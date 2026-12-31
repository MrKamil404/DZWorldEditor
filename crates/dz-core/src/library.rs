//! Reusable generators and object presets, and the generators placed in a project.
use crate::objects::Obj;
use crate::gen::{ErosionParams, PaintRule, ScatterRule, SettlementRule, TerrainParams};
use crate::town::{TownGen, TownRegion, TownSize};
use forest_core::preset::{ColorFilter, ForestProject};
use forest_core::user_presets::UserPreset;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

/// Folder of the generators that come with the program.
pub const BUILT_IN: &str = "Built-in";

/// Forest through the DayZForests engine.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ForestGen {
    pub project: ForestProject,
    /// Preset used inside the shapes the generator is applied to.
    pub preset: String,
    /// (surface layer name, forest preset)
    pub zones: Vec<(String, String)>,
    /// Trees only where the satellite image has these colours.
    pub color_filter: Option<ColorFilter>,
    /// (preset, share) planted along the edges of zones.
    pub edge_presets: Vec<(String, f32)>,
    /// Rings behind the forest edge, from the edge inwards.
    pub rings: Vec<ForestRing>,
    /// Where the forest grows, besides the height and slope of the project.
    pub conditions: crate::analysis::Conditions,
    /// Further passes over the same shapes, such as undergrowth under the trees.
    pub layers: Vec<ForestLayer>,
    pub user_presets: Vec<UserPreset>,
    /// (surface layer name, margin in metres) kept free of trees.
    pub skip_surfaces: Vec<(String, f32)>,
    /// Margin from roads in metres, when they are avoided.
    pub avoid_roads: Option<f32>,
    /// Margin from buildings in metres, when they are avoided.
    pub avoid_buildings: Option<f32>,
    /// A surface painted under the trees, as a mask modifier. A generator saved before it came
    /// keeps its forests as they were.
    #[serde(default = "ForestGround::as_before")]
    pub ground: ForestGround,
}

/// The surface a forest generator paints under its trees. A species with a layer of its own in
/// the forest project takes that one, then a model with one chosen in the asset browser.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ForestGround {
    pub enabled: bool,
    /// Name of the surface layer for species without one of their own.
    pub surface: String,
    pub stamp: crate::maskmod::StampSettings,
    /// Trees of a forest without a surface of their own get the forest floor they have in the
    /// vanilla maps ([`crate::plant_ground`]) before `surface`. Off in generators saved before
    /// it came (the field is missing), so their forests stay as they were; on in new ones.
    #[serde(default)]
    pub by_kind: bool,
}

impl Default for ForestGround {
    fn default() -> Self {
        Self { enabled: false, surface: String::new(), stamp: Default::default(), by_kind: true }
    }
}

/// What [`Library::assign_plant_floors`] did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlantFloors {
    /// Models that got a floor, `replaced` of them in place of a surface of the user's own.
    pub assigned: usize,
    pub replaced: usize,
    /// Floors the project has no layer for, by the file name of their material.
    pub missing: Vec<String>,
}

impl ForestGround {
    /// What a generator saved before the surface under trees came has: none of it.
    pub fn as_before() -> Self {
        Self { by_kind: false, ..Default::default() }
    }

    /// The surface layer under trees of `model`: the layer of its species in the forest project
    /// (`species`), else the one chosen for the model in the library, else, with `by_kind`, its
    /// forest floor, else the surface of the generator.
    pub fn layer_for(&self, layers: &[crate::world::SurfaceLayer], library: &Library, species: Option<&str>, model: &str) -> Option<usize> {
        let find = |s: &str| crate::world::find_surface(layers, s);
        species.and_then(find)
            .or_else(|| library.surface_of(model).and_then(find))
            .or_else(|| if self.by_kind { crate::plant_ground::floor_layer(layers, model) } else { None })
            .or_else(|| find(&self.surface))
    }
}

impl Default for ForestGen {
    fn default() -> Self {
        Self {
            ground: ForestGround::default(),
            // Clearings are a choice: by default a forest fills the whole shape.
            project: ForestProject { clearing_strength: 0.0, ..Default::default() },
            preset: crate::gen::forest_preset_names().into_iter().next().unwrap_or_default(),
            zones: Vec::new(),
            color_filter: None,
            edge_presets: Vec::new(),
            rings: Vec::new(),
            conditions: Default::default(),
            layers: Vec::new(),
            user_presets: Vec::new(),
            skip_surfaces: Vec::new(),
            avoid_roads: None,
            avoid_buildings: None,
        }
    }
}

/// How a generator follows its line.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LineMode {
    /// Straight between the points, with corners.
    #[default]
    Polyline,
    /// A smooth curve through the points.
    Bezier,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct LineOptions {
    pub mode: LineMode,
    /// Distance to the side of the line in metres; positive is to the right.
    pub offset: f32,
}

/// Models a generator chooses from, listed or taken from an object preset.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ObjectSet {
    /// (model, weight)
    pub models: Vec<(String, f32)>,
    /// When set, this preset's models and options are used instead.
    pub preset: Option<u64>,
    pub scale_min: f32,
    pub scale_max: f32,
    pub random_yaw: bool,
    pub align: bool,
}

impl Default for ObjectSet {
    fn default() -> Self {
        Self { models: Vec::new(), preset: None, scale_min: 0.9, scale_max: 1.1, random_yaw: true, align: false }
    }
}

impl ObjectSet {
    /// The set with its preset, if any, filled in.
    pub fn resolved(&self, presets: &[ObjectPreset]) -> ObjectSet {
        match self.preset.and_then(|id| presets.iter().find(|p| p.id == id)) {
            Some(p) => ObjectSet { models: p.items.clone(), preset: None, scale_min: p.scale_min, scale_max: p.scale_max, random_yaw: p.random_yaw, align: p.align },
            None => self.clone(),
        }
    }
    pub fn first_model<'a>(&'a self, presets: &'a [ObjectPreset]) -> Option<&'a str> {
        let listed = self.models.first().map(|m| m.0.as_str());
        self.preset.and_then(|id| presets.iter().find(|p| p.id == id)).and_then(|p| p.items.first()).map(|m| m.0.as_str()).or(listed)
    }
}

/// Objects at regular steps along a line, Terrain Processor's Line: Regular. Fences are the
/// same thing with their pieces joined at the corners.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FenceGen {
    pub model: String,
    /// Object preset used instead of `model`.
    pub preset: Option<u64>,
    /// (model, weight) worked out from the preset when the generator runs.
    #[serde(skip)]
    pub resolved: Vec<(String, f32)>,
    /// Metres between one piece and the next; negative pieces overlap.
    pub spacing: f32,
    pub yaw_offset: f32,
    pub random_rotation: bool,
    pub follow_slope: bool,
    /// Divide every stretch so its pieces end on the corners of the line.
    pub join_corners: bool,
    /// Placed at the first and last point of the line.
    pub start_model: String,
    pub end_model: String,
    pub flip_start: bool,
    pub flip_end: bool,
    /// The first and last object stand inside the line, between its end and the fence, instead
    /// of on its end with half of them beyond it.
    pub ends_inside: bool,
    /// At each corner the pieces on both sides reach past it by half the thickness of the
    /// fence, so thick walls close the outer edge of the corner instead of leaving a notch.
    #[serde(default)]
    pub close_corners: bool,
    /// Stood on every corner of the line, turned halfway between its two sides; the pieces stop
    /// at its sides. Empty for none.
    #[serde(default)]
    pub corner_model: String,
    /// With `close_corners`: metres the piece before a corner and the piece after it reach past
    /// the corner, set by hand instead of worked out from the thickness of their ends.
    #[serde(default)]
    pub corner_by_hand: bool,
    #[serde(default)]
    pub corner_reach: [f32; 2],
    pub seed: u64,
    pub line: LineOptions,
    /// Wickets and gates set into the fence.
    #[serde(default)]
    pub openings: Vec<FenceOpening>,
    /// An opening put in wherever the fence crosses a road or track.
    #[serde(default)]
    pub road_gate: Option<FenceOpening>,
    /// Centre lines of the roads, filled in when the generator runs.
    #[serde(skip)]
    pub roads: Vec<Vec<[f32; 2]>>,
    /// Where the line runs along a fence laid before (an earlier outline of the same generator,
    /// or an older fence generator), it is left open, so neighbouring plots share one fence.
    #[serde(default = "yes")]
    pub one_fence_on_shared_borders: bool,
    /// Lines of fences laid before, filled in when the generator runs.
    #[serde(skip)]
    pub laid_before: Vec<Vec<[f32; 2]>>,
    /// Ends each stretch with shorter pieces that fit what is left, instead of pushing all its
    /// pieces over each other. They come from the pieces of the fence, the same fence in other
    /// lengths on the work drive, and `short_piece`.
    #[serde(default)]
    pub fill_with_shorter: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub short_piece: String,
    /// Postboxes, bins and the like stood beside wickets and gates, outside the fence and facing
    /// away from it.
    #[serde(default = "gate_objects")]
    pub gate_objects: ObjectSet,
    /// Share of wickets and gates that get one of them; 0 for none.
    #[serde(default)]
    pub gate_object_share: f32,
    /// Inside the fence instead. Outside is away from the middle of a closed line, else to the
    /// right of the line, as a positive offset.
    #[serde(default)]
    pub gate_objects_inside: bool,
    /// Degrees they are turned by. The game's postbox and bins face away from the fence without
    /// it; models of your own may need it.
    #[serde(default)]
    pub gate_object_turn: f32,
}

/// The game's postbox on a post and bins. `Misc_PostBox2` hangs on a wall or fence, so it is
/// not among them.
pub fn gate_objects() -> ObjectSet {
    let models = [r"dz\structures\residential\misc\Misc_PostBox1.p3d", r"dz\structures\residential\misc\Garbage_Bin.p3d", r"dz\structures_bliss\residential\misc\Garbage_Bin2.p3d"];
    ObjectSet { models: models.iter().map(|m| (m.to_string(), 1.0)).collect(), preset: None, scale_min: 1.0, scale_max: 1.0, random_yaw: false, align: false }
}

fn yes() -> bool {
    true
}

/// What a [`FenceOpening`] puts into the fence.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum OpeningKind {
    /// An empty gap.
    Gap,
    /// A stretch of damaged pieces in place of the whole ones.
    Damaged,
    /// A wicket or gate: a gap with its own object or objects. Also a kind from a newer version.
    #[default]
    #[serde(other)]
    Object,
}

impl OpeningKind {
    fn is_object(&self) -> bool {
        *self == OpeningKind::Object
    }
}

/// A wicket or gate in a fence: a gap with its own object or objects. Also an empty gap or a
/// damaged stretch, see [`OpeningKind`].
///
/// Version 0.7.0 and older know only wickets and gates. A gap or a damaged stretch keeps
/// `model`, `left` and `right` empty, so they skip it and lay a whole fence there instead.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FenceOpening {
    #[serde(default, skip_serializing_if = "OpeningKind::is_object")]
    pub kind: OpeningKind,
    /// For a damaged stretch: the model laid in it, chosen by hand. Empty takes the damaged
    /// pieces of the fence's preset, or else the damaged copies of its pieces on the work drive.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub damaged_model: String,
    /// A gate rather than a wicket; only its name in the editor tells them apart.
    pub gate: bool,
    /// Metres from the start of the line to the middle of the opening.
    pub at: f32,
    /// A gate of two leaves instead of one object.
    pub two_leaves: bool,
    /// The wicket or the gate in one object.
    pub model: String,
    /// The leaves of a gate in two objects.
    pub left: String,
    pub right: String,
    /// Width of the gap; 0 takes the width of the model or of both leaves.
    pub width: f32,
    /// Turns the object or the leaves by 180°, so they open the other way. Older projects have
    /// this; [`FenceOpening::turn`] says the same in degrees.
    pub flip: bool,
    /// Degrees the object, or the left leaf, is turned about its own middle, 0 to 180. The
    /// fence closes up to what the turned object leaves of the gap.
    #[serde(default)]
    pub turn: f32,
    /// The same for the right leaf of a gate of two leaves.
    #[serde(default)]
    pub turn_right: f32,
    /// Stands upright instead of tilting with the slope as the fence pieces do.
    pub upright: bool,
}

impl Default for FenceOpening {
    fn default() -> Self {
        Self { kind: OpeningKind::Object, damaged_model: String::new(), gate: false, at: 10.0, two_leaves: false, model: String::new(), left: String::new(), right: String::new(), width: 0.0, flip: false, turn: 0.0, turn_right: 0.0, upright: true }
    }
}

impl FenceOpening {
    /// Makes this a gap or a damaged stretch, or a wicket or gate again. A gap and a damaged
    /// stretch drop the objects of a wicket, so older versions lay a whole fence there.
    pub fn set_kind(&mut self, kind: OpeningKind, gate: bool) {
        self.kind = kind;
        self.gate = gate && kind == OpeningKind::Object;
        if kind != OpeningKind::Object {
            self.two_leaves = false;
            self.model.clear();
            self.left.clear();
            self.right.clear();
        }
    }
}

impl Default for FenceGen {
    fn default() -> Self {
        Self { model: r"dz\structures\walls\wall_cnc_5.p3d".into(), preset: None, resolved: Vec::new(), spacing: 0.0, yaw_offset: 0.0, random_rotation: false, follow_slope: true, join_corners: true, start_model: String::new(), end_model: String::new(), flip_start: false, flip_end: false, ends_inside: false, close_corners: false, corner_model: String::new(), corner_by_hand: false, corner_reach: [0.0; 2], seed: 1, line: LineOptions::default(), openings: Vec::new(), road_gate: None, roads: Vec::new(), one_fence_on_shared_borders: true, laid_before: Vec::new(), fill_with_shorter: false, short_piece: String::new(), gate_objects: gate_objects(), gate_object_share: 0.0, gate_objects_inside: false, gate_object_turn: 0.0 }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum AreaMethod {
    /// Patches of single models in a dense cover.
    #[default]
    HighDensity,
    LocalMaximum,
    LocalMinimum,
    LowDensityCircle,
    LowDensityStrip,
}

/// Terrain Processor's area tasks.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AreaGen {
    pub method: AreaMethod,
    pub objects: ObjectSet,
    pub seed: u64,
    /// Objects per hectare (high density).
    pub density: f32,
    /// Patches per hectare (high density).
    pub fraction: f32,
    /// How far patches run into each other, in metres (high density).
    pub blend: f32,
    /// Clusters per hectare (low density).
    pub cluster_density: f32,
    /// Most objects in one cluster.
    pub cluster_max: u32,
    pub min_radius: f32,
    pub max_radius: f32,
    /// Width of one strip in metres.
    pub strip_width: f32,
    /// How far a peak or hollow must stand out from its surroundings, in metres.
    pub search_radius: f32,
    pub min_distance: f32,
    pub max_slope: f32,
}

impl Default for AreaGen {
    fn default() -> Self {
        Self { method: AreaMethod::HighDensity, objects: ObjectSet::default(), seed: 1, density: 300.0, fraction: 2.0, blend: 10.0, cluster_density: 4.0, cluster_max: 12, min_radius: 5.0, max_radius: 15.0, strip_width: 6.0, search_radius: 40.0, min_distance: 2.0, max_slope: 45.0 }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, Default)]
pub enum LineMethod {
    #[default]
    Random,
    SparseCluster,
    Nodes,
}

/// Terrain Processor's line tasks other than Line: Regular.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LineGen {
    pub method: LineMethod,
    pub objects: ObjectSet,
    pub seed: u64,
    /// Objects per hectare of the strip along the line.
    pub density: f32,
    /// Clusters per hectare of the strip along the line.
    pub cluster_density: f32,
    pub cluster_max: u32,
    pub min_radius: f32,
    pub max_radius: f32,
    /// Nothing nearer to the line than this, in metres.
    pub inner_distance: f32,
    /// Nothing further from the line than this, in metres.
    pub max_distance: f32,
    /// Chance of an object on each node, in percent.
    pub probability: f32,
    /// Added to the direction of the line, in degrees.
    pub rotation: f32,
    pub min_distance: f32,
    pub line: LineOptions,
}

impl Default for LineGen {
    fn default() -> Self {
        Self { method: LineMethod::Random, objects: ObjectSet::default(), seed: 1, density: 60.0, cluster_density: 6.0, cluster_max: 8, min_radius: 3.0, max_radius: 8.0, inner_distance: 0.0, max_distance: 10.0, probability: 100.0, rotation: 0.0, min_distance: 1.0, line: LineOptions::default() }
    }
}

/// Where a wire attaches to a pole, in the pole model's coordinates.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct WireJoint {
    pub incoming: bool,
    pub outgoing: bool,
    pub at: [f32; 3],
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PolePreset {
    pub name: String,
    /// Positive for poles along the line, -1 for junctions and ends.
    pub kind: i32,
    pub model_angle: f32,
    pub offset: [f32; 3],
    pub joints: Vec<WireJoint>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WirePreset {
    pub name: String,
    pub length: f32,
    pub height: f32,
    /// Drawn on the map; used for one wire of each span.
    pub main: bool,
}

/// A power line as Terrain Processor describes one.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PowerGen {
    pub config: String,
    pub poles: Vec<PolePreset>,
    pub wires: Vec<WirePreset>,
    /// Metres between poles; 0 takes the length of the wire model.
    pub spacing: f32,
    pub line: LineOptions,
}

impl Default for PowerGen {
    fn default() -> Self {
        let joint = |z: f32| WireJoint { incoming: true, outgoing: true, at: [-0.013, 15.977, z] };
        Self {
            config: "powerline_hv2".into(),
            poles: vec![PolePreset { name: "Power_HV2_Tower".into(), kind: 1, model_angle: 0.0, offset: [0.0; 3], joints: vec![joint(-7.433), joint(0.0), joint(7.533)] }],
            wires: vec![
                WirePreset { name: "Power_HV2_Wire".into(), length: 50.0, height: -0.4, main: false },
                WirePreset { name: "Power_HV2_Wire_Main".into(), length: 50.0, height: -0.4, main: true },
            ],
            spacing: 0.0,
            line: LineOptions::default(),
        }
    }
}

fn xml_blocks<'a>(text: &'a str, name: &str) -> Vec<&'a str> {
    let (open, close) = (format!("<{name}>"), format!("</{name}>"));
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(a) = rest.find(&open) {
        let body = &rest[a + open.len()..];
        let Some(b) = body.find(&close) else { break };
        out.push(&body[..b]);
        rest = &body[b + close.len()..];
    }
    out
}

fn xml_text<'a>(block: &'a str, name: &str) -> Option<&'a str> {
    xml_blocks(block, name).into_iter().next().map(str::trim)
}

/// Reads a Terrain Processor power line configuration.
pub fn parse_powerlines(text: &str, config: &str) -> anyhow::Result<PowerGen> {
    let number = |b: &str, n: &str| xml_text(b, n).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let mut poles = Vec::new();
    for p in xml_blocks(text, "Pole") {
        let offset = xml_text(p, "Offset").unwrap_or("");
        let joints = xml_blocks(p, "Joint").into_iter().map(|j| {
            let kind = xml_text(j, "Type").unwrap_or("InOut");
            WireJoint { incoming: kind != "Out", outgoing: kind != "In", at: [number(j, "X"), number(j, "Y"), number(j, "Z")] }
        }).collect();
        poles.push(PolePreset { name: xml_text(p, "Name").unwrap_or("").to_string(), kind: number(p, "Type") as i32, model_angle: number(p, "ModelAngle"), offset: [number(offset, "X"), number(offset, "Y"), number(offset, "Z")], joints });
    }
    let wires: Vec<WirePreset> = xml_blocks(text, "Wire").into_iter().map(|w| WirePreset {
        name: xml_text(w, "Name").unwrap_or("").to_string(), length: number(w, "Length"), height: number(w, "Height"), main: xml_text(w, "MapDraw").is_some_and(|v| v == "true"),
    }).collect();
    anyhow::ensure!(!poles.is_empty() && !wires.is_empty(), "No poles or wires in this configuration");
    Ok(PowerGen { config: config.to_string(), poles, wires, spacing: 0.0, line: LineOptions::default() })
}

/// Grading of a strip along a line, done as under a road.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LineTerrainGen {
    pub width: f32,
    pub falloff: f32,
    pub grading: crate::world::RoadGrading,
    pub line: LineOptions,
}

impl Default for LineTerrainGen {
    fn default() -> Self {
        Self { width: 8.0, falloff: 20.0, grading: Default::default(), line: LineOptions::default() }
    }
}

/// Custom pond and lake meshes fitted to each polygon.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct PondGen {
    /// Kept for older projects; new ponds generate custom geometry using `style`.
    pub model: String,
    /// Vanilla water material / look (Chernarus, Livonia, Sakhal, Takistan).
    pub style: crate::ponds::PondStyle,
    /// Use `level` instead of the lowest ground around the shape.
    pub fixed: bool,
    pub level: f32,
    /// Added to the height of the water, in metres.
    pub offset: f32,
    /// Dig the basin and hold the water in with a terrain modifier.
    pub modify_terrain: bool,
    /// Depth of the floor under the water, in metres.
    pub depth: f32,
    /// Width of the slopes at the shore, in metres.
    pub blend: f32,
    /// Width of the strip raised around the shape where the ground is too low, in metres.
    pub bank: f32,
    /// The ground under the water and on the shore, and the stones and reeds along it.
    pub shore: crate::pond_shore::PondShore,
}

impl Default for PondGen {
    fn default() -> Self {
        Self {
            model: r"dz\water\ponds\pond_50x50.p3d".into(),
            style: crate::ponds::PondStyle::default(),
            fixed: false,
            level: 0.0,
            offset: 0.0,
            modify_terrain: true,
            depth: 2.5,
            blend: 6.0,
            bank: 16.0,
            shore: Default::default(),
        }
    }
}

/// Takes objects off the map.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RemoveGen {
    pub trees: bool,
    pub bushes: bool,
    pub rocks: bool,
    pub buildings: bool,
    pub other: bool,
    /// Parts of model names, separated by commas; when given they replace the categories.
    pub names: String,
    /// Parts of model names that always stay.
    pub keep: String,
    /// Reach beyond a polygon, or to each side of a line, in metres.
    pub margin: f32,
    /// Part of the matching objects that goes, from 0 to 1.
    pub share: f32,
    pub seed: u32,
}

impl Default for RemoveGen {
    fn default() -> Self {
        Self { trees: true, bushes: true, rocks: false, buildings: false, other: false, names: String::new(), keep: String::new(), margin: 0.0, share: 1.0, seed: 1 }
    }
}

/// An object a generator took off the map, kept so it can be put back.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RemovedObject {
    pub model: String,
    pub x: f32,
    pub z: f32,
    pub elevation: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub scale: f32,
    pub flags: u32,
}

impl RemovedObject {
    pub fn new(model: &str, o: &crate::objects::Obj) -> Self {
        Self { model: model.to_string(), x: o.x, z: o.z, elevation: o.elevation, yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, flags: o.flags }
    }
    pub fn object(&self, model: u32) -> crate::objects::Obj {
        crate::objects::Obj { x: self.x, z: self.z, elevation: self.elevation, yaw: self.yaw, pitch: self.pitch, roll: self.roll, scale: self.scale, model, flags: self.flags }
    }
}

/// A river cut along a line, with water models in its bed.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RiverGen {
    /// Width of the water models; the bed with its blend stays within it.
    pub width: f32,
    pub depth: f32,
    pub falloff: f32,
    /// Water model laid along the bed; empty leaves the bed dry.
    pub model: String,
    /// How far each water model reaches back over the one before it, in metres.
    pub join_offset: f32,
    /// Raises or lowers the water models, in metres.
    pub water_offset: f32,
    /// Lays the models the other way round, for a current running against the line.
    pub reverse_flow: bool,
    /// Cut the bed with a terrain modifier.
    pub modify_terrain: bool,
    pub line: LineOptions,
    /// Lays a water mesh of its own fitted to the bed instead of the game's pieces. Rivers
    /// saved before it came stay ones of pieces.
    #[serde(default)]
    pub mesh: bool,
    /// What the water of the mesh looks like.
    pub style: crate::rivers::RiverStyle,
    /// How far the water lies under the lowest ground beside it, in metres.
    pub sink: f32,
    /// Steepest bank of the bed, in degrees.
    pub bank_slope: f32,
    /// How much the width of the water changes along the river, 0 to 1.
    pub width_change: f32,
    pub seed: u64,
    /// The bed and banks in the mask, and stones and reeds along the water, for a river with
    /// water of its own.
    pub shore: crate::pond_shore::PondShore,
    /// How the streams are found when the generator works on an area or the whole map.
    pub find: crate::rivers::CourseFind,
    /// Bridges and fords where the water crosses a generated road.
    pub cross: crate::rivers::RoadCrossing,
    /// How the upper end (source) of a river is shaped.
    #[serde(default)]
    pub source: crate::rivers::RiverSource,
    /// Earth banks along the river that keep its floods in.
    #[serde(default)]
    pub levees: crate::rivers::Levees,
}

impl RiverGen {
    /// A stream: narrow and shallow, as in Chernarus.
    pub fn stream() -> Self {
        Self { width: 4.0, depth: 0.5, falloff: 10.0, sink: 1.0, bank_slope: 35.0, style: crate::rivers::RiverStyle::Stream, model: r"dz\water\streams\stream_14_24.p3d".into(), ..Default::default() }
    }
}

/// Enough to close the seam; more shows as a dark band where the water doubles up.
const JOIN: f32 = 0.5;

impl Default for RiverGen {
    fn default() -> Self {
        Self {
            width: 10.0,
            depth: 1.0,
            falloff: 20.0,
            model: r"dz\water\streams\river_24_24.p3d".into(),
            join_offset: JOIN,
            water_offset: 0.0,
            reverse_flow: false,
            modify_terrain: true,
            line: LineOptions { mode: LineMode::Bezier, offset: 0.0 },
            mesh: true,
            style: crate::rivers::RiverStyle::River,
            sink: 1.0,
            bank_slope: 25.0,
            width_change: 0.3,
            seed: 1,
            shore: crate::pond_shore::PondShore::river(),
            find: crate::rivers::CourseFind::default(),
            cross: crate::rivers::RoadCrossing::default(),
            source: crate::rivers::RiverSource::default(),
            levees: crate::rivers::Levees::default(),
        }
    }
}

/// What grows at some distance from the edge of a forest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ForestRing {
    pub preset: String,
    pub width_m: f32,
    /// Plants per hectare; 0 takes the density of the preset.
    pub density_per_ha: f32,
}

impl Default for ForestRing {
    fn default() -> Self {
        Self { preset: String::new(), width_m: 15.0, density_per_ha: 0.0 }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ForestLayer {
    pub preset: String,
    /// Plants per hectare; 0 takes the density of the preset.
    pub density_per_ha: f32,
    pub seed: u64,
    pub spacing: f64,
    pub scale_min: f32,
    pub scale_max: f32,
    pub clearing_strength: f64,
    pub clearing_scale_m: f64,
    pub max_slope_deg: f64,
    pub edge_padding_m: f64,
    /// Distance kept from what the passes before planted, in metres.
    pub gap: f32,
}

impl Default for ForestLayer {
    fn default() -> Self {
        Self { preset: String::new(), density_per_ha: 0.0, seed: 2337, spacing: 1.0, scale_min: 1.0, scale_max: 1.0, clearing_strength: 0.0, clearing_scale_m: 350.0, max_slope_deg: 90.0, edge_padding_m: 0.0, gap: 1.0 }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub enum GeneratorKind {
    Forest(Box<ForestGen>),
    SurfacePaint { rules: Vec<PaintRule>, seed: u32 },
    Settlement(SettlementRule),
    Fence(FenceGen),
    PowerLine(PowerGen),
    Scatter(ScatterRule),
    Area(AreaGen),
    Line(LineGen),
    River(RiverGen),
    LineTerrain(LineTerrainGen),
    Remove(RemoveGen),
    Pond(PondGen),
    Terrain(TerrainParams),
    Erosion(ErosionParams),
    ThermalErosion { iterations: u32, talus: f32 },
    Terraces { step: f32, sharpness: f32 },
    Coast(crate::landscape::CoastGen),
    Cliffs(crate::landscape::CliffGen),
    Fields(crate::landscape::FieldGen),
    Roadside(crate::landscape::RoadsideGen),
    Wrecks(crate::dressing::WreckGen),
    Dressing(crate::dressing::DressGen),
    Orchard(crate::landscape::OrchardGen),
    TreeAlley(crate::landscape::TreeAlleyGen),
    Wetland(crate::landscape::WetlandGen),
    Roadblock(crate::dressing::RoadblockGen),
    GridArea(crate::landscape::GridAreaGen),
    Trench(crate::landscape::TrenchGen),
    Trail(crate::landscape::TrailGen),
    BendLine(crate::landscape::BendLineGen),
    Snow(crate::snow::SnowGen),
    /// Places vanilla Livonia ivy models onto the walls and roofs of buildings: see [`crate::ivy`].
    Ivy(crate::ivy::IvyGen),
    Underground(crate::underground::UndergroundGen),
    Cableway(crate::infra::CablewayGen),
    /// Divides the map between biomes: their ground, forests, rocks and satellite image.
    Biomes(Box<crate::biomes::BiomeGen>),
    /// Land shaped by uplift and rivers: see [`crate::landform`].
    Landform(Box<crate::landform::LandformGen>),
    /// A dam across a valley and the water it holds back: see [`crate::dams`].
    Dam(crate::dams::DamGen),
    /// Lakes in the hollows of the ground: see [`crate::lakes`].
    Lakes(crate::lakes::LakeGen),
    /// Villages, small towns and cities with streets of road parts: see [`crate::town`].
    Town(Box<crate::town::TownGen>),
    /// Where the towns and villages of a map lie, and their names: see [`crate::places`].
    Places(Box<crate::places::PlacesGen>),
    /// Joins the places of the map with roads: see [`crate::road_plan`].
    Roads(Box<crate::road_plan::RoadsGen>),
    /// Joins chosen settlements and reachable map edges with railways and stations: see [`crate::rail_plan`].
    Railways(Box<crate::rail_plan::RailwaysGen>),
    /// High voltage lines between the places of the map: see [`crate::power_net`].
    PowerNet(Box<crate::power_net::PowerNetGen>),
    /// Deer stands and feeders at the forests: see [`crate::stands`].
    Stands(crate::stands::StandGen),
    /// Pioneer and woodland summer camps: see [`crate::camp`].
    SummerCamp(Box<crate::camp::CampGen>),
    /// Military bases, outposts, tent camps, checkpoints and radar complexes: see [`crate::military`].
    Military(Box<crate::military::MilitaryGen>),
    /// Civilian and military airfields with runways, markings, lights and zones: see [`crate::airfield`].
    Airfield(Box<crate::airfield::AirfieldGen>),
    /// Standalone runway generator (works on a point or a line): see [`crate::runway`].
    Runway(Box<crate::runway::RunwayGen>),
    /// Medieval castles and hilltop ruins: see [`crate::castle`].
    Castle(Box<crate::castle::CastleGen>),
    /// Sea ice shelves, pack ice with leads, and navigable bridges: see [`crate::sea_ice`].
    SeaIce(Box<crate::sea_ice::SeaIceGen>),
}

/// What a generator needs to be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetKind {
    Area,
    Line,
    Point,
    /// A polygon, a line, a road or the whole map.
    Any,
    /// Works on the terrain of the whole map.
    Map,
    /// A point with a radius round it, or an area.
    Place,
    /// A point with length/heading settings, or a line/road defining both.
    PointOrLine,
}

impl GeneratorKind {
    pub fn target_kind(&self) -> TargetKind {
        match self {
            GeneratorKind::Forest(_) | GeneratorKind::SurfacePaint { .. } | GeneratorKind::Scatter(_) | GeneratorKind::Area(_) | GeneratorKind::Pond(_) | GeneratorKind::Coast(_) | GeneratorKind::Cliffs(_) | GeneratorKind::Fields(_) | GeneratorKind::Orchard(_) | GeneratorKind::Wetland(_) | GeneratorKind::GridArea(_) | GeneratorKind::Biomes(_) | GeneratorKind::Lakes(_) | GeneratorKind::SeaIce(_) => TargetKind::Area,
            GeneratorKind::Roadside(_) | GeneratorKind::Wrecks(_) | GeneratorKind::TreeAlley(_) | GeneratorKind::Roadblock(_) | GeneratorKind::BendLine(_) => TargetKind::Line,
            GeneratorKind::Dressing(_) | GeneratorKind::Snow(_) | GeneratorKind::Ivy(_) | GeneratorKind::Stands(_) => TargetKind::Area,
            GeneratorKind::Settlement(_) => TargetKind::Point,
            GeneratorKind::Runway(_) => TargetKind::PointOrLine,
            GeneratorKind::Town(_) | GeneratorKind::SummerCamp(_) | GeneratorKind::Military(_) | GeneratorKind::Airfield(_) | GeneratorKind::Castle(_) => TargetKind::Place,
            GeneratorKind::Places(_) | GeneratorKind::Roads(_) | GeneratorKind::Railways(_) | GeneratorKind::PowerNet(_) => TargetKind::Map,
            // A river with water of its own also finds its streams in an area or on the map.
            GeneratorKind::River(g) if g.mesh => TargetKind::Any,
            GeneratorKind::Fence(_) | GeneratorKind::Dam(_) | GeneratorKind::PowerLine(_) | GeneratorKind::River(_) | GeneratorKind::Line(_) | GeneratorKind::LineTerrain(_) | GeneratorKind::Trench(_) | GeneratorKind::Trail(_) | GeneratorKind::Underground(_) | GeneratorKind::Cableway(_) => TargetKind::Line,
            GeneratorKind::Remove(_) => TargetKind::Any,
            // Terrain generators work on the whole map or inside shapes, fading out at their edge.
            GeneratorKind::Terrain(_) | GeneratorKind::Erosion(_) | GeneratorKind::ThermalErosion { .. } | GeneratorKind::Terraces { .. } | GeneratorKind::Landform(_) => TargetKind::Area,
        }
    }
    /// The generator writes models of its own to the work drive while it runs, so two runs must
    /// not go on at once.
    pub fn writes_files(&self) -> bool {
        match self {
            GeneratorKind::River(g) => g.mesh,
            GeneratorKind::Pond(_) | GeneratorKind::Dam(_) | GeneratorKind::Lakes(_) | GeneratorKind::Snow(_) | GeneratorKind::Underground(_) | GeneratorKind::Biomes(_) => true,
            _ => false,
        }
    }
    /// The generator places nothing and only changes the ground or its surfaces, which a map of
    /// the game keeps as the game has them.
    pub fn shapes_ground_only(&self) -> bool {
        matches!(
            self,
            GeneratorKind::SurfacePaint { .. }
                | GeneratorKind::LineTerrain(_)
                | GeneratorKind::Terrain(_)
                | GeneratorKind::Erosion(_)
                | GeneratorKind::ThermalErosion { .. }
                | GeneratorKind::Terraces { .. }
                | GeneratorKind::Landform(_)
        )
    }
    /// Variants added after 0.6.1. Whatever is saved keeps them in a `newer_generators` field
    /// of its own (see [`crate::apart`]), so every new kind goes here and nowhere else.
    pub fn is_newer(&self) -> bool {
        matches!(
            self,
            GeneratorKind::BendLine(_)
                | GeneratorKind::Snow(_)
                | GeneratorKind::Ivy(_)
                | GeneratorKind::Underground(_)
                | GeneratorKind::Cableway(_)
                | GeneratorKind::Biomes(_)
                | GeneratorKind::Landform(_)
                | GeneratorKind::Dam(_)
                | GeneratorKind::Lakes(_)
                | GeneratorKind::Town(_)
                | GeneratorKind::Places(_)
                | GeneratorKind::Roads(_)
                | GeneratorKind::Railways(_)
                | GeneratorKind::PowerNet(_)
                | GeneratorKind::Stands(_)
                | GeneratorKind::SummerCamp(_)
                | GeneratorKind::Military(_)
                | GeneratorKind::Airfield(_)
                | GeneratorKind::Runway(_)
                | GeneratorKind::Castle(_)
                | GeneratorKind::SeaIce(_)
        )
    }
    /// Variants of 0.4.4 to 0.6.1 that projects keep in `extra_generators`.
    pub fn is_extended(&self) -> bool {
        matches!(
            self,
            GeneratorKind::Orchard(_)
                | GeneratorKind::TreeAlley(_)
                | GeneratorKind::Wetland(_)
                | GeneratorKind::Roadblock(_)
                | GeneratorKind::GridArea(_)
                | GeneratorKind::Trench(_)
                | GeneratorKind::Trail(_)
        ) || matches!(self, GeneratorKind::Terrain(t) if t.kind.is_extended())
    }
    /// Name of the built-in generator this one derives from.
    pub fn type_name(&self) -> &'static str {
        match self {
            GeneratorKind::Forest(_) => "Forest",
            GeneratorKind::SurfacePaint { .. } => "Surface painting",
            GeneratorKind::Settlement(_) => "Group of buildings",
            GeneratorKind::Town(_) => "Village, town, city",
            GeneratorKind::Places(_) => "Settlement network",
            GeneratorKind::Roads(_) => "Road network",
            GeneratorKind::Railways(_) => "Railway network",
            GeneratorKind::PowerNet(_) => "High voltage network",
            GeneratorKind::Stands(_) => "Deer stands",
            GeneratorKind::SummerCamp(_) => "Summer camp",
            GeneratorKind::Military(_) => "Military base",
            GeneratorKind::Airfield(_) => "Airfield",
            GeneratorKind::Runway(_) => "Runway",
            GeneratorKind::Castle(_) => "Castle",
            GeneratorKind::SeaIce(_) => "Sea ice",
            GeneratorKind::Fence(_) => "Fence",
            GeneratorKind::PowerLine(_) => "Power line",
            GeneratorKind::Scatter(_) => "Area: Random",
            GeneratorKind::Area(g) => match g.method {
                AreaMethod::HighDensity => "Area: High-density Cluster",
                AreaMethod::LocalMaximum => "Area: Local Maximum Cluster",
                AreaMethod::LocalMinimum => "Area: Local Minimum Cluster",
                AreaMethod::LowDensityCircle => "Area: Low-density Cluster (circle)",
                AreaMethod::LowDensityStrip => "Area: Low-density Cluster (strip)",
            },
            GeneratorKind::Line(g) => match g.method {
                LineMethod::Random => "Line: Random",
                LineMethod::SparseCluster => "Line: Sparse Cluster",
                LineMethod::Nodes => "Line: Nodes Objects",
            },
            GeneratorKind::River(_) => "River",
            GeneratorKind::LineTerrain(_) => "Terrain along a line",
            GeneratorKind::Remove(_) => "Remove objects",
            GeneratorKind::Pond(_) => "Ponds and lakes",
            GeneratorKind::Dam(_) => "Dam",
            GeneratorKind::Lakes(_) => "Lakes in hollows",
            GeneratorKind::Terrain(_) => "Terrain shape",
            GeneratorKind::Erosion(_) => "Hydraulic erosion",
            GeneratorKind::ThermalErosion { .. } => "Thermal erosion",
            GeneratorKind::Terraces { .. } => "Terraces",
            GeneratorKind::Coast(_) => "Coast",
            GeneratorKind::Cliffs(_) => "Cliffs and rocks",
            GeneratorKind::Fields(_) => "Fields",
            GeneratorKind::Roadside(_) => "Road verges",
            GeneratorKind::Wrecks(_) => "Wrecks and road decals",
            GeneratorKind::Dressing(_) => "Things round buildings",
            GeneratorKind::Orchard(_) => "Orchard",
            GeneratorKind::TreeAlley(_) => "Tree alley",
            GeneratorKind::Wetland(_) => "Wetland and marsh",
            GeneratorKind::Roadblock(_) => "Roadblock and checkpoint",
            GeneratorKind::GridArea(_) => "Grid area",
            GeneratorKind::Trench(_) => "Trenches",
            GeneratorKind::Trail(_) => "Tourist trail",
            GeneratorKind::BendLine(_) => "Objects on bends",
            GeneratorKind::Snow(_) => "Snow on buildings",
            GeneratorKind::Ivy(_) => "Ivy on buildings",
            GeneratorKind::Underground(_) => "Underground passage",
            GeneratorKind::Cableway(_) => "Cableway and ski lift",
            GeneratorKind::Biomes(_) => "Biomes",
            GeneratorKind::Landform(_) => "Realistic terrain",
        }
    }

    /// The generator's random seed, when it has one.
    pub fn seed_mut(&mut self) -> Option<SeedMut<'_>> {
        match self {
            GeneratorKind::Forest(g) => Some(SeedMut::U64(&mut g.project.seed)),
            GeneratorKind::SurfacePaint { seed, .. } => Some(SeedMut::U32(seed)),
            GeneratorKind::Settlement(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Scatter(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Area(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Line(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::River(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Remove(g) => Some(SeedMut::U32(&mut g.seed)),
            GeneratorKind::Terrain(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Coast(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Cliffs(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Fields(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Roadside(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Wrecks(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Dressing(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Orchard(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::TreeAlley(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Wetland(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Roadblock(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::GridArea(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Trench(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Trail(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::BendLine(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Ivy(g) => Some(SeedMut::U32(&mut g.seed)),
            GeneratorKind::Underground(g) => Some(SeedMut::U32(&mut g.seed)),
            GeneratorKind::Cableway(g) => Some(SeedMut::U32(&mut g.seed)),
            GeneratorKind::Biomes(g) => Some(SeedMut::U32(&mut g.seed)),
            GeneratorKind::Landform(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Dam(g) => Some(SeedMut::U64(&mut g.shore.seed)),
            GeneratorKind::Lakes(g) => Some(SeedMut::U64(&mut g.shore.seed)),
            GeneratorKind::Town(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Places(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::PowerNet(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Stands(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::SummerCamp(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Military(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Airfield(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Runway(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Castle(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::SeaIce(g) => Some(SeedMut::U64(&mut g.seed)),
            GeneratorKind::Fence(_)
            | GeneratorKind::PowerLine(_)
            | GeneratorKind::LineTerrain(_)
            | GeneratorKind::Pond(_)
            | GeneratorKind::Erosion(_)
            | GeneratorKind::ThermalErosion { .. }
            | GeneratorKind::Terraces { .. }
            | GeneratorKind::Snow(_)
            | GeneratorKind::Roads(_)
            | GeneratorKind::Railways(_) => None,
        }
    }
}

/// Mutable handle to a generator's random seed, whether stored as `u32` or `u64`.
pub enum SeedMut<'a> {
    U32(&'a mut u32),
    U64(&'a mut u64),
}

impl SeedMut<'_> {
    /// Picks a new seed derived from the current one, guaranteed to differ from the previous value.
    pub fn randomize(&mut self) {
        let next = |v: u64| v.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
        match self {
            SeedMut::U32(s) => {
                let prev = **s;
                let mut v = next(u64::from(prev)) as u32;
                if v == prev { v = prev.wrapping_add(1); }
                **s = v;
            }
            SeedMut::U64(s) => {
                let prev = **s;
                let mut v = next(prev);
                if v == prev { v = prev.wrapping_add(1); }
                **s = v;
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct GeneratorPreset {
    pub id: u64,
    pub name: String,
    pub folder: String,
    pub kind: GeneratorKind,
}

/// A set of models placed together, one chosen at random each time.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObjectPreset {
    pub id: u64,
    pub name: String,
    pub folder: String,
    /// (model, weight)
    pub items: Vec<(String, f32)>,
    pub scale_min: f32,
    pub scale_max: f32,
    pub random_yaw: bool,
    pub align: bool,
}

/// Models by their share of `objects` in percent (as the weights of presets go up to 100), the
/// most first.
fn counted(objects: &[(String, crate::objects::Obj)]) -> Vec<(String, f32)> {
    let mut counts: Vec<(String, f32)> = Vec::new();
    for (m, _) in objects {
        match counts.iter_mut().find(|c| c.0 == *m) {
            Some(c) => c.1 += 1.0,
            None => counts.push((m.clone(), 1.0)),
        }
    }
    counts.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    let all = objects.len().max(1) as f32;
    counts.into_iter().map(|(m, n)| (m, ((n / all * 1000.0).round() / 10.0).max(0.1))).collect()
}

/// Degrees between two angles, 0 to 180.
fn angle_apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

impl ObjectPreset {
    /// A preset that places objects like `objects` (model path, object), as found on the map:
    /// each model as often as it comes there, the sizes they have, turned at random unless they
    /// all face one way (as a fence does), and leaning with the slope when they lean with it.
    pub fn from_objects(id: u64, name: String, objects: &[(String, crate::objects::Obj)], height: &crate::terrain::Heightmap) -> Self {
        let round = |v: f32, up: bool| { let v = v * 20.0; (if up { v.ceil() } else { v.floor() }) / 20.0 };
        let (lo, hi) = objects.iter().fold((f32::MAX, f32::MIN), |(lo, hi), (_, o)| (lo.min(o.scale), hi.max(o.scale)));
        let (scale_min, scale_max) = if objects.is_empty() { (1.0, 1.0) } else { (round(lo, false).max(0.05), round(hi, true).max(0.05)) };
        let first = objects.first().map_or(0.0, |o| o.1.yaw);
        let random_yaw = objects.iter().any(|(_, o)| angle_apart(o.yaw, first) > 10.0);
        // Leaning with the slope: most objects on sloping ground lean as the ground does there.
        let sloped: Vec<bool> = objects.iter().filter(|(_, o)| {
            let n = height.normal(o.x, o.z);
            n[1].clamp(-1.0, 1.0).acos().to_degrees() > 3.0
        }).map(|(_, o)| {
            let (pitch, roll) = crate::gen::slope_angles(height, o.x, o.z, o.yaw);
            angle_apart(o.pitch, pitch) < 2.0 && angle_apart(o.roll, roll) < 2.0
        }).collect();
        let align = !sloped.is_empty() && sloped.iter().filter(|a| **a).count() * 2 > sloped.len();
        Self { id, name, folder: String::new(), items: counted(objects), scale_min, scale_max, random_yaw, align }
    }
}

/// A forest preset that plants trees and bushes as they grow in `objects` (model path, object):
/// each kind as often as it comes there, as densely as they stand. The density counts the
/// outline round the plants and half the room between them along its edge, so that a small
/// grove is not taken for a thick one. `None` for fewer than three plants.
pub fn forest_preset_from_objects(name: String, objects: &[(String, crate::objects::Obj)]) -> Option<UserPreset> {
    if objects.len() < 3 {
        return None;
    }
    let points: Vec<[f32; 2]> = objects.iter().map(|(_, o)| [o.x, o.z]).collect();
    let ring = crate::snap::hull(&points);
    let n = ring.len();
    let area = (0..n).map(|i| { let (a, b) = (ring[i], ring[(i + 1) % n]); a[0] * b[1] - b[0] * a[1] }).sum::<f32>().abs() * 0.5;
    let edge: f32 = (0..n).map(|i| { let (a, b) = (ring[i], ring[(i + 1) % n]); ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() }).sum();
    // The room each plant has, and half of it round the outline.
    let room = (area.max(1.0) / objects.len() as f32).sqrt().max(1.0);
    let area = area + edge * room * 0.5 + std::f32::consts::PI * (room * 0.5).powi(2);
    let weights = counted(objects).into_iter().map(|(m, w)| (forest_core::species::normalize_model_name(&m), w)).collect::<Vec<_>>();
    // The forest presets name their plants by file name, as Terrain Builder does.
    let mut merged: Vec<(String, f32)> = Vec::new();
    for (m, w) in weights {
        match merged.iter_mut().find(|x| x.0 == m) { Some(x) => x.1 += w, None => merged.push((m, w)) }
    }
    let density = (objects.len() as f32 / (area / 10_000.0)).clamp(1.0, 20_000.0);
    Some(UserPreset { group: String::new(), name, density_per_ha: (density * 10.0).round() / 10.0, weights: merged })
}

impl ObjectPreset {
    pub fn is_built_in(&self) -> bool {
        self.folder == BUILT_IN || self.folder.starts_with("Built-in/")
    }

    pub fn built_in_category(&self) -> Option<&str> {
        self.folder.strip_prefix("Built-in/")
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub generators: Vec<GeneratorPreset>,
    /// Only in the file: presets of generator kinds older versions do not know, with their
    /// places in `generators`. Loading puts them back there.
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::apart::known")]
    newer_generators: Vec<(usize, GeneratorPreset)>,
    pub objects: Vec<ObjectPreset>,
    /// Forest presets read from DayZForests files.
    pub forest_presets: Vec<UserPreset>,
    pub generator_folders: Vec<String>,
    pub object_folders: Vec<String>,
    /// Surface layer painted under a model, by model path (see `model_key`). Trees take it as
    /// the colour of the mask under them, as species do in a DayZ Forests project.
    pub model_surfaces: std::collections::BTreeMap<String, String>,
    /// The user was asked whether trees of a forest with a surface of their own in
    /// `model_surfaces` keep it or take the floor of their kind ([`crate::plant_ground`]).
    #[serde(default)]
    pub plant_floors_asked: bool,
    /// Folders of the asset browser made by the user.
    pub asset_folders: Vec<AssetFolder>,
    /// Folders of the library's generators and presets, named as paths with `/`. Those inside
    /// the generators or the presets start with [`GENERATORS_ROOT`] or [`PRESETS_ROOT`]; the
    /// others lie at the top of the library and take both.
    pub library_folders: Vec<String>,
    /// Sets of objects placed as one, made from a selection.
    pub prefabs: Vec<Prefab>,
    /// Folders of the presets of the library that things kept in files of their own were put
    /// in: kits of bridges, tunnels and tracks (`kit:<file>`) and forest presets
    /// (`forest:<name>`), by that key. Those not here lie in the presets themselves.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub homes: std::collections::BTreeMap<String, String>,
    /// Biomes of one's own, known by their names. Left out while there are none, and skipped
    /// by versions older than the biomes.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub biomes: Vec<crate::biomes::Biome>,
}

/// One object of a prefab, placed relative to the middle of the set.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PrefabItem {
    pub model: String,
    pub x: f32,
    pub z: f32,
    /// Over the ground, or for an object at a fixed height over the ground at the middle.
    pub elevation: f32,
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub scale: f32,
    pub flags: u32,
}

/// A set of objects laid out by hand and saved, to be placed again anywhere as one.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Prefab {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub folder: String,
    /// What it is for the generator of villages, towns and cities (see `town::prefabs`); `None`
    /// for a set that is only placed by hand.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<crate::town::TownRole>,
    /// The side of it that generator turns to the road.
    #[serde(default, skip_serializing_if = "crate::town::TownFront::is_auto")]
    pub front: crate::town::TownFront,
    pub items: Vec<PrefabItem>,
}

impl Prefab {
    pub fn is_built_in(&self) -> bool {
        self.folder == BUILT_IN || self.folder.starts_with("Built-in/")
    }

    /// The layout of objects round the middle of their footprint on the map.
    pub fn from_objects(id: u64, name: String, objects: &[(String, Obj)], height: &crate::terrain::Heightmap) -> Self {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (_, o) in objects {
            lo = [lo[0].min(o.x), lo[1].min(o.z)];
            hi = [hi[0].max(o.x), hi[1].max(o.z)];
        }
        let mid = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let ground = height.sample(mid[0], mid[1]);
        let items = objects.iter().map(|(model, o)| {
            let fixed = o.flags & crate::objects::FLAG_ABSOLUTE != 0;
            PrefabItem {
                model: model.clone(),
                x: o.x - mid[0],
                z: o.z - mid[1],
                elevation: if fixed { o.elevation - ground } else { o.elevation },
                yaw: o.yaw,
                pitch: o.pitch,
                roll: o.roll,
                scale: o.scale,
                // Its layer is chosen where it is placed.
                flags: o.flags & ((1 << crate::objects::LAYER_SHIFT) - 1) & !crate::objects::FLAG_TOWN_SIGN,
            }
        }).collect();
        Prefab { id, name, folder: String::new(), place: None, front: Default::default(), items }
    }
    /// The objects of the prefab with its middle at (x, z), turned by `yaw` degrees.
    pub fn objects_at(&self, x: f32, z: f32, yaw: f32, height: &crate::terrain::Heightmap) -> Vec<(String, Obj)> {
        let m = crate::world::Motion { pivot: [0.0, 0.0], yaw, shift: [x, z] };
        let ground = height.sample(x, z);
        self.items.iter().map(|i| {
            let p = m.apply([i.x, i.z]);
            let fixed = i.flags & crate::objects::FLAG_ABSOLUTE != 0;
            let o = Obj { x: p[0], z: p[1], elevation: if fixed { i.elevation + ground } else { i.elevation }, yaw: i.yaw + yaw, pitch: i.pitch, roll: i.roll, scale: i.scale, model: 0, flags: i.flags };
            (i.model.clone(), o)
        }).collect()
    }
}

/// The library's own group of generators, which holds folders but is never renamed or deleted.
pub const GENERATORS_ROOT: &str = "#generators";
/// The library's own group of object presets, like [`GENERATORS_ROOT`].
pub const PRESETS_ROOT: &str = "#presets";
/// The library's own group of prefabs, like [`GENERATORS_ROOT`].
pub const PREFABS_ROOT: &str = "#prefabs";

/// What a folder of the library holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LibraryItem {
    Generator,
    Preset,
    Prefab,
}

/// A folder of the asset browser made by the user, holding models and object presets that
/// stay where they are on the work drive. Its name is a path with `/` between the folders it
/// lies in; the folder named "" is the top of them, where favourites can lie too.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AssetFolder {
    pub name: String,
    pub models: Vec<String>,
    pub presets: Vec<u64>,
    /// Shortcuts to other places of the browser (folders of the work drive or of the library,
    /// built-in groups) and to things that are neither models nor object presets (generators,
    /// prefabs, roads...). Each is `kind:value` text, like `lib:#generators/Rivers` (see
    /// [`LINK_LIBRARY`]). Plain text, so that a version which does not know a kind still
    /// reads the folder, and one older than the shortcuts skips the field.
    pub links: Vec<String>,
}

/// The start of a shortcut to a folder of the library, followed by its name ("" for its top).
/// The library keeps these up to date when its folders are renamed or deleted.
pub const LINK_LIBRARY: &str = "lib:";

/// The folder that holds `name`, or "" for one at the top.
pub fn parent_folder(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |p| p.0)
}

/// True when `name` is `folder` or lies inside it.
pub fn in_folder(name: &str, folder: &str) -> bool {
    name == folder || name.strip_prefix(folder).is_some_and(|r| r.starts_with('/'))
}

/// True when a folder of the library may hold things of `kind`: those in the generators hold
/// generators, those in the presets presets, and those at the top both.
pub fn library_folder_takes(folder: &str, kind: LibraryItem) -> bool {
    match folder.split('/').next().unwrap_or("") {
        GENERATORS_ROOT => kind == LibraryItem::Generator,
        PRESETS_ROOT => kind == LibraryItem::Preset,
        PREFABS_ROOT => kind == LibraryItem::Prefab,
        _ => true,
    }
}

/// The form of a model path the library keys models by.
pub fn model_key(path: &str) -> String {
    path.trim().trim_start_matches(['\\', '/']).replace('/', "\\").to_ascii_lowercase()
}

impl Library {
    /// User object presets followed by the built-in ones.
    pub fn all_objects(&self) -> Vec<ObjectPreset> {
        let mut out = self.objects.clone();
        out.extend(built_in_objects());
        out
    }

    /// Finds an object preset by id in the user library or the built-in ones.
    pub fn find_object(&self, id: u64) -> Option<ObjectPreset> {
        self.objects.iter().find(|p| p.id == id).cloned().or_else(|| built_in_objects().into_iter().find(|p| p.id == id))
    }

    /// Finds a prefab by id in the user library or the built-in ones.
    pub fn find_prefab(&self, id: u64) -> Option<Prefab> {
        self.prefabs.iter().find(|p| p.id == id).cloned().or_else(|| built_in_prefabs().into_iter().find(|p| p.id == id))
    }

    /// Everything in the library a forest can be planted with.
    pub fn all_forest_presets(&self) -> Vec<UserPreset> {
        let mut out = self.forest_presets.clone();
        for p in &self.objects {
            if p.items.is_empty() || out.iter().any(|x| x.name == p.name) {
                continue;
            }
            let weights = p.items.iter().map(|(m, k)| (m.rsplit('\\').next().unwrap_or(m).trim_end_matches(".p3d").to_string(), *k)).collect();
            out.push(UserPreset { group: p.folder.clone(), name: p.name.clone(), density_per_ha: 300.0, weights });
        }
        out
    }
    pub fn folder(&self, name: &str) -> Option<&AssetFolder> {
        self.asset_folders.iter().find(|f| f.name == name)
    }
    /// Makes a folder inside `parent` ("" for the top) with a name not yet taken there.
    pub fn new_folder(&mut self, parent: &str, base: &str) -> String {
        let at = |n: &str| if parent.is_empty() { n.to_string() } else { format!("{parent}/{n}") };
        let mut name = at(base);
        let mut k = 2;
        while self.folder(&name).is_some() {
            name = at(&format!("{base} {k}"));
            k += 1;
        }
        // The folders it lies in exist too.
        let mut up = parent_folder(&name).to_string();
        while !up.is_empty() {
            if self.folder(&up).is_none() {
                self.asset_folders.push(AssetFolder { name: up.clone(), ..Default::default() });
            }
            up = parent_folder(&up).to_string();
        }
        self.asset_folders.push(AssetFolder { name: name.clone(), ..Default::default() });
        self.asset_folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        name
    }
    /// Renames a folder and the folders inside it. False when the new name is taken or empty.
    pub fn rename_folder(&mut self, old: &str, new_leaf: &str) -> bool {
        let leaf = new_leaf.trim().replace('/', "-");
        let parent = parent_folder(old);
        let new = if parent.is_empty() { leaf.clone() } else { format!("{parent}/{leaf}") };
        if new == old {
            return true;
        }
        if leaf.is_empty() || self.folder(&new).is_some() {
            return false;
        }
        for f in &mut self.asset_folders {
            if in_folder(&f.name, old) {
                f.name = format!("{new}{}", &f.name[old.len()..]);
            }
        }
        self.asset_folders.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        true
    }
    /// Deletes a folder and the folders inside it; the models and presets stay where they are.
    pub fn delete_folder(&mut self, name: &str) {
        self.asset_folders.retain(|f| !in_folder(&f.name, name));
    }
    /// Puts models and presets into a folder, made if it is missing.
    pub fn add_to_folder(&mut self, name: &str, models: &[String], presets: &[u64]) {
        if self.folder(name).is_none() {
            let (parent, leaf) = name.rsplit_once('/').unwrap_or(("", name));
            let made = self.new_folder(parent, leaf);
            debug_assert_eq!(made, name);
        }
        let Some(f) = self.asset_folders.iter_mut().find(|f| f.name == name) else { return };
        for m in models {
            let key = model_key(m);
            if !f.models.contains(&key) {
                f.models.push(key);
            }
        }
        for p in presets {
            if !f.presets.contains(p) {
                f.presets.push(*p);
            }
        }
    }
    pub fn remove_from_folder(&mut self, name: &str, models: &[String], presets: &[u64]) {
        let Some(f) = self.asset_folders.iter_mut().find(|f| f.name == name) else { return };
        let keys: Vec<String> = models.iter().map(|m| model_key(m)).collect();
        f.models.retain(|m| !keys.contains(m));
        f.presets.retain(|p| !presets.contains(p));
    }
    /// Puts shortcuts (see [`AssetFolder::links`]) into a folder, made if it is missing. A
    /// shortcut already there is not added twice. Returns how many were added.
    pub fn add_links_to_folder(&mut self, name: &str, links: &[String]) -> usize {
        if self.folder(name).is_none() {
            self.add_to_folder(name, &[], &[]);
        }
        let Some(f) = self.asset_folders.iter_mut().find(|f| f.name == name) else { return 0 };
        let mut n = 0;
        for l in links {
            if !l.is_empty() && !f.links.contains(l) {
                f.links.push(l.clone());
                n += 1;
            }
        }
        n
    }
    pub fn remove_links_from_folder(&mut self, name: &str, links: &[String]) {
        if let Some(f) = self.asset_folders.iter_mut().find(|f| f.name == name) {
            f.links.retain(|l| !links.contains(l));
        }
    }
    /// Takes a shortcut out of every folder, when what it points to is deleted.
    pub fn forget_link(&mut self, link: &str) {
        for f in &mut self.asset_folders {
            f.links.retain(|l| l != link);
        }
    }
    /// True for a folder of the library, its two groups included.
    pub fn library_folder_exists(&self, name: &str) -> bool {
        name == GENERATORS_ROOT || name == PRESETS_ROOT || name == PREFABS_ROOT || self.library_folders.iter().any(|f| f == name)
    }
    /// The folder a generator or preset is shown in: its own, or "" (its group) when that
    /// folder is gone or holds the other kind.
    pub fn library_home<'a>(&self, folder: &'a str, kind: LibraryItem) -> &'a str {
        if self.library_folders.iter().any(|f| f == folder) && library_folder_takes(folder, kind) {
            folder
        } else {
            ""
        }
    }
    /// Makes a folder inside `parent` of the library: "" for its top, one of its groups or
    /// another folder. Returns its name.
    pub fn new_library_folder(&mut self, parent: &str, base: &str) -> String {
        let base = base.trim().replace('/', "-");
        let base = base.trim_start_matches('#');
        let base = if base.is_empty() { "Folder" } else { base };
        let at = |n: &str| if parent.is_empty() { n.to_string() } else { format!("{parent}/{n}") };
        let mut name = at(base);
        let mut k = 2;
        while self.library_folder_exists(&name) {
            name = at(&format!("{base} {k}"));
            k += 1;
        }
        let mut up = parent_folder(&name).to_string();
        while !up.is_empty() && !self.library_folder_exists(&up) {
            self.library_folders.push(up.clone());
            up = parent_folder(&up).to_string();
        }
        self.library_folders.push(name.clone());
        self.library_folders.sort_by_key(|f| f.to_lowercase());
        name
    }
    /// Renames a folder of the library with what lies in it. False when the name is taken or
    /// empty, or for the library's own groups.
    pub fn rename_library_folder(&mut self, old: &str, new_leaf: &str) -> bool {
        if !self.library_folders.iter().any(|f| f == old) {
            return false;
        }
        let leaf = new_leaf.trim().replace('/', "-");
        let leaf = leaf.trim_start_matches('#');
        let parent = parent_folder(old);
        let new = if parent.is_empty() { leaf.to_string() } else { format!("{parent}/{leaf}") };
        if new == old {
            return true;
        }
        if leaf.is_empty() || self.library_folder_exists(&new) {
            return false;
        }
        let moved = |name: &mut String| {
            if in_folder(name, old) {
                *name = format!("{new}{}", &name[old.len()..]);
            }
        };
        self.library_folders.iter_mut().for_each(moved);
        self.generators.iter_mut().for_each(|g| moved(&mut g.folder));
        self.objects.iter_mut().for_each(|p| moved(&mut p.folder));
        self.prefabs.iter_mut().for_each(|p| moved(&mut p.folder));
        self.homes.values_mut().for_each(moved);
        // Shortcuts to the folder and to those inside it follow it.
        for l in self.asset_folders.iter_mut().flat_map(|f| f.links.iter_mut()) {
            if let Some(mut name) = l.strip_prefix(LINK_LIBRARY).map(str::to_string) {
                moved(&mut name);
                *l = format!("{LINK_LIBRARY}{name}");
            }
        }
        self.library_folders.sort_by_key(|f| f.to_lowercase());
        true
    }
    /// Deletes a folder of the library and the folders in it; their generators and presets go
    /// back to their groups. The groups themselves stay.
    pub fn delete_library_folder(&mut self, name: &str) {
        if !self.library_folders.iter().any(|f| f == name) {
            return;
        }
        self.library_folders.retain(|f| !in_folder(f, name));
        for f in &mut self.asset_folders {
            f.links.retain(|l| !l.strip_prefix(LINK_LIBRARY).is_some_and(|n| in_folder(n, name)));
        }
        for g in &mut self.generators {
            if in_folder(&g.folder, name) {
                g.folder.clear();
            }
        }
        for p in &mut self.objects {
            if in_folder(&p.folder, name) {
                p.folder.clear();
            }
        }
        for p in &mut self.prefabs {
            if in_folder(&p.folder, name) {
                p.folder.clear();
            }
        }
        self.homes.retain(|_, f| !in_folder(f, name));
    }
    /// The folder of the presets a kit or a forest preset (by its key, see `homes`) is shown
    /// in, or "" for the presets themselves.
    pub fn home(&self, key: &str) -> &str {
        self.homes.get(key).map_or("", |f| self.library_home(f, LibraryItem::Preset))
    }
    /// Puts kits and forest presets (by their keys, see `homes`) into a folder of the library
    /// that takes presets, or back into the presets. Returns how many moved.
    pub fn move_homes_to_library_folder(&mut self, name: &str, keys: &[String]) -> usize {
        let to = if name == PRESETS_ROOT {
            None
        } else if self.library_folders.iter().any(|f| f == name) && library_folder_takes(name, LibraryItem::Preset) {
            Some(name.to_string())
        } else {
            return 0;
        };
        for k in keys {
            match &to {
                Some(f) => self.homes.insert(k.clone(), f.clone()),
                None => self.homes.remove(k),
            };
        }
        keys.len()
    }
    /// Puts prefabs into a folder of the library that takes them, or back into their group.
    pub fn move_prefabs_to_library_folder(&mut self, name: &str, prefabs: &[u64]) -> usize {
        let to = if name == PREFABS_ROOT {
            String::new()
        } else if self.library_folders.iter().any(|f| f == name) && library_folder_takes(name, LibraryItem::Prefab) {
            name.to_string()
        } else {
            return 0;
        };
        let mut n = 0;
        for p in self.prefabs.iter_mut().filter(|p| prefabs.contains(&p.id)) {
            p.folder = to.clone();
            n += 1;
        }
        n
    }
    /// Puts generators and presets into a folder of the library, each kind only where it
    /// belongs; a group of the library takes its own kind back. Returns how many moved.
    pub fn move_to_library_folder(&mut self, name: &str, generators: &[u64], presets: &[u64]) -> usize {
        if name == PREFABS_ROOT {
            return 0;
        }
        let to = |kind| {
            if name == GENERATORS_ROOT || name == PRESETS_ROOT {
                Some(String::new())
            } else {
                (self.library_folders.iter().any(|f| f == name) && library_folder_takes(name, kind)).then(|| name.to_string())
            }
        };
        let gen_to = if name == PRESETS_ROOT { None } else { to(LibraryItem::Generator) };
        let preset_to = if name == GENERATORS_ROOT { None } else { to(LibraryItem::Preset) };
        let mut n = 0;
        if let Some(f) = gen_to {
            for g in self.generators.iter_mut().filter(|g| generators.contains(&g.id)) {
                g.folder = f.clone();
                n += 1;
            }
        }
        if let Some(f) = preset_to {
            for p in self.objects.iter_mut().filter(|p| presets.contains(&p.id)) {
                p.folder = f.clone();
                n += 1;
            }
        }
        n
    }
    /// The surface layer assigned to a model, if any.
    pub fn surface_of(&self, model: &str) -> Option<&str> {
        self.model_surfaces.get(&model_key(model)).map(String::as_str).filter(|s| !s.is_empty())
    }
    /// Models with a surface of the user's own that are trees of a forest, which have a floor of
    /// their kind otherwise.
    pub fn surfaced_forest_trees(&self) -> Vec<String> {
        self.model_surfaces.keys().filter(|m| crate::plant_ground::floor_of(m).is_some()).cloned().collect()
    }
    /// Gives each of `models` that is a tree, bush, stump or fallen trunk the forest floor of
    /// its kind in `floors`: one under conifers, one under the others, kept by its texture.
    pub fn assign_plant_floors(&mut self, layers: &[crate::world::SurfaceLayer], models: &[String], floors: &crate::plant_ground::KindFloors) -> PlantFloors {
        let mut out = PlantFloors::default();
        for m in models {
            let Some(floor) = floors.of(m) else { continue };
            let i = match floor {
                Ok(i) => *i,
                Err(s) => {
                    let stem = crate::world::surface_file(&s.material);
                    if !out.missing.contains(&stem) {
                        out.missing.push(stem);
                    }
                    continue;
                }
            };
            let key = layers[i].key();
            match self.surface_of(m) {
                Some(old) if crate::world::find_surface(layers, old) == Some(i) => continue,
                Some(_) => out.replaced += 1,
                None => {}
            }
            self.set_surface(m, Some(&key));
            out.assigned += 1;
        }
        out
    }

    /// How many of `models` [`Self::assign_plant_floors`] would give another surface than the
    /// one of the user's own they have.
    pub fn plant_floors_to_replace(&self, layers: &[crate::world::SurfaceLayer], models: &[String], floors: &crate::plant_ground::KindFloors) -> usize {
        models.iter().filter(|m| {
            let Some(old) = self.surface_of(m) else { return false };
            let new = floors.of(m).and_then(|f| f.as_ref().ok().copied());
            new.is_some() && crate::world::find_surface(layers, old) != new
        }).count()
    }

    /// Assigns a surface layer to a model, or takes it away with `None`.
    pub fn set_surface(&mut self, model: &str, surface: Option<&str>) {
        match surface.filter(|s| !s.is_empty()) {
            Some(s) => {
                self.model_surfaces.insert(model_key(model), s.to_string());
            }
            None => {
                self.model_surfaces.remove(&model_key(model));
            }
        }
    }
    pub fn load(path: &Path) -> Self {
        let mut l: Self = std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        l.generators = crate::apart::join(std::mem::take(&mut l.generators), std::mem::take(&mut l.newer_generators));
        l
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(d) = path.parent() {
            std::fs::create_dir_all(d)?;
        }
        let mut file = self.clone();
        (file.generators, file.newer_generators) = crate::apart::split(file.generators, |g| g.kind.is_newer());
        crate::fsutil::atomic_write(path, &serde_json::to_vec_pretty(&file)?)
    }
}

/// Marks a file made by [`Library::export_bundle`].
pub const BUNDLE_FORMAT: &str = "DZWorldEditor library";

/// Generators, object presets and prefabs taken out of a library to be given to somebody else
/// (a `.dzwelib` file). Everything a generator needs from the library comes along: the object
/// presets it uses. Models stay where they are on the work drive, only their paths are kept.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryBundle {
    pub format: String,
    pub version: u32,
    pub generators: Vec<GeneratorPreset>,
    /// Only in the file, as in [`Library`].
    #[serde(skip_serializing_if = "Vec::is_empty", deserialize_with = "crate::apart::known")]
    newer_generators: Vec<(usize, GeneratorPreset)>,
    pub objects: Vec<ObjectPreset>,
    pub prefabs: Vec<Prefab>,
    /// The folders the things lay in, so that they can be made again.
    pub folders: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub biomes: Vec<crate::biomes::Biome>,
}

/// How many things an import added.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub generators: usize,
    pub presets: usize,
    pub prefabs: usize,
    pub biomes: usize,
}

impl ImportReport {
    pub fn total(&self) -> usize {
        self.generators + self.presets + self.prefabs + self.biomes
    }
}

/// Ids of the object presets a generator uses. Every field that holds a preset is called
/// `preset`, so they are found by name, whatever the kind of generator.
fn preset_refs(v: &serde_json::Value, out: &mut Vec<u64>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m {
                match (k.as_str(), x.as_u64()) {
                    ("preset", Some(id)) => out.push(id),
                    _ => preset_refs(x, out),
                }
            }
        }
        serde_json::Value::Array(a) => a.iter().for_each(|x| preset_refs(x, out)),
        _ => {}
    }
}

/// Points the preset fields of a generator to other ids.
fn remap_preset_refs(v: &mut serde_json::Value, map: &std::collections::HashMap<u64, u64>) {
    match v {
        serde_json::Value::Object(m) => {
            for (k, x) in m.iter_mut() {
                match (k.as_str(), x.as_u64().and_then(|id| map.get(&id))) {
                    ("preset", Some(new)) => *x = (*new).into(),
                    _ => remap_preset_refs(x, map),
                }
            }
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(|x| remap_preset_refs(x, map)),
        _ => {}
    }
}

impl Library {
    /// The generators, presets and prefabs that lie in a folder of the library, the ones in
    /// the folders inside it too: "" is the whole library, a group or a folder is its part.
    /// Returns their ids.
    pub fn ids_in_library_folder(&self, name: &str) -> (Vec<u64>, Vec<u64>, Vec<u64>) {
        let inside = |folder: &str, kind: LibraryItem| {
            let home = self.library_home(folder, kind);
            if name.is_empty() {
                true
            } else if name == GENERATORS_ROOT || name == PRESETS_ROOT || name == PREFABS_ROOT {
                library_folder_takes(name, kind) && (home.is_empty() || in_folder(home, name))
            } else {
                !home.is_empty() && in_folder(home, name)
            }
        };
        (
            self.generators.iter().filter(|g| inside(&g.folder, LibraryItem::Generator)).map(|g| g.id).collect(),
            self.objects.iter().filter(|p| inside(&p.folder, LibraryItem::Preset)).map(|p| p.id).collect(),
            self.prefabs.iter().filter(|p| inside(&p.folder, LibraryItem::Prefab)).map(|p| p.id).collect(),
        )
    }

    /// Adds a biome of one's own under its name, or one like it when a biome of that name is
    /// there already. Returns the name it got.
    pub fn add_biome(&mut self, mut b: crate::biomes::Biome) -> String {
        let base = if b.name.trim().is_empty() { "Biome".to_string() } else { b.name.trim().to_string() };
        let taken = |n: &str| crate::biomes::all(&self.biomes).any(|x| x.name.eq_ignore_ascii_case(n));
        b.name = std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} {i}"))).find(|n| !taken(n)).unwrap_or(base);
        self.biomes.push(b);
        self.biomes[self.biomes.len() - 1].name.clone()
    }

    /// Copies of the chosen things, with the object presets the generators and biomes use.
    /// Biomes are chosen by name.
    pub fn export_bundle(&self, generators: &[u64], presets: &[u64], prefabs: &[u64], biomes: &[String]) -> LibraryBundle {
        let mut b = LibraryBundle { format: BUNDLE_FORMAT.to_string(), version: 1, ..Default::default() };
        let mut wanted: Vec<u64> = presets.to_vec();
        for g in self.generators.iter().filter(|g| generators.contains(&g.id)) {
            if let Ok(v) = serde_json::to_value(&g.kind) {
                preset_refs(&v, &mut wanted);
            }
            b.generators.push(g.clone());
        }
        b.biomes = self.biomes.iter().filter(|x| biomes.contains(&x.name)).cloned().collect();
        if let Ok(v) = serde_json::to_value(&b.biomes) {
            preset_refs(&v, &mut wanted);
        }
        b.objects = self.objects.iter().filter(|p| wanted.contains(&p.id)).cloned().collect();
        b.prefabs = self.prefabs.iter().filter(|p| prefabs.contains(&p.id)).cloned().collect();
        let mut folders: Vec<String> = Vec::new();
        for f in b.generators.iter().map(|g| &g.folder).chain(b.objects.iter().map(|p| &p.folder)).chain(b.prefabs.iter().map(|p| &p.folder)) {
            let mut at = f.as_str();
            while !at.is_empty() {
                if self.library_folders.iter().any(|x| x == at) && !folders.iter().any(|x| x == at) {
                    folders.push(at.to_string());
                }
                at = parent_folder(at);
            }
        }
        folders.sort_by_key(|f| f.to_lowercase());
        b.folders = folders;
        b
    }

    /// Adds what a bundle holds, as new things with their own ids, next to what is there.
    /// With `into` empty each thing goes back to the folder it came from (made when it is
    /// missing); otherwise it goes into that folder, or stays in its group when the folder
    /// does not take its kind.
    pub fn import_bundle(&mut self, bundle: LibraryBundle, into: &str) -> ImportReport {
        let mut report = ImportReport::default();
        let keep_folders = into.is_empty();
        if keep_folders {
            for f in &bundle.folders {
                let mut up = f.as_str();
                let mut chain = Vec::new();
                while !up.is_empty() && !self.library_folder_exists(up) {
                    chain.push(up.to_string());
                    up = parent_folder(up);
                }
                self.library_folders.extend(chain);
            }
            self.library_folders.sort_by_key(|f| f.to_lowercase());
        }
        let is_group = into == GENERATORS_ROOT || into == PRESETS_ROOT || into == PREFABS_ROOT;
        let place = |lib: &Library, folder: &str, kind: LibraryItem| -> String {
            if keep_folders {
                lib.library_home(folder, kind).to_string()
            } else if !is_group && lib.library_folder_exists(into) && library_folder_takes(into, kind) {
                into.to_string()
            } else {
                String::new()
            }
        };
        let mut ids: std::collections::HashMap<u64, u64> = std::collections::HashMap::new();
        for mut p in bundle.objects {
            let id = new_id();
            ids.insert(p.id, id);
            p.id = id;
            p.folder = place(self, &p.folder, LibraryItem::Preset);
            self.objects.push(p);
            report.presets += 1;
        }
        for mut g in bundle.generators {
            g.id = new_id();
            g.folder = place(self, &g.folder, LibraryItem::Generator);
            // Its presets are the new copies.
            if let Ok(mut v) = serde_json::to_value(&g.kind) {
                remap_preset_refs(&mut v, &ids);
                if let Ok(kind) = serde_json::from_value(v) {
                    g.kind = kind;
                }
            }
            self.generators.push(g);
            report.generators += 1;
        }
        for mut p in bundle.prefabs {
            p.id = new_id();
            p.folder = place(self, &p.folder, LibraryItem::Prefab);
            self.prefabs.push(p);
            report.prefabs += 1;
        }
        for b in bundle.biomes {
            let mut v = serde_json::to_value(&b).unwrap_or_default();
            remap_preset_refs(&mut v, &ids);
            self.add_biome(serde_json::from_value(v).unwrap_or(b));
            report.biomes += 1;
        }
        report
    }
}

impl LibraryBundle {
    pub fn is_empty(&self) -> bool {
        self.generators.is_empty() && self.objects.is_empty() && self.prefabs.is_empty() && self.biomes.is_empty()
    }
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let mut file = self.clone();
        (file.generators, file.newer_generators) = crate::apart::split(file.generators, |g| g.kind.is_newer());
        crate::fsutil::atomic_write(path, &serde_json::to_vec_pretty(&file)?)
    }
    /// Reads a `.dzwelib` file. Anything else is refused with a reason.
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let bytes = std::fs::read(path)?;
        let mut b: LibraryBundle = serde_json::from_slice(&bytes).map_err(|e| anyhow::anyhow!("not a library file: {e}"))?;
        if b.format != BUNDLE_FORMAT {
            anyhow::bail!("not a DZ World Editor library file");
        }
        b.generators = crate::apart::join(std::mem::take(&mut b.generators), std::mem::take(&mut b.newer_generators));
        Ok(b)
    }
}

#[cfg(test)]
mod bundle_tests {
    use super::*;

    fn library() -> Library {
        let mut l = Library::default();
        let f = l.new_library_folder(GENERATORS_ROOT, "Farm");
        l.objects.push(ObjectPreset { id: 7, name: "Crates".into(), folder: String::new(), items: vec![("a.p3d".into(), 1.0)], scale_min: 1.0, scale_max: 1.0, random_yaw: true, align: false });
        let kind = GeneratorKind::Fence(FenceGen { preset: Some(7), ..Default::default() });
        l.generators.push(GeneratorPreset { id: 1, name: "Farm fence".into(), folder: f, kind });
        l.prefabs.push(Prefab { id: 3, name: "Camp".into(), folder: String::new(), place: None, front: Default::default(), items: Vec::new() });
        l
    }

    #[test]
    fn a_generator_takes_its_object_preset_and_folder_along_and_gets_it_back_under_new_ids() {
        let l = library();
        let b = l.export_bundle(&[1], &[], &[], &[]);
        assert_eq!((b.generators.len(), b.objects.len(), b.prefabs.len()), (1, 1, 0), "the preset it uses comes along");
        assert_eq!(b.folders, vec!["#generators/Farm".to_string()]);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.dzwelib");
        b.save(&path).unwrap();
        let mut other = Library::default();
        let r = other.import_bundle(LibraryBundle::load(&path).unwrap(), "");
        assert_eq!((r.generators, r.presets, r.prefabs), (1, 1, 0));
        assert_eq!(other.generators[0].folder, "#generators/Farm");
        assert!(other.library_folders.contains(&"#generators/Farm".to_string()));
        let new_preset = other.objects[0].id;
        assert_ne!(new_preset, 7, "its own id");
        match &other.generators[0].kind {
            GeneratorKind::Fence(g) => assert_eq!(g.preset, Some(new_preset), "points to the copy"),
            _ => panic!("kind changed"),
        }
        // Importing again adds copies and never touches what is there.
        other.import_bundle(b, "");
        assert_eq!((other.generators.len(), other.objects.len()), (2, 2));
    }

    #[test]
    fn presets_older_versions_do_not_know_are_apart_in_the_library_and_its_files() {
        let mut l = library();
        l.generators.insert(0, GeneratorPreset { id: 2, name: "Guardrails".into(), folder: String::new(), kind: GeneratorKind::BendLine(Default::default()) });
        let dir = tempfile::tempdir().unwrap();
        let (own, shared) = (dir.path().join("library.json"), dir.path().join("x.dzwelib"));
        l.save(&own).unwrap();
        l.export_bundle(&[1, 2], &[], &[], &[]).save(&shared).unwrap();
        // What 0.6.1 reads holds nothing it would fail on, or it would show the library empty.
        for path in [&own, &shared] {
            let file: serde_json::Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert!(!file["generators"].to_string().contains("BendLine"), "{}", file["generators"]);
            assert_eq!(file["newer_generators"].as_array().unwrap().len(), 1);
        }
        let names = |g: &[GeneratorPreset]| g.iter().map(|g| g.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&Library::load(&own).generators), ["Guardrails", "Farm fence"]);
        assert_eq!(names(&LibraryBundle::load(&shared).unwrap().generators), ["Guardrails", "Farm fence"]);

        // A kind of a later version is left out, and the rest of the library stays.
        let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&own).unwrap()).unwrap();
        file["newer_generators"][0][1]["kind"] = serde_json::json!({ "FromTheFuture": {} });
        std::fs::write(&own, serde_json::to_vec(&file).unwrap()).unwrap();
        let back = Library::load(&own);
        assert_eq!((names(&back.generators), back.objects.len()), (vec!["Farm fence".to_string()], 1));
    }

    #[test]
    fn biomes_of_ones_own_are_saved_shared_and_never_take_a_name_in_use() {
        use crate::biomes::{built_in_biomes, Biome, BiomeStones};
        let mut l = library();
        let dir = tempfile::tempdir().unwrap();
        let (own, shared) = (dir.path().join("library.json"), dir.path().join("x.dzwelib"));
        l.save(&own).unwrap();
        assert!(!std::fs::read_to_string(&own).unwrap().contains("biomes"), "nothing new in the file without any");
        let mut b = built_in_biomes()[0].clone();
        b.stones = vec![BiomeStones { rule: ScatterRule { preset: Some(7), ..Default::default() }, ..Default::default() }];
        assert_eq!(l.add_biome(b.clone()), "Central Europe (Chernarus) 2");
        assert_eq!(l.add_biome(Biome { name: "Mine".into(), ..b.clone() }), "Mine");
        l.save(&own).unwrap();
        let back = Library::load(&own);
        assert_eq!(back.biomes, l.biomes);
        // The object preset its stones use comes along, and the copy points to the new one.
        l.export_bundle(&[], &[], &[], &["Mine".to_string()]).save(&shared).unwrap();
        let file = LibraryBundle::load(&shared).unwrap();
        assert_eq!((file.biomes.len(), file.objects.len()), (1, 1));
        assert_eq!(l.import_bundle(file, "").biomes, 1);
        let copy = l.biomes.last().unwrap();
        assert_eq!((copy.name.as_str(), copy.stones[0].rule.preset), ("Mine 2", Some(l.objects.last().unwrap().id)));
    }

    #[test]
    fn a_folder_exports_what_lies_in_it_and_a_foreign_file_is_refused() {
        let mut l = library();
        let (g, p, f) = l.ids_in_library_folder("#generators/Farm");
        assert_eq!((g, p, f), (vec![1], vec![], vec![]));
        let (g, p, f) = l.ids_in_library_folder("");
        assert_eq!((g.len(), p.len(), f.len()), (1, 1, 1));
        let (g, _, f) = l.ids_in_library_folder(PREFABS_ROOT);
        assert_eq!((g.len(), f.len()), (0, 1));
        // Into a chosen folder.
        let b = l.export_bundle(&[], &[7], &[3], &[]);
        let into = l.new_library_folder("", "Mine");
        l.import_bundle(b, &into);
        assert_eq!(l.objects.last().unwrap().folder, into);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("no.dzwelib");
        std::fs::write(&path, br#"{"generators":[]}"#).unwrap();
        assert!(LibraryBundle::load(&path).is_err());
    }

    #[test]
    fn gaps_and_damaged_stretches_leave_older_versions_a_whole_fence() {
        // A wicket as 0.7.0 writes it still reads.
        let old: FenceOpening = serde_json::from_str(r#"{"gate":false,"at":12.0,"two_leaves":false,"model":"w.p3d","left":"","right":"","width":0.0,"flip":false,"upright":true}"#).unwrap();
        assert_eq!((old.kind, old.model.as_str()), (OpeningKind::Object, "w.p3d"));
        // A wicket writes nothing new.
        let text = serde_json::to_string(&old).unwrap();
        assert!(!text.contains("kind") && !text.contains("damaged_model"), "{text}");
        // A wicket turned into a gap or a damaged stretch drops its objects, so 0.7.0, which
        // skips an opening without them, lays the fence there.
        for kind in [OpeningKind::Gap, OpeningKind::Damaged] {
            let mut o = FenceOpening { two_leaves: true, left: "l.p3d".into(), right: "r.p3d".into(), ..old.clone() };
            o.set_kind(kind, false);
            o.damaged_model = "d.p3d".into();
            let v: serde_json::Value = serde_json::to_value(&o).unwrap();
            assert_eq!((v["model"].as_str(), v["left"].as_str(), v["right"].as_str(), v["two_leaves"].as_bool()), (Some(""), Some(""), Some(""), Some(false)));
            let back: FenceOpening = serde_json::from_value(v).unwrap();
            assert_eq!(back, o);
        }
        // A kind from a newer version reads as a wicket.
        let newer: FenceOpening = serde_json::from_str(r#"{"kind":"Mailbox","at":3.0}"#).unwrap();
        assert_eq!(newer.kind, OpeningKind::Object);
    }
}

/// The generators every installation starts with; they cannot be changed, only copied.
pub fn built_in_generators() -> Vec<GeneratorPreset> {
    let rule = PaintRule::default();
    let make = |id, name: &str, kind| GeneratorPreset { id, name: name.to_string(), folder: BUILT_IN.to_string(), kind };
    let town = |size| GeneratorKind::Town(Box::new(TownGen::preset(TownRegion::Chernarus, size)));
    vec![
        make(1, "Forest", GeneratorKind::Forest(Box::default())),
        make(2, "Surface painting", GeneratorKind::SurfacePaint { rules: vec![rule], seed: 1 }),
        make(57, "Hamlet", town(TownSize::Hamlet)),
        make(58, "Village", town(TownSize::Village)),
        make(59, "Small town", town(TownSize::SmallTown)),
        make(60, "City", town(TownSize::City)),
        make(61, "Settlement network", GeneratorKind::Places(Box::default())),
        make(62, "Road network", GeneratorKind::Roads(Box::default())),
        make(82, "Railway network", GeneratorKind::Railways(Box::default())),
        make(63, "High voltage network", GeneratorKind::PowerNet(Box::default())),
        make(64, "Deer stands", GeneratorKind::Stands(Default::default())),
        make(66, "Summer camp (Chernarus)", GeneratorKind::SummerCamp(Box::new(crate::camp::CampGen::preset(crate::camp::CampStyle::Chernarus)))),
        make(67, "Summer camp (Livonia)", GeneratorKind::SummerCamp(Box::new(crate::camp::CampGen::preset(crate::camp::CampStyle::Livonia)))),
        make(68, "Military base", GeneratorKind::Military(Box::new(crate::military::MilitaryGen::preset(crate::military::MilitaryStyle::Chernarus, crate::military::MilitarySize::Base, crate::military::MilitaryPurpose::Garrison)))),
        make(69, "Military outpost", GeneratorKind::Military(Box::new(crate::military::MilitaryGen::preset(crate::military::MilitaryStyle::Chernarus, crate::military::MilitarySize::Outpost, crate::military::MilitaryPurpose::FieldCamp)))),
        make(70, "Military complex", GeneratorKind::Military(Box::new(crate::military::MilitaryGen::preset(crate::military::MilitaryStyle::Chernarus, crate::military::MilitarySize::Complex, crate::military::MilitaryPurpose::Garrison)))),
        make(71, "Civilian airfield", GeneratorKind::Airfield(Box::new(crate::airfield::AirfieldGen::preset(crate::airfield::AirfieldKind::Civilian, crate::airfield::AirfieldStyle::Chernarus, crate::airfield::AirfieldSize::Regional)))),
        make(72, "Bush airstrip", GeneratorKind::Airfield(Box::new(crate::airfield::AirfieldGen::preset(crate::airfield::AirfieldKind::Civilian, crate::airfield::AirfieldStyle::Chernarus, crate::airfield::AirfieldSize::Airstrip)))),
        make(73, "Military airfield", GeneratorKind::Airfield(Box::new(crate::airfield::AirfieldGen::preset(crate::airfield::AirfieldKind::Military, crate::airfield::AirfieldStyle::Chernarus, crate::airfield::AirfieldSize::Base)))),
        make(74, "Heavy airbase", GeneratorKind::Airfield(Box::new(crate::airfield::AirfieldGen::preset(crate::airfield::AirfieldKind::Military, crate::airfield::AirfieldStyle::Chernarus, crate::airfield::AirfieldSize::Major)))),
        make(75, "Medieval castle", GeneratorKind::Castle(Box::new(crate::castle::CastleGen::preset(crate::castle::CastleStyle::Chernarus, crate::castle::CastleSize::Keep)))),
        make(76, "Castle ruins", GeneratorKind::Castle(Box::new(crate::castle::CastleGen::preset(crate::castle::CastleStyle::Chernarus, crate::castle::CastleSize::Ruin)))),
        make(77, "Sea ice field", GeneratorKind::SeaIce(Box::new(crate::sea_ice::SeaIceGen::preset(crate::sea_ice::SeaIcePreset::PackField)))),
        make(78, "Coastal ice shelf", GeneratorKind::SeaIce(Box::new(crate::sea_ice::SeaIceGen::preset(crate::sea_ice::SeaIcePreset::CoastalShelf)))),
        make(79, "Concrete runway", GeneratorKind::Runway(Box::new(crate::runway::RunwayGen::preset_concrete()))),
        make(80, "Asphalt runway", GeneratorKind::Runway(Box::new(crate::runway::RunwayGen::preset_asphalt()))),
        make(81, "Grass airstrip", GeneratorKind::Runway(Box::new(crate::runway::RunwayGen::preset_grass()))),
        make(3, "Group of buildings", GeneratorKind::Settlement(SettlementRule::default())),
        make(4, "Fence", GeneratorKind::Fence(FenceGen::default())),
        make(5, "Power line", GeneratorKind::PowerLine(PowerGen::default())),
        make(6, "Area: Random", GeneratorKind::Scatter(ScatterRule::default())),
        make(7, "River", GeneratorKind::River(RiverGen::default())),
        make(8, "Terrain shape", GeneratorKind::Terrain(TerrainParams::default())),
        make(9, "Hydraulic erosion", GeneratorKind::Erosion(ErosionParams::default())),
        make(10, "Thermal erosion", GeneratorKind::ThermalErosion { iterations: 20, talus: 40.0 }),
        make(11, "Terraces", GeneratorKind::Terraces { step: 12.0, sharpness: 0.6 }),
        make(12, "Area: High-density Cluster", GeneratorKind::Area(AreaGen::default())),
        make(13, "Area: Local Maximum Cluster", GeneratorKind::Area(AreaGen { method: AreaMethod::LocalMaximum, ..Default::default() })),
        make(14, "Area: Local Minimum Cluster", GeneratorKind::Area(AreaGen { method: AreaMethod::LocalMinimum, ..Default::default() })),
        make(15, "Area: Low-density Cluster (circle)", GeneratorKind::Area(AreaGen { method: AreaMethod::LowDensityCircle, ..Default::default() })),
        make(16, "Area: Low-density Cluster (strip)", GeneratorKind::Area(AreaGen { method: AreaMethod::LowDensityStrip, max_radius: 25.0, ..Default::default() })),
        make(17, "Line: Random", GeneratorKind::Line(LineGen::default())),
        make(18, "Line: Regular", GeneratorKind::Fence(FenceGen { model: String::new(), spacing: 10.0, follow_slope: false, join_corners: false, ..Default::default() })),
        make(19, "Line: Sparse Cluster", GeneratorKind::Line(LineGen { method: LineMethod::SparseCluster, ..Default::default() })),
        make(20, "Line: Nodes Objects", GeneratorKind::Line(LineGen { method: LineMethod::Nodes, ..Default::default() })),
        make(21, "Terrain along a line", GeneratorKind::LineTerrain(LineTerrainGen::default())),
        make(22, "Remove objects", GeneratorKind::Remove(RemoveGen::default())),
        make(23, "Ponds and lakes", GeneratorKind::Pond(PondGen::default())),
        make(24, "Stream", GeneratorKind::River(RiverGen::stream())),
        make(25, "Streambed", GeneratorKind::River(RiverGen { width: 14.0, depth: 1.5, falloff: 5.0, model: r"dz\water\streambed\streambed_moss_long_straight.p3d".into(), mesh: false, ..Default::default() })),
        make(26, "Coast", GeneratorKind::Coast(Default::default())),
        make(27, "Cliffs and rocks", GeneratorKind::Cliffs(Default::default())),
        make(28, "Fields", GeneratorKind::Fields(Default::default())),
        make(29, "Road verges", GeneratorKind::Roadside(Default::default())),
        make(30, "Railway surroundings", GeneratorKind::Roadside(crate::landscape::RoadsideGen::railway())),
        make(31, "Wrecks and road decals", GeneratorKind::Wrecks(Default::default())),
        make(32, "Things round buildings", GeneratorKind::Dressing(Default::default())),
        make(33, "Orchard", GeneratorKind::Orchard(Default::default())),
        make(34, "Vineyard", GeneratorKind::Orchard(crate::landscape::OrchardGen::vineyard())),
        make(35, "Tree alley", GeneratorKind::TreeAlley(Default::default())),
        make(36, "Wetland and marsh", GeneratorKind::Wetland(Default::default())),
        make(37, "Roadblock and checkpoint", GeneratorKind::Roadblock(Default::default())),
        make(38, "Cemetery", GeneratorKind::GridArea(crate::landscape::GridAreaGen::cemetery())),
        make(39, "Parking lot", GeneratorKind::GridArea(crate::landscape::GridAreaGen::parking())),
        make(40, "Container yard", GeneratorKind::GridArea(crate::landscape::GridAreaGen::containers())),
        make(41, "Trenches", GeneratorKind::Trench(Default::default())),
        make(42, "Tourist trail", GeneratorKind::Trail(Default::default())),
        make(43, "Objects on bends", GeneratorKind::BendLine(Default::default())),
        make(65, "Crash barriers on bends", GeneratorKind::BendLine(crate::landscape::BendLineGen::crash_barriers())),
        make(44, "Road damage zone: light", GeneratorKind::Wrecks(crate::dressing::WreckGen::damage(crate::dressing::Damage::Light))),
        make(45, "Road damage zone: medium", GeneratorKind::Wrecks(crate::dressing::WreckGen::damage(crate::dressing::Damage::Medium))),
        make(46, "Road damage zone: heavy", GeneratorKind::Wrecks(crate::dressing::WreckGen::damage(crate::dressing::Damage::Heavy))),
        make(47, "Snow on buildings", GeneratorKind::Snow(Default::default())),
        make(48, "Cave", GeneratorKind::Underground(crate::underground::UndergroundGen::cave())),
        make(49, "Mine adit", GeneratorKind::Underground(crate::underground::UndergroundGen::mine())),
        make(50, "Underground bunker", GeneratorKind::Underground(crate::underground::UndergroundGen::bunker())),
        make(51, "Cableway and ski lift", GeneratorKind::Cableway(Default::default())),
        make(52, "Biomes", GeneratorKind::Biomes(Default::default())),
        make(53, "Realistic terrain", GeneratorKind::Landform(Default::default())),
        make(54, "Dam", GeneratorKind::Dam(Default::default())),
        make(55, "Lakes in hollows", GeneratorKind::Lakes(Default::default())),
        make(56, "Ivy on buildings", GeneratorKind::Ivy(Default::default())),
    ]
}

/// Categories of the built-in object presets, in the order shown in the Content Browser.
pub const BUILT_IN_OBJECT_CATEGORIES: &[&str] = &[
    "Walls and fences",
    "Rocks and stones",
    "Wrecks",
    "Props and debris",
    "Street and roadside",
    "Beaches and coast",
];

/// The object presets every installation starts with; they cannot be changed, only duplicated.
///
/// Damaged and holed wall/fence variants carry low weights (~5–8% total) so rows and fences
/// stay mostly intact with only occasional breaks.
pub fn built_in_objects() -> Vec<ObjectPreset> {
    let make = |id, cat: &str, name: &str, items: &[(&str, f32)], scale_min, scale_max, random_yaw, align| ObjectPreset {
        id,
        name: name.to_string(),
        folder: format!("{BUILT_IN}/{cat}"),
        items: items.iter().map(|(m, w)| ((*m).to_string(), *w)).collect(),
        scale_min,
        scale_max,
        random_yaw,
        align,
    };
    let wall = |id, name: &str, items: &[(&str, f32)]| make(id, "Walls and fences", name, items, 1.0, 1.0, false, false);
    vec![
        // Walls and fences (damaged/hole weights kept low: ~4–8% of total)
        wall(1001, "Wooden fence (village)", &[
            (r"dz\structures\walls\Wall_Wood2_5.p3d", 12.0),
            (r"dz\structures\walls\Wall_Wood2_5_D.p3d", 0.8),
        ]),
        wall(1002, "Wooden plank fence", &[
            (r"dz\structures\walls\Wall_Wood1_5.p3d", 6.0),
            (r"dz\structures\walls\Wall_Wood1_5_2.p3d", 6.0),
            (r"dz\structures\walls\Wall_Wood1D_5.p3d", 0.5),
            (r"dz\structures\walls\Wall_Wood1D_5_2.p3d", 0.5),
        ]),
        wall(1003, "Picket fence (village)", &[
            (r"dz\structures\walls\Wall_VilVar2_4.p3d", 6.0),
            (r"dz\structures\walls\Wall_VilVar2_4_2.p3d", 6.0),
            (r"dz\structures\walls\Wall_VilVar2_4_D.p3d", 0.8),
        ]),
        wall(1004, "Wire fence (low)", &[
            (r"dz\structures\walls\Wall_Fen1_5.p3d", 6.0),
            (r"dz\structures\walls\Wall_Fen1_5_2.p3d", 6.0),
            (r"dz\structures\walls\Wall_Fen1_5_Hole.p3d", 0.5),
        ]),
        wall(1005, "Wire mesh fence (tall)", &[
            (r"dz\structures\walls\Wall_Fen2_6.p3d", 12.0),
            (r"dz\structures\walls\Wall_Fen2_6_Hole.p3d", 0.5),
        ]),
        wall(1006, "Industrial chain-link fence", &[
            (r"dz\structures\walls\Wall_IndFnc_3.p3d", 12.0),
            (r"dz\structures\walls\Wall_IndFnc_3_D.p3d", 0.7),
            (r"dz\structures\walls\Wall_IndFnc_3_Hole.p3d", 0.4),
        ]),
        wall(1007, "Brick wall", &[
            (r"dz\structures\walls\Wall_CBrk_5.p3d", 12.0),
            (r"dz\structures\walls\Wall_CBrk_5_D.p3d", 0.8),
        ]),
        wall(1008, "Grey concrete wall", &[
            (r"dz\structures\walls\Wall_CGry_5.p3d", 12.0),
            (r"dz\structures\walls\Wall_CGry_5_D.p3d", 0.8),
        ]),
        wall(1009, "Industrial concrete wall", &[
            (r"dz\structures\walls\Wall_IndCnc_4.p3d", 12.0),
            (r"dz\structures\walls\Wall_IndCnc_4_D.p3d", 0.8),
        ]),
        wall(1010, "Industrial panel wall", &[
            (r"dz\structures\walls\Wall_IndVar1_5.p3d", 6.0),
            (r"dz\structures\walls\Wall_IndVar1_5_2.p3d", 6.0),
            (r"dz\structures\walls\Wall_IndVar1_5_D.p3d", 0.5),
            (r"dz\structures\walls\Wall_IndVar1_5_D_2.p3d", 0.5),
        ]),
        wall(1011, "Stone wall", &[
            (r"dz\structures\walls\Wall_Stone.p3d", 12.0),
            (r"dz\structures\walls\Wall_StoneD.p3d", 0.8),
        ]),
        wall(1012, "Wooden fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_Fen3_4.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_Fen3_D.p3d", 0.8),
        ]),
        wall(1013, "Wooden fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_Wood5_4.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_Wood5_4_2.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_Wood5_4_D.p3d", 0.8),
        ]),
        // Additional Chernarus walls and fences
        wall(1101, "Wooden rail fence", &[
            (r"dz\structures\walls\Wall_FenW_7.p3d", 6.0),
            (r"dz\structures\walls\Wall_FenW_7_S.p3d", 6.0),
            (r"dz\structures\walls\Wall_FenW_7_D.p3d", 0.8),
        ]),
        wall(1102, "Forest field fence", &[
            (r"dz\structures\walls\Wall_ForFieldFen_1.p3d", 1.0),
            (r"dz\structures\walls\Wall_ForFieldFen_2.p3d", 1.0),
        ]),
        wall(1103, "Industrial corrugated wall", &[
            (r"dz\structures\walls\Wall_IndVar2_5.p3d", 12.0),
            (r"dz\structures\walls\Wall_IndVar2_5_D.p3d", 0.8),
        ]),
        wall(1104, "Tin fence (4 m)", &[
            (r"dz\structures\walls\Wall_Tin_4.p3d", 1.0),
            (r"dz\structures\walls\Wall_Tin_4_2.p3d", 1.0),
        ]),
        wall(1105, "Commercial tin fence (9 m)", &[
            (r"dz\structures\walls\Wall_TinCom_9.p3d", 1.0),
            (r"dz\structures\walls\Wall_TinCom_9_2.p3d", 1.0),
        ]),
        wall(1106, "Wooden farm fence", &[
            (r"dz\structures\walls\Wall_WoodF_5.p3d", 1.0),
            (r"dz\structures\walls\Wall_WoodF_5_2.p3d", 1.0),
        ]),
        wall(1107, "Wooden village fence (4 m)", &[
            (r"dz\structures\walls\Wall_WoodVil_4.p3d", 1.0),
            (r"dz\structures\walls\Wall_WoodVil_4_2.p3d", 1.0),
        ]),
        // Additional Livonia walls and fences
        wall(1108, "Wire fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_Fen4_4.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_Fen4_D.p3d", 0.8),
        ]),
        wall(1109, "Pasture fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_Fen5_10.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_Fen5_10_D.p3d", 0.8),
        ]),
        wall(1110, "Forest mesh fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_FenForest_5.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_FenForest_5_D.p3d", 0.8),
        ]),
        wall(1111, "Concrete slab wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndCnc3_1_4.p3d", 6.0),
            (r"dz\structures_bliss\walls\Wall_IndCnc3_2_4.p3d", 6.0),
            (r"dz\structures_bliss\walls\Wall_IndCnc3_1_D.p3d", 0.5),
            (r"dz\structures_bliss\walls\Wall_IndCnc3_2_D.p3d", 0.5),
        ]),
        wall(1112, "Tall concrete wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndCnc4_4.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_IndCnc4_D.p3d", 0.8),
        ]),
        wall(1113, "Tall concrete wall 8 m (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndCnc4_8.p3d", 6.0),
            (r"dz\structures_bliss\walls\Wall_IndCnc4_8_Graffiti.p3d", 1.5),
        ]),
        wall(1114, "Low concrete wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndCnc4_Low_4.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_IndCnc4_Low_D.p3d", 0.8),
        ]),
        wall(1115, "Industrial chain-link fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndFnc2_3.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_IndFnc2_3_D.p3d", 0.7),
            (r"dz\structures_bliss\walls\Wall_IndFnc2_3_Hole.p3d", 0.4),
        ]),
        wall(1116, "Industrial panel wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_IndVar3_5.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_IndVar3_5_D.p3d", 0.8),
        ]),
        wall(1117, "Wooden pole fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_PoleWall_5_1.p3d", 1.0),
            (r"dz\structures_bliss\walls\Wall_PoleWall_5_2.p3d", 1.0),
        ]),
        wall(1118, "Silage concrete wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_SilageWall_5.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_SilageWall_5_D.p3d", 0.8),
        ]),
        wall(1119, "Stone wall (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_Stone2.p3d", 12.0),
            (r"dz\structures_bliss\walls\Wall_Stone2D.p3d", 0.8),
        ]),
        wall(1120, "Tin fence (Livonia)", &[
            (r"dz\structures_bliss\walls\Wall_Tin6_1_4.p3d", 1.0),
            (r"dz\structures_bliss\walls\Wall_Tin6_2_4.p3d", 1.0),
        ]),
        // Additional Sakhal walls and fences
        wall(1121, "Green picket fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Green_4.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Green_4_2.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Green_4_D.p3d", 0.8),
        ]),
        wall(1122, "Red picket fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Red_4.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Red_4_2.p3d", 6.0),
            (r"dz\structures_sakhal\walls\Wall_VilVar2_Red_4_D.p3d", 0.8),
        ]),
        wall(1123, "Low blue tin fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowBlue_4.p3d", 12.0),
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowBlue_4_D.p3d", 0.8),
        ]),
        wall(1124, "Low green tin fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowGreen_4.p3d", 12.0),
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowGreen_4_D.p3d", 0.8),
        ]),
        wall(1125, "Low red tin fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowRed_4.p3d", 12.0),
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowRed_4_D.p3d", 0.8),
        ]),
        wall(1126, "Low rusty tin fence (Sakhal)", &[
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowRusty_4.p3d", 12.0),
            (r"dz\structures_sakhal\walls\Wall_Tin8_LowRusty_4_D.p3d", 0.8),
        ]),
        // Rocks and stones
        make(1020, "Rocks and stones", "Stones (Chernarus)", &[
            (r"dz\rocks\stone1.p3d", 1.0),
            (r"dz\rocks\stone2.p3d", 1.0),
            (r"dz\rocks\stone3.p3d", 1.0),
            (r"dz\rocks\stone4.p3d", 1.0),
            (r"dz\rocks\stone5.p3d", 1.0),
        ], 0.75, 1.3, true, true),
        make(1021, "Rocks and stones", "Rocks and boulders (Chernarus)", &[
            (r"dz\rocks\rock_monolith1.p3d", 1.0),
            (r"dz\rocks\rock_monolith2.p3d", 1.0),
            (r"dz\rocks\rock_monolith3.p3d", 1.0),
            (r"dz\rocks\rock_monolith4.p3d", 1.0),
            (r"dz\rocks\rock_wallh1.p3d", 1.0),
            (r"dz\rocks\rock_wallh2.p3d", 1.0),
            (r"dz\rocks\rock_wallh3.p3d", 1.0),
            (r"dz\rocks\rock_spike1.p3d", 1.0),
            (r"dz\rocks\rock_apart1.p3d", 1.0),
            (r"dz\rocks\rock_apart2.p3d", 1.0),
        ], 0.8, 1.2, true, false),
        make(1022, "Rocks and stones", "Mossy stones (Livonia)", &[
            (r"dz\rocks_bliss\stone6_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone7_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone8_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone9_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone10_moss.p3d", 1.0),
        ], 0.75, 1.3, true, true),
        make(1023, "Rocks and stones", "Snowy stones (Sakhal)", &[
            (r"dz\rocks_sakhal\stone6_snow.p3d", 1.0),
            (r"dz\rocks_sakhal\stone7_snow.p3d", 1.0),
            (r"dz\rocks_sakhal\stone8_snow.p3d", 1.0),
            (r"dz\rocks_sakhal\stone9_snow.p3d", 1.0),
            (r"dz\rocks_sakhal\stone10_snow.p3d", 1.0),
        ], 0.75, 1.3, true, true),
        make(1024, "Rocks and stones", "Volcanic rocks (Sakhal)", &[
            (r"dz\rocks_sakhal\rock_lava_boulder1.p3d", 1.0),
            (r"dz\rocks_sakhal\rock_lava_boulder2.p3d", 1.0),
            (r"dz\rocks_sakhal\rock_lava_boulder3.p3d", 1.0),
            (r"dz\rocks_sakhal\rock_lava_boulder4.p3d", 1.0),
            (r"dz\rocks_sakhal\stone14_lava.p3d", 1.0),
            (r"dz\rocks_sakhal\stone15_lava.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_lava_cluster1.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_lava_cluster2.p3d", 1.0),
        ], 0.8, 1.25, true, false),
        // Wrecks
        make(1030, "Wrecks", "Civilian car wrecks", &[
            (r"dz\structures\wrecks\vehicles\wreck_sed01_aban1_black.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_sed01_aban2_white.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_sed02_aban1_grey.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_sed02_aban2_red.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_hb01_aban1_blue.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_hb01_aban2_green.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_hb02_aban1_red.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_offroad02_aban1.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_truck01_aban1_blue.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Volha_Grey.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Lada_Red.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_S1023_Blue.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_V3S.p3d", 1.0),
        ], 1.0, 1.0, false, true),
        make(1031, "Wrecks", "Military vehicle wrecks", &[
            (r"dz\structures\wrecks\vehicles\Wreck_BMP1.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_BMP2.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_BRDM.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_HMMWV.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_MTVR_Cargo.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Stryker.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Uaz.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Ural.p3d", 1.0),
        ], 1.0, 1.0, false, true),
        make(1032, "Wrecks", "Farm and construction wrecks", &[
            (r"dz\structures\wrecks\vehicles\Wreck_Baler.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Bulldozer.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Digger.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Harverster.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_PowGen.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Trailer_Flat.p3d", 1.0),
        ], 1.0, 1.0, false, true),
        // Props and debris
        make(1040, "Props and debris", "Garbage and rubble", &[
            (r"dz\structures\residential\misc\Garbage_Pile1.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Pile2.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Pile3.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Pile4.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Pile5.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Pile6.p3d", 1.0),
            (r"dz\structures\residential\misc\Garbage_Bin.p3d", 0.6),
            (r"dz\structures\residential\misc\Garbage_Container.p3d", 0.4),
        ], 0.95, 1.05, true, true),
        make(1041, "Props and debris", "Industrial pallets and barrels", &[
            (r"dz\structures\industrial\misc\misc_barrelempty.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_pallet.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_pallets1.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_pallets2.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_tirepile.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_tire_big.p3d", 0.7),
            (r"dz\structures\industrial\misc\misc_boardspack1.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_coil.p3d", 0.7),
            (r"dz\structures\industrial\misc\misc_timbers1.p3d", 1.0),
        ], 0.95, 1.05, true, true),
        make(1042, "Props and debris", "Yard and woodpiles", &[
            (r"dz\structures\residential\misc\Misc_WoodPile1.p3d", 1.5),
            (r"dz\structures\residential\misc\Misc_WoodPile2.p3d", 1.5),
            (r"dz\structures\residential\misc\Misc_WoodReserve.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_BoxWooden.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_DogHouse.p3d", 0.6),
            (r"dz\structures\residential\misc\Misc_Hutch.p3d", 0.6),
            (r"dz\structures\residential\misc\Misc_WoodBlock.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_WoodTable_Outdoor.p3d", 0.7),
        ], 0.95, 1.05, true, true),
        make(1043, "Props and debris", "Hay bales and farm props", &[
            (r"dz\structures\industrial\misc\misc_haybale.p3d", 4.0),
            (r"dz\structures\industrial\misc\misc_haybale_decayed.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_HayStack.p3d", 1.2),
            (r"dz\structures\residential\misc\Misc_FeedRack.p3d", 0.8),
            (r"dz\structures\industrial\misc\misc_timbers_log1.p3d", 1.0),
            (r"dz\structures\industrial\misc\misc_timbers_log2.p3d", 1.0),
        ], 0.95, 1.05, true, true),
        make(1044, "Props and debris", "Military crates and sandbags", &[
            (r"dz\structures\military\misc\misc_bagfence_3m.p3d", 1.0),
            (r"dz\structures\military\misc\misc_supplybox1.p3d", 1.0),
            (r"dz\structures\military\misc\misc_supplybox2.p3d", 1.0),
            (r"dz\structures\military\misc\misc_supplybox3.p3d", 1.0),
            (r"dz\structures\military\misc\misc_concreteblock1.p3d", 1.0),
            (r"dz\structures\military\misc\misc_cover_small.p3d", 0.8),
        ], 1.0, 1.0, true, true),
        // Street and roadside
        make(1050, "Street and roadside", "Street lamps", &[
            (r"dz\structures\residential\misc\Lamp_City1.p3d", 1.0),
            (r"dz\structures\residential\misc\Lamp_City2.p3d", 1.0),
            (r"dz\structures\residential\misc\Lamp_City3.p3d", 1.0),
        ], 1.0, 1.0, false, false),
        make(1051, "Street and roadside", "Traffic signs (warning)", &[
            (r"dz\structures\signs\traffic\sign_danger.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_deer.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_cow.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_attention.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_downHill.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_upHill.p3d", 1.0),
            (r"dz\structures\signs\traffic\sign_badRoadside.p3d", 1.0),
        ], 1.0, 1.0, false, false),
        make(1052, "Street and roadside", "Park benches", &[
            (r"dz\structures\residential\misc\Misc_Bench1.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_Bench2.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_Bench3.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_Bench4.p3d", 1.0),
            (r"dz\structures\residential\misc\Misc_Bench5.p3d", 1.0),
        ], 1.0, 1.0, false, false),
        make(1053, "Street and roadside", "Roadside bushes", &[
            (r"dz\plants\bush\b_corylusAvellana_1f.p3d", 1.0),
            (r"dz\plants\bush\b_prunusSpinosa_1s.p3d", 1.0),
            (r"dz\plants\bush\b_rosaCanina_1s.p3d", 1.0),
            (r"dz\plants\bush\b_sambucusNigra_1s.p3d", 1.0),
            (r"dz\plants\bush\b_crataegusLaevigata_1s.p3d", 1.0),
        ], 0.85, 1.2, true, false),
        make(1054, "Street and roadside", "Shore reeds and shrubs", &[
            (r"dz\plants\clutter\p_Phragmites.p3d", 3.0),
            (r"dz\plants\bush\b_betulaHumilis_1s.p3d", 1.5),
            (r"dz\plants\bush\b_corylusAvellana_2s.p3d", 1.0),
        ], 0.85, 1.25, true, false),
        // Beaches and coast
        make(1055, "Beaches and coast", "Beach stones (Chernarus)", &[
            (r"dz\rocks\stone1.p3d", 1.0),
            (r"dz\rocks\stone2.p3d", 1.0),
            (r"dz\rocks\stone3.p3d", 1.0),
            (r"dz\rocks\stone4.p3d", 1.0),
            (r"dz\rocks\stone5.p3d", 1.0),
            (r"dz\rocks\stones_erosion.p3d", 1.0),
        ], 0.65, 1.15, true, true),
        make(1056, "Beaches and coast", "Beach stones (Livonia)", &[
            (r"dz\rocks_bliss\stone6_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone7_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone8_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone9_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone10_moss.p3d", 1.0),
            (r"dz\rocks_bliss\stone6.p3d", 1.0),
            (r"dz\rocks_bliss\stone7.p3d", 1.0),
            (r"dz\rocks_bliss\stone8.p3d", 1.0),
        ], 0.65, 1.15, true, true),
        make(1057, "Beaches and coast", "Beach stones (Sakhal snow)", &[
            (r"dz\rocks_sakhal\stone6_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone7_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone8_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone9_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone10_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone11_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone12_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone13_snow_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_erosion2_snow.p3d", 1.0),
        ], 0.65, 1.15, true, true),
        make(1058, "Beaches and coast", "Beach stones (Sakhal volcanic)", &[
            (r"dz\rocks_sakhal\stone11_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone12_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone13_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone14_lava_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stone15_lava_lc.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_lava_cluster1.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_lava_cluster2.p3d", 1.0),
            (r"dz\rocks_sakhal\stones_erosion2.p3d", 1.0),
        ], 0.65, 1.15, true, true),
        make(1059, "Beaches and coast", "Beach stones (Takistan)", &[
            (r"dz\rocks_takistan\stone1_sand.p3d", 1.0),
            (r"dz\rocks_takistan\stone2_sand.p3d", 1.0),
            (r"dz\rocks_takistan\stone3_sand.p3d", 1.0),
            (r"dz\rocks_takistan\stone4_sand.p3d", 1.0),
            (r"dz\rocks_takistan\stone5_sand.p3d", 1.0),
            (r"dz\rocks_takistan\stones_sand_erosion.p3d", 1.0),
        ], 0.65, 1.15, true, true),
        make(1060, "Beaches and coast", "Beach driftwood (Chernarus)", &[
            (r"dz\plants\tree\d_piceaabies_fallen.p3d", 1.0),
            (r"dz\plants\tree\d_piceaabies_fallenb.p3d", 1.0),
            (r"dz\plants\tree\d_piceaabies_fallenc.p3d", 1.0),
        ], 0.7, 1.05, true, true),
        make(1061, "Beaches and coast", "Beach driftwood (Sakhal winter)", &[
            (r"dz\plants_sakhal\winter\d_piceaabies_fallen_winter.p3d", 1.0),
            (r"dz\plants_sakhal\winter\d_piceaabies_fallenb_winter.p3d", 1.0),
            (r"dz\plants_sakhal\winter\d_BetulaPendula_fallen_winter.p3d", 1.0),
        ], 0.7, 1.05, true, true),
        make(1062, "Beaches and coast", "Beach shrubs (Chernarus)", &[
            (r"dz\plants\bush\b_rosaCanina_1s.p3d", 1.0),
            (r"dz\plants\bush\b_rosaCanina_2s.p3d", 1.0),
            (r"dz\plants\bush\b_betulaHumilis_1s.p3d", 1.0),
        ], 0.75, 1.15, true, false),
        make(1063, "Beaches and coast", "Beach shrubs (Livonia)", &[
            (r"dz\plants_bliss\Bush\b_rosaCanina_1s_summer.p3d", 1.0),
            (r"dz\plants_bliss\Bush\b_rosaCanina_2s_summer.p3d", 1.0),
            (r"dz\plants_bliss\Bush\b_betulaNana_1s_summer.p3d", 1.0),
            (r"dz\plants_bliss\Bush\b_phragmitesAustralis_summer.p3d", 1.5),
        ], 0.75, 1.15, true, false),
        make(1064, "Beaches and coast", "Beach shrubs (Takistan)", &[
            (r"dz\plants_takistan\Bush\b_PeganumHarmala_1s.p3d", 1.0),
            (r"dz\plants_takistan\Bush\b_PeganumHarmala_2s.p3d", 1.0),
            (r"dz\plants_takistan\Bush\b_NeriumOleander_1s.p3d", 1.0),
            (r"dz\plants_takistan\Bush\b_Cycas_2s.p3d", 0.8),
            (r"dz\plants_takistan\Tree\t_PhoenixRupicola_1s.p3d", 0.4),
        ], 0.75, 1.15, true, false),
        make(1065, "Beaches and coast", "Sea ice pieces (Sakhal)", &[
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_1.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_2.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_3.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_4.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_5.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_6.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_7.p3d", 1.0),
            (r"dz\water_sakhal\Ice_Sea\Ice_Sea_Piece_8.p3d", 1.0),
        ], 0.8, 1.2, true, false),
        make(1066, "Beaches and coast", "Beach boats (Chernarus)", &[
            (r"dz\structures\wrecks\ships\Boat_Small1.p3d", 1.0),
            (r"dz\structures\wrecks\ships\Boat_Small2.p3d", 1.0),
            (r"dz\structures\wrecks\ships\Boat_Small3.p3d", 1.0),
        ], 0.95, 1.05, false, true),
        make(1067, "Beaches and coast", "Beach boats and buoys (Sakhal)", &[
            (r"dz\structures_sakhal\wrecks\Boat_Small7.p3d", 1.0),
            (r"dz\structures_sakhal\wrecks\Boat_Small8_Blue.p3d", 1.0),
            (r"dz\structures_sakhal\wrecks\Boat_Small8_Red.p3d", 1.0),
            (r"dz\structures_sakhal\wrecks\Boat_Small9.p3d", 1.0),
            (r"dz\structures_sakhal\wrecks\Boat_Small10_Blue.p3d", 1.0),
            (r"dz\structures_sakhal\wrecks\Boat_Small10_Red.p3d", 1.0),
            (r"dz\structures_sakhal\industrial\harbour\Buoy.p3d", 0.7),
            (r"dz\structures_sakhal\industrial\harbour\MooringBuoy.p3d", 0.7),
        ], 0.95, 1.05, false, true),
    ]
}

/// The prefabs every installation starts with; they cannot be changed, only duplicated.
pub fn built_in_prefabs() -> Vec<Prefab> {
    let item = |model: &str, x: f32, z: f32, yaw: f32| PrefabItem {
        model: model.to_string(),
        x,
        z,
        elevation: 0.0,
        yaw,
        pitch: 0.0,
        roll: 0.0,
        scale: 1.0,
        flags: 0,
    };
    let make = |id, name: &str, items: Vec<PrefabItem>| Prefab {
        id,
        name: name.to_string(),
        folder: BUILT_IN.to_string(),
        place: None,
        front: Default::default(),
        items,
    };
    vec![
        make(2001, "Bus stop (village)", vec![
            item(r"dz\structures\residential\bus\BusStop_Village.p3d", 0.0, 0.0, 270.0),
            item(r"dz\structures\residential\bus\BusStop_Village_Sign.p3d", 3.4, 1.4, 0.0),
            item(r"dz\structures\residential\misc\Garbage_Bin.p3d", -3.0, 0.6, 0.0),
            item(r"dz\structures\residential\misc\Misc_Bench1.p3d", 3.5, -0.4, 0.0),
        ]),
        make(2002, "Forest camp", vec![
            item(r"dz\structures\residential\misc\Misc_WoodTable_Outdoor.p3d", -1.4, 0.0, 0.0),
            item(r"dz\structures\residential\misc\Misc_Table_Camp.p3d", 2.0, 0.8, 15.0),
            item(r"dz\structures\residential\misc\Misc_Chair_Camp1.p3d", 1.8, 2.0, 195.0),
            item(r"dz\structures\residential\misc\Misc_Chair_Camp1.p3d", 2.3, -0.4, 15.0),
            item(r"dz\structures\residential\misc\Misc_WoodPile1.p3d", -2.2, -2.6, 90.0),
            item(r"dz\structures\residential\misc\Misc_WoodBlock.p3d", 0.4, -2.2, 30.0),
        ]),
        make(2003, "Hunting post", vec![
            item(r"dz\structures\residential\misc\Misc_DeerStand1.p3d", 0.0, 0.0, 0.0),
            item(r"dz\structures\residential\misc\Misc_FeedRack.p3d", 3.2, 2.8, 20.0),
            item(r"dz\structures\residential\misc\Misc_WoodPile2.p3d", -3.2, -0.6, 0.0),
        ]),
        make(2004, "Road checkpoint", vec![
            item(r"dz\structures\military\improvised\Mil_GuardShed.p3d", -3.8, 0.0, 90.0),
            item(r"dz\structures\residential\misc\Misc_RoadBarrier.p3d", -1.2, 0.0, 90.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", -3.8, -2.5, 0.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", -3.8, 2.5, 0.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", 4.2, 1.4, 0.0),
            item(r"dz\structures\military\misc\Misc_Hedgehog_Iron.p3d", 4.4, -1.5, 35.0),
            item(r"dz\structures\industrial\misc\misc_barrelempty.p3d", -2.3, -1.8, 0.0),
        ]),
        make(2005, "Military outpost", vec![
            item(r"dz\structures\military\improvised\Mil_GuardShed.p3d", 0.0, -1.6, 0.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", 0.0, 2.8, 0.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", -3.4, 1.2, 40.0),
            item(r"dz\structures\military\misc\Misc_BagFence_3m.p3d", 3.4, 1.2, 320.0),
            item(r"dz\structures\military\misc\Misc_SupplyBox1.p3d", -3.0, -2.0, 15.0),
            item(r"dz\structures\military\misc\Misc_SupplyBox2.p3d", -3.2, -0.4, 0.0),
            item(r"dz\structures\military\misc\Misc_SupplyBox3.p3d", 3.0, -1.6, 90.0),
            item(r"dz\structures\industrial\misc\misc_barrelempty.p3d", 2.8, -0.1, 0.0),
            item(r"dz\structures\industrial\misc\misc_barrelempty.p3d", 3.4, 0.3, 40.0),
        ]),
        make(2006, "Transformer station", vec![
            item(r"dz\structures\industrial\power\Power_Transformer_Small.p3d", 0.0, 0.0, 0.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", -1.5, -3.0, 0.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", 1.5, -3.0, 0.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", -3.0, -1.5, 90.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", -3.0, 1.5, 90.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", 3.0, -1.5, 90.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", 3.0, 1.5, 90.0),
            item(r"dz\structures\walls\Wall_IndFnc_3.p3d", -1.5, 3.0, 0.0),
            item(r"dz\structures\industrial\misc\misc_coil.p3d", 5.4, -1.0, 20.0),
        ]),
    ]
}

/// Where a generator in the project works.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum GenTarget {
    Map,
    /// All shapes of a layer, by name so the shapes can be edited.
    Layer(String),
    Shape { layer: String, index: usize },
    /// A road or track, by its id.
    Route(u64),
    Point([f32; 2]),
}

impl GenTarget {
    /// The shapes of `kind` this target is made of; none for the map, a road or a point.
    pub fn shapes(&self, w: &crate::world::World, kind: crate::shapes::ShapeKind) -> Vec<crate::shapes::MapShape> {
        match self {
            GenTarget::Layer(name) => w.shape_layers.iter().find(|l| l.name == *name).map(|l| l.shapes.iter().filter(|s| s.kind == kind).cloned().collect()).unwrap_or_default(),
            GenTarget::Shape { layer, index } => w.shape_layers.iter().find(|l| l.name == *layer).and_then(|l| l.shapes.get(*index)).filter(|s| s.kind == kind).cloned().into_iter().collect(),
            _ => Vec::new(),
        }
    }
}

/// A generator placed in the project. Running it again replaces what it made before.
#[derive(Clone, Serialize, Deserialize)]
pub struct GeneratorInstance {
    pub id: u64,
    pub name: String,
    pub kind: GeneratorKind,
    pub target: GenTarget,
    pub objects: Vec<u32>,
    /// The terrain modifier this generator made, if any.
    #[serde(default)]
    pub modifier: Option<u64>,
    /// What this generator took off the map.
    #[serde(default)]
    pub removed: Vec<RemovedObject>,
    /// The mask modifier this generator made, if any.
    #[serde(default)]
    pub mask_modifier: Option<u32>,
    /// The satellite modifier this generator made, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sat_modifier: Option<u32>,
    /// Terrain hole cells cut by this generator (e.g. underground portals), restored when the
    /// generator is re-run or deleted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<[u32; 2]>,
    /// The water of the rivers this generator made with a mesh of their own, so their model
    /// files can be made again where they are missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub courses: Vec<crate::rivers::Course>,
    /// A second terrain modifier, the bed of the streams of a generator whose own modifier is
    /// something else (the ponds of the Biomes generator).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub river_modifier: Option<u64>,
    /// The ponds and lakes the generator made (the water a dam holds back, the ponds of biomes),
    /// so their model files can be made again where they are missing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ponds: Vec<crate::ponds::KeptPond>,
    /// The roads the generator laid: the streets of a town, by their ids in the project's roads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub routes: Vec<u64>,
    /// The generated roads it laid: the bridges of a town, by their ids in the network of roads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub net_roads: Vec<u64>,
}

impl GeneratorInstance {
    /// A generator that has not run yet.
    pub fn new(id: u64, name: String, kind: GeneratorKind, target: GenTarget) -> Self {
        Self { id, name, kind, target, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() }
    }
}

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// An id unlikely to meet another one, also across sessions.
pub fn new_id() -> u64 {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0);
    // Each run starts the counter somewhere else, so two people working at the same moment
    // do not make the same ids.
    static SALT: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    let salt = *SALT.get_or_init(rand::random::<u64>);
    (now << 12) | (COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_add(salt) & 0xfff)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_prefab_keeps_its_layout_wherever_it_is_placed() {
        use crate::objects::{Obj, FLAG_ABSOLUTE, FLAG_UNDERGROUND};
        let mut h = crate::terrain::Heightmap::new(64, 64, 4.0, 10.0);
        for j in 0..64 { for i in 0..64 { h.data[j * 64 + i] = i as f32; } }
        let o = |x, z, yaw, elevation, flags| Obj { x, z, elevation, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags };
        // A crate on the ground and a lamp at a fixed height, 4 m over the ground at the middle.
        // A crate on the ground, a lamp at a fixed height, a cellar door underground.
        let objects = vec![("a.p3d".to_string(), o(100.0, 100.0, 0.0, 0.0, 3 << 16)), ("b.p3d".to_string(), o(110.0, 100.0, 90.0, 26.25 + 4.0, FLAG_ABSOLUTE)), ("c.p3d".to_string(), o(105.0, 100.0, 0.0, -1.0, FLAG_UNDERGROUND | (2 << 16)))];
        let p = Prefab::from_objects(1, "Set".into(), &objects, &h);
        assert_eq!((p.items[0].x, p.items[1].x), (-5.0, 5.0));
        assert_eq!(p.items[0].flags, 0, "no layer");
        assert_eq!((p.items[1].flags, p.items[2].flags), (FLAG_ABSOLUTE, FLAG_UNDERGROUND), "flags but no layer");
        let placed = p.objects_at(200.0, 50.0, 90.0, &h);
        // Turned a quarter: east becomes south, as objects turn.
        assert!((placed[0].1.x - 200.0).abs() < 1e-3 && (placed[0].1.z - 55.0).abs() < 1e-3, "{:?}", placed[0].1);
        assert!((placed[1].1.z - 45.0).abs() < 1e-3);
        assert_eq!(placed[1].1.yaw, 180.0);
        assert!((placed[1].1.elevation - (h.sample(200.0, 50.0) + 4.0)).abs() < 0.01, "{}", placed[1].1.elevation);
        // Placed, each keeps its flags; the cellar door stays underground at its depth.
        assert_eq!((placed[0].1.flags, placed[1].1.flags, placed[2].1.flags), (0, FLAG_ABSOLUTE, FLAG_UNDERGROUND));
        assert_eq!(placed[2].1.elevation, -1.0);
        // In its own group of the library, and folders made there.
        let mut l = Library::default();
        l.prefabs.push(p);
        let f = l.new_library_folder(PREFABS_ROOT, "Camps");
        assert_eq!(l.move_to_library_folder(&f, &[], &[]), 0);
        assert_eq!(l.move_prefabs_to_library_folder(&f, &[1]), 1);
        assert_eq!(l.move_prefabs_to_library_folder(GENERATORS_ROOT, &[1]), 0, "not among the generators");
        l.delete_library_folder(&f);
        assert_eq!(l.prefabs[0].folder, "");
    }

    #[test]
    fn library_folders_hold_their_kind_and_give_it_back_when_deleted() {
        let mut l = Library::default();
        l.generators.push(GeneratorPreset { id: 1, name: "Road".into(), folder: String::new(), kind: built_in_generators()[0].kind.clone() });
        l.objects.push(ObjectPreset { id: 2, name: "Rocks".into(), folder: String::new(), items: Vec::new(), scale_min: 1.0, scale_max: 1.0, random_yaw: true, align: false });
        let roads = l.new_library_folder(GENERATORS_ROOT, "Roads");
        assert_eq!(roads, "#generators/Roads");
        let mine = l.new_library_folder("", "#Mine");
        assert_eq!(mine, "Mine", "no name of a group");
        // A preset does not go among the generators; the top takes both.
        assert_eq!(l.move_to_library_folder(&roads, &[1], &[2]), 1);
        assert_eq!(l.generators[0].folder, "#generators/Roads");
        assert_eq!(l.objects[0].folder, "");
        assert_eq!(l.move_to_library_folder(&mine, &[], &[2]), 1);
        assert_eq!(l.library_home(&l.objects[0].folder.clone(), LibraryItem::Preset), "Mine");
        // The groups are fixed.
        assert!(!l.rename_library_folder(GENERATORS_ROOT, "Gens"));
        l.delete_library_folder(PRESETS_ROOT);
        assert!(l.library_folder_exists(PRESETS_ROOT));
        assert!(l.rename_library_folder(&roads, "Streets"));
        assert_eq!(l.generators[0].folder, "#generators/Streets");
        let inner = l.new_library_folder("Mine", "Inner");
        l.move_to_library_folder(&inner, &[], &[2]);
        l.delete_library_folder("Mine");
        assert!(!l.library_folder_exists(&inner));
        assert_eq!(l.objects[0].folder, "", "back in its group");
        // Into the group again.
        l.move_to_library_folder(GENERATORS_ROOT, &[1], &[]);
        assert_eq!(l.generators[0].folder, "");
        // A folder that is gone shows its things in the group.
        assert_eq!(l.library_home("Gone", LibraryItem::Generator), "");
    }

    #[test]
    fn kits_and_forest_presets_go_into_folders_of_the_presets() {
        let mut l = Library::default();
        let rails = l.new_library_folder(PRESETS_ROOT, "Rails");
        let gens = l.new_library_folder(GENERATORS_ROOT, "Roads");
        let keys = ["kit:Timber-1.dzkit".to_string(), "forest:Pines".to_string()];
        assert_eq!(l.move_homes_to_library_folder(&gens, &keys), 0, "not among the generators");
        assert_eq!(l.move_homes_to_library_folder(&rails, &keys), 2);
        assert_eq!((l.home(&keys[0]), l.home(&keys[1]), l.home("kit:other.dzkit")), ("#presets/Rails", "#presets/Rails", ""));
        // Kept in the library file, and a file without it still loads.
        let back: Library = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back.home(&keys[0]), "#presets/Rails");
        assert!(serde_json::from_str::<Library>("{}").unwrap().homes.is_empty());
        assert!(!serde_json::to_string(&Library::default()).unwrap().contains("homes"));
        // They follow their folder, and go back to the presets with it or when moved there.
        assert!(l.rename_library_folder(&rails, "Tracks"));
        assert_eq!(l.home(&keys[0]), "#presets/Tracks");
        l.move_homes_to_library_folder(PRESETS_ROOT, &keys[..1]);
        assert_eq!(l.home(&keys[0]), "");
        l.delete_library_folder("#presets/Tracks");
        assert_eq!(l.home(&keys[1]), "");
    }

    #[test]
    fn folders_nest_rename_with_what_lies_in_them_and_delete_alone() {
        let mut l = super::Library::default();
        let trees = l.new_folder("", "Trees");
        let birch = l.new_folder(&trees, "Birch");
        assert_eq!(birch, "Trees/Birch");
        assert_eq!(l.new_folder("", "Trees"), "Trees 2");
        l.add_to_folder(&birch, &[r"DZ\plants\tree\t_betula.p3d".to_string()], &[7]);
        l.add_to_folder(&birch, &[r"dz\plants\tree\t_betula.p3d".to_string()], &[7]);
        assert_eq!((l.folder(&birch).unwrap().models.len(), l.folder(&birch).unwrap().presets.len()), (1, 1));
        assert!(l.rename_folder("Trees", "Forest"));
        assert!(l.folder("Forest/Birch").is_some());
        assert!(!l.rename_folder("Forest", "Trees 2"), "the name is taken");
        // A folder named with a path brings the folders above it.
        l.add_to_folder("Rocks/Big", &[], &[1]);
        assert!(l.folder("Rocks").is_some());
        l.delete_folder("Forest");
        assert!(l.folder("Forest/Birch").is_none() && l.folder("Trees 2").is_some());
        assert!(super::in_folder("Rocks/Big", "Rocks") && !super::in_folder("Rocksy", "Rocks"));
    }

    #[test]
    fn shortcuts_lie_in_folders_and_follow_library_folders() {
        let mut l = super::Library::default();
        let rivers = l.new_library_folder(GENERATORS_ROOT, "Rivers");
        let deep = l.new_library_folder(&rivers, "Deep");
        let links = vec![format!("{LINK_LIBRARY}{rivers}"), format!("{LINK_LIBRARY}{deep}"), r"drive:dz\plants".to_string(), "generator:5".to_string()];
        // Favourites at the top of the folders, and the same ones twice only once.
        assert_eq!(l.add_links_to_folder("", &links), 4);
        assert_eq!(l.add_links_to_folder("", &links), 0);
        assert_eq!(l.add_links_to_folder("Fav/Water", &links[..1]), 1);
        assert!(l.folder("Fav").is_some(), "the folders above are made");
        // Renaming a library folder takes the shortcuts to it and into it along.
        assert!(l.rename_library_folder(&rivers, "Streams"));
        assert_eq!(l.folder("").unwrap().links[..2], ["lib:#generators/Streams".to_string(), "lib:#generators/Streams/Deep".to_string()]);
        assert_eq!(l.folder("Fav/Water").unwrap().links, ["lib:#generators/Streams"]);
        // Deleting it takes them away; the others stay.
        l.delete_library_folder("#generators/Streams/Deep");
        assert_eq!(l.folder("").unwrap().links.len(), 3);
        l.forget_link("generator:5");
        l.remove_links_from_folder("", &[r"drive:dz\plants".to_string()]);
        assert_eq!(l.folder("").unwrap().links, ["lib:#generators/Streams"]);
        // Older library files have no shortcuts and still read. Shortcuts are saved as plain
        // text, so a version that does not know a kind of them still reads the file.
        let old: super::Library = serde_json::from_str(r#"{"asset_folders":[{"name":"Trees","models":["a.p3d"],"presets":[3]}]}"#).unwrap();
        assert!(old.folder("Trees").unwrap().links.is_empty());
        let saved = serde_json::to_value(&l).unwrap();
        assert!(saved["asset_folders"].as_array().unwrap().iter().all(|f| f["links"].as_array().unwrap().iter().all(|l| l.is_string())));
    }
    #[test]
    fn a_model_keeps_its_surface_whatever_the_form_of_its_path() {
        let mut l = super::Library::default();
        l.set_surface(r"DZ\plants\tree\t_BetulaPendula_3s.p3d", Some("forest"));
        assert_eq!(l.surface_of(r"\dz\plants\tree\t_betulapendula_3s.p3d"), Some("forest"));
        assert_eq!(l.surface_of("dz/plants/tree/t_betulapendula_3s.p3d"), Some("forest"));
        let back: super::Library = serde_json::from_slice(&serde_json::to_vec(&l).unwrap()).unwrap();
        assert_eq!(back.surface_of(r"dz\plants\tree\t_betulapendula_3s.p3d"), Some("forest"));
        l.set_surface(r"dz\plants\tree\t_betulapendula_3s.p3d", None);
        assert!(l.model_surfaces.is_empty());
    }
    use super::*;

    /// Forest generators saved before trees got their floor by kind keep their forests: without
    /// a ground, or with one without `by_kind`, nothing changes; new generators have it.
    #[test]
    fn old_forest_generators_keep_the_surface_under_their_trees() {
        let old: ForestGen = serde_json::from_str("{}").unwrap();
        assert!(!old.ground.enabled && !old.ground.by_kind);
        let old: ForestGen = serde_json::from_str(r#"{"ground":{"enabled":true,"surface":"grass1"}}"#).unwrap();
        assert!(old.ground.enabled && !old.ground.by_kind && old.ground.surface == "grass1");
        assert!(ForestGen::default().ground.by_kind);
        let back: ForestGen = serde_json::from_str(&serde_json::to_string(&ForestGen::default()).unwrap()).unwrap();
        assert!(back.ground.by_kind);
    }

    #[test]
    fn forest_ground_takes_species_then_library_then_kind_then_its_own() {
        let l = |name: &str, stem: &str| crate::world::SurfaceLayer { name: name.into(), texture: format!(r"dz\surfaces\data\terrain\{stem}_ca.paa"), material: String::new(), color: [0; 3] };
        let layers = vec![l("grass", "cp_grass"), l("spruce", "cp_conifer_common2"), l("dirt", "cp_dirt")];
        let mut lib = Library::default();
        let g = ForestGround { enabled: true, surface: "grass".into(), ..Default::default() };
        let spruce = r"dz\plants\tree\t_piceaabies_3f.p3d";
        assert_eq!(g.layer_for(&layers, &lib, None, spruce), Some(1));
        assert_eq!(g.layer_for(&layers, &lib, None, r"dz\plants\tree\t_piceaabies_1s.p3d"), Some(0));
        assert_eq!(ForestGround { by_kind: false, ..g.clone() }.layer_for(&layers, &lib, None, spruce), Some(0));
        lib.set_surface(spruce, Some(r"dz\surfaces\data\terrain\cp_dirt_ca.paa"));
        assert_eq!(g.layer_for(&layers, &lib, None, spruce), Some(2));
        assert_eq!(g.layer_for(&layers, &lib, Some("grass"), spruce), Some(0));
    }

    #[test]
    fn plants_get_the_floor_of_their_kind_on_request() {
        let l = |name: &str, stem: &str| crate::world::SurfaceLayer { name: name.into(), texture: format!(r"dz\surfaces_bliss\data\terrain\{stem}_ca.paa"), material: format!(r"dz\surfaces_bliss\data\terrain\{stem}.rvmat"), color: [0; 3] };
        let layers = vec![l("grass1", "en_grass1"), l("forest_dec", "en_forest_dec"), l("forest_con", "en_forest_con")];
        let mut lib = Library::default();
        let bush = r"dz\plants\bush\b_corylusavellana_2s.p3d".to_string();
        let stump = r"dz\plants\tree\d_piceaabies_stump.p3d".to_string();
        let grass = r"dz\plants\clutter\c_grass.p3d".to_string();
        lib.set_surface(&bush, Some("conifer_common1"));
        lib.set_surface(&stump, Some("forest_con"));
        let models = vec![bush.clone(), stump.clone(), grass.clone()];
        let floors = crate::plant_ground::kind_floors(&layers, &[], "Enoch");
        assert_eq!(lib.plant_floors_to_replace(&layers, &models, &floors), 1);
        let done = lib.assign_plant_floors(&layers, &models, &floors);
        assert_eq!((done.assigned, done.replaced), (1, 1));
        assert_eq!(lib.surface_of(&bush), Some(r"dz\surfaces_bliss\data\terrain\en_forest_dec_ca.paa"));
        assert_eq!(lib.surface_of(&stump), Some("forest_con"), "one that is right already stays as it is");
        assert_eq!(lib.surface_of(&grass), None);
        let bare = [l("grass1", "en_grass1")];
        let none = lib.clone().assign_plant_floors(&bare, &models, &crate::plant_ground::kind_floors(&bare, &[], "Enoch"));
        assert_eq!(none.missing, vec!["en_forest_dec".to_string(), "en_forest_con".to_string()]);
    }

    /// The button gives all conifers one floor and all other plants another, the one of each
    /// kind the mask uses most, so a tile holds few kinds of forest floor.
    #[test]
    fn plants_get_one_floor_for_conifers_and_one_for_the_others() {
        let l = |name: &str, stem: &str| crate::world::SurfaceLayer { name: name.into(), texture: format!(r"dz\surfaces\data\terrain\{stem}_ca.paa"), material: format!(r"dz\surfaces\data\terrain\{stem}.rvmat"), color: [0; 3] };
        let layers = vec![l("grass", "cp_grass"), l("conifer_common1", "cp_conifer_common1"), l("conifer_moss1", "cp_conifer_moss1"), l("broadleaf_dense1", "cp_broadleaf_dense1"), l("broadleaf_sparse1", "cp_broadleaf_sparse1")];
        let floors = crate::plant_ground::kind_floors(&layers, &[100, 5, 40, 2, 30], "ChernarusPlus");
        assert_eq!((floors.conifer.as_ref().ok(), floors.broadleaf.as_ref().ok()), (Some(&2), Some(&4)));
        let mut lib = Library::default();
        let models: Vec<String> = ["t_PiceaAbies_3f", "t_PinusSylvestris_2f", "t_LarixDecidua_3f", "t_FagusSylvatica_2f", "t_BetulaPendula_3f", "b_CorylusAvellana_2s"].iter().map(|m| format!(r"dz\plants\tree\{m}.p3d")).collect();
        lib.assign_plant_floors(&layers, &models, &floors);
        let got: Vec<Option<usize>> = models.iter().map(|m| lib.surface_of(m).and_then(|s| crate::world::find_surface(&layers, s))).collect();
        assert_eq!(got, vec![Some(2), Some(2), Some(2), Some(4), Some(4), Some(4)]);
    }

    #[test]
    fn library_round_trips_through_a_file() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("sub/library.json");
        let mut l = Library::default();
        l.generators.push(GeneratorPreset { id: new_id(), name: "Pines".into(), folder: "Woods".into(), kind: GeneratorKind::Forest(Box::default()) });
        l.objects.push(ObjectPreset { id: 7, name: "Rocks".into(), folder: String::new(), items: vec![("dz\\a.p3d".into(), 2.0)], scale_min: 0.5, scale_max: 2.0, random_yaw: true, align: false });
        l.save(&p).unwrap();
        let r = Library::load(&p);
        assert_eq!(r.generators[0].name, "Pines");
        assert_eq!(r.objects[0].items[0].1, 2.0);
    }

    #[test]
    fn ids_differ() {
        assert_ne!(new_id(), new_id());
    }

    #[test]
    fn built_ins_cover_every_kind() {
        let names: Vec<&str> = built_in_generators().iter().map(|g| g.kind.type_name()).collect();
        assert_eq!(names.len(), 82);
        assert!(names.contains(&"Village, town, city") && names.contains(&"Group of buildings") && names.contains(&"Summer camp") && names.contains(&"Military base") && names.contains(&"Railway network") && names.contains(&"Airfield") && names.contains(&"Runway") && names.contains(&"Castle") && names.contains(&"Sea ice"));
        assert!(names.contains(&"Biomes") && names.contains(&"Realistic terrain") && names.contains(&"Dam") && names.contains(&"Lakes in hollows") && names.contains(&"Ivy on buildings"));
        assert!(names.contains(&"River") && names.contains(&"Area: Random") && names.contains(&"Terrain shape") && names.contains(&"Line: Nodes Objects") && names.contains(&"Orchard") && names.contains(&"Tree alley") && names.contains(&"Wetland and marsh") && names.contains(&"Roadblock and checkpoint") && names.contains(&"Grid area") && names.contains(&"Trenches") && names.contains(&"Tourist trail") && names.contains(&"Objects on bends") && names.contains(&"Snow on buildings") && names.contains(&"Underground passage") && names.contains(&"Cableway and ski lift"));
    }

    #[test]
    fn power_line_configuration_is_read() {
        let xml = "<PowerlinesConfiguration><Poles><Pole><Name>Tower</Name><Type>-1</Type><ModelAngle>90</ModelAngle><Offset><X>1</X><Y>0</Y><Z>0</Z></Offset><JointLines><JointLine><Joint><Type>In</Type><X>0.5</X><Y>9</Y><Z>-2</Z></Joint><Joint><Type>InOut</Type><X>0</X><Y>9</Y><Z>2</Z></Joint></JointLine></JointLines></Pole></Poles><Wires><Wire><Name>W</Name><Length>50</Length><Height>-0.4</Height><MapDraw>true</MapDraw></Wire></Wires></PowerlinesConfiguration>";
        let g = parse_powerlines(xml, "x").unwrap();
        assert_eq!(g.poles[0].name, "Tower");
        assert_eq!((g.poles[0].kind, g.poles[0].model_angle, g.poles[0].offset[0]), (-1, 90.0, 1.0));
        assert_eq!(g.poles[0].joints.len(), 2);
        assert!(g.poles[0].joints[0].incoming && !g.poles[0].joints[0].outgoing);
        assert!(g.wires[0].main && g.wires[0].length == 50.0 && g.wires[0].height == -0.4);
    }

    #[test]
    fn built_in_objects_are_valid_and_damaged_fences_are_rare() {
        let gens: std::collections::HashSet<u64> = built_in_generators().iter().map(|g| g.id).collect();
        let objs = built_in_objects();
        assert!(!objs.is_empty());
        let mut seen = std::collections::HashSet::new();
        for p in &objs {
            assert!(seen.insert(p.id), "duplicate built-in object id {}", p.id);
            assert!(!gens.contains(&p.id), "id {} collides with built-in generator", p.id);
            assert!(p.is_built_in());
            let cat = p.built_in_category().expect("built-in object has a category");
            assert!(BUILT_IN_OBJECT_CATEGORIES.contains(&cat), "unknown category {cat}");
            assert!(!p.items.is_empty(), "empty preset {}", p.name);
            assert!(p.scale_min > 0.0 && p.scale_max >= p.scale_min, "bad scale in {}", p.name);
            for (m, w) in &p.items {
                assert!(!m.is_empty() && *w > 0.0, "bad item in {}", p.name);
            }
            if cat == "Walls and fences" {
                let total: f32 = p.items.iter().map(|(_, w)| *w).sum();
                let broken: f32 = p.items.iter().filter(|(m, _)| {
                    let s = m.to_ascii_lowercase();
                    s.contains("_d.") || s.contains("_d_") || s.contains("1d_") || s.contains("stoned.") || s.contains("stone2d.") || s.contains("hole")
                }).map(|(_, w)| *w).sum();
                assert!(broken / total <= 0.12, "damaged share too high in {}: {:.1}%", p.name, broken / total * 100.0);
                // Damaged stretches of a fence find these pieces by their names.
                for (m, _) in &p.items {
                    let s = m.to_ascii_lowercase();
                    let damaged = s.contains("_d.") || s.contains("_d_") || s.contains("1d_") || s.contains("stoned.") || s.contains("stone2d.") || s.contains("hole");
                    let copy = p.items.iter().any(|(o, _)| o != m && crate::model_info::is_damaged_copy(m, o));
                    assert_eq!(copy, damaged, "{m} in {}", p.name);
                }
            }
        }
        // Built-in presets resolve through Library::all_objects and Library::find_object.
        let lib = Library::default();
        let first = &objs[0];
        assert_eq!(lib.find_object(first.id).as_ref(), Some(first));
        let set = ObjectSet { preset: Some(first.id), ..Default::default() };
        let resolved = set.resolved(&lib.all_objects());
        assert_eq!(resolved.models, first.items);

        // When P:\dz is mounted locally, every built-in model path must exist on disk.
        let drive = std::path::Path::new(r"P:\dz");
        if drive.is_dir() {
            for p in &objs {
                for (m, _) in &p.items {
                    let full = std::path::Path::new(r"P:\").join(m);
                    assert!(full.is_file(), "missing model in {}: {}", p.name, full.display());
                }
            }
            for pf in built_in_prefabs() {
                assert!(pf.is_built_in() && !pf.items.is_empty());
                assert!(seen.insert(pf.id) && !gens.contains(&pf.id), "duplicate id {}", pf.id);
                for it in &pf.items {
                    let full = std::path::Path::new(r"P:\").join(&it.model);
                    assert!(full.is_file(), "missing prefab model in {}: {}", pf.name, full.display());
                }
            }
        }
    }
}

#[cfg(test)]
mod from_selection_tests {
    use super::*;
    use crate::objects::Obj;

    fn obj(x: f32, z: f32, yaw: f32, scale: f32) -> Obj {
        Obj { x, z, elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale, model: 0, flags: 0 }
    }

    #[test]
    fn a_preset_is_made_from_the_objects_of_the_map() {
        let flat = crate::terrain::Heightmap::new(64, 64, 4.0, 10.0);
        let objects = vec![
            ("dz\\a\\t_pine.p3d".to_string(), obj(10.0, 10.0, 0.0, 0.93)),
            ("dz\\a\\t_pine.p3d".to_string(), obj(20.0, 10.0, 120.0, 1.12)),
            ("dz\\a\\t_birch.p3d".to_string(), obj(30.0, 10.0, 250.0, 1.0)),
        ];
        let p = ObjectPreset::from_objects(5, "Mix".into(), &objects, &flat);
        // Each model as often as it comes, in percent, the most first.
        assert_eq!(p.items, vec![("dz\\a\\t_pine.p3d".to_string(), 66.7), ("dz\\a\\t_birch.p3d".to_string(), 33.3)]);
        assert_eq!((p.scale_min, p.scale_max), (0.9, 1.15));
        assert!(p.random_yaw && !p.align);
        // A fence faces one way, 359 and 1 degrees being the same.
        let fence: Vec<_> = [1.0, 359.0, 0.5].iter().enumerate().map(|(i, y)| ("f.p3d".to_string(), obj(i as f32 * 4.0, 0.0, *y, 1.0))).collect();
        let p = ObjectPreset::from_objects(6, "Fence".into(), &fence, &flat);
        assert!(!p.random_yaw && p.items.len() == 1 && (p.scale_min, p.scale_max) == (1.0, 1.0));
    }

    #[test]
    fn objects_that_lean_with_the_slope_make_a_preset_that_does() {
        let mut slope = crate::terrain::Heightmap::new(64, 64, 4.0, 0.0);
        for j in 0..64 { for i in 0..64 { slope.set(i, j, i as f32 * 1.0); } }
        let leaning: Vec<_> = (0..4).map(|i| {
            let mut o = obj(100.0, 40.0 + i as f32 * 10.0, i as f32 * 80.0, 1.0);
            (o.pitch, o.roll) = crate::gen::slope_angles(&slope, o.x, o.z, o.yaw);
            ("rock.p3d".to_string(), o)
        }).collect();
        assert!(ObjectPreset::from_objects(1, "Rocks".into(), &leaning, &slope).align);
        let upright: Vec<_> = leaning.iter().map(|(m, o)| (m.clone(), Obj { pitch: 0.0, roll: 0.0, ..*o })).collect();
        assert!(!ObjectPreset::from_objects(1, "Rocks".into(), &upright, &slope).align);
    }

    #[test]
    fn a_forest_preset_plants_as_densely_as_the_trees_stand() {
        // 100 trees 10 m apart: 100 m by 100 m with the room round the edge, 100 a hectare.
        let trees: Vec<_> = (0..100).map(|i| {
            let m = if i % 4 == 0 { "dz\\plants\\tree\\t_BetulaPendula_2f.p3d" } else { "dz\\plants\\tree\\t_PiceaAbies_3f.p3d" };
            (m.to_string(), obj((i % 10) as f32 * 10.0, (i / 10) as f32 * 10.0, 0.0, 1.0))
        }).collect();
        let p = forest_preset_from_objects("Grove".into(), &trees).unwrap();
        assert!((p.density_per_ha - 100.0).abs() < 3.0, "{}", p.density_per_ha);
        // By file name, as forest presets name their plants.
        assert_eq!(p.weights, vec![("t_piceaabies_3f".to_string(), 75.0), ("t_betulapendula_2f".to_string(), 25.0)]);
        assert!(forest_preset_from_objects("Two".into(), &trees[..2]).is_none());
    }

    #[test]
    fn seed_mut_and_randomize_work_for_u32_and_u64() {
        let mut paint = GeneratorKind::SurfacePaint { rules: Vec::new(), seed: 3 };
        let mut seed = paint.seed_mut().expect("SurfacePaint has a seed");
        seed.randomize();
        let GeneratorKind::SurfacePaint { seed: s32, .. } = paint else { unreachable!() };
        assert_ne!(s32, 3);

        let mut settlement = GeneratorKind::Settlement(Default::default());
        let before = match &settlement { GeneratorKind::Settlement(g) => g.seed, _ => unreachable!() };
        settlement.seed_mut().expect("Settlement has a seed").randomize();
        let after = match &settlement { GeneratorKind::Settlement(g) => g.seed, _ => unreachable!() };
        assert_ne!(after, before);

        let mut remove = GeneratorKind::Remove(Default::default());
        assert!(remove.seed_mut().is_some());

        let mut erosion = GeneratorKind::Erosion(Default::default());
        assert!(erosion.seed_mut().is_none());
    }
}
