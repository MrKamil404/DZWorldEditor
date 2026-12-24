//! The Realistic terrain generator: land shaped the way the Earth shapes it, by rock pushed up
//! and worn down by rivers, instead of by noise alone.
//!
//! What makes ground look real is mostly its valleys. Water runs down, gathers, and cuts into
//! the rock the faster the more of it there is, so every valley branches into smaller ones like
//! a tree and every ridge between them falls evenly to the valley floors. Noise has none of
//! that. The generator works through a list of steps ([`StepKind`]), each one a process:
//!
//! - **Base**: the ground to start from, the terrain there now or a new shape of the
//!   "Terrain shape" generator ([`crate::gen::generate_terrain_in`]), with a little roughness
//!   for the water to find its first ways.
//! - **Coastline**: polygons drawn on a shape layer are the land, an island each or the
//!   mainland when one reaches past the edge of the map; everything else goes under the sea.
//!   A line is a coast too: it is drawn on past its ends to the edges of the map, and the land
//!   lies on its left as it was drawn (or on its right, when the step says so). Each part of the
//!   map the lines cut off goes to the side most of its cells lie on, so bends of the line
//!   cannot make stray patches.
//!   The drawn line is made ragged with bays and points, the land rises from the water over a
//!   shore (or straight up as cliffs) and the sea floor falls away over a shelf. It comes before
//!   Uplift, so the ranges start inland and the rivers find the sea.
//! - **Uplift**: where the ground rises into ranges: along ridge lines and inside areas drawn as
//!   shapes, where the uplift map is painted, or, without any of them, in ranges of noise.
//! - **River erosion**: the stream power law. A river cuts down by `K · A^m · S^n`, `A` the
//!   area that drains through a place (times the rain that falls on it, see
//!   [`crate::climate`]) and `S` its slope, with `m = 0.5` and `n = 1`. It is solved with the
//!   implicit scheme of Braun and Willett (2013, "A very efficient O(n), implicit and parallel
//!   method to solve the stream power equation", the "Fastscape" method): cells are taken from
//!   the lowest up and each one moves towards the cell below it by `F / (1 + F)`, so a step can
//!   be as long as we like. The ground can keep rising while it is worn, which gives the
//!   balance of young ranges (Cordonnier et al. 2016, "Large scale terrain generation from
//!   tectonic uplift and fluvial erosion"). Layers of harder and softer rock make benches and
//!   cliffs. At the end every hollow is filled, as lakes fill with mud, so every stream reaches
//!   the sea or the edge of the map.
//! - **Slopes**: soil creeping down the slopes (diffusion) rounds the hills, as in old ranges.
//! - **Valley floors**: big rivers lay down mud in flat floors along their course.
//! - **Warp**: pushes the shapes about with noise, so ranges and coasts are less regular.
//! - **Smooth**, **Height curve**, **Sharpen ridges**, **Terraces**, **Scree** and **Detail**
//!   work at the full resolution of the map, after the others, in their order in the list:
//!   smoothing (everywhere, or only in the valleys or on the ridges), a curve of the heights
//!   (flat lowlands and steep peaks, or the other way round), sharper crests, steps of harder
//!   rock ([`crate::gen::terrace`]), slopes too steep sliding into scree
//!   ([`crate::gen::thermal_erosion`]), and fine gullies of droplet erosion
//!   ([`crate::gen::erode_droplets`]) with a little fine roughness.
//!
//! Everything else runs on a coarser grid (`sim_side` cells a side, 1024 by default:
//! about 15 m a cell on a map of 15 km), which is plenty for valleys and keeps a run of the
//! whole map to a minute or two. The change is then laid over the terrain smoothly, keeping
//! its finer detail unless the Base step made a new shape.
//!
//! The biomes of a Biomes generator can shape the land too, each in its own way: high and sharp
//! in the Alps, flat in a swamp. See [`relief`].
//!
//! Water is worked out with [`crate::analysis::Drainage`], the same code the Biomes and River
//! generators find their streams with, so their streams run in the valleys cut here.
use crate::analysis::{nearest_seed, Drainage, NO_RECEIVER};
use crate::climate::Climate;
use crate::gen::{smooth, TerrainParams};
use crate::noise::Perlin;
use crate::shapes::{PolygonIndex, ShapeKind};
use crate::terrain::Heightmap;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

pub(crate) mod paint;
mod relief;
pub use paint::UpliftPaint;
pub use relief::{agree_with_terrain, Relief, ReliefSource};

/// The generator "Realistic terrain".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LandformGen {
    pub seed: u64,
    /// The steps, worked through in their order (Detail always last). A step of a later
    /// version is left out when the file is read.
    #[serde(deserialize_with = "crate::apart::known_items")]
    pub steps: Vec<Step>,
    /// Shape layer whose lines are ridges and whose polygons are areas that rise; empty for
    /// none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub guide_layer: String,
    /// The Biomes generator whose climate is used, so both agree; `None` uses `climate`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub climate_from: Option<u64>,
    pub climate: Climate,
    /// Run the Biomes generators again after the terrain, so their streams, forests and
    /// surfaces fit the new ground.
    pub rerun_biomes: bool,
    /// Cells a side of the grid the valleys are worked out on.
    pub sim_side: u32,
    /// Width over which the result fades into the terrain round a shape, in metres.
    pub edge: f32,
    /// Where the ground rises, painted by hand.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paint: Option<UpliftPaint>,
    /// Each biome of the Biomes generator shapes its land in its own way
    /// ([`crate::biomes::BiomeRelief`]). Off in older projects, whose land stays as it was.
    #[serde(default)]
    pub by_biome: bool,
    /// Width of the strip over which the land of one biome turns into that of the next, in
    /// metres.
    pub relief_blend_m: f32,
}

/// The usual width between the land of two biomes, in metres.
const RELIEF_BLEND: f32 = 1200.0;

impl Default for LandformGen {
    fn default() -> Self {
        let mut g = Self { seed: 1, steps: Vec::new(), guide_layer: String::new(), climate_from: None, climate: Climate::default(), rerun_biomes: true, sim_side: 1024, edge: 200.0, paint: None, by_biome: false, relief_blend_m: RELIEF_BLEND };
        g.steps = preset(PRESETS[0]).map(|p| p.steps).unwrap_or_default();
        g
    }
}

/// A step of the generator, which can be switched off.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub on: bool,
    pub kind: StepKind,
}

impl Step {
    pub fn new(kind: StepKind) -> Self {
        Self { on: true, kind }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StepKind {
    Base(BaseStep),
    Coast(CoastStep),
    Uplift(UpliftStep),
    Warp(WarpStep),
    Rivers(RiverStep),
    Slopes(SlopeStep),
    Floors(FloorStep),
    Smooth(SmoothStep),
    Curve(CurveStep),
    Sharpen(SharpenStep),
    Terraces(TerraceStep),
    Scree(ScreeStep),
    Detail(DetailStep),
}

impl StepKind {
    /// Every kind, with its settings at their defaults, in the order they usually come.
    pub fn all() -> Vec<StepKind> {
        vec![
            StepKind::Base(Default::default()),
            StepKind::Coast(Default::default()),
            StepKind::Uplift(Default::default()),
            StepKind::Warp(Default::default()),
            StepKind::Rivers(Default::default()),
            StepKind::Slopes(Default::default()),
            StepKind::Floors(Default::default()),
            StepKind::Smooth(Default::default()),
            StepKind::Curve(Default::default()),
            StepKind::Sharpen(Default::default()),
            StepKind::Terraces(Default::default()),
            StepKind::Scree(Default::default()),
            StepKind::Detail(Default::default()),
        ]
    }
    pub fn name(&self) -> &'static str {
        match self {
            StepKind::Base(_) => "Base ground",
            StepKind::Coast(_) => "Coastline",
            StepKind::Uplift(_) => "Uplift",
            StepKind::Rivers(_) => "River erosion",
            StepKind::Slopes(_) => "Slopes",
            StepKind::Floors(_) => "Valley floors",
            StepKind::Warp(_) => "Warp",
            StepKind::Smooth(_) => "Smooth",
            StepKind::Curve(_) => "Height curve",
            StepKind::Sharpen(_) => "Sharpen ridges",
            StepKind::Terraces(_) => "Terraces",
            StepKind::Scree(_) => "Scree",
            StepKind::Detail(_) => "Detail",
        }
    }
    /// What the step does, in a sentence for its tooltip.
    pub fn summary(&self) -> &'static str {
        match self {
            StepKind::Base(_) => "The ground to start from: the terrain there now, or a new shape.",
            StepKind::Coast(_) => "Polygons you draw are the land, as islands or a coast; everything else goes under the sea.",
            StepKind::Uplift(_) => "Raises ranges along ridge lines, inside areas, where the uplift map is painted, or by noise.",
            StepKind::Rivers(_) => "Rivers cut branching valleys into the ground, the deeper the more water gathers.",
            StepKind::Slopes(_) => "Soil creeps down the slopes and rounds the hills, as in old ranges.",
            StepKind::Floors(_) => "Big rivers lay down flat valley floors.",
            StepKind::Warp(_) => "Pushes the shapes about with noise, so ranges and coasts look less regular.",
            StepKind::Smooth(_) => "Smooths the ground everywhere, or only in the valleys or on the ridges.",
            StepKind::Curve(_) => "Changes the heights along a curve: flat lowlands and steep peaks, or round, high hills.",
            StepKind::Sharpen(_) => "Makes the crests of the ridges sharper.",
            StepKind::Terraces(_) => "Steps and ledges of harder rock on the slopes.",
            StepKind::Scree(_) => "Slopes steeper than a limit slide down into scree.",
            StepKind::Detail(_) => "Fine gullies, scree and roughness at the full resolution of the map.",
        }
    }
    /// It works at the full resolution of the map, after the steps on the grid of the valleys.
    pub fn is_fine(&self) -> bool {
        matches!(self, StepKind::Smooth(_) | StepKind::Curve(_) | StepKind::Sharpen(_) | StepKind::Terraces(_) | StepKind::Scree(_) | StepKind::Detail(_))
    }
    /// Its place in the usual order of [`StepKind::all`].
    pub fn order(&self) -> usize {
        Self::all().iter().position(|k| std::mem::discriminant(k) == std::mem::discriminant(self)).unwrap_or(usize::MAX)
    }
}

/// Where a new step of `kind` goes in `steps`: after the steps that usually come before it.
pub fn place_for(steps: &[Step], kind: &StepKind) -> usize {
    steps.iter().position(|s| s.kind.order() > kind.order()).unwrap_or(steps.len())
}

/// The ground to start from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BaseStep {
    /// Start from a new shape instead of the terrain there now.
    pub new_shape: bool,
    pub shape: TerrainParams,
    /// Height of the roughness that gives the water its first ways, in metres, and its size.
    pub roughness: f32,
    pub roughness_size: f32,
}

impl Default for BaseStep {
    fn default() -> Self {
        Self { new_shape: false, shape: TerrainParams { kind: crate::gen::TerrainKind::Plains, base: 40.0, amplitude: 60.0, ..Default::default() }, roughness: 8.0, roughness_size: 400.0 }
    }
}

/// The coastline drawn as polygons of land.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CoastStep {
    /// Shape layer whose polygons are the land and whose lines are coasts; empty, or without
    /// either, nothing changes.
    pub layer: String,
    /// The land lies on the right of the lines as they were drawn, not on their left.
    pub land_right: bool,
    /// How far the coast wanders from the drawn line into bays and points, in metres.
    pub ragged: f32,
    /// Width over which the land rises from the water, in metres.
    pub shore: f32,
    /// 0 a gentle shore, 1 cliffs straight out of the water.
    pub cliffs: f32,
    /// Depth of the sea, in metres, reached that far out from the coast (the shelf).
    pub depth: f32,
    pub shelf: f32,
}

impl Default for CoastStep {
    fn default() -> Self {
        Self { layer: String::new(), land_right: false, ragged: 120.0, shore: 300.0, cliffs: 0.0, depth: 40.0, shelf: 1000.0 }
    }
}

/// Where the ground rises.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UpliftStep {
    /// How high the ranges rise, in metres. A ridge line with heights rises to them instead.
    pub height: f32,
    /// Width of the ranges, in metres.
    pub size: f32,
    /// How much noise breaks up the ranges, 0 to 1.
    pub noise: f32,
    /// Use the ridge lines and areas of the guide layer, and the painted uplift map.
    pub guides: bool,
    pub painted: bool,
    /// How much the land rises inland, away from the sea (or from the edge of the map where
    /// there is no sea), in metres a kilometre. It gives the rivers their way to the sea.
    #[serde(default = "default_inland")]
    pub inland: f32,
}

fn default_inland() -> f32 {
    10.0
}

impl Default for UpliftStep {
    fn default() -> Self {
        Self { height: 450.0, size: 3000.0, noise: 0.5, guides: true, painted: true, inland: default_inland() }
    }
}

/// River erosion.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct RiverStep {
    /// How hard the rivers cut, 0 to 1.
    pub strength: f32,
    /// How long they work, in rounds.
    pub time: u32,
    /// How much the ground keeps rising while it is worn, 0 to 1: young, sharp ranges.
    pub uplift: f32,
    /// How much harder and softer layers of rock differ, 0 to 1, and how thick they are in
    /// metres.
    pub rock: f32,
    pub rock_layer: f32,
    /// How much soil creeps down the slopes meanwhile, 0 to 1.
    pub slopes: f32,
    /// Keep the highest point as high as before.
    pub keep_height: bool,
    /// Leave the larger, deeper hollows empty for lakes (the Lakes generator fills them) instead
    /// of filling every hollow so its streams reach the sea. Off in older projects.
    pub keep_lakes: bool,
    /// The smallest hollow kept, in hectares, and its least depth in metres.
    pub lake_ha: f32,
    pub lake_depth: f32,
}

impl Default for RiverStep {
    fn default() -> Self {
        Self { strength: 0.5, time: 120, uplift: 0.4, rock: 0.3, rock_layer: 60.0, slopes: 0.15, keep_height: true, keep_lakes: false, lake_ha: 2.0, lake_depth: 3.0 }
    }
}

/// Soil creeping down slopes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SlopeStep {
    /// How much the hills are rounded, 0 to 1.
    pub amount: f32,
}

impl Default for SlopeStep {
    fn default() -> Self {
        Self { amount: 0.3 }
    }
}

/// Flat floors of big valleys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FloorStep {
    /// The land that drains into a river before it lays down a floor, in km².
    pub min_area: f32,
    /// Half the width of the floor where it begins, in metres; it widens downstream.
    pub width: f32,
    /// How flat the floor is, 0 to 1.
    pub flatness: f32,
}

impl Default for FloorStep {
    fn default() -> Self {
        Self { min_area: 4.0, width: 60.0, flatness: 0.6 }
    }
}

/// Noise that pushes the shapes about.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WarpStep {
    /// How far, in metres, and the size of the waves, in metres.
    pub amount: f32,
    pub size: f32,
}

impl Default for WarpStep {
    fn default() -> Self {
        Self { amount: 150.0, size: 1500.0 }
    }
}

/// Where Smooth works.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmoothWhere {
    #[default]
    All,
    Valleys,
    Ridges,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SmoothStep {
    /// 0 to 1.
    pub amount: f32,
    /// Size of what is smoothed away, in metres.
    pub size: f32,
    pub only: SmoothWhere,
}

impl Default for SmoothStep {
    fn default() -> Self {
        Self { amount: 0.5, size: 30.0, only: SmoothWhere::All }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CurveStep {
    /// -1 to 1: above 0 flatter lowlands and steeper peaks, below 0 rounder, higher hills.
    pub amount: f32,
}

impl Default for CurveStep {
    fn default() -> Self {
        Self { amount: 0.4 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharpenStep {
    /// 0 to 1, and the width of the crests, in metres.
    pub amount: f32,
    pub size: f32,
}

impl Default for SharpenStep {
    fn default() -> Self {
        Self { amount: 0.5, size: 150.0 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerraceStep {
    /// Height of a step, in metres; how sharp its edge is and how much of it is laid on, 0 to 1.
    pub step: f32,
    pub sharpness: f32,
    pub amount: f32,
}

impl Default for TerraceStep {
    fn default() -> Self {
        Self { step: 15.0, sharpness: 0.6, amount: 0.6 }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreeStep {
    /// Steepest slope that stays, in degrees, and how many times the scree slides.
    pub talus: f32,
    pub passes: u32,
}

impl Default for ScreeStep {
    fn default() -> Self {
        Self { talus: 38.0, passes: 30 }
    }
}

/// Detail at the full resolution.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DetailStep {
    /// Droplets of rain a square kilometre, which wear fine gullies.
    pub droplets: f32,
    /// Slopes steeper than this many degrees slide down into scree; 0 for none.
    pub talus: f32,
    /// Height of the fine roughness, in metres.
    pub roughness: f32,
}

impl Default for DetailStep {
    fn default() -> Self {
        Self { droplets: 1500.0, talus: 0.0, roughness: 0.6 }
    }
}

/// Names of the built-in presets.
pub const PRESETS: [&str; 6] = ["Young mountains", "Old worn hills", "Plateau with gorges", "Coastal hills", "Rolling lowland", LAND_OF_BIOMES];

/// The preset for maps of several biomes: a step of every kind, and each biome takes what suits
/// it. The numbers of the built-in biomes are made for it.
pub const LAND_OF_BIOMES: &str = "Land of the biomes";

/// The steps of a built-in preset.
pub fn preset(name: &str) -> Option<LandformGen> {
    use StepKind as K;
    let base = |roughness: f32| K::Base(BaseStep { roughness, ..Default::default() });
    let up = |height: f32, size: f32, noise: f32| K::Uplift(UpliftStep { height, size, noise, ..Default::default() });
    let steps: Vec<StepKind> = match name {
        "Young mountains" => vec![
            base(10.0),
            up(650.0, 3500.0, 0.6),
            K::Rivers(RiverStep { strength: 0.6, time: 150, uplift: 0.6, rock: 0.35, slopes: 0.08, ..Default::default() }),
            K::Floors(FloorStep { min_area: 8.0, width: 40.0, flatness: 0.5 }),
            K::Sharpen(SharpenStep { amount: 0.4, size: 200.0 }),
            K::Detail(DetailStep { droplets: 2000.0, talus: 38.0, roughness: 0.8 }),
        ],
        "Old worn hills" => vec![
            base(6.0),
            up(260.0, 4000.0, 0.5),
            K::Rivers(RiverStep { strength: 0.45, time: 110, uplift: 0.15, rock: 0.15, slopes: 0.35, ..Default::default() }),
            K::Slopes(SlopeStep { amount: 0.4 }),
            K::Floors(FloorStep { min_area: 3.0, width: 70.0, flatness: 0.7 }),
            K::Smooth(SmoothStep { amount: 0.5, size: 60.0, only: SmoothWhere::Ridges }),
            K::Detail(DetailStep { droplets: 1500.0, talus: 0.0, roughness: 0.5 }),
        ],
        "Plateau with gorges" => vec![
            K::Base(BaseStep { new_shape: true, shape: TerrainParams { kind: crate::gen::TerrainKind::Highlands, base: 60.0, amplitude: 260.0, ..Default::default() }, roughness: 6.0, roughness_size: 300.0 }),
            K::Rivers(RiverStep { strength: 0.7, time: 130, uplift: 0.0, rock: 0.8, rock_layer: 40.0, slopes: 0.03, keep_height: true, ..Default::default() }),
            K::Terraces(TerraceStep { step: 20.0, sharpness: 0.7, amount: 0.5 }),
            K::Scree(ScreeStep { talus: 42.0, passes: 30 }),
            K::Detail(DetailStep { droplets: 1200.0, talus: 0.0, roughness: 0.5 }),
        ],
        "Coastal hills" => vec![
            K::Base(BaseStep { new_shape: true, shape: TerrainParams { kind: crate::gen::TerrainKind::Coast, base: 50.0, amplitude: 160.0, ..Default::default() }, roughness: 6.0, roughness_size: 400.0 }),
            up(180.0, 3000.0, 0.7),
            K::Warp(WarpStep { amount: 120.0, size: 1500.0 }),
            K::Rivers(RiverStep { strength: 0.5, time: 110, uplift: 0.25, rock: 0.2, slopes: 0.2, ..Default::default() }),
            K::Floors(FloorStep { min_area: 3.0, width: 60.0, flatness: 0.7 }),
            K::Detail(DetailStep { droplets: 1500.0, talus: 0.0, roughness: 0.5 }),
        ],
        "Rolling lowland" => vec![
            base(4.0),
            up(90.0, 5000.0, 0.6),
            K::Rivers(RiverStep { strength: 0.35, time: 80, uplift: 0.1, rock: 0.0, slopes: 0.4, ..Default::default() }),
            K::Slopes(SlopeStep { amount: 0.5 }),
            K::Floors(FloorStep { min_area: 2.0, width: 90.0, flatness: 0.8 }),
            K::Smooth(SmoothStep { amount: 0.4, size: 40.0, only: SmoothWhere::All }),
            K::Curve(CurveStep { amount: 0.35 }),
            K::Detail(DetailStep { droplets: 1000.0, talus: 0.0, roughness: 0.4 }),
        ],
        LAND_OF_BIOMES => vec![
            base(8.0),
            K::Uplift(UpliftStep { height: 480.0, size: 3000.0, noise: 0.6, inland: 9.0, ..Default::default() }),
            K::Rivers(RiverStep { strength: 0.55, time: 140, uplift: 0.45, rock: 0.25, slopes: 0.16, ..Default::default() }),
            K::Slopes(SlopeStep { amount: 0.2 }),
            K::Floors(FloorStep { min_area: 4.0, width: 60.0, flatness: 0.6 }),
            K::Smooth(SmoothStep { amount: 0.5, size: 60.0, only: SmoothWhere::Ridges }),
            K::Sharpen(SharpenStep { amount: 0.35, size: 200.0 }),
            K::Terraces(TerraceStep { step: 18.0, sharpness: 0.4, amount: 0.55 }),
            K::Scree(ScreeStep { talus: 42.0, passes: 30 }),
            K::Detail(DetailStep { droplets: 1500.0, talus: 0.0, roughness: 0.6 }),
        ],
        _ => return None,
    };
    Some(LandformGen { by_biome: name == LAND_OF_BIOMES, steps: steps.into_iter().map(Step::new).collect(), ..LandformGen { steps: Vec::new(), ..default_settings() } })
}

/// The presets whose ground suits a biome, the best first; none for a biome that is not known.
fn presets_of(b: &crate::biomes::Biome) -> &'static [&'static str] {
    // A second one of a kind has a number after its name.
    let is = |n: &str| b.name.strip_prefix(n).is_some_and(|r| r.is_empty() || r.trim().parse::<u32>().is_ok());
    const FOR: [(&str, &[&str]); 12] = [
        ("Central Europe (Chernarus)", &["Old worn hills", "Coastal hills"]),
        ("Summer countryside (Livonia)", &["Old worn hills", "Rolling lowland"]),
        ("Arctic and volcanic (Sakhal)", &["Young mountains", "Coastal hills"]),
        ("Desert and steppe (Takistan)", &["Plateau with gorges"]),
        ("Alpine mountains", &["Young mountains"]),
        ("Winter forest", &["Old worn hills", "Young mountains"]),
        ("First snow (early winter)", &["Old worn hills", "Young mountains"]),
        ("Taiga in late autumn", &["Old worn hills", "Rolling lowland"]),
        ("Dry steppe", &["Rolling lowland", "Plateau with gorges"]),
        ("Dry steppe (Chernarus and Livonia)", &["Rolling lowland", "Plateau with gorges"]),
        ("Mediterranean coast", &["Coastal hills"]),
        ("Swamp", &["Rolling lowland"]),
    ];
    FOR.iter().find(|(n, _)| is(n)).map_or(&[], |(_, p)| *p)
}

/// The preset whose ground suits the biomes of a generator best, each biome counting by its
/// share of the land. `None` when no biome is known.
///
/// Biomes whose land is as different as mountains and a lowland get [`LAND_OF_BIOMES`], as no
/// single land suits them.
pub fn preset_for(g: &crate::biomes::BiomeGen) -> Option<&'static str> {
    let (low, high) = g.active().filter(|(_, e)| e.share > 0.0 || !e.shape_layer.is_empty()).map(|(_, e)| e.biome.relief().height).fold((f32::MAX, f32::MIN), |m, h| (m.0.min(h), m.1.max(h)));
    if high > low.max(0.01) * 1.5 {
        return Some(LAND_OF_BIOMES);
    }
    let even = g.active().all(|(_, e)| e.share <= 0.0);
    let score = |name: &str| g.active().map(|(_, e)| {
        let share = if even { 1.0 } else { e.share.max(0.0) };
        // The second choice counts half.
        presets_of(&e.biome).iter().position(|p| *p == name).map_or(0.0, |k| share / (k + 1) as f32)
    }).sum::<f32>();
    let mut best: Option<(&'static str, f32)> = None;
    for name in PRESETS {
        let s = score(name);
        if s > best.map_or(0.0, |b| b.1) { best = Some((name, s)); }
    }
    best.map(|b| b.0)
}

/// The settings of a new generator without any steps.
fn default_settings() -> LandformGen {
    LandformGen { seed: 1, steps: Vec::new(), guide_layer: String::new(), climate_from: None, climate: Climate::default(), rerun_biomes: true, sim_side: 1024, edge: 200.0, paint: None, by_biome: false, relief_blend_m: RELIEF_BLEND }
}

impl LandformGen {
    /// Takes the steps of a built-in preset, keeping everything else.
    pub fn take_preset(&mut self, name: &str) {
        if let Some(p) = preset(name) {
            self.steps = p.steps;
            self.by_biome |= p.by_biome;
        }
    }

    /// The shape layers of its Coastline steps.
    pub fn coast_layers(&self) -> Vec<&str> {
        self.steps.iter().filter_map(|s| if let StepKind::Coast(c) = &s.kind { Some(c.layer.as_str()) } else { None }).filter(|l| !l.is_empty()).collect()
    }

    /// The shape layers it reads: the guide layer and those of its Coastline steps.
    pub fn layers_used(&self) -> Vec<&str> {
        let mut out = self.coast_layers();
        if !self.guide_layer.is_empty() { out.push(&self.guide_layer); }
        out
    }

    /// The Biomes generator of `w` whose climate this one uses, when there still is one.
    pub fn climate_source<'a>(&self, w: &'a World) -> Option<&'a crate::library::GeneratorInstance> {
        let id = self.climate_from?;
        w.generators.iter().find(|g| g.id == id && matches!(g.kind, crate::library::GeneratorKind::Biomes(_)))
    }

    /// The Biomes generator whose biomes suit or shape the land: the one it follows, or the
    /// first of the project.
    pub fn biomes_source<'a>(&self, w: &'a World) -> Option<&'a crate::library::GeneratorInstance> {
        self.climate_source(w).or_else(|| w.generators.iter().find(|g| matches!(g.kind, crate::library::GeneratorKind::Biomes(_))))
    }

    /// The climate the rain comes from: that of the Biomes generator it follows, or its own.
    pub fn climate_in(&self, w: &World) -> Climate {
        match self.climate_source(w).map(|g| &g.kind) {
            Some(crate::library::GeneratorKind::Biomes(b)) => b.climate.clone(),
            _ => self.climate.clone(),
        }
    }
}

/// Ridge lines and areas that rise, from a shape layer.
#[derive(Clone, Default)]
pub struct Guides {
    /// Points of each line, with the height of each point when the line has them.
    pub lines: Vec<(Vec<[f32; 2]>, Vec<f32>)>,
    pub areas: Vec<Vec<[f32; 2]>>,
    /// The land of the Coastline steps, by the name of their shape layer.
    pub land: Vec<(String, Land)>,
}

impl Guides {
    pub fn of_layer(w: &World, layer: &str) -> Self {
        let mut g = Guides::default();
        let Some(l) = w.shape_layers.iter().find(|l| !layer.is_empty() && l.name == layer) else { return g };
        for s in &l.shapes {
            match s.kind {
                ShapeKind::Polyline if s.points.len() >= 2 => {
                    let heights = if s.heights.len() == s.points.len() { s.heights.clone() } else { Vec::new() };
                    g.lines.push((s.points.clone(), heights));
                }
                ShapeKind::Polygon if s.points.len() >= 3 => g.areas.push(s.points.clone()),
                _ => {}
            }
        }
        g
    }
    pub fn is_empty(&self) -> bool {
        self.lines.is_empty() && self.areas.is_empty()
    }

    /// The ridges and areas of the guide layer of `g` and the land of its Coastline steps.
    pub fn of(w: &World, g: &LandformGen) -> Self {
        let mut out = Self::of_layer(w, &g.guide_layer);
        for name in g.coast_layers() {
            if let Some(l) = w.shape_layers.iter().find(|l| l.name == name) {
                let land = Land {
                    polygons: PolygonIndex::new(l),
                    lines: l.shapes.iter().filter(|s| s.kind == ShapeKind::Polyline && s.points.len() >= 2).map(|s| s.points.clone()).collect(),
                };
                if !land.is_empty() && !out.land.iter().any(|(n, _)| n == name) {
                    out.land.push((name.to_string(), land));
                }
            }
        }
        out
    }
}

/// The land of a Coastline step: polygons of land and lines of coast.
#[derive(Clone, Default)]
pub struct Land {
    pub polygons: PolygonIndex,
    pub lines: Vec<Vec<[f32; 2]>>,
}

impl Land {
    pub fn is_empty(&self) -> bool {
        self.polygons.is_empty() && self.lines.is_empty()
    }
}

/// What a run works with besides the generator itself.
pub struct Inputs<'a> {
    pub sea: f32,
    /// The shapes it is put on; `None` for the whole map.
    pub area: Option<&'a PolygonIndex>,
    pub guides: &'a Guides,
    /// The climate the rain comes from.
    pub climate: &'a Climate,
    /// The land of the biomes; `None` takes the steps as they are everywhere.
    pub relief: Option<&'a Relief>,
}

/// The valleys worked out on the coarse grid: the ground before and after.
pub struct Sim {
    pub before: Heightmap,
    pub after: Heightmap,
    /// Cells of the map a cell of the grid stands for.
    factor: usize,
    /// How much of the finer detail of the terrain is kept, 0 to 1.
    keep_detail: f32,
}

/// The coarse grid and what the steps keep on it.
struct Field {
    h: Heightmap,
    /// Metres from the map's corner of the vertex of each cell.
    offset: f32,
    /// Cells that stay as they are: outside the area.
    fixed: Vec<bool>,
    /// Cells where the water leaves and rivers cut no deeper: those outside the area and on
    /// the edge of the map.
    outlet: Vec<bool>,
    /// Where the ground keeps rising, 0 to 1.
    uplift: Vec<f32>,
    rain: Option<Vec<f32>>,
    sea: f32,
    seed: u64,
}

impl Field {
    #[inline]
    fn pos(&self, c: usize) -> (f32, f32) {
        let (i, j) = (c % self.h.cols, c / self.h.cols);
        (i as f32 * self.h.cell + self.offset, j as f32 * self.h.cell + self.offset)
    }

    /// A setting of the biomes for each cell.
    fn setting(&self, r: Option<&Relief>, kind: usize) -> Option<Vec<f32>> {
        r.map(|r| (0..self.h.data.len()).into_par_iter().map(|c| { let (x, z) = self.pos(c); r.at(kind, x, z) }).collect())
    }
}

/// Runs the steps on the terrain `full` and gives the new terrain.
pub fn run(full: &Heightmap, g: &LandformGen, inp: &Inputs, job: &Job) -> Result<Heightmap> {
    let sim = simulate(full, g, inp, g.sim_side as usize, job)?;
    finish(full, &sim, g, inp, job)
}

/// Works out the valleys on a grid of at most `side` cells a side; a small one is a quick
/// preview.
pub fn simulate(full: &Heightmap, g: &LandformGen, inp: &Inputs, side: usize, job: &Job) -> Result<Sim> {
    let side = side.clamp(32, 4096);
    let before = crate::analysis::downsample(full, side);
    let factor = full.cols.max(full.rows).div_ceil(side.max(1)).max(1);
    let (cols, rows) = (before.cols, before.rows);
    let mut f = Field { offset: (factor as f32 - 1.0) * 0.5 * full.cell, fixed: Vec::new(), outlet: Vec::new(), uplift: vec![0.0; cols * rows], rain: None, sea: inp.sea, seed: g.seed, h: before.clone() };
    f.fixed = (0..cols * rows)
        .into_par_iter()
        .map(|c| {
            let (i, j) = (c % cols, c / cols);
            let (x, z) = (i as f32 * before.cell + f.offset, j as f32 * before.cell + f.offset);
            inp.area.is_some_and(|a| !a.contains(x, z))
        })
        .collect();
    // Water leaves at the sea, at the edge of the map and round the area, as everywhere else
    // in the editor (see `analysis::Drainage`), so the streams the Biomes generator finds run
    // where the rivers cut their valleys.
    f.outlet = (0..cols * rows).map(|c| { let (i, j) = (c % cols, c / cols); f.fixed[c] || i == 0 || j == 0 || i + 1 == cols || j + 1 == rows }).collect();
    let mut keep_detail = 1.0f32;
    let steps: Vec<&StepKind> = g.steps.iter().filter(|s| s.on && !s.kind.is_fine()).map(|s| &s.kind).collect();
    for (k, s) in steps.iter().enumerate() {
        job.stage(s.name());
        let share = |p: f32| job.set_progress((k as f32 + p) / steps.len() as f32);
        match s {
            StepKind::Base(b) => {
                if b.new_shape {
                    keep_detail *= 1.0 - b.shape.blend.clamp(0.0, 1.0);
                }
                base(&mut f, b, inp, full);
            }
            StepKind::Coast(c) => {
                if let Some((_, land)) = inp.guides.land.iter().find(|(n, _)| *n == c.layer) {
                    coast(&mut f, c, land);
                }
            }
            StepKind::Uplift(u) => uplift(&mut f, u, g, inp),
            StepKind::Warp(w) => warp(&mut f, w),
            StepKind::Rivers(r) => {
                if f.rain.is_none() {
                    f.rain = crate::climate::relative_rain(&f.h, f.sea, inp.climate);
                }
                rivers(&mut f, r, inp.relief, job, &share)?;
            }
            StepKind::Slopes(s) => {
                // More rounds where the soil creeps the most, and as much less in each elsewhere.
                let creep = f.setting(inp.relief, relief::CREEP);
                let top = creep.as_ref().map_or(1.0, |c| c.iter().copied().fold(0.01, f32::max));
                let share: Option<Vec<f32>> = creep.map(|c| c.into_iter().map(|v| v / top).collect());
                let rounds = (s.amount.clamp(0.0, 1.0) * 60.0 * top.min(5.0)).round() as u32;
                for _ in 0..rounds {
                    diffuse(&mut f.h, &f.fixed, 0.5, share.as_deref());
                }
            }
            StepKind::Floors(fl) => floors(&mut f, fl, inp.relief),
            _ => {}
        }
        job.check()?;
    }
    Ok(Sim { before, after: f.h, factor, keep_detail })
}

/// Lays the valleys over the terrain `full`, adds the Detail steps and fades the result into
/// the terrain round the area.
pub fn finish(full: &Heightmap, sim: &Sim, g: &LandformGen, inp: &Inputs, job: &Job) -> Result<Heightmap> {
    job.stage("Laying the valleys over the terrain");
    let mut out = full.clone();
    let (before, after) = (&sim.before, &sim.after);
    // The vertex of a grid cell stands in the middle of the cells of the map it covers.
    let shift = (sim.factor as f32 - 1.0) * 0.5 * full.cell;
    let keep = sim.keep_detail;
    let cols = full.cols;
    out.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            let (x, z) = (i as f32 * full.cell - shift, j as f32 * full.cell - shift);
            let (a, b) = (after.sample_smooth(x, z), before.sample_smooth(x, z));
            *v = a + keep * (*v - b);
        }
    });
    for s in g.steps.iter().filter(|s| s.on && s.kind.is_fine()) {
        job.stage(s.kind.name());
        // How much of the step each biome takes, and the most that makes sense.
        let part = match &s.kind {
            StepKind::Smooth(m) => Some((relief::CREEP, 1.0 / m.amount.clamp(0.01, 1.0))),
            StepKind::Sharpen(_) => Some((relief::CRESTS, 5.0)),
            StepKind::Terraces(t) => Some((relief::BENCHES, 1.0 / t.amount.clamp(0.01, 1.0))),
            _ => None,
        };
        let was = part.zip(inp.relief).map(|(p, r)| (p, r, out.data.clone()));
        match &s.kind {
            StepKind::Smooth(m) => smooth_ground(&mut out, m),
            StepKind::Curve(c) => curve(&mut out, c, inp.sea),
            StepKind::Sharpen(r) => sharpen(&mut out, r, inp.sea),
            StepKind::Terraces(t) => terraces(&mut out, t, inp.sea),
            StepKind::Scree(r) => crate::gen::thermal_erosion(&mut out, r.passes.clamp(1, 500), r.talus.clamp(5.0, 89.0), job),
            StepKind::Detail(d) => detail(&mut out, d, g.seed, inp, job),
            _ => {}
        }
        if let Some(((kind, most), r, was)) = was {
            let cell = out.cell;
            out.data.par_chunks_mut(cols).zip(was.par_chunks(cols)).enumerate().for_each(|(j, (row, was))| {
                for (i, (v, was)) in row.iter_mut().zip(was).enumerate() {
                    *v = was + (*v - was) * r.at(kind, i as f32 * cell, j as f32 * cell).min(most);
                }
            });
        }
        job.check()?;
    }
    if let Some(r) = inp.relief {
        relief::sand_and_bogs(&mut out, after, shift, r, inp, g.seed);
    }
    if let Some(area) = inp.area {
        crate::gen::blend_in_area(full, &mut out, area, g.edge);
    }
    Ok(out)
}

// ---------------------------------------------------------------- the steps

fn base(f: &mut Field, b: &BaseStep, inp: &Inputs, full: &Heightmap) {
    if b.new_shape {
        // The shape fits the area as the Terrain shape generator fits it.
        let size = full.cols.max(full.rows) as f32 * full.cell;
        let frame = inp.area.map(|_| area_frame(f, size));
        crate::gen::generate_terrain_in(&mut f.h, &b.shape, frame, &Job::default());
        if let Some(height) = f.setting(inp.relief, relief::HEIGHT) {
            // The hills of the shape stand on its foot, higher or lower by biome.
            let foot = b.shape.base.max(f.sea);
            f.h.data.iter_mut().zip(height).filter(|(v, _)| **v > foot).for_each(|(v, k)| *v = foot + (*v - foot) * k);
        }
    }
    if b.roughness > 0.0 {
        let n = Perlin::new(f.seed ^ 0x0ba5e);
        let s = 1.0 / b.roughness_size.max(10.0);
        let rough: Vec<f32> = (0..f.h.data.len()).into_par_iter().map(|c| {
            let (x, z) = f.pos(c);
            n.fbm(x * s, z * s, 4, 0.5, 2.0) * b.roughness * inp.relief.map_or(1.0, |r| r.at(relief::HEIGHT, x, z).sqrt().clamp(0.15, 1.3))
        }).collect();
        for (c, r) in rough.into_iter().enumerate() {
            if !f.fixed[c] && f.h.data[c] >= f.sea {
                f.h.data[c] += r;
            }
        }
    }
}

/// Puts the land inside the polygons of `land` and the sea round it.
/// Which cells of the grid of `f` lie on the land side of the coast lines.
fn land_of_lines(f: &Field, lines: &[Vec<[f32; 2]>], right: bool) -> Vec<bool> {
    let (cols, rows, cell) = (f.h.cols, f.h.rows, f.h.cell);
    let n = cols * rows;
    let size = cols.max(rows) as f32 * cell;
    // Each line runs on straight past its ends, beyond the edges of the map.
    let mut segments: Vec<([f32; 2], [f32; 2])> = Vec::new();
    for l in lines {
        let mut pts = l.clone();
        pts.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01);
        if pts.len() < 2 {
            continue;
        }
        let out = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = dx.hypot(dz).max(1e-3);
            [b[0] + dx / len * size * 2.0, b[1] + dz / len * size * 2.0]
        };
        let (first, last) = (out(pts[1], pts[0]), out(pts[pts.len() - 2], pts[pts.len() - 1]));
        pts.insert(0, first);
        pts.push(last);
        segments.extend(pts.windows(2).map(|w| (w[0], w[1])));
    }
    // The line as a wall of cells, with the segment each wall cell belongs to.
    let mut seg = vec![f32::NAN; n];
    let cell_of = |x: f32, z: f32| {
        let (i, j) = (((x - f.offset) / cell).round(), ((z - f.offset) / cell).round());
        (i >= 0.0 && j >= 0.0 && i < cols as f32 && j < rows as f32).then(|| j as usize * cols + i as usize)
    };
    for (k, (a, b)) in segments.iter().enumerate() {
        // Only the part of the segment over the map.
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = (len / (cell * 0.3)).ceil() as usize;
        let (lo, hi) = (-cell, size + cell);
        for t in 0..=steps {
            let u = t as f32 / steps.max(1) as f32;
            let (x, z) = (a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u);
            if x < lo || z < lo || x > hi || z > hi {
                continue;
            }
            if let Some(c) = cell_of(x, z) {
                seg[c] = k as f32;
            }
        }
    }
    // The side of the nearest segment, for every cell: + on the left of it as drawn.
    let (_, nearest) = crate::analysis::nearest_seed(&seg, cols, rows, cell);
    let side: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|c| {
            let Some((a, b)) = (!nearest[c].is_nan()).then(|| segments[nearest[c] as usize]) else { return 0.0 };
            let (x, z) = f.pos(c);
            let cross = (b[0] - a[0]) * (z - a[1]) - (b[1] - a[1]) * (x - a[0]);
            cross.signum()
        })
        .collect();
    // The parts of the map between the walls, each going whole to the side most of it lies on.
    let mut part = vec![usize::MAX; n];
    let mut votes: Vec<f32> = Vec::new();
    for start in 0..n {
        if part[start] != usize::MAX || !seg[start].is_nan() {
            continue;
        }
        let id = votes.len();
        let mut vote = 0.0;
        let mut stack = vec![start];
        part[start] = id;
        while let Some(c) = stack.pop() {
            vote += side[c];
            let (i, j) = (c % cols, c / cols);
            for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (ni, nj) = (i as i64 + di, j as i64 + dj);
                if ni < 0 || nj < 0 || ni >= cols as i64 || nj >= rows as i64 {
                    continue;
                }
                let k = nj as usize * cols + ni as usize;
                if part[k] == usize::MAX && seg[k].is_nan() {
                    part[k] = id;
                    stack.push(k);
                }
            }
        }
        votes.push(vote);
    }
    let left_is_land = !right;
    (0..n)
        .map(|c| {
            let left = match part[c] {
                usize::MAX => side[c] >= 0.0,
                p => votes[p] >= 0.0,
            };
            left == left_is_land
        })
        .collect()
}

fn coast(f: &mut Field, c: &CoastStep, land: &Land) {
    let (cols, rows, cell) = (f.h.cols, f.h.rows, f.h.cell);
    let n = cols * rows;
    let by_lines = (!land.lines.is_empty()).then(|| land_of_lines(f, &land.lines, c.land_right));
    let line_land = |x: f32, z: f32| {
        by_lines.as_ref().is_some_and(|l| {
            let i = ((x - f.offset) / cell).round().clamp(0.0, (cols - 1) as f32) as usize;
            let j = ((z - f.offset) / cell).round().clamp(0.0, (rows - 1) as f32) as usize;
            l[j * cols + i]
        })
    };
    // The drawn line is looked up at a place pushed about by noise, which makes bays and
    // points of the size of `ragged`.
    let warp = Perlin::new(f.seed ^ 0xc0a57);
    let ragged = c.ragged.max(0.0);
    let s = 1.0 / (ragged * 4.0).max(cell * 4.0);
    let inside: Vec<bool> = (0..n)
        .into_par_iter()
        .map(|k| {
            let (x, z) = f.pos(k);
            let (dx, dz) = if ragged > 0.0 { (warp.fbm(x * s, z * s, 4, 0.55, 2.0) * ragged * 1.6, warp.fbm(x * s + 31.7, z * s - 12.3, 4, 0.55, 2.0) * ragged * 1.6) } else { (0.0, 0.0) };
            land.polygons.contains(x + dx, z + dz) || line_land(x + dx, z + dz)
        })
        .collect();
    let outside: Vec<bool> = inside.iter().map(|v| !v).collect();
    // Metres to the water from the land, and to the land from the water.
    let to_water = crate::analysis::distance_field(&outside, cols, rows, cell);
    let to_land = crate::analysis::distance_field(&inside, cols, rows, cell);
    let shore = (c.shore * (1.0 - 0.9 * c.cliffs.clamp(0.0, 1.0))).max(cell);
    let sea = f.sea;
    for k in 0..n {
        if f.fixed[k] {
            continue;
        }
        let h = &mut f.h.data[k];
        if inside[k] {
            let d = if to_water[k] < f32::MAX { to_water[k] } else { f32::MAX };
            let ground = h.max(sea + 1.5);
            let t = smooth(0.0, shore, d);
            *h = sea + 0.5 + (ground - sea - 0.5) * t;
        } else {
            let d = if to_land[k] < f32::MAX { to_land[k] } else { f32::MAX };
            // A steep step just off the shore, then the shelf.
            let floor = sea - 0.5 - c.depth.max(0.0) * (0.15 * smooth(0.0, cell * 3.0, d) + 0.85 * smooth(0.0, c.shelf.max(cell), d));
            *h = h.min(floor);
        }
    }
}

/// Pushes the ground, and where it keeps rising, about with noise.
fn warp(f: &mut Field, w: &WarpStep) {
    if w.amount <= 0.0 {
        return;
    }
    let (cols, cell) = (f.h.cols, f.h.cell);
    let n = Perlin::new(f.seed ^ 0x3a4b);
    let s = 1.0 / w.size.max(cell * 4.0);
    let before = f.h.clone();
    let lift = Heightmap { data: f.uplift.clone(), ..before.clone() };
    let moved: Vec<(f32, f32)> = (0..before.data.len())
        .into_par_iter()
        .map(|c| {
            let (x, z) = ((c % cols) as f32 * cell, (c / cols) as f32 * cell);
            let (dx, dz) = (n.fbm(x * s, z * s, 4, 0.5, 2.0) * w.amount, n.fbm(x * s + 41.3, z * s - 7.9, 4, 0.5, 2.0) * w.amount);
            (before.sample_smooth(x + dx, z + dz), lift.sample_smooth(x + dx, z + dz))
        })
        .collect();
    for (c, (h, u)) in moved.into_iter().enumerate() {
        if !f.fixed[c] {
            f.h.data[c] = h;
            f.uplift[c] = u.clamp(0.0, 1.0);
        }
    }
}

/// The ground blurred over about `size` metres, twice for a soft result.
fn blurred(h: &Heightmap, size: f32) -> Vec<f32> {
    let r = ((size / h.cell) * 0.5).round().max(1.0) as usize;
    let once = crate::analysis::box_blur(&h.data, h.cols, h.rows, r);
    crate::analysis::box_blur(&once, h.cols, h.rows, r)
}

fn smooth_ground(h: &mut Heightmap, m: &SmoothStep) {
    let b = blurred(h, m.size);
    let amount = m.amount.clamp(0.0, 1.0);
    // How much a place lies below (a valley) or above (a ridge) the ground round it, against
    // the size: a hollow of a tenth of the size is a valley through and through.
    let scale = (m.size * 0.1).max(0.2);
    h.data.par_iter_mut().zip(b.par_iter()).for_each(|(v, b)| {
        let w = match m.only {
            SmoothWhere::All => 1.0,
            SmoothWhere::Valleys => smooth(0.0, scale, *b - *v),
            SmoothWhere::Ridges => smooth(0.0, scale, *v - *b),
        };
        *v += (*b - *v) * amount * w;
    });
}

fn curve(h: &mut Heightmap, c: &CurveStep, sea: f32) {
    let top = h.data.par_iter().copied().reduce(|| f32::MIN, f32::max);
    if top <= sea + 1.0 {
        return;
    }
    let span = top - sea;
    let gamma = 2f32.powf(c.amount.clamp(-1.0, 1.0) * 1.5);
    h.data.par_iter_mut().filter(|v| **v > sea).for_each(|v| *v = sea + span * ((*v - sea) / span).powf(gamma));
}

fn sharpen(h: &mut Heightmap, r: &SharpenStep, sea: f32) {
    let b = blurred(h, r.size);
    let amount = r.amount.clamp(0.0, 1.0) * 1.5;
    h.data.par_iter_mut().zip(b.par_iter()).filter(|(v, _)| **v > sea).for_each(|(v, b)| *v += (*v - *b).max(0.0) * amount);
}

fn terraces(h: &mut Heightmap, t: &TerraceStep, sea: f32) {
    let mut stepped = h.clone();
    crate::gen::terrace(&mut stepped, t.step, t.sharpness.clamp(0.0, 1.0));
    let amount = t.amount.clamp(0.0, 1.0);
    h.data.par_iter_mut().zip(stepped.data.par_iter()).filter(|(v, _)| **v > sea).for_each(|(v, s)| *v += (s.max(sea + 0.3) - *v) * amount);
}

/// The rectangle round the cells that are not fixed, in metres.
fn area_frame(f: &Field, size: f32) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for c in (0..f.fixed.len()).filter(|c| !f.fixed[*c]) {
        let (x, z) = f.pos(c);
        b = [b[0].min(x), b[1].min(z), b[2].max(x), b[3].max(z)];
    }
    if b[0] > b[2] { [0.0, 0.0, size, size] } else { b }
}

/// How far the land of a map without a sea keeps rising from where its water leaves, in metres.
const LEAN: f32 = 6000.0;

fn uplift(f: &mut Field, u: &UpliftStep, g: &LandformGen, inp: &Inputs) {
    let (cols, rows, cell) = (f.h.cols, f.h.rows, f.h.cell);
    let n = cols * rows;
    let half = (u.size * 0.5).max(cell * 2.0);
    let noise = Perlin::new(f.seed ^ 0x0011f7);
    let warp = Perlin::new(f.seed ^ 0x77aa);
    let s = 1.0 / u.size.max(50.0);
    // Ranges of noise in 0..1: sharp crests where ridged noise is high, in belts where a
    // coarser noise lets them be.
    let ranges: Vec<f32> = (0..n)
        .into_par_iter()
        .map(|c| {
            let (x, z) = f.pos(c);
            let (x, z) = (x + warp.fbm(x * s * 0.7, z * s * 0.7, 3, 0.5, 2.0) * u.size * 0.3, z + warp.fbm(x * s * 0.7 + 5.2, z * s * 0.7, 3, 0.5, 2.0) * u.size * 0.3);
            let r = noise.ridged(x * s, z * s, 5, 0.5, 2.0);
            let belt = smooth(-0.35, 0.35, noise.fbm(x * s * 0.35 + 17.0, z * s * 0.35, 3, 0.5, 2.0));
            // The biomes already say where the high ground is.
            let belt = if inp.relief.is_some() { 0.7 + 0.3 * belt } else { belt };
            let range = (r.powf(1.3) * (0.35 + 0.65 * belt)).clamp(0.0, 1.0);
            let Some(height) = inp.relief.map(|b| { let (x, z) = f.pos(c); b.at(relief::HEIGHT, x, z) }) else { return range };
            // High mountains have no plains between their ranges: lower ones fill the gaps.
            let lower = noise.ridged(x * s * 2.3 + 40.0, z * s * 2.3, 4, 0.5, 2.0).powf(1.2) * 0.6 + 0.08;
            range + (lower - range).max(0.0) * smooth(0.6, 1.3, height)
        })
        .collect();
    // How much each cell belongs to a ridge line, an area or the painted map, 0 to 1, and
    // the height of the nearest ridge line that has heights.
    let mut guide = vec![0.0f32; n];
    let mut target = vec![f32::NAN; n];
    let mut reach = vec![0.0f32; n];
    let mut any = false;
    if u.guides && !inp.guides.is_empty() {
        any = true;
        let mut plain = vec![f32::NAN; n];
        let mut high = vec![f32::NAN; n];
        for (points, heights) in &inp.guides.lines {
            for (p, h) in dense(points, heights, cell * 0.5) {
                let (i, j) = (((p[0] - f.offset) / cell).round(), ((p[1] - f.offset) / cell).round());
                if i < 0.0 || j < 0.0 || i >= cols as f32 || j >= rows as f32 {
                    continue;
                }
                let c = j as usize * cols + i as usize;
                match h {
                    Some(h) => high[c] = h,
                    None => plain[c] = 1.0,
                }
            }
        }
        // A wavy distance, so a range is not a smooth tube along its line.
        let wavy = |d: f32, c: usize| {
            let (x, z) = f.pos(c);
            d * (1.0 + 0.4 * warp.fbm(x * s * 2.0, z * s * 2.0, 3, 0.5, 2.0))
        };
        let (dp, _) = nearest_seed(&plain, cols, rows, cell);
        let (dh, hv) = nearest_seed(&high, cols, rows, cell);
        let shapes = inp.guides.areas.iter().map(|a| crate::shapes::MapShape { kind: ShapeKind::Polygon, points: a.clone(), attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None }).collect();
        let index = PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes });
        let outside: Vec<bool> = (0..n).into_par_iter().map(|c| { let (x, z) = f.pos(c); !index.contains(x, z) }).collect();
        let inside = if inp.guides.areas.is_empty() { vec![0.0; n] } else { crate::analysis::distance_field(&outside, cols, rows, cell) };
        for c in 0..n {
            let line = if dp[c] < f32::MAX { 1.0 - smooth(0.0, half, wavy(dp[c], c)) } else { 0.0 };
            let area = if outside[c] { 0.0 } else { smooth(0.0, half, wavy(inside[c], c)) };
            guide[c] = line.max(area);
            if dh[c] < f32::MAX {
                reach[c] = 1.0 - smooth(0.0, half, wavy(dh[c], c));
                target[c] = hv[c];
            }
        }
    }
    if u.painted {
        if let Some(p) = &g.paint {
            any = true;
            let size = cols.max(rows) as f32 * cell;
            for c in 0..n {
                let (x, z) = f.pos(c);
                guide[c] = guide[c].max(p.sample(x / size, z / size));
            }
        }
    }
    // The sea stays sea, and the land rises from it: ranges reach their full height only
    // half their width inland. Metres from the sea, or from where the water leaves the map
    // when there is no sea.
    let sea: Vec<bool> = (0..n).map(|c| f.h.data[c] < f.sea && !f.fixed[c]).collect();
    let has_sea = sea.iter().any(|v| *v);
    let from_sea = crate::analysis::distance_field(if has_sea { &sea } else { &f.outlet }, cols, rows, cell);
    let k = u.noise.clamp(0.0, 1.0);
    // By biome: how high the ground rises, and the rise inland at the pace of the biomes on
    // the way. Ridges and areas drawn or painted by hand are never made lower by a biome.
    let mut lift = f.setting(inp.relief, relief::HEIGHT);
    // Without a sea the whole map leans towards one place on its edge, where the main river
    // leaves it. Rising from all four edges alike it would be a pyramid with ridges along the
    // diagonals.
    let inside = !has_sea && !f.fixed.iter().any(|v| *v);
    let climb = lift.as_ref().map(|l| {
        let pace: Vec<f32> = l.iter().map(|v| v.clamp(0.08, 1.3)).collect();
        if !inside {
            return relief::rise_inland(if has_sea { &sea } else { &f.outlet }, &pace, cols, rows, cell);
        }
        let mut v = relief::rise_inland(&relief::way_out(l, cols, rows, f.seed), &pace, cols, rows, cell);
        // Ever slower far from there, so a large map does not become one long slope.
        v.iter_mut().for_each(|v| *v = LEAN * (1.0 - (-*v / LEAN).exp()));
        v
    });
    if let Some(l) = &mut lift {
        for (c, v) in l.iter_mut().enumerate() {
            let by_hand = guide[c].max(reach[c]).clamp(0.0, 1.0);
            *v += (v.max(1.0) - *v) * by_hand;
        }
    }
    let most = lift.as_ref().map_or(1.0, |l| l.iter().copied().fold(0.01, f32::max));
    for c in 0..n {
        if f.fixed[c] || sea[c] {
            continue;
        }
        let d = if from_sea[c] < f32::MAX { from_sea[c] } else { 0.0 };
        f.h.data[c] += u.inland.max(0.0) * climb.as_ref().map_or(d, |v| v[c]) / 1000.0;
        let lift = lift.as_ref().map_or(1.0, |l| l[c]);
        let coast = if has_sea { smooth(0.0, half, d) } else { 1.0 };
        // With guides the noise only breaks up their ranges; without, it lays them out.
        let broken = 1.0 - k + k * (0.25 + ranges[c] * 1.1).min(1.0);
        let shape = (if any { guide[c] * broken } else { ranges[c] } * coast).clamp(0.0, 1.0);
        f.h.data[c] += u.height * shape * lift;
        // A ridge line with heights rises to them, fading out over half the width of a range.
        let to_line = if target[c].is_nan() { 0.0 } else { (target[c] - f.h.data[c]).max(0.0) * reach[c] * broken };
        f.h.data[c] += to_line;
        f.uplift[c] = f.uplift[c].max(shape * lift / most).max(reach[c] * broken);
    }
}

/// Points along a line every `step` metres or closer, with their heights when it has them.
fn dense(points: &[[f32; 2]], heights: &[f32], step: f32) -> Vec<([f32; 2], Option<f32>)> {
    let mut out = Vec::new();
    for k in 0..points.len().saturating_sub(1) {
        let (a, b) = (points[k], points[k + 1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let n = (len / step.max(0.1)).ceil().max(1.0) as usize;
        for s in 0..=n {
            let t = s as f32 / n as f32;
            let h = (!heights.is_empty()).then(|| heights[k] + (heights[k + 1] - heights[k]) * t);
            out.push(([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], h));
        }
    }
    out
}

fn rivers(f: &mut Field, r: &RiverStep, relief: Option<&Relief>, job: &Job, progress: &dyn Fn(f32)) -> Result<()> {
    let (orig_cols, orig_rows) = (f.h.cols, f.h.rows);
    let orig_n = orig_cols * orig_rows;
    if r.time == 0 || !(0..orig_n).any(|c| !f.fixed[c] && f.h.data[c] >= f.sea) {
        return Ok(());
    }
    // Pad open map edges so river erosion, uplift and height scaling treat the map border the
    // same as the interior instead of freezing a 1-cell rim that turns into cliffs or trenches.
    let open_edge = (0..orig_cols).any(|i| !f.fixed[i] || !f.fixed[(orig_rows - 1) * orig_cols + i])
        || (0..orig_rows).any(|j| !f.fixed[j * orig_cols] || !f.fixed[j * orig_cols + orig_cols - 1]);
    let pad = if open_edge { ((orig_cols.min(orig_rows) / 8) / 4 * 4).clamp(4, 16) } else { 0 };
    let (pcols, prows) = (orig_cols + 2 * pad, orig_rows + 2 * pad);
    let pn = pcols * prows;
    let src_of = |c: usize| {
        let si = ((c % pcols) as isize - pad as isize).clamp(0, orig_cols as isize - 1) as usize;
        let sj = ((c / pcols) as isize - pad as isize).clamp(0, orig_rows as isize - 1) as usize;
        sj * orig_cols + si
    };
    let mut ph = if pad == 0 {
        f.h.clone()
    } else {
        Heightmap { cols: pcols, rows: prows, cell: f.h.cell, data: (0..pn).map(|c| f.h.data[src_of(c)]).collect() }
    };
    let pfixed: Vec<bool> = if pad == 0 { f.fixed.clone() } else { (0..pn).map(|c| f.fixed[src_of(c)]).collect() };
    let poutlet: Vec<bool> = (0..pn)
        .map(|c| {
            let (i, j) = (c % pcols, c / pcols);
            pfixed[c] || i == 0 || j == 0 || i + 1 == pcols || j + 1 == prows
        })
        .collect();
    let puplift: Vec<f32> = if pad == 0 { f.uplift.clone() } else { (0..pn).map(|c| f.uplift[src_of(c)]).collect() };
    let prain: Option<Vec<f32>> = f.rain.as_ref().map(|rain| if pad == 0 { rain.clone() } else { (0..pn).map(|c| rain[src_of(c)]).collect() });
    let padded = |v: Option<Vec<f32>>| v.map(|v| if pad == 0 { v } else { (0..pn).map(|c| v[src_of(c)]).collect::<Vec<f32>>() });
    let pcut = padded(f.setting(relief, relief::RIVERS));
    let pcreep = padded(f.setting(relief, relief::CREEP));
    let poffset = f.offset - pad as f32 * f.h.cell;

    let sim_land: Vec<usize> = (0..pn).filter(|&c| !poutlet[c] && ph.data[c] >= f.sea).collect();
    if sim_land.is_empty() {
        return Ok(());
    }
    let inner_land: Vec<usize> = (pad..pad + orig_rows)
        .flat_map(|j| (pad..pad + orig_cols).map(move |i| j * pcols + i))
        .filter(|&c| !poutlet[c] && ph.data[c] >= f.sea)
        .collect();
    let range_cells = if inner_land.is_empty() { &sim_land } else { &inner_land };
    let range = |h: &Heightmap| range_cells.iter().fold((f32::MAX, f32::MIN), |m, c| (m.0.min(h.data[*c]), m.1.max(h.data[*c])));
    let (low0, high0) = range(&ph);
    let relief = (high0 - low0).max(1.0);
    // The rivers first work on grids four and two times coarser, where a round carries them
    // as far in cells but over more metres: they cut through whole ranges there, cheaply, and
    // the finer grids only sharpen their valleys. The ground keeps rising on the coarsest.
    let side = pcols.max(prows);
    let factors: Vec<usize> = [4usize, 2, 1].into_iter().filter(|k| *k == 1 || side / k >= 96).collect();
    let levels: Vec<(usize, u32)> = factors.iter().enumerate().map(|(i, k)| (*k, (r.time / (i as u32 + 1)).max(1))).collect();
    let rounds: u32 = levels.iter().map(|l| l.1 / (l.0 * l.0) as u32 + 1).sum();
    let mut done = 0u32;
    for (level, &(k, time)) in levels.iter().enumerate() {
        let rise = if level == 0 { r.uplift.clamp(0.0, 1.0) * relief / time.max(1) as f32 } else { 0.0 };
        let cost = |t: u32| t / (k * k) as u32 + 1;
        let tick = |t: u32| progress((done + cost(t)) as f32 / rounds as f32 * 0.95);
        if k == 1 {
            let mut g = Grid { h: &mut ph, offset: poffset, outlet: &poutlet, uplift: &puplift, rain: prain.as_deref(), cut: pcut.as_deref(), creep: pcreep.as_deref(), sea: f.sea, seed: f.seed };
            g.erode(r, time, rise, job, &tick);
        } else {
            let before = crate::analysis::downsample(&ph, side.div_ceil(k));
            let (cols, rows) = (before.cols, before.rows);
            let centre = |c: usize| ((c / cols) * k + k / 2).min(prows - 1) * pcols + ((c % cols) * k + k / 2).min(pcols - 1);
            let outlet: Vec<bool> = (0..cols * rows)
                .map(|c| {
                    let (i, j) = (c % cols, c / cols);
                    poutlet[centre(c)] || i == 0 || j == 0 || i + 1 == cols || j + 1 == rows
                })
                .collect();
            let mean = |v: &[f32]| -> Vec<f32> { (0..cols * rows).map(|c| { let (i, j) = (c % cols, c / cols); let mut s = 0.0; for b in 0..k { for a in 0..k { s += v[((j * k + b).min(prows - 1)) * pcols + (i * k + a).min(pcols - 1)]; } } s / (k * k) as f32 }).collect() };
            let uplift = mean(&puplift);
            let (rain, cut, creep) = (prain.as_deref().map(mean), pcut.as_deref().map(mean), pcreep.as_deref().map(mean));
            let mut coarse = before.clone();
            let offset = poffset + (k as f32 - 1.0) * 0.5 * ph.cell;
            let mut g = Grid { h: &mut coarse, offset, outlet: &outlet, uplift: &uplift, rain: rain.as_deref(), cut: cut.as_deref(), creep: creep.as_deref(), sea: f.sea, seed: f.seed };
            g.erode(r, time, rise, job, &tick);
            // What the rivers did on the coarse grid, laid smoothly over the finer one.
            let delta = Heightmap { data: coarse.data.iter().zip(&before.data).map(|(a, b)| a - b).collect(), ..coarse };
            let shift = (k as f32 - 1.0) * 0.5 * ph.cell;
            let cell = ph.cell;
            let change: Vec<f32> = (0..pn).into_par_iter().map(|c| delta.sample_smooth((c % pcols) as f32 * cell - shift, (c / pcols) as f32 * cell - shift)).collect();
            for &c in &sim_land {
                ph.data[c] += change[c];
            }
        }
        done += cost(time);
        if job.cancelled() {
            return Ok(());
        }
    }
    // Hollows fill with mud as lakes do, so every stream reaches the sea or the edge; with
    // `keep_lakes` the large, deep ones stay for the water of lakes.
    let filled = crate::analysis::drained_to(&ph, f.sea, Some(&poutlet));
    let kept = if r.keep_lakes { kept_hollows(&ph, &filled, r) } else { Vec::new() };
    for &c in &sim_land {
        if !kept.get(c).copied().unwrap_or(false) {
            ph.data[c] = filled.data[c];
        }
    }
    if r.keep_height {
        let (low, high) = range(&ph);
        if high - low > 1.0 && high0 > low {
            // By biome the height of the peaks comes from the slopes that can stand, so they are
            // not stretched into walls again.
            let s = ((high0 - low) / (high - low)).min(if pcut.is_some() { 1.08 } else { f32::MAX });
            for &c in &sim_land {
                ph.data[c] = low + (ph.data[c] - low) * s;
            }
        }
    }
    for j in 0..orig_rows {
        let dst = j * orig_cols;
        let src = (j + pad) * pcols + pad;
        f.h.data[dst..dst + orig_cols].copy_from_slice(&ph.data[src..src + orig_cols]);
    }
    Ok(())
}

/// A grid river erosion works on.
struct Grid<'a> {
    h: &'a mut Heightmap,
    offset: f32,
    outlet: &'a [bool],
    uplift: &'a [f32],
    rain: Option<&'a [f32]>,
    /// Times how hard the rivers cut and how much soil creeps in each cell.
    cut: Option<&'a [f32]>,
    creep: Option<&'a [f32]>,
    sea: f32,
    seed: u64,
}

impl Grid<'_> {
    /// `time` rounds of the stream power law, the ground rising by `rise` times the uplift
    /// map each round.
    fn erode(&mut self, r: &RiverStep, time: u32, rise: f32, job: &Job, progress: &dyn Fn(u32)) {
        let (cols, cell) = (self.h.cols, self.h.cell);
        let n = self.h.data.len();
        let land = |h: &Heightmap, c: usize| !self.outlet[c] && h.data[c] >= self.sea;
        // How fast rivers cut a round: the same in metres whatever the grid.
        let k = r.strength.clamp(0.0, 1.0) * 0.012;
        // Harder rock wears more slowly: layers by height, broken up by noise.
        let rock = Perlin::new(self.seed ^ 0x40c4);
        let offset = self.offset;
        let sideways: Vec<f32> = (0..n).into_par_iter().map(|c| {
            let (x, z) = ((c % cols) as f32 * cell + offset, (c / cols) as f32 * cell + offset);
            rock.fbm(x / 1500.0, z / 1500.0, 3, 0.5, 2.0)
        }).collect();
        let layer = r.rock_layer.max(5.0);
        let strength = r.rock.clamp(0.0, 1.0);
        let cell_area = cell * cell;
        // Soil creeps as far in metres on every grid.
        let creep = r.slopes.clamp(0.0, 1.0) * 0.5;
        let fixed: Vec<bool> = (0..n).map(|c| self.outlet[c] && !(self.h.data[c] < self.sea)).collect();
        for round in 0..time {
            // Every hollow gets a way out, which the rivers then widen into a valley; while
            // the ground rises, ranges dam the valleys again and again, as rivers that keep
            // their course through rising ranges cut gorges.
            if round == 0 || (rise > 0.0 && round % 10 == 0) {
                let cut = crate::analysis::breached(self.h, self.sea, Some(self.outlet));
                for c in 0..n {
                    if land(self.h, c) {
                        self.h.data[c] = cut.data[c];
                    }
                }
            }
            if rise > 0.0 {
                for c in 0..n {
                    if land(self.h, c) {
                        self.h.data[c] += rise * self.uplift[c];
                    }
                }
            }
            let d = Drainage::with_outlets(self.h, self.sea, Some(self.outlet));
            let area = d.area(self.rain);
            for &c in d.order.iter().rev() {
                let c = c as usize;
                let to = d.receiver[c];
                if to == NO_RECEIVER || !land(self.h, c) {
                    continue;
                }
                let to = to as usize;
                let (here, below) = (self.h.data[c], self.h.data[to]);
                if here <= below {
                    continue;
                }
                let hard = if strength > 0.0 {
                    let band = (here / layer + sideways[c] * 0.6) * std::f32::consts::TAU;
                    1.0 - strength * 0.85 * smooth(-0.2, 0.6, band.sin())
                } else {
                    1.0
                };
                let (dx, dz) = ((c % cols) as f32 - (to % cols) as f32, (c / cols) as f32 - (to / cols) as f32);
                let length = dx.hypot(dz) * cell;
                let flow = (area[c] * cell_area).sqrt();
                let ff = k * hard * flow / length * self.cut.map_or(1.0, |v| v[c]);
                let cut = (here + ff * below) / (1.0 + ff);
                // By biome the rise can be fast, and rivers alone would leave walls: rock too
                // steep to stand slides down, hard rock standing a little steeper.
                let stands = if self.cut.is_some() { below + length * (0.5 + 0.35 * (1.0 - hard)) } else { f32::MAX };
                self.h.data[c] = cut.min(stands.max(below));
            }
            if creep > 0.0 {
                diffuse(self.h, &fixed, creep, self.creep);
            }
            progress(round + 1);
            if job.cancelled() {
                return;
            }
        }
    }
}

/// Moves each cell towards the mean of its neighbours by `rate` (0 to 1), leaving fixed
/// cells as they are. `by` is how many times the rate each cell takes.
fn diffuse(h: &mut Heightmap, fixed: &[bool], rate: f32, by: Option<&[f32]>) {
    let (cols, rows) = (h.cols, h.rows);
    let src = h.data.clone();
    let rate = |c: usize| by.map_or(rate, |b| (rate * b[c]).min(0.9));
    h.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
        if j > 0 && j + 1 < rows {
            for i in 1..cols.saturating_sub(1) {
                let c = j * cols + i;
                if fixed[c] {
                    continue;
                }
                let mean = (src[c - 1] + src[c + 1] + src[c - cols] + src[c + cols]) * 0.25;
                row[i] = src[c] + (mean - src[c]) * rate(c);
            }
            for i in [0, cols.saturating_sub(1)] {
                let c = j * cols + i;
                if fixed[c] {
                    continue;
                }
                let (mut sum, mut cnt) = (src[c - cols] + src[c + cols], 2.0);
                if i > 0 { sum += src[c - 1]; cnt += 1.0; }
                if i + 1 < cols { sum += src[c + 1]; cnt += 1.0; }
                row[i] = src[c] + (sum / cnt - src[c]) * rate(c);
            }
        } else {
            for i in 0..cols {
                let c = j * cols + i;
                if fixed[c] {
                    continue;
                }
                let (mut sum, mut cnt) = (0.0, 0.0);
                if i > 0 { sum += src[c - 1]; cnt += 1.0; }
                if i + 1 < cols { sum += src[c + 1]; cnt += 1.0; }
                if j > 0 { sum += src[c - cols]; cnt += 1.0; }
                if j + 1 < rows { sum += src[c + cols]; cnt += 1.0; }
                if cnt > 0.0 {
                    row[i] = src[c] + (sum / cnt - src[c]) * rate(c);
                }
            }
        }
    });
}

fn floors(f: &mut Field, fl: &FloorStep, relief: Option<&Relief>) {
    let wide = f.setting(relief, relief::FLOORS);
    let (cols, rows, cell) = (f.h.cols, f.h.rows, f.h.cell);
    let n = f.h.data.len();
    let d = Drainage::with_outlets(&f.h, f.sea, Some(&f.outlet));
    let area = d.area(f.rain.as_deref());
    let min = (fl.min_area.max(0.01) * 1e6 / (cell * cell)).max(4.0);
    // For each cell, the river its water reaches first: its level, how far along the way, and
    // how wide the floor is there.
    let (mut level, mut dist, mut half) = (vec![f32::NAN; n], vec![0.0f32; n], vec![0.0f32; n]);
    for &c in d.order.iter().rev() {
        let c = c as usize;
        if area[c] >= min && f.h.data[c] >= f.sea {
            level[c] = f.h.data[c];
            half[c] = fl.width * (area[c] / min).sqrt().min(6.0) * wide.as_ref().map_or(1.0, |w| w[c]);
        } else if d.receiver[c] != NO_RECEIVER {
            let to = d.receiver[c] as usize;
            let (dx, dz) = ((c % cols) as f32 - (to % cols) as f32, (c / cols) as f32 - (to / cols) as f32);
            level[c] = level[to];
            dist[c] = dist[to] + dx.hypot(dz) * cell;
            half[c] = half[to];
        }
    }
    // Open map edges have no drainage receiver, so carry valley floors across them from the
    // adjacent interior cell.
    if cols >= 2 && rows >= 2 {
        for c in 0..n {
            let (i, j) = (c % cols, c / cols);
            if !(i == 0 || j == 0 || i + 1 == cols || j + 1 == rows) || f.fixed[c] || !level[c].is_nan() {
                continue;
            }
            let ni = if i == 0 { 1 } else if i + 1 == cols { cols - 2 } else { i };
            let nj = if j == 0 { 1 } else if j + 1 == rows { rows - 2 } else { j };
            let nb = nj * cols + ni;
            if !level[nb].is_nan() {
                level[c] = level[nb];
                dist[c] = dist[nb] + ((i as f32 - ni as f32).hypot(j as f32 - nj as f32)) * cell;
                half[c] = half[nb];
            }
        }
    }
    let flat = fl.flatness.clamp(0.0, 1.0);
    for c in 0..n {
        if f.fixed[c] || f.h.data[c] < f.sea || level[c].is_nan() || dist[c] >= half[c] {
            continue;
        }
        // A floor rising gently from the river, and banks of a few metres at its edge.
        let floor = level[c] + 1.0 + dist[c] * 0.02;
        if f.h.data[c] > floor {
            let t = flat * (1.0 - smooth(half[c] * 0.6, half[c], dist[c]));
            f.h.data[c] += (floor - f.h.data[c]) * t;
        }
    }
}

fn detail(h: &mut Heightmap, d: &DetailStep, seed: u64, inp: &Inputs, job: &Job) {
    let (cols, rows, cell) = (h.cols, h.rows, h.cell);
    // Where the droplets fall: in the area, or anywhere.
    let mut b = [1.0f32, 1.0, cols as f32 - 2.5, rows as f32 - 2.5];
    if let Some(area) = inp.area {
        let mut found = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for j in (0..rows).step_by(8) {
            for i in (0..cols).step_by(8) {
                if area.contains(i as f32 * cell, j as f32 * cell) {
                    found = [found[0].min(i as f32), found[1].min(j as f32), found[2].max(i as f32), found[3].max(j as f32)];
                }
            }
        }
        if found[0] <= found[2] {
            b = [(found[0] - 8.0).max(1.0), (found[1] - 8.0).max(1.0), (found[2] + 8.0).min(cols as f32 - 2.5), (found[3] + 8.0).min(rows as f32 - 2.5)];
        }
    }
    if d.roughness > 0.0 {
        let n = Perlin::new(seed ^ 0xde7a11);
        h.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
            for (i, v) in row.iter_mut().enumerate() {
                let (x, z) = (i as f32 * cell, j as f32 * cell);
                *v += n.fbm(x / 70.0, z / 70.0, 4, 0.5, 2.0) * d.roughness * inp.relief.map_or(1.0, |r| r.at(relief::ROUGHNESS, x, z));
            }
        });
    }
    let km2 = (b[2] - b[0]) * (b[3] - b[1]) * cell * cell / 1e6;
    let droplets = (d.droplets.max(0.0) * km2) as u32;
    if droplets > 0 {
        let before = inp.relief.map(|_| h.data.clone());
        let p = crate::gen::ErosionParams { droplets, seed, ..Default::default() };
        crate::gen::erode_droplets(h, &p, job, |rng| {
            use rand::Rng;
            for _ in 0..16 {
                let (x, z) = (rng.gen_range(b[0]..b[2]), rng.gen_range(b[1]..b[3]));
                if inp.area.is_none_or(|a| a.contains(x * cell, z * cell)) {
                    return (x, z);
                }
            }
            (rng.gen_range(b[0]..b[2]), rng.gen_range(b[1]..b[3]))
        });
        if let Some(before) = before {
            // Droplets drop their mud in single points, which looks like sand strewn over the
            // slopes: only the gullies wider than that stay.
            let change: Vec<f32> = h.data.par_iter().zip(&before).map(|(a, b)| a - b).collect();
            let change = crate::analysis::box_blur(&crate::analysis::box_blur(&change, cols, rows, 1), cols, rows, 1);
            h.data.par_iter_mut().zip(before).zip(change).for_each(|((v, b), c)| *v = b + c);
        }
    }
    if d.talus > 0.0 {
        crate::gen::thermal_erosion(h, 20, d.talus, job);
    }
}

// ---------------------------------------------------------------- the picture

/// A shaded picture of `h`, `size` pixels a side, RGBA: the sea blue, the land tinted by
/// height and lit from the north-west, and the biggest streams drawn in.
pub fn picture(h: &Heightmap, sea: f32, size: usize) -> Vec<u8> {
    picture_of(h, sea, size, &|_, _| None)
}

/// [`picture`] with the land tinted by the colour of its place, such as that of its biome.
pub fn picture_of(h: &Heightmap, sea: f32, size: usize, tint: &(dyn Fn(f32, f32) -> Option<[u8; 3]> + Sync)) -> Vec<u8> {
    let small = crate::analysis::downsample(h, size.max(16));
    let (cols, rows, cell) = (small.cols, small.rows, small.cell);
    let (low, high) = small.data.iter().filter(|v| **v >= sea).fold((f32::MAX, f32::MIN), |m, v| (m.0.min(*v), m.1.max(*v)));
    let span = (high - low).max(1.0);
    let d = Drainage::new(&small, sea);
    let area = d.area(None);
    let stream = (cols * rows) as f32 / 400.0;
    let mut out = vec![0u8; size * size * 4];
    out.par_chunks_mut(size * 4).enumerate().for_each(|(y, row)| {
        for x in 0..size {
            // Row 0 of the picture is the north edge.
            let (i, j) = ((x * cols / size).min(cols - 1), ((size - 1 - y) * rows / size).min(rows - 1));
            let c = j * cols + i;
            let v = small.data[c];
            let rgb = if v < sea {
                [40, 80, 130]
            } else if area[c] > stream && d.filled.data[c] - v < 0.2 {
                // Not across hollows, where the water stands.
                [70, 120, 200]
            } else {
                let dx = small.clamped(i as i64 + 1, j as i64) - small.clamped(i as i64 - 1, j as i64);
                let dz = small.clamped(i as i64, j as i64 + 1) - small.clamped(i as i64, j as i64 - 1);
                let (nx, nz, ny) = (-dx, -dz, 2.0 * cell);
                let l = (nx * nx + ny * ny + nz * nz).sqrt();
                let light = ((-nx * 0.6 + nz * 0.6 + ny * 0.55) / l).clamp(0.0, 1.0);
                let t = ((v - low) / span).clamp(0.0, 1.0);
                // Green lowland, brown hills, grey and white peaks.
                let stops = [(0.0, [96.0, 128.0, 72.0]), (0.45, [150.0, 135.0, 90.0]), (0.8, [140.0, 130.0, 125.0]), (1.0, [235.0, 235.0, 235.0])];
                let mut col = stops[0].1;
                for w in stops.windows(2) {
                    if t >= w[0].0 && t <= w[1].0 {
                        let s = (t - w[0].0) / (w[1].0 - w[0].0);
                        col = [0, 1, 2].map(|k| w[0].1[k] + (w[1].1[k] - w[0].1[k]) * s);
                    }
                }
                if let Some(t) = tint((x as f32 + 0.5) / size as f32 * cols as f32 * cell, (size as f32 - y as f32 - 0.5) / size as f32 * rows as f32 * cell) {
                    col = [0, 1, 2].map(|k| col[k] * 0.35 + (t[k] as f32 * 0.8 + 30.0) * 0.65);
                }
                let shade = 0.45 + 0.75 * light;
                col.map(|k| (k * shade).clamp(0.0, 255.0) as u8)
            };
            row[x * 4..x * 4 + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
        }
    });
    out
}


/// The cells of the hollows of `h` (where `filled` stands above it) that are at least
/// `r.lake_ha` large and `r.lake_depth` deep, which stay empty for lakes.
fn kept_hollows(h: &Heightmap, filled: &Heightmap, r: &RiverStep) -> Vec<bool> {
    let wet: Vec<bool> = h.data.iter().zip(&filled.data).map(|(a, b)| b - a > 0.05).collect();
    let mut kept = vec![false; wet.len()];
    let cell_ha = h.cell * h.cell / 10_000.0;
    for group in crate::lakes::groups(&wet, h.cols) {
        let deep = group.iter().map(|&c| filled.data[c] - h.data[c]).fold(0.0, f32::max);
        if group.len() as f32 * cell_ha >= r.lake_ha && deep >= r.lake_depth {
            for c in group {
                kept[c] = true;
            }
        }
    }
    kept
}

#[cfg(test)]
mod tests;
