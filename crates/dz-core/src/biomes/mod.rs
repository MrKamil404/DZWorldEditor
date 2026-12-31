//! Biomes: what the ground, the forests and the rocks of a kind of country look like, and the
//! generator that divides a map between several of them.
//!
//! A [`Biome`] names its surfaces by material and keywords, not by their place in the list of a
//! project, so it works in every project. The same list serves the presets of the surface
//! painting generator ([`build_rules`]) and the generator "Biomes" ([`BiomeGen`]).
//!
//! The generator lays the biomes out on a grid ([`map::BiomeMap`]) by climate: each place has a
//! temperature (height, north or south) and a moisture (water, valleys), and gets the biome it
//! suits best. Polygons with an attribute [`SHAPE_ATTRIBUTE`], or of the shape layer of a biome,
//! take that biome whatever the climate is. The mask, the trees and the rocks all ask the same
//! map, so their borders agree ([`run::run`]).
//!
//! What the game has to say about it, measured in its own worlds: the forests of Chernarus and
//! Livonia hold 180 to 230 plants a hectare with the bushes under them and cover almost half of
//! the land, open country 36 (Chernarus) to 84 (Livonia); a whole world has about 2.5 million
//! plants. Livonia has some 25 mossy stones a hectare of forest. The mixes of [`built_in`] come
//! from there; those of Sakhal and Nasdara are chosen by eye, as their worlds are not on the
//! work drive. A world has one climate, so a biome changes only how the land looks: the
//! temperature of the server stays the same everywhere.
use crate::gen::{PaintRule, ScatterRule};
use crate::landscape::CliffGen;
use crate::satgen::{SatGenSettings, SatGenStyle};
use crate::world::{SurfaceLayer, World};
use serde::{Deserialize, Serialize};

mod built_in;
pub mod map;
pub mod ponds;
mod relief;
pub use relief::BiomeRelief;
pub mod run;
pub mod waters;
pub mod wetlands;

/// Attribute of a polygon naming the biome inside it.
pub const SHAPE_ATTRIBUTE: &str = "Biome";
/// Most biomes one generator divides a map between.
pub const MAX_BIOMES: usize = crate::satgen::MAX_PICKED;

/// A surface a biome paints, found among the layers of each project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SurfaceRef {
    /// What it is in words ("Snow", "Grass"), told when the project lacks it.
    pub role: String,
    /// Name of a layer of the project to use whatever the rest says; empty looks for one.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub layer: String,
    /// Vanilla `.rvmat` (relative to `P:\`) to add when the project has no layer that fits.
    pub material: String,
    /// Groups of words in the names of layers; the first group that matches any layer wins.
    pub keywords: Vec<Vec<String>>,
}

/// One rule of the ground of a biome; later rules paint over earlier ones.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeSurface {
    pub surface: SurfaceRef,
    /// Prefer a layer no earlier rule uses, and leave the rule out when there is none.
    pub distinct: bool,
    /// Heights are metres above the sea level of the project, except -500 and lower or 5000
    /// and higher, which mean no limit.
    pub above_sea: bool,
    pub min_height: f32,
    pub max_height: f32,
    pub min_slope: f32,
    pub max_slope: f32,
    /// Blotch size in metres; 0 disables.
    pub noise_scale: f32,
    /// Share of the area the rule covers, 0..1.
    pub coverage: f32,
    pub conditions: crate::analysis::Conditions,
    /// Forest floor painted at random, for when no forest is planted: the biome generator
    /// leaves it out when its own forests paint the ground under them.
    pub without_forest: bool,
}

impl Default for BiomeSurface {
    fn default() -> Self {
        Self { surface: SurfaceRef::default(), distinct: false, above_sea: true, min_height: -1000.0, max_height: 9000.0, min_slope: 0.0, max_slope: 90.0, noise_scale: 0.0, coverage: 1.0, conditions: Default::default(), without_forest: false }
    }
}

/// A kind of forest, grove or scrub of a biome.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeForest {
    pub name: String,
    /// (model, weight)
    pub plants: Vec<(String, f32)>,
    /// Plants per hectare.
    pub density: f32,
    /// Share of the land of the biome it covers, 0 to 1.
    pub cover: f32,
    /// Metres above the sea level of the project.
    pub min_height: f32,
    pub max_height: f32,
    pub max_slope: f32,
    pub conditions: crate::analysis::Conditions,
    /// Painted under the plants; a surface without a material and a layer leaves the ground.
    pub floor: SurfaceRef,
    /// Open scrub and groves have no belt of bushes along their edge.
    pub edge: bool,
}

impl Default for BiomeForest {
    fn default() -> Self {
        Self { name: String::new(), plants: Vec::new(), density: 200.0, cover: 0.2, min_height: 1.0, max_height: 9000.0, max_slope: 35.0, conditions: Default::default(), floor: SurfaceRef::default(), edge: true }
    }
}

/// Where the stones of a biome lie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum StonePlace {
    #[default]
    Anywhere,
    Forest,
    Open,
}

/// Loose stones and boulders. The heights of the rule are above the sea level of the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeStones {
    pub rule: ScatterRule,
    pub place: StonePlace,
}

/// A kind of country.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Biome {
    pub name: String,
    pub summary: String,
    /// Colour on the preview of the biomes.
    pub color: [u8; 3],
    /// The mean temperature of a year it suits, in °C, from and to.
    pub temperature: [f32; 2],
    /// The moisture it suits, 0 desert to 1 swamp, from and to.
    pub moisture: [f32; 2],
    pub surfaces: Vec<BiomeSurface>,
    pub forests: Vec<BiomeForest>,
    /// Bushes along the edge of the forests, (model, weight), and how many per hectare.
    pub edge: Vec<(String, f32)>,
    pub edge_density: f32,
    /// Rocks on steep slopes.
    pub cliffs: Option<CliffGen>,
    pub stones: Vec<BiomeStones>,
    /// The look of its satellite; `None` takes that of the generator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sat_style: Option<SatGenStyle>,
    /// How far its grass has dried to straw on the satellite, 0 to 1, in a style of a map of
    /// the game; `None` is 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dry_grass: Option<f32>,
    /// How many ponds and lakes it has against the number set in the generator; `None` is 1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ponds: Option<f32>,
    /// The look of their water; `None` goes by its satellite style.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pond_style: Option<crate::ponds::PondStyle>,
    /// How wide its streams and rivers are against the width set in the generator; 0 for none,
    /// `None` is 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streams: Option<f32>,
    /// Share of flat, low ground covered by shallow wetlands using vanilla `pond_50x50.p3d`,
    /// 0 (none) to 1. `None` is 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wetlands: Option<f32>,
    /// Beach object style for this biome when the generator is set to `BeachStyle::ByBiome`.
    #[serde(default, skip_serializing_if = "BeachStyle::is_default")]
    pub beach_style: BeachStyle,
    /// Custom beach object presets for this biome when `beach_style` is `BeachStyle::Custom`.
    #[serde(default, skip_serializing_if = "BeachPresets::is_empty")]
    pub beach_objects: BeachPresets,
    /// The shape of its land in the Realistic terrain generator; `None` takes that of the
    /// built-in biome of the same name, see [`Biome::relief`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relief: Option<BiomeRelief>,
}

impl Biome {
    /// The shape of its land: its own, or that of the built-in biome of its name (biomes of
    /// older projects have none), or the steps as they are.
    pub fn relief(&self) -> BiomeRelief {
        self.relief.unwrap_or_else(|| self.usual_relief())
    }

    /// The shape of the land of the built-in biome of its name, or the steps as they are for a
    /// biome of the user's own.
    pub fn usual_relief(&self) -> BiomeRelief {
        relief::built_in(self.base_name()).unwrap_or_default()
    }

    /// The name without the number a second one of a kind has after it.
    fn base_name(&self) -> &str {
        match self.name.rsplit_once(' ') {
            Some((n, k)) if k.parse::<u32>().is_ok() => n,
            _ => &self.name,
        }
    }

    /// The worlds of the expansions whose files it uses ("Sakhal", "Nasdara").
    pub fn expansions(&self) -> Vec<&'static str> {
        let uses = |part: &str| {
            let has = |p: &str| p.to_ascii_lowercase().contains(part);
            let set = |s: &crate::library::ObjectSet| s.models.iter().any(|m| has(&m.0));
            self.surfaces.iter().any(|s| has(&s.surface.material)) || self.forests.iter().any(|f| has(&f.floor.material)) || self.cliffs.as_ref().is_some_and(|c| set(&c.objects)) || self.stones.iter().any(|s| s.rule.models.iter().any(|m| has(&m.0)))
        };
        [("_sakhal", "Sakhal"), ("_takistan", "Nasdara")].into_iter().filter(|(p, _)| uses(p)).map(|(_, n)| n).collect()
    }
}

/// The biomes the program comes with.
pub fn built_in_biomes() -> &'static [Biome] {
    static MADE: std::sync::LazyLock<Vec<Biome>> = std::sync::LazyLock::new(built_in::all);
    &MADE
}

/// The biomes to choose from: those the program comes with, then the user's own. A biome is
/// known by its place in this list, or by its name where it is saved.
pub fn all<'a>(own: &'a [Biome]) -> impl Iterator<Item = &'a Biome> + 'a {
    built_in_biomes().iter().chain(own)
}

pub fn get(own: &[Biome], index: usize) -> Option<&Biome> {
    let built_in = built_in_biomes();
    built_in.get(index).or_else(|| own.get(index - built_in.len()))
}

// ---------------------------------------------------------------- surfaces of a project

/// A surface layer a biome needs that is not yet in the project, with a vanilla suggestion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingSurface {
    pub role: String,
    pub name: String,
    pub texture: String,
    pub material: String,
}

impl MissingSurface {
    pub fn of(s: &SurfaceRef) -> Self {
        let stem = s.material.strip_suffix(".rvmat").unwrap_or(&s.material);
        let name = stem.rsplit(['\\', '/']).next().unwrap_or(stem).to_string();
        Self { role: s.role.clone(), name, texture: format!("{stem}_ca.paa"), material: s.material.clone() }
    }
}

/// The paint rules of a biome in a project.
#[derive(Clone, Debug, Default)]
pub struct BiomeMatch {
    pub rules: Vec<PaintRule>,
    /// Surfaces without a layer in the project, with suggested vanilla layers to add.
    pub missing: Vec<MissingSurface>,
}

/// Whether two vanilla materials are of the same world of the game; what is not of the game
/// belongs with everything.
fn same_family(a: &str, b: &str) -> bool {
    let family = |p: &str| {
        let p = p.to_ascii_lowercase().replace('/', "\\");
        p.strip_prefix("dz\\surfaces").map(|r| r.split('\\').next().unwrap_or("").to_string())
    };
    match (family(a), family(b)) {
        (Some(a), Some(b)) => a == b,
        _ => true,
    }
}

/// The layer of a project that fits a surface best. `avoid` are layers earlier rules use: others
/// go first, and with `distinct` they are not taken at all. Within the first group of words,
/// layers of the world of the game the biome comes from go first, then the suggested surface
/// itself, then any layer of that group and of the next ones.
pub fn match_layer(layers: &[SurfaceLayer], s: &SurfaceRef, avoid: &[usize], distinct: bool) -> Option<usize> {
    if !s.layer.is_empty() {
        if let Some(i) = crate::world::find_surface(layers, &s.layer) {
            return Some(i);
        }
    }
    // The suggested surface itself, known by its texture or material, when no earlier rule
    // took it: the game knows a surface by its texture, whatever the layer is called.
    if let Some(i) = crate::world::find_surface(layers, &s.material).filter(|i| !avoid.contains(i)) {
        return Some(i);
    }
    let texts: Vec<String> = layers.iter().map(|l| {
        let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_string();
        format!("{} {} {}", l.name, file(&l.material), file(&l.texture)).to_ascii_lowercase()
    }).collect();
    let find = |group: &[String], used: bool, own: bool| {
        (0..layers.len()).find(|i| avoid.contains(i) == used && (!own || same_family(&layers[*i].material, &s.material)) && group.iter().any(|k| texts[*i].contains(k.as_str())))
    };
    let used = if distinct { &[false][..] } else { &[false, true] };
    let first = s.keywords.first().and_then(|g| used.iter().find_map(|u| find(g, *u, true)));
    let itself = || layers.iter().position(|l| !s.material.is_empty() && l.material.eq_ignore_ascii_case(&s.material)).filter(|i| !distinct || !avoid.contains(i));
    first.or_else(itself).or_else(|| s.keywords.iter().find_map(|g| used.iter().find_map(|u| find(g, *u, false))))
}

impl BiomeSurface {
    fn paint_rule(&self, layer: usize, sea: f32) -> PaintRule {
        let h = |v: f32| if self.above_sea && v > -500.0 && v < 5000.0 { sea + v } else { v };
        PaintRule { layer, min_height: h(self.min_height), max_height: h(self.max_height), min_slope: self.min_slope, max_slope: self.max_slope, noise_scale: self.noise_scale, coverage: self.coverage, conditions: self.conditions.clone() }
    }
}

/// The paint rules of `biome` on `layers`, with heights from the `sea` level. With `forests`
/// the rules of forest floor painted at random are left out.
pub fn build_rules_for(layers: &[SurfaceLayer], sea: f32, biome: &Biome, forests: bool) -> BiomeMatch {
    let mut out = BiomeMatch::default();
    let mut used: Vec<usize> = Vec::new();
    let mut taken: Vec<(&SurfaceRef, usize)> = Vec::new();
    for r in biome.surfaces.iter().filter(|r| !(forests && r.without_forest)) {
        // Two rules with the same surface (rock on the tops and on the slopes, soil on flat and on steep ground) get the same
        // layer, not a stand-in for the second.
        let same = taken.iter().find(|(s, _)| !s.material.is_empty() && s.material.eq_ignore_ascii_case(&r.surface.material) && s.layer == r.surface.layer).map(|(_, l)| *l);
        let Some(layer) = same.or_else(|| match_layer(layers, &r.surface, &used, r.distinct)) else {
            if !r.surface.material.is_empty() && !out.missing.iter().any(|m| m.material.eq_ignore_ascii_case(&r.surface.material)) {
                out.missing.push(MissingSurface::of(&r.surface));
            }
            continue;
        };
        if !used.contains(&layer) {
            used.push(layer);
        }
        taken.push((&r.surface, layer));
        out.rules.push(r.paint_rule(layer, sea));
    }
    // Never return an empty list if the project has at least one layer.
    if out.rules.is_empty() && !layers.is_empty() {
        out.rules.push(PaintRule::default());
    }
    out
}

/// The paint rules of `biome` in a project, for the surface painting generator.
/// Maps any surface reference in `biome` whose material matches a `(material, layer_name)` entry
/// in `remaps` to that existing project layer.
pub fn remap_biome_surfaces(biome: &mut Biome, remaps: &[(String, String)]) {
    if remaps.is_empty() {
        return;
    }
    let find = |mat: &str| {
        remaps
            .iter()
            .find(|(m, _)| m.eq_ignore_ascii_case(mat))
            .map(|(_, layer)| layer.as_str())
    };
    for r in &mut biome.surfaces {
        if let Some(layer) = find(&r.surface.material) {
            r.surface.layer = layer.to_string();
        }
    }
    for f in &mut biome.forests {
        if let Some(layer) = find(&f.floor.material) {
            f.floor.layer = layer.to_string();
        }
    }
}

pub fn build_rules(w: &World, biome: &Biome) -> BiomeMatch {
    build_rules_for(&w.layers, w.meta.sea_level, biome, false)
}

// ---------------------------------------------------------------- the generator

pub use crate::climate::Climate;

/// A biome of a generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeEntry {
    pub on: bool,
    /// Part of the land it gets, against the shares of the others; 0 only inside shapes.
    pub share: f32,
    /// Shape layer whose polygons get this biome; empty for none.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub shape_layer: String,
    pub biome: Biome,
}

impl Default for BiomeEntry {
    fn default() -> Self {
        Self { on: true, share: 1.0, shape_layer: String::new(), biome: Biome::default() }
    }
}

/// Which map's coastal props are placed along beaches in the Biomes generator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BeachStyle {
    /// Picks a map style from each biome (its `beach_style`, or inferred from name and climate).
    #[default]
    ByBiome,
    Chernarus,
    Livonia,
    Sakhal,
    SakhalVolcanic,
    Takistan,
    /// Uses the custom beach object presets chosen by the user.
    Custom,
}

impl BeachStyle {
    pub fn is_default(&self) -> bool {
        matches!(self, Self::ByBiome)
    }
}

fn is_false(b: &bool) -> bool { !*b }
fn is_true(b: &bool) -> bool { *b }
fn default_true() -> bool { true }
fn default_one() -> f32 { 1.0 }
fn is_one(v: &f32) -> bool { (*v - 1.0).abs() < 1e-6 }
fn is_empty_set(s: &crate::library::ObjectSet) -> bool { s.preset.is_none() && s.models.is_empty() }

/// Custom beach object sets (each can pick a built-in or user object preset, or a custom model list).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeachPresets {
    #[serde(default, skip_serializing_if = "is_empty_set")]
    pub stones: crate::library::ObjectSet,
    #[serde(default, skip_serializing_if = "is_empty_set")]
    pub waterline: crate::library::ObjectSet,
    #[serde(default, skip_serializing_if = "is_empty_set")]
    pub driftwood: crate::library::ObjectSet,
    #[serde(default, skip_serializing_if = "is_empty_set")]
    pub shrubs: crate::library::ObjectSet,
    #[serde(default, skip_serializing_if = "is_empty_set")]
    pub wreck_objects: crate::library::ObjectSet,
}

impl BeachPresets {
    pub fn is_empty(&self) -> bool {
        is_empty_set(&self.stones)
            && is_empty_set(&self.waterline)
            && is_empty_set(&self.driftwood)
            && is_empty_set(&self.shrubs)
            && is_empty_set(&self.wreck_objects)
    }

    pub fn resolved(&self, presets: &[crate::library::ObjectPreset]) -> Self {
        Self {
            stones: self.stones.resolved(presets),
            waterline: self.waterline.resolved(presets),
            driftwood: self.driftwood.resolved(presets),
            shrubs: self.shrubs.resolved(presets),
            wreck_objects: self.wreck_objects.resolved(presets),
        }
    }

    /// Pre-fills the slots with the built-in preset IDs matching `style` so switching to Custom
    /// starts from a ready-to-tweak set instead of blank slots.
    pub fn for_style(style: BeachStyle) -> Self {
        let pick = |id: u64| crate::library::ObjectSet { preset: Some(id), ..Default::default() };
        match style {
            BeachStyle::Livonia => Self {
                stones: pick(1056),
                waterline: pick(1054),
                driftwood: pick(1060),
                shrubs: pick(1063),
                wreck_objects: pick(1066),
            },
            BeachStyle::Sakhal => Self {
                stones: pick(1057),
                waterline: pick(1065),
                driftwood: pick(1061),
                shrubs: Default::default(),
                wreck_objects: pick(1067),
            },
            BeachStyle::SakhalVolcanic => Self {
                stones: pick(1058),
                waterline: Default::default(),
                driftwood: pick(1061),
                shrubs: Default::default(),
                wreck_objects: pick(1067),
            },
            BeachStyle::Takistan => Self {
                stones: pick(1059),
                waterline: Default::default(),
                driftwood: pick(1060),
                shrubs: pick(1064),
                wreck_objects: pick(1066),
            },
            BeachStyle::Chernarus | BeachStyle::ByBiome | BeachStyle::Custom => Self {
                stones: pick(1055),
                waterline: Default::default(),
                driftwood: pick(1060),
                shrubs: pick(1062),
                wreck_objects: pick(1066),
            },
        }
    }
}

/// Sea coast and beaches: how high above sea level a beach reaches, how far from the sea
/// trees and bushes stay, and optional coastal props placed along beaches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BeachSettings {
    /// Paint a beach surface along the sea up to `height_m` above sea level.
    pub paint: bool,
    /// Surface layer of the beach; empty uses the biome's own beach/shore surface.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub surface: String,
    /// Height above sea level the beach reaches, in metres.
    pub height_m: f32,
    /// Steepest slope that gets a beach, in degrees (steeper cliffs stay rock).
    pub max_slope: f32,
    /// Height variation along the upper edge of the beach, in metres.
    pub ragged_m: f32,
    /// Horizontal distance from the sea kept free of trees and bushes, in metres.
    pub tree_margin_m: f32,
    /// Place coastal objects (small stones, driftwood, reeds/sea ice, shrubs, optional boats) on beaches.
    #[serde(default, skip_serializing_if = "is_false")]
    pub objects: bool,
    /// Map style of the beach objects.
    #[serde(default, skip_serializing_if = "BeachStyle::is_default")]
    pub style: BeachStyle,
    /// Density multiplier of beach objects (1 is natural).
    #[serde(default = "default_one", skip_serializing_if = "is_one")]
    pub density: f32,
    /// Place rare fishing boats and buoys along beaches.
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub wrecks: bool,
    /// Custom presets/models used when `style` is `BeachStyle::Custom`.
    #[serde(default, skip_serializing_if = "BeachPresets::is_empty")]
    pub custom: BeachPresets,
}

impl BeachSettings {
    /// Metres over the sea from which on no ground is a beach.
    pub fn top(&self) -> f32 {
        if self.paint && self.height_m > 0.0 { self.height_m + self.ragged_m.max(0.0) } else { 0.0 }
    }
}

impl Default for BeachSettings {
    fn default() -> Self {
        Self {
            paint: true,
            surface: String::new(),
            height_m: 4.0,
            max_slope: 25.0,
            ragged_m: 0.6,
            tree_margin_m: 6.0,
            objects: false,
            style: BeachStyle::ByBiome,
            density: 1.0,
            wrecks: true,
            custom: Default::default(),
        }
    }
}

/// Divides the map (or the shapes it is put on) between biomes and makes their ground, forests,
/// rocks and satellite image.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BiomeGen {
    pub biomes: Vec<BiomeEntry>,
    /// What to make.
    pub mask: bool,
    pub forests: bool,
    pub rocks: bool,
    pub satellite: bool,
    /// Ponds and lakes, with the water models and basins of the Pond generator.
    pub water: bool,
    pub ponds: ponds::PondSettings,
    /// Streams and rivers where water runs on the terrain, with the water models and beds of
    /// the River generator. Off in generators made before there were any.
    #[serde(default)]
    pub streams: bool,
    pub river: crate::library::RiverGen,
    /// Shallow marshy wetlands using vanilla `pond_50x50.p3d` in biomes that configure `wetlands`.
    #[serde(default = "default_true")]
    pub wetlands: bool,
    /// Sea coast and beaches, and how far from the sea trees and bushes stay.
    #[serde(default)]
    pub beach: BeachSettings,
    /// Free surfaces to leave on each texture tile for hand painting (roads, towns, fields).
    /// With the project limit at 6 and this at 2, the generator uses at most 4 surfaces a tile.
    #[serde(default = "default_tile_reserve")]
    pub tile_reserve: u8,
    /// Move the heights of the biomes (belts of forest, snow) to the height of the map, see
    /// [`BiomeGen::fitted`]. Off in generators made before there was any.
    #[serde(default)]
    pub fit_heights: bool,
    pub climate: Climate,
    /// Every biome gets its share of the land, the coldest parts going to the coldest of them
    /// and so on. Without it only the climate decides and a biome may get nothing.
    pub keep_shares: bool,
    /// Size of the regions in metres, and the smallest one kept, in hectares.
    pub region_m: f32,
    pub min_region_ha: f32,
    /// Width of the mixed strip between two biomes and how ragged the border is, in metres.
    pub border_m: f32,
    pub ragged_m: f32,
    /// How much one biome reaches into the other in patches, 0 to 1.
    pub patches: f32,
    /// Times the cover of forests each biome has, times their density, and the size of woods
    /// and clearings in metres.
    pub forest_cover: f32,
    pub forest_density: f32,
    pub forest_patch_m: f32,
    /// Width of the belt of bushes along the forests in metres; 0 for none.
    pub forest_edge_m: f32,
    /// Times the number of rocks and stones.
    pub rock_amount: f32,
    /// Metres kept free of trees and rocks along roads, round buildings and round other objects.
    pub road_gap: f32,
    pub building_gap: f32,
    pub object_gap: f32,
    /// Take away the trees and bushes, or the rocks, that stand there already. They come back
    /// when the generator is deleted.
    pub replace_plants: bool,
    pub replace_rocks: bool,
    pub sat: SatGenSettings,
    pub seed: u32,
    /// The regions the Realistic terrain generator shaped the land for. They are kept while
    /// nothing they depend on changes, so the mountains stay under the biome they were made
    /// for; see [`map::RegionMap`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub regions: Option<map::RegionMap>,
    /// Streams, rivers, ponds and lakes switched off by hand, see [`waters`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waters_off: Vec<waters::WaterOff>,
    /// Running it again lays the rivers and lakes it made where they were, whatever was built
    /// or changed since. Off in generators made before there was any.
    #[serde(default)]
    pub keep_water: bool,
    /// Shape layers whose polygons get no plants, rocks or ponds: the fields.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keep_off: Vec<String>,
}

impl BiomeGen {
    /// The polygons of the layers in `keep_off`, and the strips under high voltage lines.
    pub fn keep_off_areas(&self, w: &World) -> Vec<Vec<[f32; 2]>> {
        crate::power_net::corridors(w).cloned().chain(w.shape_layers.iter().filter(|l| self.keep_off.contains(&l.name)).flat_map(|l| &l.shapes).filter(|s| s.kind == crate::shapes::ShapeKind::Polygon).map(|s| s.points.clone())).collect()
    }

    /// The same generator making its rivers, ponds and lakes and nothing else.
    pub fn only_water(mut self) -> Self {
        (self.mask, self.forests, self.rocks, self.satellite, self.wetlands, self.beach.objects) = (false, false, false, false, false, false);
        (self.replace_plants, self.replace_rocks, self.keep_water) = (false, false, false);
        self
    }
}

impl Default for BiomeGen {
    fn default() -> Self {
        let named = |name: &str, share: f32| built_in_biomes().iter().find(|b| b.name == name).map(|b| BiomeEntry { share, biome: b.clone(), ..Default::default() });
        Self {
            biomes: [named("Winter forest", 25.0), named("Central Europe (Chernarus)", 50.0), named("Dry steppe (Chernarus and Livonia)", 25.0)].into_iter().flatten().collect(),
            mask: true,
            forests: true,
            rocks: true,
            satellite: true,
            water: true,
            ponds: ponds::PondSettings::default(),
            streams: true,
            wetlands: true,
            river: crate::library::RiverGen {
                width: 30.0,
                depth: 1.0,
                falloff: 25.0,
                water_offset: 0.0,
                sink: 1.2,
                bank_slope: 25.0,
                seed: 1,
                shore: crate::pond_shore::PondShore { width_m: 2.0, ragged_m: 1.0, ..crate::pond_shore::PondShore::river() },
                ..Default::default()
            },
            beach: BeachSettings::default(),
            tile_reserve: default_tile_reserve(),
            fit_heights: true,
            climate: Climate::default(),
            keep_shares: true,
            region_m: 1800.0,
            min_region_ha: 12.0,
            border_m: 60.0,
            ragged_m: 50.0,
            patches: 0.6,
            forest_cover: 1.0,
            forest_density: 1.0,
            forest_patch_m: 420.0,
            forest_edge_m: 6.0,
            rock_amount: 1.0,
            road_gap: 4.0,
            building_gap: 6.0,
            object_gap: 1.5,
            replace_plants: false,
            replace_rocks: false,
            // Dark as the game, as the styles of the biomes that have their own are.
            sat: SatGenSettings::for_style(SatGenStyle::Chernarus),
            seed: 1,
            regions: None,
            waters_off: Vec::new(),
            keep_water: false,
            keep_off: Vec::new(),
        }
    }
}

/// The look of the water of the streams in a biome: frozen where its ponds are ice.
pub fn river_style(g: &BiomeGen, biome: usize) -> crate::rivers::RiverStyle {
    match ponds::style_for(g, biome) {
        crate::ponds::PondStyle::SakhalIce => crate::rivers::RiverStyle::Still(crate::ponds::PondStyle::SakhalIce),
        _ => g.river.style,
    }
}

/// The highest point of the land the heights of the built-in biomes are made for, in metres
/// above the sea.
pub const BELTS_TOP: f32 = 400.0;
/// Heights up to this belong to the shore and stay as they are.
const SHORE_TOP: f32 = 20.0;

fn default_tile_reserve() -> u8 {
    2
}

impl BiomeGen {
    /// Forgets what belongs to one map alone, for a generator that goes to the library: the
    /// regions its land was shaped for and the waters switched off there.
    pub fn leave_map(&mut self) {
        self.regions = None;
        self.waters_off.clear();
    }

    /// Most surfaces this generator may put on one texture tile, leaving `tile_reserve` free
    /// under the project's `limit`. Always at least 1.
    pub fn tile_budget(&self, limit: u8) -> usize {
        (limit.max(1) as usize).saturating_sub(self.tile_reserve as usize).max(1)
    }

    /// A generator with one biome only, for a shape it is put on.
    pub fn only(biome: Biome) -> Self {
        Self { biomes: vec![BiomeEntry { biome, ..Default::default() }], ..Default::default() }
    }

    /// The generator with the models of the object presets its rocks and stones use.
    pub fn resolved(&self, presets: &[crate::library::ObjectPreset]) -> Self {
        let mut g = self.clone();
        for b in g.biomes.iter_mut().map(|e| &mut e.biome) {
            if let Some(c) = &mut b.cliffs {
                c.objects = c.objects.resolved(presets);
            }
            for r in b.stones.iter_mut().map(|s| &mut s.rule) {
                if let Some(p) = r.preset.and_then(|id| presets.iter().find(|p| p.id == id)) {
                    r.models = p.items.clone();
                    (r.scale_min, r.scale_max, r.align_to_slope) = (p.scale_min, p.scale_max, p.align);
                }
            }
            b.beach_objects = b.beach_objects.resolved(presets);
        }
        g.ponds.shore = g.ponds.shore.resolved(presets);
        g.river.shore = g.river.shore.resolved(presets);
        g.beach.custom = g.beach.custom.resolved(presets);
        g
    }

    /// How many times higher or lower the belts of the biomes lie in `w`: its highest point
    /// against [`BELTS_TOP`]. 1 when the heights are not fitted.
    pub fn height_factor(&self, w: &World) -> f32 {
        if !self.fit_heights {
            return 1.0;
        }
        ((w.height.min_max().1 - w.meta.sea_level) / BELTS_TOP).clamp(0.2, 5.0)
    }

    /// The generator with the heights of its biomes moved to the height of the map, so a low
    /// map has snow on its tops and a high one does not lie under it. The heights of the shore
    /// and those that mean no limit stay.
    pub fn fitted(&self, w: &World) -> Self {
        let mut g = self.clone();
        let k = self.height_factor(w);
        let fit = |v: &mut f32| if *v > SHORE_TOP && *v < 5000.0 { *v = (*v * k).max(SHORE_TOP) };
        for b in g.biomes.iter_mut().map(|e| &mut e.biome) {
            for s in b.surfaces.iter_mut().filter(|s| s.above_sea) {
                fit(&mut s.min_height);
                fit(&mut s.max_height);
            }
            for f in &mut b.forests {
                fit(&mut f.min_height);
                fit(&mut f.max_height);
            }
            for s in &mut b.stones {
                fit(&mut s.rule.min_height);
                fit(&mut s.rule.max_height);
            }
        }
        g
    }

    /// The biomes switched on, with their places in the list.
    pub fn active(&self) -> impl Iterator<Item = (usize, &BiomeEntry)> {
        self.biomes.iter().enumerate().filter(|(_, b)| b.on).take(MAX_BIOMES)
    }

    /// The surfaces the active biomes would paint that the project has no layer for, and
    /// whether another layer would stand in for each.
    pub fn missing_surfaces(&self, layers: &[SurfaceLayer]) -> Vec<(MissingSurface, bool)> {
        let mut out: Vec<(MissingSurface, bool)> = Vec::new();
        if !self.mask {
            return out;
        }
        for (i, e) in self.active() {
            let ground = e.biome.surfaces.iter().filter(|s| !(self.forests && s.without_forest)).map(|s| &s.surface);
            let floors = e.biome.forests.iter().filter(|f| self.forests && f.cover > 0.0).map(|f| &f.floor);
            // The bed and shore of its ponds, unless layers of their own are chosen.
            let shore = &self.ponds.shore;
            let ponds = (self.water && shore.paint && e.biome.ponds.unwrap_or(1.0) > 0.0).then(|| crate::pond_shore::style_surfaces(ponds::style_for(self, i))).into_iter().flatten()
                .zip([shore.bed.is_empty(), shore.shore.is_empty()]).filter(|(_, own)| *own).map(|(s, _)| s).collect::<Vec<_>>();
            // And of its streams.
            let shore = &self.river.shore;
            let streams = (self.streams && shore.paint && e.biome.streams.unwrap_or(1.0) > 0.0).then(|| crate::pond_shore::style_surfaces(river_style(self, i))).into_iter().flatten()
                .zip([shore.bed.is_empty(), shore.shore.is_empty()]).filter(|(_, own)| *own).map(|(s, _)| s).collect::<Vec<_>>();
            for s in ground.chain(floors).chain(ponds.iter()).chain(streams.iter()).filter(|s| !s.material.is_empty()) {
                if crate::world::find_surface(layers, &s.layer).is_some() || out.iter().any(|m| m.0.material.eq_ignore_ascii_case(&s.material)) {
                    continue;
                }
                // Fits: the surface itself, or one of its first group of words from the same world.
                let first = SurfaceRef { keywords: s.keywords.first().cloned().into_iter().collect(), ..s.clone() };
                let own: Vec<SurfaceLayer> = layers.iter().filter(|l| same_family(&l.material, &s.material)).cloned().collect();
                if match_layer(&own, &first, &[], false).is_none() {
                    out.push((MissingSurface::of(s), match_layer(layers, s, &[], false).is_some()));
                }
            }
        }
        out
    }

    /// Maps missing surface materials across active biomes (ground, forest floors, pond/stream
    /// beds and shores) to existing project surface layers chosen by the user.
    pub fn remap_surfaces(&mut self, remaps: &[(String, String)]) {
        if remaps.is_empty() {
            return;
        }
        let find = |mat: &str| {
            remaps
                .iter()
                .find(|(m, _)| m.eq_ignore_ascii_case(mat))
                .map(|(_, layer)| layer.as_str())
        };
        let mut pond_bed = None;
        let mut pond_shore = None;
        let mut river_bed = None;
        let mut river_shore = None;
        for (i, e) in self.active() {
            let [pb, ps] = crate::pond_shore::style_surfaces(ponds::style_for(self, i));
            if self.ponds.shore.bed.is_empty() && pond_bed.is_none() {
                pond_bed = find(&pb.material).map(str::to_string);
            }
            if self.ponds.shore.shore.is_empty() && pond_shore.is_none() {
                pond_shore = find(&ps.material).map(str::to_string);
            }
            let [rb, rs] = crate::pond_shore::style_surfaces(river_style(self, i));
            if self.river.shore.bed.is_empty() && river_bed.is_none() {
                river_bed = find(&rb.material).map(str::to_string);
            }
            if self.river.shore.shore.is_empty() && river_shore.is_none() {
                river_shore = find(&rs.material).map(str::to_string);
            }
        }
        if let Some(l) = pond_bed { self.ponds.shore.bed = l; }
        if let Some(l) = pond_shore { self.ponds.shore.shore = l; }
        if let Some(l) = river_bed { self.river.shore.bed = l; }
        if let Some(l) = river_shore { self.river.shore.shore = l; }
        for e in &mut self.biomes {
            remap_biome_surfaces(&mut e.biome, remaps);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;
    use std::path::Path;

    fn by_name(name: &str) -> &'static Biome {
        built_in_biomes().iter().find(|b| b.name == name).unwrap()
    }

    #[test]
    fn surface_biomes_adapt_to_different_layer_setups() {
        let mk = |name: &str, mat: &str| SurfaceLayer { name: name.into(), texture: format!("{mat}_ca.paa"), material: format!("{mat}.rvmat"), color: [100, 100, 100] };
        let (livonia, sakhal) = (by_name("Summer countryside (Livonia)"), by_name("Arctic and volcanic (Sakhal)"));

        // 1. Default Livonia project: Livonia biome matches every rule.
        let w_liv = World::new(WorldMeta::new("liv", 64, 4.0), 10.0);
        let liv = build_rules(&w_liv, livonia);
        assert!(liv.missing.is_empty(), "missing in Livonia: {:?}", liv.missing);
        assert_eq!(liv.rules.len(), livonia.surfaces.len());
        assert_ne!(liv.rules[0].layer, liv.rules[1].layer, "distinct forest floor layer");

        // 2. Sakhal layers with custom sea level: Sakhal biome matches every rule & shifts heights.
        let mut meta = WorldMeta::new("sak", 64, 4.0);
        meta.sea_level = 15.0;
        let mut w_sak = World::new(meta, 20.0);
        w_sak.layers = vec![
            mk("snieg", "dz\\surfaces_sakhal\\data\\terrain\\sakhal_snow"),
            mk("las_zima", "dz\\surfaces_sakhal\\data\\terrain\\sakhal_snow_forest"),
            mk("trawa_b", "dz\\surfaces_sakhal\\data\\terrain\\sakhal_grass_brown"),
            mk("wulkan_c", "dz\\surfaces_sakhal\\data\\terrain\\sakhal_volcanic_red"),
            mk("plaza", "dz\\surfaces_sakhal\\data\\terrain\\sakhal_beach"),
        ];
        // Notice layer names are Polish ("snieg", "las_zima"...), matched via material path!
        let sak = build_rules(&w_sak, sakhal);
        assert!(sak.missing.is_empty(), "missing in Sakhal: {:?}", sak.missing);
        assert_eq!(sak.rules[0].layer, 0);
        let beach = sak.rules.last().unwrap();
        assert_eq!(beach.layer, 4);
        assert!((beach.max_height - 17.5).abs() < 1e-3, "beach adapts to sea_level=15");

        // 3. Applying Sakhal biome to a Livonia project reports Snow as missing with a vanilla suggestion.
        let sak_on_liv = build_rules(&w_liv, sakhal);
        assert!(sak_on_liv.missing.iter().any(|m| m.role == "Snow" && m.material.contains("sakhal_snow.rvmat")));
        assert!(!sak_on_liv.rules.is_empty());
    }

    /// Two rules of a biome with one surface share its layer, also beside a layer that could
    /// stand in, such as the gravel of the ponds of Sakhal.
    #[test]
    fn rules_with_the_same_surface_get_the_same_layer() {
        let w = World::new(WorldMeta::new("m", 64, 4.0), 10.0);
        for b in built_in_biomes() {
            let g = BiomeGen::only(b.clone());
            let mut layers = w.layers.clone();
            layers.extend(g.missing_surfaces(&w.layers).into_iter().map(|(m, _)| SurfaceLayer { name: m.name, texture: m.texture, material: m.material, color: [1, 2, 3] }));
            let rules = build_rules_for(&layers, 0.0, b, true).rules;
            let ground: Vec<_> = b.surfaces.iter().filter(|s| !s.without_forest).collect();
            assert_eq!(rules.len(), ground.len(), "{}", b.name);
            for (r, s) in rules.iter().zip(&ground) {
                let first = ground.iter().position(|o| o.surface.material == s.surface.material).unwrap();
                assert_eq!(r.layer, rules[first].layer, "{}: {}", b.name, s.surface.role);
            }
            if b.name.contains("Sakhal") {
                assert!(rules.iter().zip(&ground).filter(|(_, s)| s.surface.role == "Rock").all(|(r, _)| layers[r.layer].name == "sakhal_volcanic_red"));
            }
        }
    }

    /// The belts move with the highest point of the map; the shore and old generators stay.
    #[test]
    fn the_belts_of_plants_fit_the_height_of_the_map() {
        let world = |top: f32| {
            let mut meta = WorldMeta::new("m", 64, 4.0);
            meta.sea_level = 10.0;
            let mut w = World::new(meta, 10.0);
            w.base.set(30, 30, 10.0 + top);
            w.recompose(None);
            w
        };
        let g = BiomeGen::only(by_name("Alpine mountains").clone());
        let snow = |g: &BiomeGen| g.biomes[0].biome.surfaces.iter().find(|s| s.surface.role == "Snow").unwrap().min_height;
        let at = snow(&g);
        assert!((snow(&g.fitted(&world(BELTS_TOP))) - at).abs() < 0.5);
        assert!((snow(&g.fitted(&world(BELTS_TOP / 2.0))) - at / 2.0).abs() < 0.5);
        assert!((snow(&g.fitted(&world(BELTS_TOP * 2.0))) - at * 2.0).abs() < 0.5);
        let low = g.fitted(&world(100.0));
        for (a, b) in g.biomes[0].biome.surfaces.iter().zip(&low.biomes[0].biome.surfaces) {
            assert!(b.min_height <= b.max_height);
            assert!(a.max_height > SHORE_TOP || a.max_height == b.max_height, "the shore stays");
            assert!(a.max_height < 5000.0 || a.max_height == b.max_height, "no limit stays none");
        }
        // Projects made before keep the heights they have.
        let mut old = serde_json::to_value(&g).unwrap();
        old.as_object_mut().unwrap().remove("fit_heights");
        let old: BiomeGen = serde_json::from_value(old).unwrap();
        assert!(!old.fit_heights);
        assert_eq!(snow(&old.fitted(&world(100.0))), at);
    }

    #[test]
    fn a_biome_takes_the_surfaces_of_its_own_world_first() {
        let mk = |mat: &str| SurfaceLayer { name: mat.rsplit('\\').next().unwrap().into(), texture: format!("{mat}_ca.paa"), material: format!("{mat}.rvmat"), color: [100; 3] };
        // Grass of Sakhal stands first in the list, as it would in a project begun with it.
        let layers = vec![mk(r"dz\surfaces_sakhal\data\terrain\sakhal_grass_green"), mk(r"dz\surfaces\data\terrain\cp_grass"), mk(r"dz\surfaces_bliss\data\terrain\en_grass1")];
        let first = |b: &str| build_rules_for(&layers, 0.0, by_name(b), true).rules[0].layer;
        assert_eq!(first("Central Europe (Chernarus)"), 1);
        assert_eq!(first("Summer countryside (Livonia)"), 2);
        // A layer chosen by hand wins over both.
        let mut b = by_name("Central Europe (Chernarus)").clone();
        b.surfaces[0].surface.layer = "en_grass1".into();
        assert_eq!(build_rules_for(&layers, 0.0, &b, true).rules[0].layer, 2);
    }

    /// The generator asks for the surfaces of each biome even where a layer of another world
    /// could stand in, and for nothing once they are added.
    #[test]
    fn missing_surfaces_are_those_no_layer_of_the_same_world_fits() {
        let w = World::new(WorldMeta::new("m", 64, 4.0), 10.0);
        let g = BiomeGen::default();
        let missing = g.missing_surfaces(&w.layers);
        assert!(missing.iter().any(|m| m.0.name == "cp_grass" && m.1), "{missing:?}");
        assert!(missing.iter().any(|m| m.0.name == "sakhal_snow" && !m.1));
        let mut layers = w.layers.clone();
        layers.extend(missing.into_iter().map(|(m, _)| SurfaceLayer { name: m.name, texture: m.texture, material: m.material, color: [1, 2, 3] }));
        assert_eq!(g.missing_surfaces(&layers), Vec::new());
        assert!(BiomeGen { mask: false, ..g }.missing_surfaces(&w.layers).is_empty());
    }

    /// A layer with the texture of the suggested surface is that surface, whatever it is
    /// called, so no second layer of it is offered.
    #[test]
    fn a_layer_with_the_texture_of_the_surface_is_that_surface_whatever_its_name() {
        let l = |name: &str, stem: &str, material: bool| SurfaceLayer { name: name.into(), texture: format!(r"dz\surfaces\data\terrain\{stem}_ca.paa"), material: if material { format!(r"dz\surfaces\data\terrain\{stem}.rvmat") } else { String::new() }, color: [0; 3] };
        let layers = vec![l("grass meadow", "cp_grass_tall", true), l("L1", "cp_grass", false)];
        let s = SurfaceRef { material: r"dz\surfaces\data\terrain\cp_grass.rvmat".into(), keywords: vec![vec!["grass".into()]], ..Default::default() };
        assert_eq!(match_layer(&layers, &s, &[], false), Some(1));
        // Taken by an earlier rule, it gives way as before.
        assert_eq!(match_layer(&layers, &s, &[1], false), Some(0));
    }

    /// Everything the built-in biomes name is on the work drive (skipped without one).
    #[test]
    fn built_in_biomes_use_only_files_of_the_game() {
        for b in built_in_biomes() {
            assert!(!b.surfaces.is_empty() && !b.summary.is_empty() && b.temperature[0] < b.temperature[1] && b.moisture[0] < b.moisture[1], "{}", b.name);
            // The closed forests are laid out first and the open scrub between them, each within
            // its own share of the land.
            for closed in [true, false] {
                let cover: f32 = b.forests.iter().filter(|f| f.edge == closed).map(|f| f.cover).sum();
                assert!(cover < 0.9, "{}: {cover}", b.name);
            }
        }
        if !Path::new(r"P:\dz\plants").is_dir() {
            return;
        }
        let have: std::collections::HashSet<String> = forest_core::species::game_plant_models(Path::new("P:\\")).unwrap().into_iter().map(|m| m.to_lowercase()).collect();
        let mut gone = Vec::new();
        for b in built_in_biomes() {
            let files = b.surfaces.iter().map(|s| &s.surface.material).chain(b.forests.iter().map(|f| &f.floor.material)).chain(b.cliffs.iter().flat_map(|c| c.objects.models.iter().map(|m| &m.0))).chain(b.stones.iter().flat_map(|s| s.rule.models.iter().map(|m| &m.0)));
            gone.extend(files.filter(|f| !f.is_empty() && !Path::new(r"P:\").join(f).is_file()).cloned());
            gone.extend(b.forests.iter().flat_map(|f| &f.plants).chain(&b.edge).map(|p| p.0.clone()).filter(|p| !have.contains(&p.to_lowercase())));
        }
        assert!(gone.is_empty(), "{gone:?}");
    }

    #[test]
    fn remap_surfaces_resolves_missing_layers_to_existing_ones() {
        let mut g = BiomeGen::default();
        let w = World::new(WorldMeta::new("remap", 64, 4.0), 10.0);
        let missing = g.missing_surfaces(&w.layers);
        let Some((first, _)) = missing.first() else { return };
        let existing_name = w.layers[0].name.clone();
        g.remap_surfaces(&[(first.material.clone(), existing_name)]);
        let after = g.missing_surfaces(&w.layers);
        assert!(
            !after.iter().any(|(m, _)| m.material.eq_ignore_ascii_case(&first.material)),
            "remapped material {} should no longer be reported missing",
            first.material
        );
    }
}
