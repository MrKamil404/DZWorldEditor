//! Summer camp generator (pioneer resorts and woodland holiday camps).
//!
//! Built from measurements of all 18 summer camps on Chernarus (`ChernarusPlus.wrp`, 13 camps)
//! and Livonia (`Enoch.wrp`, 5 camps) plus ODOL geometry inspection (`examples/camp_survey.rs`):
//!
//! * `Camp_House_{brown,red,white}.p3d` measures 7.63 × 10.38 m with `doors1` at `Z = -0.85`
//!   behind a 3.7 m covered veranda (`Z = -4.56..-0.85`). Its front is therefore local `-Z`
//!   (yaw + 180°). Cabins stand 14–22 m apart (median 15.9 m) on gentle ground (avg 1.5–2.0°),
//!   verandas facing inward toward the clearing, walkway or sports court.
//! * Two distinct vanilla styles:
//!   - **Chernarus pioneer camps** (`Metalurg`, `Arsenovo`, `Romashka`, `Druzhba`, `Stroytel`,
//!     `Nadezhda`, `Pobeda`): mix brown/red/white cabins 1:1:1; anchor on `village_pub` (canteen,
//!     8/13 camps) and `village_healthcare` (clinic, 5/13); enter through `wall_gate_camp`
//!     (7.73 m wide, joined directly to 5 m `wall_fen1_5` segments at ±6.37 m) with a
//!     `sign_camp_*` board 5–15 m ahead; feature `misc_woodtable_outdoor` + `misc_sunshade`
//!     paired at `(0, 0)`, `misc_noticeboard1/2` + `sign_decal_campschedule`, `misc_well_pump_blue`,
//!     `path_panels`/`path_panels_damaged` walkways, and `asf3`/`mud` access roads.
//!   - **Livonia woodland camps** (`Lawenda`, `Pionier`, `Tymianka`, `Rumianek`, `Potoki`): use a
//!     uniform cabin color per camp (all brown or all white); rustic timber shelters
//!     (`slum_roof5`, `slum_house5/3/6`); `misc_table_large` flanked by two `misc_bench6` at
//!     `(±0.95, 0, ±90°)`; campfire rings of 4–5 `misc_bench5` around a scorched decal; timber
//!     log decks/steps (`misc_timbers_log*`); wooden fences (`wall_vilvar2_4` / `wall_fen3_8`)
//!     often left partly open to the forest; and `mudenoch`/`path_dirt` tracks.
//! * Half of all vanilla camps include a sports court built from 5 m `misc_football_line`
//!   segments: either a 9 × 18 m volleyball court with two `wall_fen1_5_pole` net posts and
//!   sideline benches (`Metalurg`, `Pionier`, `Rumianek`) or a mini-football pitch with two
//!   `misc_football_gate` goals and center circle (`Lawenda`, `Romashka`).
//! * Per-cabin lamps (`power_pole_wood1_lamp` / `lamp_harbour`) sit beside the veranda corner
//!   at local `(-4.2, -2.6)`.
use crate::footprint::{Footprint, Point};
use crate::gen::{self, InlandWater, RouteRequest};
use crate::library::{FenceGen, FenceOpening, ObjectPreset, OpeningKind, Prefab};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::town::{Area, Clearing, KeptSurfaces, Town, TownPaint, TownRoad};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};

// ---------------------------------------------------------------- vanilla model catalog

const CABIN_BROWN: &str = r"dz\structures\specific\camps\camp_house_brown.p3d";
const CABIN_RED: &str = r"dz\structures\specific\camps\camp_house_red.p3d";
const CABIN_WHITE: &str = r"dz\structures\specific\camps\camp_house_white.p3d";

const VILLAGE_PUB: &str = r"dz\structures\residential\houses\village_pub.p3d";
const VILLAGE_CLINIC: &str = r"dz\structures\residential\medical\village_healthcare.p3d";
const GUARDHOUSE: &str = r"dz\structures\industrial\houses\guardhouse.p3d";
const SLUM_ROOF5: &str = r"dz\structures_bliss\residential\slums\slum_roof5.p3d";
const SLUM_HOUSE5: &str = r"dz\structures_bliss\residential\slums\slum_house5.p3d";
const SLUM_HOUSE3: &str = r"dz\structures_bliss\residential\slums\slum_house3.p3d";

const WALL_GATE_CAMP: &str = r"dz\structures\walls\wall_gate_camp.p3d";
const WALL_GATE_FEN3: &str = r"dz\structures_bliss\walls\wall_gate_fen3.p3d";
const WALL_FEN1_5: &str = r"dz\structures\walls\wall_fen1_5.p3d";
const WALL_FEN1_5_HOLE: &str = r"dz\structures\walls\wall_fen1_5_hole.p3d";
const WALL_FEN1_5_POLE: &str = r"dz\structures\walls\wall_fen1_5_pole.p3d";
const WALL_VILVAR2_4: &str = r"dz\structures\walls\wall_vilvar2_4.p3d";
const WALL_VILVAR2_4_D: &str = r"dz\structures\walls\wall_vilvar2_4_d.p3d";
const WALL_VILVAR2_POLE: &str = r"dz\structures\walls\wall_vilvar2_pole.p3d";
const WALL_GARBCONT: &str = r"dz\structures\walls\wall_garbcont.p3d";
const WALL_GARBCONT_CORNER: &str = r"dz\structures\walls\wall_garbcont_corner.p3d";

const CAMP_SIGNS: [&str; 10] = [
    r"dz\structures\signs\misc\sign_camp_pioneer.p3d",
    r"dz\structures\signs\misc\sign_camp_arsenevo.p3d",
    r"dz\structures\signs\misc\sign_camp_builder.p3d",
    r"dz\structures\signs\misc\sign_camp_camomile.p3d",
    r"dz\structures\signs\misc\sign_camp_comet.p3d",
    r"dz\structures\signs\misc\sign_camp_friendship.p3d",
    r"dz\structures\signs\misc\sign_camp_hope.p3d",
    r"dz\structures\signs\misc\sign_camp_prchernarus.p3d",
    r"dz\structures\signs\misc\sign_camp_scholar.p3d",
    r"dz\structures\signs\misc\sign_camp_victory.p3d",
];
const SIGN_SCHEDULE: &str = r"dz\structures\signs\misc\sign_decal_campschedule.p3d";

const TABLE_OUTDOOR: &str = r"dz\structures\residential\misc\misc_woodtable_outdoor.p3d";
const SUNSHADE: &str = r"dz\structures\residential\misc\misc_sunshade.p3d";
const TABLE_LARGE: &str = r"dz\structures_bliss\residential\misc\misc_table_large.p3d";
const BENCH2: &str = r"dz\structures\residential\misc\misc_bench2.p3d";
const BENCH3: &str = r"dz\structures\residential\misc\misc_bench3.p3d";
const BENCH5: &str = r"dz\structures\residential\misc\misc_bench5.p3d";
const BENCH6: &str = r"dz\structures_bliss\residential\misc\misc_bench6.p3d";
const BENCH9: &str = r"dz\structures_bliss\residential\misc\misc_bench9.p3d";
const NOTICE1: &str = r"dz\structures\residential\misc\misc_noticeboard1.p3d";
const NOTICE2: &str = r"dz\structures\residential\misc\misc_noticeboard2.p3d";
const WATER_PUMP: &str = r"dz\structures\residential\misc\misc_well_pump_blue.p3d";
const TOILET_MOBILE: &str = r"dz\structures\residential\misc\misc_toilet_mobile.p3d";
const TOILET_DRY: &str = r"dz\structures\residential\misc\misc_toilet_dry.p3d";
const SHED_M1: &str = r"dz\structures\residential\sheds\shed_m1.p3d";
const SHED_W2: &str = r"dz\structures\residential\sheds\shed_w2.p3d";

const FOOTBALL_LINE: &str = r"dz\structures\residential\misc\misc_football_line.p3d";
const FOOTBALL_CORNER: &str = r"dz\structures\residential\misc\misc_football_line_corner.p3d";
const FOOTBALL_HCIRCLE: &str = r"dz\structures\residential\misc\misc_football_line_hcircle.p3d";
const FOOTBALL_GATE: &str = r"dz\structures\residential\misc\misc_football_gate.p3d";

const PATH_PANEL: &str = r"dz\structures\roads\panels\path_panels.p3d";
const PATH_PANEL_DAM: &str = r"dz\structures\roads\panels\path_panels_damaged.p3d";
const PATH_DIRT: &str = r"dz\structures\roads\parts\path_dirt_30.p3d";

const POLE_LAMP: &str = r"dz\structures\industrial\power\power_pole_wood1_lamp.p3d";
const LAMP_CITY1: &str = r"dz\structures\residential\misc\lamp_city1.p3d";
const LAMP_HARBOUR: &str = r"dz\structures_bliss\residential\misc\lamp_harbour.p3d";

const GARBAGE_BIN: &str = r"dz\structures\residential\misc\garbage_bin.p3d";
const GARBAGE_CONT: &str = r"dz\structures\residential\misc\garbage_container.p3d";
const GARBAGE_CONT_PLASTIC: &str = r"dz\structures\residential\misc\garbage_container_plastic.p3d";
const GARBAGE_CONT2_CLOSED: &str = r"dz\structures_bliss\residential\misc\garbage_container2_closed.p3d";
const GARBAGE_CONT2_OPEN: &str = r"dz\structures_bliss\residential\misc\garbage_container2_open.p3d";
const GARBAGE_GROUND: &str = r"dz\structures\residential\misc\garbage_groundsq_5m.p3d";
const WOODPILE1: &str = r"dz\structures\industrial\misc\misc_woodpile_forest1.p3d";
const WOODPILE2: &str = r"dz\structures\industrial\misc\misc_woodpile_forest2.p3d";
const WOODBLOCK: &str = r"dz\structures\residential\misc\misc_woodblock.p3d";
const BOX_WOODEN: &str = r"dz\structures\residential\misc\misc_boxwooden.p3d";
const BOUNDARY_STONE: &str = r"dz\structures\residential\misc\misc_boundarystone_plastic.p3d";
const SCORCH_DECAL: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small2.p3d";
const WRECK_DECAL: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small1.p3d";
const TIMBER_LOG4: &str = r"dz\structures\industrial\misc\misc_timbers_log4.p3d";

const WRECKS: [&str; 6] = [
    r"dz\structures\wrecks\vehicles\wreck_sed01_aban1_white.p3d",
    r"dz\structures\wrecks\vehicles\wreck_sed01_aban2_black.p3d",
    r"dz\structures\wrecks\vehicles\wreck_hb01_aban1_blue.p3d",
    r"dz\structures\wrecks\vehicles\wreck_hb02_aban1_red.p3d",
    r"dz\structures\wrecks\vehicles\wreck_sed02_aban1_yellow.p3d",
    r"dz\structures\wrecks\vehicles\wreck_uaz.p3d",
];

const TREES_CHERNO: [&str; 5] = [
    r"dz\plants\tree\t_betulapendula_1s.p3d",
    r"dz\plants\tree\t_fagussylvatica_2s.p3d",
    r"dz\plants\tree\t_piceaabies_1s.p3d",
    r"dz\plants\tree\t_piceaabies_2s.p3d",
    r"dz\plants\tree\t_quercusrobur_2sc.p3d",
];
const TREES_LIVONIA: [&str; 5] = [
    r"dz\plants_bliss\tree\t_fagussylvatica_2s_summer.p3d",
    r"dz\plants_bliss\tree\t_piceaabies_1s_summer.p3d",
    r"dz\plants_bliss\tree\t_piceaabies_2s_summer.p3d",
    r"dz\plants_bliss\tree\t_larixdecidua_1s_summer.p3d",
    r"dz\plants_bliss\tree\t_betulapendulae_3s_summer.p3d",
];
const BUSHES_CHERNO: [&str; 4] = [
    r"dz\plants\bush\b_prunusspinosa_1s.p3d",
    r"dz\plants\bush\b_prunusspinosa_2s.p3d",
    r"dz\plants\bush\b_corylusavellana_2s.p3d",
    r"dz\plants\bush\b_rosacanina_2s.p3d",
];
const BUSHES_LIVONIA: [&str; 3] = [
    r"dz\plants_bliss\bush\b_corylusheterophylla_1s_summer.p3d",
    r"dz\plants_bliss\bush\b_corylusheterophylla_2s_summer.p3d",
    r"dz\plants_bliss\bush\b_rosacanina_2s_summer.p3d",
];

// ---------------------------------------------------------------- settings

/// Regional architecture and prop palette of the camp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampStyle {
    /// Rustic woodland camp like on Livonia (`Lawenda`, `Pionier`, `Rumianek`).
    Livonia,
    /// Pioneer holiday camp like on Chernarus (`Metalurg`, `Arsenovo`, `Romashka`).
    #[default]
    #[serde(other)]
    Chernarus,
}

impl CampStyle {
    pub const ALL: [CampStyle; 2] = [CampStyle::Chernarus, CampStyle::Livonia];
    pub fn name(self) -> &'static str {
        match self {
            CampStyle::Chernarus => "Chernarus pioneer",
            CampStyle::Livonia => "Livonia woodland",
        }
    }
}

/// Overall arrangement of cabins and central yard.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampLayout {
    /// Loose asymmetric clusters of cabins tucked along an irregular forest clearing (`Romashka`, `Arsenovo`).
    Clearing,
    /// Two asymmetric gently curving flanks along a bending spine (`Metalurg`, `Pionier`).
    CurvedValley,
    /// Broken organic horseshoe opening toward the entrance and main buildings.
    Courtyard,
    /// Two angled cabin wings framing a central sports pitch or lawn (`Lawenda`, `Rumianek`).
    LShape,
    /// Two separate woodland glades joined by a winding camp path (`Arsenovo`, `Stroytel`).
    TwoGlades,
    /// Chooses a distinct camp layout from the seed.
    #[default]
    #[serde(other)]
    Auto,
}

impl CampLayout {
    pub const ALL: [CampLayout; 6] = [
        CampLayout::Auto,
        CampLayout::Clearing,
        CampLayout::CurvedValley,
        CampLayout::Courtyard,
        CampLayout::LShape,
        CampLayout::TwoGlades,
    ];
    pub fn name(self) -> &'static str {
        match self {
            CampLayout::Auto => "Automatic",
            CampLayout::Clearing => "Forest clearing",
            CampLayout::CurvedValley => "Curved promenade",
            CampLayout::Courtyard => "Organic horseshoe",
            CampLayout::LShape => "L-shape by pitch",
            CampLayout::TwoGlades => "Twin glades",
        }
    }
}

/// Sports court placed inside or beside the camp.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampSport {
    None,
    Volleyball,
    Football,
    /// Volleyball on small and medium camps, mini-football or volleyball on large camps.
    #[default]
    #[serde(other)]
    Auto,
}

impl CampSport {
    pub const ALL: [CampSport; 4] = [CampSport::Auto, CampSport::Volleyball, CampSport::Football, CampSport::None];
    pub fn name(self) -> &'static str {
        match self {
            CampSport::Auto => "Automatic",
            CampSport::Volleyball => "Volleyball court",
            CampSport::Football => "Football pitch",
            CampSport::None => "None",
        }
    }
}

/// Optional library `Prefab` overrides for individual summer camp element groups
/// (plus `ObjectPreset` or `Prefab` override for the perimeter fence).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampPresets {
    pub cabins: Option<u64>,
    pub canteen: Option<u64>,
    pub clinic: Option<u64>,
    pub sport: Option<u64>,
    pub campfire: Option<u64>,
    pub details: Option<u64>,
    pub perimeter_fence: Option<u64>,
    #[serde(skip)] pub resolved_cabins: Option<Prefab>,
    #[serde(skip)] pub resolved_canteen: Option<Prefab>,
    #[serde(skip)] pub resolved_clinic: Option<Prefab>,
    #[serde(skip)] pub resolved_sport: Option<Prefab>,
    #[serde(skip)] pub resolved_campfire: Option<Prefab>,
    #[serde(skip)] pub resolved_details: Option<Prefab>,
    #[serde(skip)] pub resolved_fence: Vec<(String, f32)>,
}

impl CampPresets {
    pub fn count(&self) -> usize {
        [
            self.cabins,
            self.canteen,
            self.clinic,
            self.sport,
            self.campfire,
            self.details,
            self.perimeter_fence,
        ]
        .into_iter()
        .flatten()
        .count()
    }

    pub fn resolve_prefabs(&mut self, prefabs: &[Prefab], obj_presets: &[ObjectPreset]) {
        let lookup = |id: Option<u64>| -> Option<Prefab> {
            let id = id?;
            prefabs.iter().find(|p| p.id == id && !p.items.is_empty()).cloned()
        };
        self.resolved_cabins = lookup(self.cabins);
        self.resolved_canteen = lookup(self.canteen);
        self.resolved_clinic = lookup(self.clinic);
        self.resolved_sport = lookup(self.sport);
        self.resolved_campfire = lookup(self.campfire);
        self.resolved_details = lookup(self.details);
        self.resolved_fence = self
            .perimeter_fence
            .and_then(|id| {
                obj_presets
                    .iter()
                    .find(|p| p.id == id)
                    .map(|p| p.items.iter().filter(|(m, w)| !m.is_empty() && *w > 0.0).cloned().collect::<Vec<_>>())
                    .or_else(|| {
                        prefabs.iter().find(|p| p.id == id).map(|p| {
                            p.items
                                .iter()
                                .filter(|i| !i.model.is_empty())
                                .map(|i| (i.model.clone(), 1.0))
                                .collect::<Vec<_>>()
                        })
                    })
            })
            .unwrap_or_default();
    }
}

/// Settings for the summer camp generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CampGen {
    pub seed: u64,
    pub style: CampStyle,
    pub layout: CampLayout,
    /// Metres from the centre to the outer limit when placed at a point.
    pub radius: f32,
    /// Target number of wooden holiday cabins (`Camp_House_*`).
    pub cabins: u32,
    /// Typical distance between neighbouring cabins, in metres (vanilla median: 15.9 m).
    pub spacing: f32,
    /// How irregular and hand-placed the camp feels, 0..1 (0 orderly, 1 wild woodland clearing).
    pub organic: f32,
    /// Direction the entrance faces in degrees from north; `None` faces a nearby road or random.
    pub heading: Option<f32>,
    /// Main canteen / dining hall (`village_pub` on Chernarus, timber shelters on Livonia).
    pub canteen: bool,
    /// Camp medical clinic (`village_healthcare` on Chernarus, cabin/hut on Livonia).
    pub clinic: bool,
    /// Volleyball court or mini-football pitch.
    pub sport: CampSport,
    /// Central campfire gathering ring with inward-facing benches and firewood.
    pub campfire: bool,
    /// Outdoor dining terrace (tables + sunshades on Chernarus; large tables + benches on Livonia).
    pub picnic_terrace: bool,
    /// Irregular perimeter fence with camp archway gate and name sign.
    pub fence: bool,
    /// Extra gap between perimeter fence segments in metres (negative overlaps panels).
    #[serde(default)]
    pub fence_spacing: f32,
    /// Share of non-gate perimeter sides left open to the forest, 0..1.
    pub fence_open: f32,
    /// Access road from the gate to the nearest road on the map (or curving out into the woods).
    pub road: bool,
    /// Road type of the access road (`asf3`, `mud`, `mudenoch`, ...).
    pub road_family: String,
    /// How far, in metres, the access road looks for an existing road to join; 0 for no joining.
    pub link_road: f32,
    /// Curving internal walkways (`path_panels` on Chernarus, dirt tracks on Livonia).
    pub paths: bool,
    /// Density of lived-in details: lamps, benches, toilets, pump, noticeboards, woodpiles, wrecks.
    pub details: f32,
    /// Native shade trees and bushes kept in unused pockets inside the camp, 0..1.
    pub trees: f32,
    /// Steepest ground a building is placed on, in degrees.
    pub max_slope: f32,
    /// Levels the ground under cabins, main buildings and the sports court.
    pub flatten: bool,
    /// Clears existing plants inside the camp footprint before building.
    pub clear: bool,
    /// Paints camp grass, dirt yards/paths and entrance gravel.
    pub paint: bool,
    /// Surface overrides; empty picks a matching layer of the map automatically.
    pub yard_surface: String,
    pub path_surface: String,
    pub parking_surface: String,
    #[serde(default)]
    pub presets: CampPresets,
    /// Fitted perimeter polygon computed on the last build so outlines match expanded prefabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fitted_perimeter: Vec<Point>,
}

impl Default for CampGen {
    fn default() -> Self {
        Self::preset(CampStyle::Chernarus)
    }
}

impl CampGen {
    pub fn preset(style: CampStyle) -> Self {
        match style {
            CampStyle::Chernarus => Self {
                seed: 1,
                style,
                layout: CampLayout::Auto,
                radius: 90.0,
                cabins: 8,
                spacing: 15.5,
                organic: 0.72,
                heading: None,
                canteen: true,
                clinic: true,
                sport: CampSport::Auto,
                campfire: true,
                picnic_terrace: true,
                fence: true,
                fence_spacing: 0.0,
                fence_open: 0.0,
                road: true,
                road_family: "asf3".into(),
                link_road: 180.0,
                paths: true,
                details: 0.85,
                trees: 0.65,
                max_slope: 12.0,
                flatten: true,
                clear: true,
                paint: true,
                yard_surface: String::new(),
                path_surface: String::new(),
                parking_surface: String::new(),
                presets: CampPresets::default(),
                fitted_perimeter: Vec::new(),
            },
            CampStyle::Livonia => Self {
                seed: 1,
                style,
                layout: CampLayout::Auto,
                radius: 85.0,
                cabins: 6,
                spacing: 15.0,
                organic: 0.78,
                heading: None,
                canteen: true,
                clinic: false,
                sport: CampSport::Auto,
                campfire: true,
                picnic_terrace: true,
                fence: true,
                fence_spacing: 0.0,
                fence_open: 0.35,
                road: true,
                road_family: "mud".into(),
                link_road: 180.0,
                paths: true,
                details: 0.85,
                trees: 0.75,
                max_slope: 13.0,
                flatten: true,
                clear: true,
                paint: true,
                yard_surface: String::new(),
                path_surface: String::new(),
                parking_surface: String::new(),
                presets: CampPresets::default(),
                fitted_perimeter: Vec::new(),
            },
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        Some(match self.style {
            CampStyle::Chernarus => CABIN_RED.to_string(),
            CampStyle::Livonia => CABIN_BROWN.to_string(),
        })
    }
}

// ---------------------------------------------------------------- geometry & placement helper

/// Converts a world-space facing direction `(dx, dz)` into DayZ yaw so that the object's
/// local `-Z` axis (front of `Camp_House_*`, `Village_Pub`, `Slum_House5`, toilets) points
/// along `(dx, dz)`.
fn yaw_for_south_front(dx: f32, dz: f32) -> f32 {
    (-dx).atan2(-dz).to_degrees()
}

/// Yaw so that local `+Z` points along `(dx, dz)`.
fn yaw_for_north_front(dx: f32, dz: f32) -> f32 {
    dx.atan2(dz).to_degrees()
}

/// Yaw so that local `+X` (front of `Village_HealthCare`) points along `(dx, dz)`.
fn yaw_for_east_front(dx: f32, dz: f32) -> f32 {
    (-dz).atan2(dx).to_degrees()
}

fn to_world_vec(lx: f32, lz: f32, yaw_deg: f32) -> Point {
    let (s, c) = yaw_deg.to_radians().sin_cos();
    // DayZ local +X = (cos, -sin), local +Z = (sin, cos)
    [lx * c + lz * s, -lx * s + lz * c]
}

fn terrain_slope_deg(w: &World, p: Point) -> f32 {
    let n = w.height.normal(p[0], p[1]);
    n[1].clamp(-1.0, 1.0).acos().to_degrees()
}

/// Maximum slope sampled at centre + 4 corners of `foot`.
fn footprint_slope_deg(w: &World, foot: &Footprint) -> f32 {
    let mut best = terrain_slope_deg(w, foot.centre);
    for c in foot.corners() {
        best = best.max(terrain_slope_deg(w, c));
    }
    best
}

/// Convex hull (Andrew's monotone chain) in CCW order.
pub(crate) fn convex_hull(mut pts: Vec<Point>) -> Vec<Point> {
    if pts.len() < 3 {
        return pts;
    }
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let cross = |o: Point, a: Point, b: Point| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lo: Vec<Point> = Vec::new();
    for &p in &pts {
        while lo.len() >= 2 && cross(lo[lo.len() - 2], lo[lo.len() - 1], p) <= 0.0 {
            lo.pop();
        }
        lo.push(p);
    }
    let mut hi: Vec<Point> = Vec::new();
    for &p in pts.iter().rev() {
        while hi.len() >= 2 && cross(hi[hi.len() - 2], hi[hi.len() - 1], p) <= 0.0 {
            hi.pop();
        }
        hi.push(p);
    }
    lo.pop();
    hi.pop();
    lo.extend(hi);
    lo
}

/// Simplifies consecutive vertices closer than `min_edge` so fence edges stay clean and natural.
pub(crate) fn simplify_hull(poly: &[Point], min_edge: f32) -> Vec<Point> {
    if poly.len() <= 4 {
        return poly.to_vec();
    }
    let mut out = Vec::with_capacity(poly.len());
    for &p in poly {
        if out.last().is_none_or(|q: &Point| (p[0] - q[0]).hypot(p[1] - q[1]) >= min_edge) {
            out.push(p);
        }
    }
    if out.len() > 3 {
        let (first, last) = (out[0], *out.last().unwrap());
        if (first[0] - last[0]).hypot(first[1] - last[1]) < min_edge * 0.7 {
            out.pop();
        }
    }
    out
}

fn polygon_centroid(poly: &[Point]) -> Point {
    if poly.is_empty() {
        return [0.0, 0.0];
    }
    let n = poly.len() as f32;
    poly.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n])
}

fn offset_polygon(poly: &[Point], by: f32) -> Vec<Point> {
    let c = polygon_centroid(poly);
    poly.iter()
        .map(|&p| {
            let (dx, dz) = (p[0] - c[0], p[1] - c[1]);
            let d = dx.hypot(dz).max(1e-4);
            [p[0] + dx / d * by, p[1] + dz / d * by]
        })
        .collect()
}

fn strip_polygon(a: Point, b: Point, half_w: f32) -> Vec<Point> {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let d = dx.hypot(dz).max(1e-4);
    let (nx, nz) = (-dz / d * half_w, dx / d * half_w);
    vec![[a[0] + nx, a[1] + nz], [b[0] + nx, b[1] + nz], [b[0] - nx, b[1] - nz], [a[0] - nx, a[1] - nz]]
}

fn circle_polygon(c: Point, r: f32, sides: usize) -> Vec<Point> {
    (0..sides)
        .map(|k| {
            let a = k as f32 / sides as f32 * TAU;
            [c[0] + a.cos() * r, c[1] + a.sin() * r]
        })
        .collect()
}

/// Finds the nearest point on any existing road of `w` within `max_dist` of `origin`.
fn nearest_existing_road(w: &World, origin: Point, max_dist: f32) -> Option<(Point, f32)> {
    let mut best: Option<(Point, f32)> = None;
    for r in w.road_lines() {
        for seg in r.line.windows(2) {
            let (d, t) = crate::footprint::to_segment(origin, seg[0], seg[1]);
            if d <= max_dist && best.is_none_or(|b| d < b.1) {
                let q = [seg[0][0] + (seg[1][0] - seg[0][0]) * t, seg[0][1] + (seg[1][1] - seg[0][1]) * t];
                best = Some((q, d));
            }
        }
    }
    best
}

/// Picks the best available road family in `catalog` matching the desired `pref`.
fn pick_road_family(catalog: &[CatalogPart], pref: &str, livonia: bool) -> Option<String> {
    if catalog.is_empty() {
        return None;
    }
    let has = |name: &str| catalog.iter().any(|c| c.family.eq_ignore_ascii_case(name));
    if !pref.trim().is_empty() && has(pref.trim()) {
        return catalog.iter().find(|c| c.family.eq_ignore_ascii_case(pref.trim())).map(|c| c.family.clone());
    }
    let fallbacks: &[&str] = if livonia {
        &["mudenoch", "mud", "gravenoch", "grav", "asf3enoch", "asf3", "asf2enoch", "asf2"]
    } else {
        &["asf3", "mud", "grav", "asf2", "asf3enoch", "mudenoch"]
    };
    for f in fallbacks {
        if let Some(c) = catalog.iter().find(|c| c.family.eq_ignore_ascii_case(f)) {
            return Some(c.family.clone());
        }
    }
    Some(catalog[0].family.clone())
}

// ---------------------------------------------------------------- builder state

struct CampBuilder<'a> {
    w: &'a mut World,
    db: &'a ModelDb,
    area: &'a Area,
    g: &'a CampGen,
    water: InlandWater,
    /// Occupied solid footprints (existing map structures + newly placed buildings/props).
    solids: Vec<Footprint>,
    /// Footprints of objects placed by this camp (used to compute the organic perimeter hull).
    camp_boxes: Vec<Footprint>,
    /// Output container shared with `town::put`.
    out: Town,
    /// Polygons painted as dirt/path surface (central yard, paths, campfire, service nook).
    dirt_polys: Vec<Vec<Point>>,
    /// Polygons painted as gravel/parking surface.
    parking_polys: Vec<Vec<Point>>,
    /// Centre-lines cleared of trees/bushes.
    clear_lines: Vec<(Vec<Point>, f32)>,
}

struct PlacedPose {
    pos: Point,
    yaw: f32,
    local: Point,
    foot: Footprint,
}

impl<'a> CampBuilder<'a> {
    fn new(w: &'a mut World, db: &'a ModelDb, area: &'a Area, g: &'a CampGen) -> Self {
        let water = InlandWater::of(w, db);
        let mut solids = Vec::new();
        let r = area.radius + 50.0;
        let [cx, cz] = area.centre;
        // Read existing non-plant objects in the area so we never build on top of them.
        w.objects.for_each_in(cx - r, cz - r, cx + r, cz + r, |_, o| {
            let p = w.objects.model_path(o);
            if !crate::check::is_plant(p) && !crate::objects::is_water_model(p) {
                let info = db.get(p);
                let (hx, hz) = info.footprint();
                if hx.max(hz) > 0.3 {
                    solids.push(Footprint::of(o, &info));
                }
            }
        });
        Self {
            w,
            db,
            area,
            g,
            water,
            solids,
            camp_boxes: Vec::new(),
            out: Town::default(),
            dirt_polys: Vec::new(),
            parking_polys: Vec::new(),
            clear_lines: Vec::new(),
        }
    }

    fn model_half(&self, model: &str, fallback: [f32; 2]) -> [f32; 2] {
        let info = self.db.get(model);
        if info.known {
            let (hx, hz) = info.footprint();
            [hx, hz]
        } else {
            fallback
        }
    }

    fn on_dry_land(&self, p: Point) -> bool {
        let sz = self.w.meta.size_m();
        if p[0] < 8.0 || p[1] < 8.0 || p[0] > sz - 8.0 || p[1] > sz - 8.0 {
            return false;
        }
        if self.w.height.sample(p[0], p[1]) <= self.w.meta.sea_level + 0.5 {
            return false;
        }
        !self.water.contains(p[0], p[1])
    }

    fn in_bounds(&self, foot: &Footprint) -> bool {
        if !self.area.contains(foot.centre) {
            return false;
        }
        if !self.area.outlines.is_empty() {
            // For user-drawn polygons, keep every corner inside the polygon.
            for c in foot.corners() {
                if !self.area.contains(c) {
                    return false;
                }
            }
        }
        self.on_dry_land(foot.centre) && foot.corners().iter().all(|&c| self.on_dry_land(c))
    }

    fn fits_solid(&self, foot: &Footprint, gap: f32) -> bool {
        self.solids.iter().all(|s| s.gap(foot) >= gap)
    }

    fn place_obj(&mut self, model: &str, pos: Point, yaw: f32, fallback_half: [f32; 2], solid: bool, in_hull: bool, pad: bool) -> usize {
        let mid = self.w.objects.intern(model);
        let obj = Obj { x: pos[0], z: pos[1], elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: mid, flags: 0 };
        let idx = self.out.objects.len();
        self.out.objects.push(obj);
        let info = self.db.get(model);
        let foot = if info.known {
            Footprint::of(&obj, &info)
        } else {
            Footprint::new(pos, yaw, fallback_half)
        };
        if solid {
            self.solids.push(foot);
        }
        if in_hull {
            self.camp_boxes.push(foot);
        }
        if pad && self.g.flatten {
            self.out.pads.push((idx, [foot.half[0], foot.half[1]]));
        }
        idx
    }

    fn prefab_local_bounds(&self, prefab: &Prefab) -> ([f32; 2], [f32; 2]) {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for item in &prefab.items {
            let info = self.db.get(&item.model);
            let sc = if item.scale > 0.01 { item.scale } else { 1.0 };
            let (hx, hz) = if info.known {
                ((info.max[0] - info.min[0]).abs() * 0.5 * sc, (info.max[2] - info.min[2]).abs() * 0.5 * sc)
            } else {
                (3.0 * sc, 3.0 * sc)
            };
            let (sy, cy) = item.yaw.to_radians().sin_cos();
            let ex = (cy * hx).abs() + (sy * hz).abs();
            let ez = (sy * hx).abs() + (cy * hz).abs();
            lo[0] = lo[0].min(item.x - ex);
            hi[0] = hi[0].max(item.x + ex);
            lo[1] = lo[1].min(item.z - ez);
            hi[1] = hi[1].max(item.z + ez);
        }
        if lo[0] > hi[0] {
            return ([-4.0, -4.0], [4.0, 4.0]);
        }
        (lo, hi)
    }

    /// Places a custom library prefab near `pref_local`, expanding beyond the initial camp radius
    /// when `allow_expand` is true so arbitrarily large prefabs never overlap anything.
    #[allow(clippy::too_many_arguments)]
    fn place_prefab(
        &mut self,
        prefab: &Prefab,
        origin: Point,
        camp_yaw: f32,
        pref_local: Point,
        base_local_yaw: f32,
        gap: f32,
        allow_expand: bool,
        pad: bool,
    ) -> Option<PlacedPose> {
        let (lo, hi) = self.prefab_local_bounds(prefab);
        let half = [((hi[0] - lo[0]) * 0.5).max(1.5), ((hi[1] - lo[1]) * 0.5).max(1.5)];
        let mid_l = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let yaw = base_local_yaw + camp_yaw;
        let (sy, cy) = yaw.to_radians().sin_cos();
        let step = (half[0].max(half[1]) + gap + 4.0).max(8.0);
        let max_rings = if allow_expand { 12 } else { 4 };

        let mut chosen: Option<(Point, Point, Footprint)> = None;
        'search: for ring in 0..=max_rings {
            let count = if ring == 0 { 1 } else { 12 };
            let r = ring as f32 * step;
            for k in 0..count {
                let a = k as f32 * TAU / count as f32;
                let local = [pref_local[0] + a.cos() * r, pref_local[1] + a.sin() * r];
                let off = to_world_vec(local[0], local[1], camp_yaw);
                let pos = [origin[0] + off[0], origin[1] + off[1]];
                let fc = [pos[0] + mid_l[0] * cy + mid_l[1] * sy, pos[1] - mid_l[0] * sy + mid_l[1] * cy];
                let foot = Footprint::new(fc, yaw, half);
                if !self.on_dry_land(fc) || !foot.corners().iter().all(|&c| self.on_dry_land(c)) {
                    continue;
                }
                if !allow_expand && !self.in_bounds(&foot) {
                    continue;
                }
                if !self.fits_solid(&foot, gap) {
                    continue;
                }
                if ring < max_rings - 2 && footprint_slope_deg(self.w, &foot) > self.g.max_slope {
                    continue;
                }
                chosen = Some((pos, local, foot));
                break 'search;
            }
        }
        let (pos, local, foot) = chosen?;
        let objs = prefab.objects_at(pos[0], pos[1], yaw, &self.w.height);
        let mut first_idx = None;
        for (model, mut o) in objs {
            o.model = self.w.objects.intern(&model);
            let info = self.db.get(&model);
            let ifp = if info.known { Footprint::of(&o, &info) } else { Footprint::new([o.x, o.z], o.yaw, [2.0, 2.0]) };
            let idx = self.out.objects.len();
            self.out.objects.push(o);
            self.solids.push(ifp);
            self.camp_boxes.push(ifp);
            first_idx.get_or_insert(idx);
        }
        self.solids.push(foot);
        self.camp_boxes.push(foot);
        if pad && self.g.flatten {
            if let Some(idx) = first_idx {
                self.out.plates.push((idx, foot.grown(1.0)));
            }
        }
        Some(PlacedPose { pos, yaw, local, foot })
    }

    /// Searches organically around `pref_local` (in camp-local frame) for the flattest,
    /// non-overlapping spot inside the target area.
    #[allow(clippy::too_many_arguments)]
    fn find_spot(
        &self,
        origin: Point,
        camp_yaw: f32,
        pref_local: Point,
        half: [f32; 2],
        base_local_yaw: f32,
        spread: f32,
        gap: f32,
        tries: usize,
        rng: &mut StdRng,
    ) -> Option<(Point, f32, Point, Footprint)> {
        let org = self.g.organic.clamp(0.0, 1.0);
        let mut best: Option<(f32, Point, f32, Point, Footprint)> = None;
        for k in 0..tries {
            let frac = if k == 0 { 0.0 } else { (k as f32 / tries as f32).sqrt() };
            let r = frac * spread;
            let a = rng.gen_range(0.0..TAU);
            let local = [pref_local[0] + a.cos() * r, pref_local[1] + a.sin() * r];
            let off = to_world_vec(local[0], local[1], camp_yaw);
            let pos = [origin[0] + off[0], origin[1] + off[1]];
            let lyaw = base_local_yaw + rng.gen_range(-16.0..16.0) * org;
            let yaw = lyaw + camp_yaw;
            let foot = Footprint::new(pos, yaw, half);
            if !self.in_bounds(&foot) || !self.fits_solid(&foot, gap) {
                continue;
            }
            let slope = footprint_slope_deg(self.w, &foot);
            if slope > self.g.max_slope {
                continue;
            }
            // Prefer closer to desired zone + flatter ground
            let score = r * 0.45 + slope * 1.8;
            if best.as_ref().is_none_or(|b| score < b.0) {
                best = Some((score, pos, yaw, local, foot));
                if k == 0 && slope < 3.5 {
                    break;
                }
            }
        }
        best.map(|(_, pos, yaw, local, foot)| (pos, yaw, local, foot))
    }

    /// Places a gently curving walkway between `a` and `b` using concrete path panels (Chernarus)
    /// or dirt path pieces (Livonia), skipping spots that would collide with buildings.
    fn lay_walkway(&mut self, a: Point, b: Point, rng: &mut StdRng) {
        let dist = (b[0] - a[0]).hypot(b[1] - a[1]);
        if dist < 6.0 {
            return;
        }
        let liv = self.g.style == CampStyle::Livonia;
        let org = self.g.organic.clamp(0.0, 1.0);
        let step = if liv { 7.5 } else { 4.15 };
        let n = (dist / step).floor() as usize;
        if n < 2 {
            return;
        }
        let bend = rng.gen_range(-4.0..4.0) * org * (dist / 45.0).clamp(0.3, 1.3);
        let (ux, uz) = ((b[0] - a[0]) / dist, (b[1] - a[1]) / dist);
        let sample = |t: f32| -> Point {
            let arc = (t * PI).sin() * bend;
            [a[0] + (b[0] - a[0]) * t - uz * arc, a[1] + (b[1] - a[1]) * t + ux * arc]
        };

        let mut pts = Vec::with_capacity(n + 1);
        for i in 0..=n {
            pts.push(sample(i as f32 / n as f32));
        }
        // Paint worn dirt strip beneath walkway
        for seg in pts.windows(2) {
            self.dirt_polys.push(strip_polygon(seg[0], seg[1], if liv { 1.7 } else { 1.3 }));
        }
        self.clear_lines.push((pts.clone(), 2.4));

        if !self.g.paths {
            return;
        }
        // On Livonia, worn painted dirt path + sparse path_dirt pieces; on Chernarus, path_panels
        for i in 0..n {
            let p0 = pts[i];
            let p1 = pts[i + 1];
            let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let yaw = yaw_for_north_front(p1[0] - p0[0], p1[1] - p0[1]);
            let foot = Footprint::new(mid, yaw, [0.85, step * 0.45]);
            if !self.on_dry_land(mid) || !self.fits_solid(&foot, -0.15) {
                continue;
            }
            if liv {
                if i % 3 == 1 && rng.gen_bool(0.55) {
                    let _ = self.place_obj(PATH_DIRT, mid, yaw, [1.5, 4.0], false, false, false);
                }
            } else {
                // Occasional missing panel on organic camps for lived-in wear
                if rng.gen_bool((0.08 * org) as f64) {
                    continue;
                }
                let model = if rng.gen_bool(0.28) { PATH_PANEL_DAM } else { PATH_PANEL };
                let jitter_yaw = yaw + rng.gen_range(-2.5..2.5) * org;
                let _ = self.place_obj(model, mid, jitter_yaw, [0.85, 2.05], false, false, false);
            }
        }
    }
    /// Places either a 9×18 m volleyball court (net posts + benches) or a 20×30 m mini-football
    /// pitch (goals, centre circle, corners, sideline benches) near `pref_local`.
    #[allow(clippy::too_many_arguments)]
    fn place_sports_court(
        &mut self,
        origin: Point,
        camp_yaw: f32,
        pref_local: Point,
        base_yaw: f32,
        spread: f32,
        football: bool,
        rng: &mut StdRng,
    ) -> Option<PlacedPose> {
        let liv = self.g.style == CampStyle::Livonia;
        let details = self.g.details.clamp(0.0, 1.0);
        let (cw, ch) = if football { (20.0f32, 30.0f32) } else { (9.0f32, 18.0f32) };
        let half = [cw * 0.5 + 2.6, ch * 0.5 + 2.6];
        let (pos, yaw, local, foot) = self.find_spot(origin, camp_yaw, pref_local, half, base_yaw, spread, 2.0, 64, rng)?;
        self.solids.push(foot);
        self.camp_boxes.push(foot);
        let pt = |ox: f32, oz: f32| -> Point {
            let v = to_world_vec(ox, oz, yaw);
            [pos[0] + v[0], pos[1] + v[1]]
        };
        let mut court_anchor: Option<usize> = None;
        let steps_z = (ch / 5.0).ceil().max(2.0) as usize;
        for i in 0..steps_z {
            let z0 = -ch * 0.5 + (ch - 5.0) * (i as f32 / (steps_z - 1) as f32);
            let a = self.place_obj(FOOTBALL_LINE, pt(-cw * 0.5, z0), yaw, [0.15, 2.5], false, false, false);
            court_anchor.get_or_insert(a);
            self.place_obj(FOOTBALL_LINE, pt(cw * 0.5, z0), yaw, [0.15, 2.5], false, false, false);
        }
        let steps_x = (cw / 5.0).ceil().max(2.0) as usize;
        let cross_zs: &[f32] = if football { &[-ch * 0.5, 0.0, ch * 0.5] } else { &[-ch * 0.5, -3.0, 0.0, 3.0, ch * 0.5] };
        for &zl in cross_zs {
            for i in 0..steps_x {
                let x0 = -cw * 0.5 + (cw - 5.0) * (i as f32 / (steps_x - 1) as f32);
                self.place_obj(FOOTBALL_LINE, pt(x0, zl), yaw + 90.0, [0.15, 2.5], false, false, false);
            }
        }
        if football {
            self.place_obj(FOOTBALL_GATE, pt(0.0, -ch * 0.5 - 0.8), yaw, [2.9, 0.9], true, false, false);
            self.place_obj(FOOTBALL_GATE, pt(0.0, ch * 0.5 + 0.8), yaw + 180.0, [2.9, 0.9], true, false, false);
            self.place_obj(FOOTBALL_HCIRCLE, pos, yaw, [4.5, 2.5], false, false, false);
            self.place_obj(FOOTBALL_HCIRCLE, pos, yaw + 180.0, [4.5, 2.5], false, false, false);
            for (cx, cz, cy) in [(-cw * 0.5, -ch * 0.5, 0.0), (cw * 0.5, -ch * 0.5, -90.0), (cw * 0.5, ch * 0.5, 180.0), (-cw * 0.5, ch * 0.5, 90.0)] {
                self.place_obj(FOOTBALL_CORNER, pt(cx, cz), yaw + cy, [0.8, 0.8], false, false, false);
            }
        } else {
            self.place_obj(WALL_FEN1_5_POLE, pt(-cw * 0.5 - 0.45, 0.0), yaw, [0.15, 0.15], true, false, false);
            self.place_obj(WALL_FEN1_5_POLE, pt(cw * 0.5 + 0.45, 0.0), yaw, [0.15, 0.15], true, false, false);
            self.dirt_polys.push(Footprint::new(pos, yaw, [cw * 0.5 + 0.8, ch * 0.5 + 0.8]).corners().to_vec());
        }
        if details > 0.2 {
            let seat = if liv { BENCH9 } else { BENCH2 };
            let bench_side = if rng.gen_bool(0.5) { -1.0f32 } else { 1.0 };
            let bench_yaw = yaw + if bench_side < 0.0 { 90.0 } else { -90.0 };
            for &z_off in &[-4.2f32, 4.2] {
                let bp = pt(bench_side * (cw * 0.5 + 2.6), z_off);
                if self.on_dry_land(bp) && self.fits_solid(&Footprint::new(bp, bench_yaw, [0.9, 0.5]), 0.2) {
                    self.place_obj(seat, bp, bench_yaw, [0.9, 0.5], true, false, false);
                }
            }
        }
        if let Some(aid) = court_anchor {
            if self.g.flatten {
                self.out.plates.push((aid, foot));
            }
        }
        Some(PlacedPose { pos, yaw, local, foot })
    }
}

/// High-level functional arrangement of main buildings, sports court and campfire relative to
/// the cabins and entrance, picked from the seed so different seeds never feel like rotated clones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZonePlan {
    /// Canteen & clinic welcome visitors near the gate; cabins spread deeper into the woods.
    EntranceHub,
    /// Visitors walk past cabins and central yard first; the canteen anchors the far end.
    RearAnchor,
    /// Canteen & clinic form a side complex facing across the lawn toward the cabins.
    SideFlank,
    /// Sports pitch sits in the heart of the camp while cabins and canteen frame it around.
    CentralCourt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PicnicPattern {
    Grid,
    Row,
    LCluster,
    Scattered,
}

// ---------------------------------------------------------------- main entry point

/// Builds a complete summer camp inside `area` on a working copy `w` of the map.
/// Returns a [`Town`] payload that [`crate::town::put`] writes onto the real world with undo,
/// terrain pads, roads, surface paint and plant clearing.
pub fn build(w: &mut World, db: &ModelDb, catalog: &[CatalogPart], area: &Area, g: &CampGen, job: &Job) -> Result<Town> {
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(0xBF58_476D_1CE4_E5B9));
    let org = g.organic.clamp(0.0, 1.0);
    let liv = g.style == CampStyle::Livonia;
    let details = g.details.clamp(0.0, 1.0);
    let n_cabins = g.cabins.clamp(2, 20) as usize;
    let spacing = g.spacing.clamp(10.0, 28.0);
    let origin = area.centre;

    // Resolve concrete layout from seed when set to Automatic.
    let layout = match g.layout {
        CampLayout::Auto => {
            let pool: &[CampLayout] = if liv {
                &[
                    CampLayout::LShape,
                    CampLayout::Clearing,
                    CampLayout::TwoGlades,
                    CampLayout::CurvedValley,
                    CampLayout::Courtyard,
                    CampLayout::Clearing,
                ]
            } else {
                &[
                    CampLayout::Clearing,
                    CampLayout::CurvedValley,
                    CampLayout::TwoGlades,
                    CampLayout::Courtyard,
                    CampLayout::LShape,
                    CampLayout::CurvedValley,
                ]
            };
            *pool.choose(&mut rng).unwrap()
        }
        explicit => explicit,
    };

    // Random left/right mirror so L-shapes, curved valleys, side hubs and service nooks flip naturally.
    let mirror: f32 = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };

    // Resolve sports court type upfront so CentralCourt can reserve the heart of the camp first.
    let sport_kind = match g.sport {
        CampSport::Auto => {
            let fb_chance = if n_cabins >= 6 { 0.42 } else { 0.20 };
            if rng.gen_bool(fb_chance) { CampSport::Football } else { CampSport::Volleyball }
        }
        other => other,
    };

    // Pick macro zone composition from seed.
    let zone_plan = {
        let can_center_court = sport_kind != CampSport::None && matches!(layout, CampLayout::LShape | CampLayout::Courtyard | CampLayout::Clearing);
        let center_prob = if layout == CampLayout::LShape { 0.48 } else { 0.26 };
        if can_center_court && rng.gen_bool(center_prob) {
            ZonePlan::CentralCourt
        } else {
            let plans = [ZonePlan::EntranceHub, ZonePlan::RearAnchor, ZonePlan::SideFlank];
            *plans.choose(&mut rng).unwrap()
        }
    };

    // Decide camp heading: explicit > face nearest existing road > organic random heading.
    let near_road = if g.link_road > 1.0 { nearest_existing_road(w, origin, area.radius + g.link_road) } else { None };
    let camp_yaw = if let Some(h) = g.heading {
        h
    } else if let Some((rp, _)) = near_road {
        // Local -Z is the entrance side, so point local -Z toward `rp`.
        yaw_for_south_front(rp[0] - origin[0], rp[1] - origin[1]) + rng.gen_range(-14.0..14.0) * org
    } else if org > 0.05 {
        rng.gen_range(-180.0..180.0)
    } else {
        0.0
    };

    job.stage("Placing summer camp cabins");
    let mut b = CampBuilder::new(w, db, area, g);

    // If the seed picked a central sports pitch, place it first so cabins and hub frame it naturally.
    let court_pose = if zone_plan == ZonePlan::CentralCourt && sport_kind != CampSport::None {
        let football = sport_kind == CampSport::Football;
        let court_yaw = if rng.gen_bool(0.5) { 0.0 } else { 90.0 } + rng.gen_range(-18.0..18.0) * org;
        let pref = [rng.gen_range(-5.0..5.0) * org, rng.gen_range(-4.0..6.0) * org];
        b.place_sports_court(origin, camp_yaw, pref, court_yaw, 18.0, football, &mut rng)
    } else {
        None
    };

    // Cabin color rule: Livonia uses one uniform color per camp; Chernarus mixes colors (2 or 3).
    let liv_cabin = match rng.gen_range(0..10u32) {
        0..=4 => CABIN_BROWN,
        5..=8 => CABIN_WHITE,
        _ => CABIN_RED,
    };
    let cherno_palette: Vec<&'static str> = if rng.gen_bool(0.25) {
        // Occasional two-tone pioneer camp (e.g. red+white or brown+white)
        let mut two = vec![CABIN_BROWN, CABIN_RED, CABIN_WHITE];
        two.shuffle(&mut rng);
        two.truncate(2);
        two
    } else {
        let mut three = vec![CABIN_BROWN, CABIN_RED, CABIN_WHITE];
        three.shuffle(&mut rng);
        three
    };
    let pick_cabin_model = |idx: usize, rng: &mut StdRng| -> &'static str {
        if liv {
            liv_cabin
        } else if idx < cherno_palette.len() {
            cherno_palette[idx]
        } else {
            *cherno_palette.choose(rng).unwrap()
        }
    };
    let cabin_half = b.model_half(CABIN_BROWN, [3.85, 5.2]);

    // Bending spine for curved valley layout (C-curve or S-curve, left or right)
    let bend = rng.gen_range(-0.014..0.014f32) * (0.25 + org * 1.25);
    let sway = rng.gen_range(-0.24..0.24f32) * org;
    let wave_amp = rng.gen_range(2.5..8.5f32) * org;
    let wave_freq = rng.gen_range(0.03..0.065f32);
    let phase = rng.gen_range(0.0..TAU);
    let spine_x = |z: f32| bend * z * z * 0.45 + (z * wave_freq + phase).sin() * wave_amp + z * sway;
    let spine_dir = |z: f32| -> Point {
        let dx = spine_x(z + 0.5) - spine_x(z - 0.5);
        let len = dx.hypot(1.0);
        [dx / len, 1.0 / len]
    };

    let mut cabins: Vec<PlacedPose> = Vec::new();
    let mut glade_hearts: Vec<Point> = Vec::new();
    let try_place_cabin = |b: &mut CampBuilder, cabins: &mut Vec<PlacedPose>, local: Point, face_local: Point, rng: &mut StdRng| -> bool {
        if let Some(prefab) = g.presets.resolved_cabins.clone() {
            let foff = to_world_vec(face_local[0], face_local[1], camp_yaw);
            let off = to_world_vec(local[0], local[1], camp_yaw);
            let base_lyaw = yaw_for_south_front(foff[0] - off[0], foff[1] - off[1]) - camp_yaw + rng.gen_range(-11.0..11.0) * org;
            if let Some(pose) = b.place_prefab(&prefab, origin, camp_yaw, local, base_lyaw, 2.2, true, true) {
                cabins.push(pose);
                b.out.homes += 1;
                return true;
            }
            return false;
        }
        let mut best: Option<(f32, Point, f32, Point)> = None;
        for attempt in 0..14 {
            let jitter = if attempt == 0 { 0.0 } else { 3.5 + attempt as f32 * 1.8 };
            let ang = rng.gen_range(0.0..TAU);
            let cand_local = [local[0] + ang.cos() * jitter, local[1] + ang.sin() * jitter];
            let off = to_world_vec(cand_local[0], cand_local[1], camp_yaw);
            let pos = [origin[0] + off[0], origin[1] + off[1]];
            let foff = to_world_vec(face_local[0], face_local[1], camp_yaw);
            let fpos = [origin[0] + foff[0], origin[1] + foff[1]];
            let yaw = yaw_for_south_front(fpos[0] - pos[0], fpos[1] - pos[1]) + rng.gen_range(-11.0..11.0) * org;
            let foot = Footprint::new(pos, yaw, cabin_half);
            if !b.in_bounds(&foot) || !b.fits_solid(&foot, 2.2) {
                continue;
            }
            let slope = footprint_slope_deg(b.w, &foot);
            if slope > g.max_slope {
                continue;
            }
            let score = jitter * 0.45 + slope * 1.5;
            if best.as_ref().is_none_or(|x| score < x.0) {
                best = Some((score, pos, yaw, cand_local));
                if attempt == 0 && slope < 4.5 {
                    break;
                }
            }
        }
        let Some((_, pos, yaw, cand_local)) = best else { return false };
        let model = pick_cabin_model(cabins.len(), rng);
        let _ = b.place_obj(model, pos, yaw, cabin_half, true, true, true);
        let foot = Footprint::new(pos, yaw, cabin_half);
        cabins.push(PlacedPose { pos, yaw, local: cand_local, foot });
        b.out.homes += 1;
        true
    };

    // Scale cabin target footprint gently to the available radius so small circles still look rich.
    let usable_r = (area.radius * 0.74).clamp(24.0, 140.0);
    // Shift cabins slightly based on ZonePlan so EntranceHub/RearAnchor/SideFlank have natural room
    let (z_shift, x_shift) = match zone_plan {
        ZonePlan::EntranceHub => (7.0, 0.0),
        ZonePlan::RearAnchor => (-6.0, 0.0),
        ZonePlan::SideFlank => (2.0, -mirror * 9.0),
        ZonePlan::CentralCourt => (4.0, 0.0),
    };

    match layout {
        CampLayout::CurvedValley => {
            // Asymmetric flank split (sometimes a dense main ridge + 2 cabins across the lane)
            let ratio = rng.gen_range(0.28..0.76f32);
            let left_n = ((n_cabins as f32) * ratio).round().clamp(1.0, n_cabins.saturating_sub(1).max(1) as f32) as usize;
            let right_n = n_cabins.saturating_sub(left_n);
            let same_view = !liv && rng.gen_bool(0.25);
            let lane_half = rng.gen_range(11.5..18.5);
            for (count, side) in [(left_n, -mirror), (right_n, mirror)] {
                let mut z = -((count.saturating_sub(1)) as f32 * spacing) * 0.48 + rng.gen_range(-7.0..7.0) * org + z_shift;
                for i in 0..count {
                    if i > 0 && rng.gen_bool((0.34 * org) as f64) {
                        z += rng.gen_range(4.5..12.0);
                    }
                    let [tx, tz] = spine_dir(z);
                    let (nx, nz) = (tz, -tx);
                    let dist = (lane_half + rng.gen_range(-2.0..(6.0 * org))) * side;
                    let sx = spine_x(z) + x_shift;
                    let local = [sx + nx * dist, z + nz * dist];
                    let face = if same_view { [local[0] + mirror * 12.0, local[1]] } else { [sx, z] };
                    try_place_cabin(&mut b, &mut cabins, local, face, &mut rng);
                    z += spacing * rng.gen_range(0.82..1.24);
                }
            }
        }
        CampLayout::Clearing => {
            // Truly asymmetric 2..4 clusters with unequal sizes, varied depths & open forest wedges
            let n_groups = if n_cabins >= 8 {
                rng.gen_range(2..=4usize)
            } else if n_cabins >= 5 {
                rng.gen_range(2..=3usize)
            } else {
                2
            };
            let mut sizes = vec![1usize; n_groups];
            for _ in n_groups..n_cabins {
                let pick = rng.gen_range(0..n_groups);
                sizes[pick] += 1;
            }
            sizes.shuffle(&mut rng);

            let court_pad = if court_pose.is_some() { 11.0 } else { 0.0 };
            let base_r = (n_cabins as f32 * spacing / 4.2 + court_pad).clamp(22.0, usable_r * 0.72);
            // Random open-wedge angle & total arc span so the forest opening shifts around
            let arc_span = rng.gen_range(3.2..5.0f32);
            let arc_start = -arc_span * 0.5 + rng.gen_range(-0.65..0.65f32) * org;

            let mut cur_ang = arc_start;
            for (grp, &in_g) in sizes.iter().enumerate() {
                if grp > 0 {
                    let avg_step = arc_span / n_groups as f32;
                    cur_ang += avg_step * rng.gen_range(0.68..1.38);
                }
                let rg = base_r * rng.gen_range(0.66..1.28);
                let gx = cur_ang.sin() * rg * mirror + x_shift;
                let gz = cur_ang.cos() * rg + z_shift;
                let tang = cur_ang + PI * 0.5 + rng.gen_range(-0.55..0.55) * org;
                let (dx, dz) = (tang.sin() * mirror, tang.cos());
                // Cluster sub-pattern: mini-arc, staggered line, or tight pocket facing a shared yard
                let pocket_mode = in_g >= 3 && rng.gen_bool(0.4);
                let cluster_focus = if pocket_mode {
                    [gx - cur_ang.sin() * 10.0 * mirror, gz - cur_ang.cos() * 10.0]
                } else {
                    [x_shift + rng.gen_range(-9.0..9.0) * org, z_shift + rng.gen_range(-9.0..9.0) * org]
                };
                for k in 0..in_g {
                    let step = (k as f32 - (in_g as f32 - 1.0) * 0.5) * spacing * rng.gen_range(0.84..1.22);
                    let curve_in = if pocket_mode { (k as f32 - (in_g as f32 - 1.0) * 0.5).abs() * 2.8 } else { 0.0 };
                    let jn = rng.gen_range(-5.5..5.5) * org - curve_in;
                    let local = [gx + dx * step - dz * jn, gz + dz * step + dx * jn];
                    try_place_cabin(&mut b, &mut cabins, local, cluster_focus, &mut rng);
                }
            }
            // Fallback fill along open clearing edge if slopes/court blocked any cluster spot
            for _ in 0..60 {
                if cabins.len() >= n_cabins {
                    break;
                }
                let a = rng.gen_range(-2.6..2.6f32);
                let r = base_r * rng.gen_range(0.75..1.32);
                try_place_cabin(&mut b, &mut cabins, [a.sin() * r + x_shift, a.cos() * r + z_shift], [x_shift, z_shift], &mut rng);
            }
        }
        CampLayout::Courtyard => {
            let court_pad = if court_pose.is_some() { 10.0 } else { 0.0 };
            let aspect = rng.gen_range(0.68..1.42f32);
            let base = (n_cabins as f32 * spacing * 0.21 + court_pad).clamp(20.0, usable_r * 0.66);
            let rx = (base * aspect.sqrt()).clamp(18.0, usable_r * 0.72);
            let rz = (base / aspect.sqrt()).clamp(17.0, usable_r * 0.68);
            // Insert 1 or 2 natural forest gaps in the horseshoe so it never looks like a rigid ring
            let gap_slot_a = rng.gen_range(1..n_cabins.max(2));
            let gap_slot_b = if n_cabins >= 7 && rng.gen_bool(0.5) { Some(rng.gen_range(1..n_cabins)) } else { None };
            let arc_span = rng.gen_range(3.6..4.7f32);
            let arc_off = rng.gen_range(-0.45..0.45f32) * org;
            let total_slots = n_cabins as f32 + 0.7 + if gap_slot_b.is_some() { 0.6 } else { 0.0 };
            let mut cursor = 0.0f32;
            for i in 0..n_cabins {
                if i == gap_slot_a {
                    cursor += 0.7;
                }
                if gap_slot_b == Some(i) {
                    cursor += 0.6;
                }
                let t = (cursor + 0.5) / total_slots;
                let ang = -arc_span * 0.5 + arc_off + t * arc_span + rng.gen_range(-0.18..0.18) * org;
                let rr = 1.0 + rng.gen_range(-0.20..0.24) * org;
                let local = [ang.sin() * rx * rr * mirror + x_shift, ang.cos() * rz * rr + z_shift];
                let face = [x_shift + rng.gen_range(-7.0..7.0) * org, z_shift + rng.gen_range(-6.0..8.0) * org];
                try_place_cabin(&mut b, &mut cabins, local, face, &mut rng);
                cursor += 1.0;
            }
        }
        CampLayout::LShape => {
            // Left- or right-handed L/J wing with variable angle and wing split
            let split = rng.gen_range(0.38..0.74f32);
            let wing_a = ((n_cabins as f32) * split).round().clamp(2.0, n_cabins.saturating_sub(1).max(2) as f32) as usize;
            let wing_b = n_cabins.saturating_sub(wing_a);
            let arm_ang = rng.gen_range(70.0..124.0f32).to_radians();
            let (bx, bz) = (arm_ang.cos(), arm_ang.sin());
            let wing_x = mirror * (usable_r * rng.gen_range(0.28..0.42)).clamp(17.0, 30.0);
            let flip_z: f32 = if zone_plan == ZonePlan::RearAnchor { -1.0 } else { 1.0 };
            let curve_amp = rng.gen_range(-4.0..4.0f32) * org;
            for i in 0..wing_a {
                let z = (i as f32 - wing_a as f32 * 0.42) * spacing * rng.gen_range(0.88..1.16) * flip_z + z_shift;
                let x = wing_x + (i as f32 * 0.75).sin() * curve_amp + rng.gen_range(-2.2..2.2) * org;
                try_place_cabin(&mut b, &mut cabins, [x, z], [-wing_x * 0.35, z * 0.55], &mut rng);
            }
            let corner_z = (wing_a as f32 * 0.56 * spacing + 8.0) * flip_z + z_shift;
            for i in 0..wing_b {
                let d = (i as f32 + 0.75) * spacing * rng.gen_range(0.88..1.16);
                let lx = wing_x - mirror * (6.0 + d * bz) + rng.gen_range(-2.8..2.8) * org;
                let lz = corner_z + flip_z * d * bx * 0.45 + rng.gen_range(-2.8..2.8) * org;
                try_place_cabin(&mut b, &mut cabins, [lx, lz], [lx * 0.45, -flip_z * 9.0], &mut rng);
            }
        }
        CampLayout::TwoGlades => {
            // Two separate woodland clearings separated by a 26..42 m tree band (Arsenovo / Stroytel)
            let split = rng.gen_range(0.35..0.65f32);
            let count_a = ((n_cabins as f32) * split).round().clamp(2.0, n_cabins.saturating_sub(1).max(2) as f32) as usize;
            let count_b = n_cabins.saturating_sub(count_a);
            let sep = rng.gen_range(26.0..40.0f32).min(usable_r * 0.75);
            let axis_ang = rng.gen_range(-0.65..0.65f32) + if rng.gen_bool(0.5) { 0.0 } else { PI * 0.5 };
            let (ax, az) = (axis_ang.cos() * mirror, axis_ang.sin());
            let glade_a = [-ax * sep * 0.5 + x_shift, -az * sep * 0.5 + z_shift];
            let glade_b = [ax * sep * 0.5 + x_shift, az * sep * 0.5 + z_shift];
            for (g_centre, g_count) in [(glade_a, count_a), (glade_b, count_b)] {
                let w_off = to_world_vec(g_centre[0], g_centre[1], camp_yaw);
                glade_hearts.push([origin[0] + w_off[0], origin[1] + w_off[1]]);
                let r_loc = (g_count as f32 * spacing * 0.28).clamp(13.5, 24.0);
                let start_a = rng.gen_range(0.0..TAU);
                let span = rng.gen_range(2.6..4.6f32);
                for k in 0..g_count {
                    let frac = if g_count <= 1 { 0.5 } else { k as f32 / (g_count - 1) as f32 };
                    let a = start_a + frac * span + rng.gen_range(-0.22..0.22) * org;
                    let rr = r_loc * rng.gen_range(0.84..1.20);
                    let local = [g_centre[0] + a.cos() * rr, g_centre[1] + a.sin() * rr];
                    try_place_cabin(&mut b, &mut cabins, local, g_centre, &mut rng);
                }
            }
        }
        CampLayout::Auto => unreachable!("resolved above"),
    }

    // Per-cabin lived-in micro-details (verified WRP offsets in cabin local axes!)
    for (i, c) in cabins.iter().enumerate() {
        let to_c = |lx: f32, lz: f32| -> Point {
            let v = to_world_vec(lx, lz, c.yaw);
            [c.pos[0] + v[0], c.pos[1] + v[1]]
        };
        // Porch dirt/footfall apron right in front of veranda (-Z)
        b.dirt_polys.push(circle_polygon(to_c(0.0, -5.2), 2.4, 8));

        if details <= 0.01 {
            continue;
        }
        // Lamp at veranda corner (-4.2, -2.6)
        if rng.gen_bool((0.55 * details) as f64) {
            let lp = to_c(-4.2 + rng.gen_range(-0.35..0.35), -2.6 + rng.gen_range(-0.35..0.35));
            let foot = Footprint::new(lp, c.yaw, [0.45, 0.75]);
            if b.on_dry_land(lp) && b.fits_solid(&foot, 0.2) {
                let lamp = if liv { LAMP_HARBOUR } else { POLE_LAMP };
                b.place_obj(lamp, lp, c.yaw + 175.0 + rng.gen_range(-10.0..10.0), [0.45, 0.75], true, false, false);
            }
        }
        // Side bench beside cabin
        if rng.gen_bool((0.58 * details) as f64) {
            let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            let bp = to_c(side * rng.gen_range(4.6..5.4), rng.gen_range(-2.4..1.4));
            let byaw = c.yaw + side * 90.0 + rng.gen_range(-8.0..8.0) * org;
            let foot = Footprint::new(bp, byaw, [1.0, 0.55]);
            if b.on_dry_land(bp) && b.fits_solid(&foot, 0.35) {
                b.place_obj(if liv { BENCH6 } else { BENCH2 }, bp, byaw, [1.0, 0.55], true, false, false);
            }
        }
        // Stacked firewood near cabin side/back
        if rng.gen_bool(((if liv { 0.58 } else { 0.28 }) * details) as f64) {
            let wp = to_c(rng.gen_range(-5.2..-4.5), rng.gen_range(2.2..4.6));
            let wyaw = c.yaw + rng.gen_range(-12.0..12.0) * org;
            let foot = Footprint::new(wp, wyaw, [1.5, 1.05]);
            if b.on_dry_land(wp) && b.fits_solid(&foot, 0.4) {
                let pile = if rng.gen_bool(0.6) { WOODPILE1 } else { WOODPILE2 };
                b.place_obj(pile, wp, wyaw, [1.5, 1.05], true, false, false);
            }
        }
        // Garbage bin near porch corner
        if rng.gen_bool((0.38 * details) as f64) {
            let gp = to_c(rng.gen_range(3.2..4.2), rng.gen_range(-5.0..-4.0));
            let foot = Footprint::new(gp, c.yaw, [0.4, 0.4]);
            if b.on_dry_land(gp) && b.fits_solid(&foot, 0.25) {
                b.place_obj(GARBAGE_BIN, gp, c.yaw + rng.gen_range(-25.0..25.0), [0.4, 0.4], true, false, false);
            }
        }
        // Livonia timber log accent at front edge of veranda (as measured in Pionier!)
        if liv && i % 2 == 0 && rng.gen_bool((0.45 * details) as f64) {
            let lp = to_c(rng.gen_range(-1.8..1.2), -5.0);
            if b.on_dry_land(lp) {
                b.place_obj(TIMBER_LOG4, lp, c.yaw + 90.0 + rng.gen_range(-4.0..4.0), [0.6, 2.5], false, false, false);
            }
        }
    }

    // Compute local bounds of placed cabins so main buildings, courts & utilities sit organically around them.
    let (mut lx0, mut lx1, mut lz0, mut lz1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for c in &cabins {
        lx0 = lx0.min(c.local[0] - 6.5);
        lx1 = lx1.max(c.local[0] + 6.5);
        lz0 = lz0.min(c.local[1] - 6.5);
        lz1 = lz1.max(c.local[1] + 6.5);
    }
    if cabins.is_empty() {
        (lx0, lx1, lz0, lz1) = (-18.0, 18.0, -18.0, 18.0);
    }
    let (lmid_x, lmid_z) = ((lx0 + lx1) * 0.5, (lz0 + lz1) * 0.5);

    // Anchor target + facing for the main canteen/clinic hub based on ZonePlan!
    let (hub_pref, hub_face_south_yaw) = match zone_plan {
        ZonePlan::EntranceHub => ([lmid_x + mirror * rng.gen_range(9.0..20.0), lz0 - rng.gen_range(14.0..22.0)], 180.0f32),
        ZonePlan::RearAnchor => ([lmid_x + mirror * rng.gen_range(-14.0..14.0), lz1 + rng.gen_range(14.0..22.0)], 0.0f32),
        ZonePlan::SideFlank => ([if mirror > 0.0 { lx1 + rng.gen_range(14.0..22.0) } else { lx0 - rng.gen_range(14.0..22.0) }, lmid_z + rng.gen_range(-10.0..10.0)], if mirror > 0.0 { 90.0 } else { -90.0 }),
        ZonePlan::CentralCourt => {
            if rng.gen_bool(0.5) {
                ([lmid_x + mirror * rng.gen_range(8.0..18.0), lz0 - rng.gen_range(14.0..22.0)], 180.0f32)
            } else {
                ([lmid_x + mirror * rng.gen_range(-14.0..14.0), lz1 + rng.gen_range(14.0..22.0)], 0.0f32)
            }
        }
    };

    // ---------------------------------------------------------------- main hub buildings
    job.stage("Placing camp buildings and sports area");
    let mut pub_pose: Option<PlacedPose> = None;
    let mut clinic_pose: Option<PlacedPose> = None;

    if g.canteen {
        if let Some(prefab) = g.presets.resolved_canteen.clone() {
            if let Some(pose) = b.place_prefab(&prefab, origin, camp_yaw, hub_pref, hub_face_south_yaw, 2.5, true, true) {
                b.out.others += 1;
                b.dirt_polys.push(pose.foot.grown(2.0).corners().to_vec());
                pub_pose = Some(pose);
            }
        } else if liv {
            // Livonia covered timber pavilion (slum_roof5) + companion camp hut(s)
            let r_half = b.model_half(SLUM_ROOF5, [3.85, 5.3]);
            if let Some((pos, yaw, local, foot)) = b.find_spot(origin, camp_yaw, hub_pref, r_half, hub_face_south_yaw, 30.0, 2.2, 52, &mut rng) {
                let _ = b.place_obj(SLUM_ROOF5, pos, yaw, r_half, true, true, true);
                b.out.others += 1;
                b.dirt_polys.push(foot.grown(2.0).corners().to_vec());
                let n_under = if rng.gen_bool(0.5) { 3 } else { 2 };
                for k in 0..n_under {
                    let t_off = (k as f32 - (n_under as f32 - 1.0) * 0.5) * 2.65;
                    let v = to_world_vec(0.0, t_off, yaw);
                    let tp = [pos[0] + v[0], pos[1] + v[1]];
                    b.place_obj(TABLE_OUTDOOR, tp, yaw + 90.0 + rng.gen_range(-5.0..5.0) * org, [1.0, 1.35], false, false, false);
                }
                pub_pose = Some(PlacedPose { pos, yaw, local, foot });
                // Companion timber cabin hut nearby (and occasionally a second angled shelter!)
                let hut_side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                let h_half = b.model_half(SLUM_HOUSE5, [4.15, 3.2]);
                if let Some((hp, hy, _, hfoot)) = b.find_spot(origin, camp_yaw, [local[0] + hut_side * 11.5, local[1] + rng.gen_range(-6.0..6.0)], h_half, hub_face_south_yaw + rng.gen_range(-35.0..35.0), 22.0, 2.0, 40, &mut rng) {
                    b.place_obj(SLUM_HOUSE5, hp, hy, h_half, true, true, true);
                    b.out.others += 1;
                    b.dirt_polys.push(hfoot.grown(1.8).corners().to_vec());
                }
                if rng.gen_bool(0.38) {
                    if let Some((rp, ry, _, rfoot)) = b.find_spot(origin, camp_yaw, [local[0] - hut_side * 11.0, local[1] + rng.gen_range(-5.0..7.0)], r_half, hub_face_south_yaw + rng.gen_range(20.0..75.0) * hut_side, 22.0, 2.0, 36, &mut rng) {
                        b.place_obj(SLUM_ROOF5, rp, ry, r_half, true, true, true);
                        b.out.others += 1;
                        b.dirt_polys.push(rfoot.grown(1.6).corners().to_vec());
                    }
                }
            }
        } else {
            // Chernarus iconic camp canteen: village_pub (front is local -Z)
            let p_half = b.model_half(VILLAGE_PUB, [9.3, 11.9]);
            let base_yaw = hub_face_south_yaw + rng.gen_range(-18.0..18.0) * org;
            if let Some((pos, yaw, local, foot)) = b.find_spot(origin, camp_yaw, hub_pref, p_half, base_yaw, 38.0, 2.5, 60, &mut rng) {
                let _ = b.place_obj(VILLAGE_PUB, pos, yaw, p_half, true, true, true);
                b.out.others += 1;
                b.dirt_polys.push(foot.grown(2.5).corners().to_vec());
                pub_pose = Some(PlacedPose { pos, yaw, local, foot });
            }
        }
    }

    if g.clinic {
        // Place clinic either across from the canteen, beside it on another edge, or near entrance
        let clinic_pref = match zone_plan {
            ZonePlan::SideFlank => {
                let side_x = if mirror > 0.0 { lx1 + 18.0 } else { lx0 - 18.0 };
                let z_off = pub_pose.as_ref().map_or(lmid_z + 18.0, |p| p.local[1] + if p.local[1] < lmid_z { 22.0 } else { -22.0 });
                [side_x, z_off]
            }
            ZonePlan::RearAnchor if rng.gen_bool(0.5) => [lmid_x - mirror * rng.gen_range(12.0..24.0), lz0 - rng.gen_range(14.0..20.0)],
            _ => {
                let c_side = pub_pose.as_ref().map_or(-mirror, |p| if p.local[0] < lmid_x { 1.0 } else { -1.0 });
                let cz = pub_pose.as_ref().map_or(hub_pref[1], |p| p.local[1] + rng.gen_range(-8.0..12.0));
                [lmid_x + c_side * rng.gen_range(16.0..28.0), cz]
            }
        };
        if let Some(prefab) = g.presets.resolved_clinic.clone() {
            let face_yaw = yaw_for_south_front(lmid_x - clinic_pref[0], lmid_z - clinic_pref[1]);
            if let Some(pose) = b.place_prefab(&prefab, origin, camp_yaw, clinic_pref, face_yaw, 2.5, true, true) {
                b.out.others += 1;
                b.dirt_polys.push(pose.foot.grown(2.0).corners().to_vec());
                clinic_pose = Some(pose);
            }
        } else if liv {
            let h_half = b.model_half(SLUM_HOUSE3, [4.0, 4.6]);
            let face_yaw = yaw_for_south_front(lmid_x - clinic_pref[0], lmid_z - clinic_pref[1]);
            if let Some((pos, yaw, local, foot)) = b.find_spot(origin, camp_yaw, clinic_pref, h_half, face_yaw, 32.0, 2.2, 48, &mut rng) {
                let _ = b.place_obj(SLUM_HOUSE3, pos, yaw, h_half, true, true, true);
                b.out.others += 1;
                b.dirt_polys.push(foot.grown(1.8).corners().to_vec());
                clinic_pose = Some(PlacedPose { pos, yaw, local, foot });
            }
        } else {
            // Chernarus iconic medical clinic: village_healthcare (front is local +X)
            let c_half = b.model_half(VILLAGE_CLINIC, [12.2, 10.1]);
            let face_local_yaw = yaw_for_east_front(lmid_x - clinic_pref[0], lmid_z - clinic_pref[1]);
            if let Some((pos, yaw, local, foot)) = b.find_spot(origin, camp_yaw, clinic_pref, c_half, face_local_yaw, 38.0, 2.5, 60, &mut rng) {
                let _ = b.place_obj(VILLAGE_CLINIC, pos, yaw, c_half, true, true, true);
                b.out.others += 1;
                b.dirt_polys.push(foot.grown(2.5).corners().to_vec());
                clinic_pose = Some(PlacedPose { pos, yaw, local, foot });
            }
        }
    }

    // ---------------------------------------------------------------- picnic dining terrace (4 varied shapes)
    if g.picnic_terrace {
        let (pref_x, pref_z) = if let Some(ref p) = pub_pose {
            let dx = if p.local[0] < lmid_x { 15.0 } else { -15.0 };
            let dz = if p.local[1] < lmid_z { rng.gen_range(2.0..11.0) } else { rng.gen_range(-11.0..-2.0) };
            (p.local[0] + dx, p.local[1] + dz)
        } else {
            (lmid_x + rng.gen_range(-10.0..10.0), lmid_z + rng.gen_range(-12.0..12.0))
        };
        let pattern = *[PicnicPattern::Grid, PicnicPattern::Row, PicnicPattern::LCluster, PicnicPattern::Scattered]
            .choose(&mut rng)
            .unwrap();
        let slots: Vec<(f32, f32)> = match pattern {
            PicnicPattern::Grid => {
                let cols = if liv { 2 } else if n_cabins >= 8 && rng.gen_bool(0.6) { 3 } else { 2 };
                let rows = 2;
                let mut v = Vec::new();
                for ri in 0..rows {
                    for ci in 0..cols {
                        if (rows * cols) > 3 && rng.gen_bool((0.18 * org) as f64) {
                            continue;
                        }
                        let ox = (ci as f32 - (cols as f32 - 1.0) * 0.5) * rng.gen_range(4.5..5.1);
                        let oz = (ri as f32 - (rows as f32 - 1.0) * 0.5) * rng.gen_range(4.6..5.2);
                        v.push((ox, oz));
                    }
                }
                v
            }
            PicnicPattern::Row => {
                let n = rng.gen_range(3..=4usize);
                (0..n).map(|i| ((i as f32 - (n as f32 - 1.0) * 0.5) * rng.gen_range(4.6..5.3), rng.gen_range(-0.6..0.6) * org)).collect()
            }
            PicnicPattern::LCluster => {
                let s = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                vec![(-4.8 * s, -2.4), (0.0, -2.4), (4.8 * s, -2.4), (-4.8 * s, 2.6), (-4.8 * s, 7.4)]
            }
            PicnicPattern::Scattered => {
                let n = rng.gen_range(3..=5usize);
                (0..n)
                    .map(|k| {
                        let a = k as f32 * TAU / n as f32 + rng.gen_range(-0.35..0.35);
                        let r = rng.gen_range(2.6..5.4);
                        (a.cos() * r, a.sin() * r)
                    })
                    .collect()
            }
        };
        let terrace_half = match pattern {
            PicnicPattern::Row => [9.5, 3.2],
            _ => [7.5, 6.5],
        };
        if let Some((pos, yaw, _, foot)) = b.find_spot(origin, camp_yaw, [pref_x, pref_z], terrace_half, rng.gen_range(-35.0..35.0) * org, 32.0, 1.5, 48, &mut rng) {
            b.dirt_polys.push(foot.grown(1.4).corners().to_vec());
            let mut anchor_idx: Option<usize> = None;
            for (ox, oz) in slots {
                let off = to_world_vec(ox + rng.gen_range(-0.35..0.35) * org, oz + rng.gen_range(-0.35..0.35) * org, yaw);
                let tp = [pos[0] + off[0], pos[1] + off[1]];
                let tyaw = yaw + rng.gen_range(-14.0..14.0) * org;
                let tfoot = Footprint::new(tp, tyaw, [1.5, 1.6]);
                if !b.in_bounds(&tfoot) || !b.fits_solid(&tfoot, 0.25) {
                    continue;
                }
                if liv {
                    let tid = b.place_obj(TABLE_LARGE, tp, tyaw, [0.6, 1.1], true, true, false);
                    anchor_idx.get_or_insert(tid);
                    let r_off = to_world_vec(0.94, 0.0, tyaw);
                    let l_off = to_world_vec(-0.98, 0.0, tyaw);
                    b.place_obj(BENCH6, [tp[0] + r_off[0], tp[1] + r_off[1]], tyaw + 90.0 + rng.gen_range(-4.0..4.0), [1.0, 0.35], false, false, false);
                    b.place_obj(BENCH6, [tp[0] + l_off[0], tp[1] + l_off[1]], tyaw - 90.0 + rng.gen_range(-4.0..4.0), [1.0, 0.35], false, false, false);
                } else {
                    let tid = b.place_obj(TABLE_OUTDOOR, tp, tyaw, [1.0, 1.35], true, true, false);
                    anchor_idx.get_or_insert(tid);
                    if rng.gen_bool(0.82) {
                        let sp = [tp[0] + rng.gen_range(-0.12..0.12), tp[1] + rng.gen_range(-0.12..0.12)];
                        b.place_obj(SUNSHADE, sp, tyaw + rng.gen_range(-20.0..20.0) * org, [1.75, 1.75], false, false, false);
                    }
                }
            }
            if let Some(aid) = anchor_idx {
                if g.flatten {
                    b.out.plates.push((aid, foot.grown(1.0)));
                }
            }
        }
    }

    // ---------------------------------------------------------------- campfire gathering ring
    let mut campfire_pos: Option<Point> = None;
    if g.campfire {
        let pref = if zone_plan == ZonePlan::CentralCourt {
            // Tuck campfire into a cozy wooded pocket outside the central court
            [lmid_x + mirror * rng.gen_range(12.0..22.0), lmid_z + rng.gen_range(-16.0..16.0)]
        } else if layout == CampLayout::TwoGlades && !glade_hearts.is_empty() {
            let pick = *glade_hearts.choose(&mut rng).unwrap();
            let dx = pick[0] - origin[0];
            let dz = pick[1] - origin[1];
            to_world_vec(dx, dz, -camp_yaw)
        } else {
            [lmid_x + rng.gen_range(-10.0..10.0) * org, lmid_z + rng.gen_range(-10.0..10.0) * org]
        };
        if let Some(prefab) = g.presets.resolved_campfire.clone() {
            if let Some(pose) = b.place_prefab(&prefab, origin, camp_yaw, pref, rng.gen_range(0.0..360.0), 1.5, true, true) {
                campfire_pos = Some(pose.pos);
                b.dirt_polys.push(pose.foot.grown(1.5).corners().to_vec());
            }
        } else if let Some((pos, _, _, foot)) = b.find_spot(origin, camp_yaw, pref, [4.6, 4.6], 0.0, 30.0, 1.2, 52, &mut rng) {
            campfire_pos = Some(pos);
            b.dirt_polys.push(circle_polygon(pos, 4.5, 12));
            let decal_idx = b.place_obj(SCORCH_DECAL, pos, rng.gen_range(0.0..360.0), [1.2, 1.2], true, true, false);
            if g.flatten {
                b.out.plates.push((decal_idx, foot));
            }
            let n_benches = rng.gen_range(3..=6usize);
            let a0 = rng.gen_range(0.0..TAU);
            let bench_model = if liv { BENCH5 } else { BENCH3 };
            for k in 0..n_benches {
                let a = a0 + k as f32 * TAU / n_benches as f32 + rng.gen_range(-0.14..0.14) * org;
                let rr = rng.gen_range(2.9..3.6);
                let bp = [pos[0] + a.sin() * rr, pos[1] + a.cos() * rr];
                let byaw = a.to_degrees() + if liv { 90.0 } else { 180.0 } + rng.gen_range(-8.0..8.0) * org;
                b.place_obj(bench_model, bp, byaw, [0.9, 0.35], true, false, false);
            }
            if details > 0.25 {
                let wa = a0 + rng.gen_range(0.0..TAU);
                let wp = [pos[0] + wa.sin() * 5.4, pos[1] + wa.cos() * 5.4];
                if b.on_dry_land(wp) && b.fits_solid(&Footprint::new(wp, 0.0, [1.5, 1.1]), 0.4) {
                    b.place_obj(WOODPILE1, wp, wa.to_degrees(), [1.5, 1.0], true, false, false);
                    let cb = [wp[0] + wa.cos() * 1.9, wp[1] - wa.sin() * 1.9];
                    if b.on_dry_land(cb) {
                        b.place_obj(WOODBLOCK, cb, rng.gen_range(0.0..360.0), [0.5, 0.5], false, false, false);
                    }
                }
            }
        }
    }

    // ---------------------------------------------------------------- sports court (if not placed centrally)
    if court_pose.is_none() && sport_kind != CampSport::None {
        let football = sport_kind == CampSport::Football;
        let cw = if football { 20.0f32 } else { 9.0f32 };
        let ch = if football { 30.0f32 } else { 18.0f32 };
        let mut sport_spots = vec![
            [lx1 + cw * 0.65 + 8.0, lmid_z + rng.gen_range(-10.0..10.0)],
            [lx0 - cw * 0.65 - 8.0, lmid_z + rng.gen_range(-10.0..10.0)],
            [lmid_x + rng.gen_range(-10.0..10.0), lz1 + ch * 0.55 + 8.0],
            [lmid_x + rng.gen_range(-10.0..10.0), lz0 - ch * 0.55 - 8.0],
        ];
        if layout == CampLayout::LShape {
            sport_spots.insert(0, [-mirror * 10.0, lmid_z + rng.gen_range(-6.0..6.0)]);
        } else {
            sport_spots.shuffle(&mut rng);
        }
        for spot in sport_spots {
            let cyaw = if rng.gen_bool(0.5) { 0.0 } else { 90.0 } + rng.gen_range(-24.0..24.0) * org;
            if let Some(prefab) = g.presets.resolved_sport.clone() {
                if b.place_prefab(&prefab, origin, camp_yaw, spot, cyaw, 2.0, true, true).is_some() {
                    break;
                }
            } else if b.place_sports_court(origin, camp_yaw, spot, cyaw, 32.0, football, &mut rng).is_some() {
                break;
            }
        }
    }

    // ---------------------------------------------------------------- utilities & service details (varied positions!)
    job.stage("Placing camp details and utilities");
    if details > 0.05 && g.presets.resolved_details.is_some() {
        let prefab = g.presets.resolved_details.clone().unwrap();
        for spot in [[lx0 - 8.0, lmid_z], [lx1 + 8.0, lmid_z], [lmid_x, lz1 + 10.0], [lmid_x, lz0 - 10.0]] {
            b.place_prefab(&prefab, origin, camp_yaw, spot, rng.gen_range(0.0..360.0), 1.2, true, false);
        }
    } else if details > 0.05 {
        let mut nook_candidates = vec![
            [lx0 - rng.gen_range(5.0..12.0), lmid_z + rng.gen_range(-8.0..14.0)],
            [lx1 + rng.gen_range(5.0..12.0), lmid_z + rng.gen_range(-8.0..14.0)],
            [lmid_x + rng.gen_range(-14.0..14.0), lz1 + rng.gen_range(6.0..14.0)],
            [lmid_x + rng.gen_range(-14.0..14.0), lz0 - rng.gen_range(6.0..14.0)],
        ];
        nook_candidates.shuffle(&mut rng);

        // 1) Blue water hand-pump (key DayZ survival landmark in camps!)
        let pump_pref = if rng.gen_bool(0.55) {
            [lmid_x + rng.gen_range(-14.0..14.0), lmid_z + rng.gen_range(-14.0..14.0)]
        } else {
            nook_candidates[0]
        };
        if let Some((pos, yaw, _, foot)) = b.find_spot(origin, camp_yaw, pump_pref, [1.7, 1.7], rng.gen_range(0.0..360.0), 28.0, 1.2, 44, &mut rng) {
            b.place_obj(WATER_PUMP, pos, yaw, [1.6, 1.6], true, true, false);
            b.dirt_polys.push(circle_polygon(foot.centre, 2.6, 8));
        }
        // 2) Twin noticeboards + camp schedule decal near the hub or central walkway
        let board_pref = pub_pose
            .as_ref()
            .map_or([lmid_x + rng.gen_range(-10.0..10.0), lz0 + rng.gen_range(-4.0..10.0)], |p| {
                [p.local[0] + rng.gen_range(-12.0..12.0), p.local[1] + rng.gen_range(-10.0..10.0)]
            });
        if let Some((pos, yaw, _, _)) = b.find_spot(origin, camp_yaw, board_pref, [1.8, 0.8], rng.gen_range(-40.0..40.0) * org, 24.0, 1.0, 36, &mut rng) {
            b.place_obj(NOTICE1, pos, yaw, [0.6, 0.2], true, false, false);
            let off = to_world_vec(1.45, 0.0, yaw);
            let p2 = [pos[0] + off[0], pos[1] + off[1]];
            b.place_obj(NOTICE2, p2, yaw, [0.6, 0.2], true, false, false);
            let dec = to_world_vec(1.45, -0.14, yaw);
            b.place_obj(SIGN_SCHEDULE, [pos[0] + dec[0], pos[1] + dec[1]], yaw, [0.3, 0.05], false, false, false);
        }
        // 3) Row of 2-3 toilets (mobile on Chernarus, dry wooden outhouses on Livonia)
        let n_wc = if liv { rng.gen_range(2..=3usize) } else if n_cabins >= 7 { rng.gen_range(2..=4usize) } else { 2 };
        let wc_model = if liv { TOILET_DRY } else { TOILET_MOBILE };
        let wc_step = if liv { 2.3 } else { 1.6 };
        let wc_pref = nook_candidates[1];
        let wc_yaw = yaw_for_south_front(lmid_x - wc_pref[0], lmid_z - wc_pref[1]);
        if let Some((pos, yaw, _, foot)) = b.find_spot(origin, camp_yaw, wc_pref, [n_wc as f32 * wc_step * 0.55, 1.5], wc_yaw, 30.0, 1.2, 44, &mut rng) {
            b.dirt_polys.push(foot.grown(1.4).corners().to_vec());
            for i in 0..n_wc {
                let off = to_world_vec((i as f32 - (n_wc as f32 - 1.0) * 0.5) * wc_step, 0.0, yaw);
                b.place_obj(wc_model, [pos[0] + off[0], pos[1] + off[1]], yaw, [0.9, 1.1], true, true, false);
            }
        }
        // 4) Utility shed + wooden crates + woodpile
        let shed_model = if liv { SHED_W2 } else { SHED_M1 };
        let s_half = b.model_half(shed_model, [1.9, 1.8]);
        if let Some((pos, yaw, _, foot)) = b.find_spot(origin, camp_yaw, nook_candidates[2], s_half, rng.gen_range(-90.0..90.0), 30.0, 1.4, 44, &mut rng) {
            b.place_obj(shed_model, pos, yaw, s_half, true, true, true);
            b.out.others += 1;
            b.dirt_polys.push(foot.grown(1.8).corners().to_vec());
            let crate_off = to_world_vec(s_half[0] + 1.0, 0.4, yaw);
            let cp = [pos[0] + crate_off[0], pos[1] + crate_off[1]];
            if b.on_dry_land(cp) {
                b.place_obj(BOX_WOODEN, cp, yaw + rng.gen_range(-20.0..20.0), [0.5, 0.5], true, false, false);
            }
        }
        // 5) Garbage container enclosure near canteen or service nook
        let g_pref = pub_pose.as_ref().map_or(nook_candidates[3], |p| [p.local[0] + mirror * rng.gen_range(9.0..15.0), p.local[1] + rng.gen_range(-10.0..10.0)]);
        if let Some((pos, yaw, _, foot)) = b.find_spot(origin, camp_yaw, g_pref, [2.8, 2.2], rng.gen_range(-45.0..45.0) * org, 26.0, 1.2, 40, &mut rng) {
            b.dirt_polys.push(foot.grown(1.0).corners().to_vec());
            b.place_obj(GARBAGE_GROUND, pos, rng.gen_range(0.0..360.0), [2.0, 2.0], false, false, false);
            let c1 = to_world_vec(-0.8, 0.0, yaw);
            let c2 = to_world_vec(0.8, 0.0, yaw);
            let (m1, m2) = if liv { (GARBAGE_CONT2_CLOSED, GARBAGE_CONT2_OPEN) } else { (GARBAGE_CONT, GARBAGE_CONT_PLASTIC) };
            b.place_obj(m1, [pos[0] + c1[0], pos[1] + c1[1]], yaw, [0.7, 0.8], true, false, false);
            b.place_obj(m2, [pos[0] + c2[0], pos[1] + c2[1]], yaw + rng.gen_range(-8.0..8.0), [0.7, 0.8], true, false, false);
            if !liv {
                let bw = to_world_vec(0.0, 1.25, yaw);
                b.place_obj(WALL_GARBCONT, [pos[0] + bw[0], pos[1] + bw[1]], yaw, [1.5, 0.2], true, false, false);
                let cw = to_world_vec(-1.7, 0.5, yaw);
                b.place_obj(WALL_GARBCONT_CORNER, [pos[0] + cw[0], pos[1] + cw[1]], yaw, [0.6, 0.6], true, false, false);
            }
        }
    }

    // ---------------------------------------------------------------- organic polygonal perimeter & gate
    job.stage("Building perimeter fence and entrance");
    let hull_pad = rng.gen_range(5.8..10.2);
    let hull_min_edge = rng.gen_range(10.5..17.5);
    let mut hull_pts: Vec<Point> = Vec::new();
    // Always enclose all placed camp boxes (including oversized custom prefabs beyond initial radius).
    for bx in &b.camp_boxes {
        let pad = bx.reach() + hull_pad;
        for k in 0..8 {
            let a = k as f32 * TAU / 8.0;
            let p = [bx.centre[0] + a.cos() * pad, bx.centre[1] + a.sin() * pad];
            hull_pts.push(p);
        }
    }
    let mut perimeter = if !b.area.outlines.is_empty() && hull_pts.len() < 4 {
        b.area.outlines[0].clone()
    } else {
        simplify_hull(&convex_hull(hull_pts), hull_min_edge)
    };
    if perimeter.len() < 3 {
        perimeter = circle_polygon(origin, 32.0, 8);
    }
    let poly_c = polygon_centroid(&perimeter);

    // Pick gate edge facing entrance side (local -Z, or nearest existing road)
    let south_world = to_world_vec(rng.gen_range(-14.0..14.0) * org, -100.0, camp_yaw);
    let mut gate_edge = 0usize;
    let mut best_edge_score = f32::MIN;
    for i in 0..perimeter.len() {
        let (pa, pb) = (perimeter[i], perimeter[(i + 1) % perimeter.len()]);
        let (mx, mz) = ((pa[0] + pb[0]) * 0.5 - poly_c[0], (pa[1] + pb[1]) * 0.5 - poly_c[1]);
        let len = (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
        let align = (mx * south_world[0] + mz * south_world[1]) / mx.hypot(mz).max(1.0);
        let score = align + if len >= 12.0 { 25.0 } else { -60.0 };
        if score > best_edge_score {
            best_edge_score = score;
            gate_edge = i;
        }
    }
    let (ga, gb) = (perimeter[gate_edge], perimeter[(gate_edge + 1) % perimeter.len()]);
    let gt = 0.5 + rng.gen_range(-0.22..0.22) * org;
    let gate_pos = [ga[0] + (gb[0] - ga[0]) * gt, ga[1] + (gb[1] - ga[1]) * gt];
    let elen = (gb[0] - ga[0]).hypot(gb[1] - ga[1]).max(1.0);
    let (ex, ez) = ((gb[0] - ga[0]) / elen, (gb[1] - ga[1]) / elen);
    // Outward normal of the gate edge
    let (mut out_x, mut out_z) = (ez, -ex);
    if out_x * (gate_pos[0] - poly_c[0]) + out_z * (gate_pos[1] - poly_c[1]) < 0.0 {
        (out_x, out_z) = (-out_x, -out_z);
    }
    // Wall_Gate_Camp spans local X (±3.87 m), pass-through is local Z -> yaw aligns local +Z with outward normal.
    let gate_yaw = yaw_for_north_front(out_x, out_z);
    let gate_side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };

    if g.fence {
        let gate_model = if liv { WALL_GATE_FEN3 } else { WALL_GATE_CAMP };
        let gate_half = b.model_half(gate_model, [3.87, 0.35]);
        if b.on_dry_land(gate_pos) {
            b.place_obj(gate_model, gate_pos, gate_yaw, gate_half, true, false, false);
        }
        if !liv && details > 0.15 {
            let sign_model = *CAMP_SIGNS.choose(&mut rng).unwrap();
            let sp = [
                gate_pos[0] + ex * gate_side * rng.gen_range(5.2..8.5) + out_x * rng.gen_range(4.5..11.0),
                gate_pos[1] + ez * gate_side * rng.gen_range(5.2..8.5) + out_z * rng.gen_range(4.5..11.0),
            ];
            if b.on_dry_land(sp) {
                b.place_obj(sign_model, sp, gate_yaw + rng.gen_range(-14.0..14.0), [1.1, 0.2], true, false, false);
            }
            let lp = [gate_pos[0] - ex * gate_side * 5.2 - out_x * 2.5, gate_pos[1] - ez * gate_side * 5.2 - out_z * 2.5];
            if b.on_dry_land(lp) {
                b.place_obj(LAMP_CITY1, lp, gate_yaw + 90.0 * gate_side, [1.2, 1.5], true, false, false);
            }
            // Guardhouse on larger pioneer camps (randomly left or right inside the gate)
            if n_cabins >= 7 && details > 0.4 && rng.gen_bool(0.7) {
                let gp = [gate_pos[0] - ex * gate_side * 7.5 - out_x * 5.5, gate_pos[1] - ez * gate_side * 7.5 - out_z * 5.5];
                let gfoot = Footprint::new(gp, gate_yaw + 180.0, [3.3, 1.9]);
                if b.on_dry_land(gp) && b.fits_solid(&gfoot, 0.8) && footprint_slope_deg(b.w, &gfoot) <= g.max_slope {
                    b.place_obj(GUARDHOUSE, gp, gate_yaw + 180.0, [3.3, 1.9], true, false, true);
                    b.out.others += 1;
                }
            }
        }

        // Lay fence segments along the irregular perimeter polygon using unified `gen::fence_objects`.
        let (f_model, f_hole, _f_pole, seg_len) = if liv {
            (WALL_VILVAR2_4, WALL_VILVAR2_4_D, WALL_VILVAR2_POLE, 4.0f32)
        } else {
            (WALL_FEN1_5, WALL_FEN1_5_HOLE, WALL_FEN1_5_POLE, 5.0f32)
        };
        let open_share = g.fence_open.clamp(0.0, 0.9);
        let hole_rate = rng.gen_range(0.06..0.18f64);
        let n_edges = perimeter.len();
        let mut active_edges = vec![true; n_edges];
        for i in 0..n_edges {
            if i != gate_edge && open_share > 0.01 && rng.gen_bool(open_share as f64) {
                active_edges[i] = false;
            }
        }
        // Group consecutive active edges into polylines so corners join cleanly.
        let mut edge_runs: Vec<(Vec<Point>, Option<f32>)> = Vec::new();
        let mut visited = vec![false; n_edges];
        for start in 0..n_edges {
            if !active_edges[start] || visited[start] {
                continue;
            }
            let mut s = start;
            if active_edges.iter().any(|&a| !a) {
                while active_edges[(s + n_edges - 1) % n_edges] && !visited[(s + n_edges - 1) % n_edges] {
                    s = (s + n_edges - 1) % n_edges;
                    if s == start { break; }
                }
            }
            let mut line = vec![perimeter[s]];
            let mut gate_s = None;
            let mut acc = 0.0f32;
            let mut cur = s;
            while active_edges[cur] && !visited[cur] {
                visited[cur] = true;
                let pa = perimeter[cur];
                let pb = perimeter[(cur + 1) % n_edges];
                if cur == gate_edge {
                    gate_s = Some(acc + (gate_pos[0] - pa[0]).hypot(gate_pos[1] - pa[1]));
                }
                acc += (pb[0] - pa[0]).hypot(pb[1] - pa[1]);
                line.push(pb);
                cur = (cur + 1) % n_edges;
                if cur == s { break; }
            }
            if line.len() >= 2 {
                edge_runs.push((line, gate_s));
            }
        }
        let use_custom = !g.presets.resolved_fence.is_empty();
        for (line, gate_s) in edge_runs {
            let mut total = 0.0f32;
            for w in line.windows(2) {
                total += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            }
            let mut openings = Vec::new();
            if let Some(gs) = gate_s {
                let mut main_gap = FenceOpening { at: gs, width: (gate_half[0] * 2.0).max(6.0), ..Default::default() };
                main_gap.set_kind(OpeningKind::Gap, false);
                openings.push(main_gap);
            }
            if !use_custom {
                let mut s_pos = seg_len;
                while s_pos < total - seg_len {
                    let near_gate = gate_s.is_some_and(|gs| (s_pos - gs).abs() < gate_half[0] + seg_len * 1.5);
                    if !near_gate && rng.gen_bool(hole_rate) {
                        let mut dmg = FenceOpening { at: s_pos, width: 0.0, ..Default::default() };
                        dmg.set_kind(OpeningKind::Damaged, false);
                        openings.push(dmg);
                    }
                    s_pos += seg_len + g.fence_spacing.max(0.0);
                }
            }
            let fg = FenceGen {
                model: if use_custom { g.presets.resolved_fence[0].0.clone() } else { f_model.to_string() },
                resolved: if use_custom { g.presets.resolved_fence.clone() } else { Vec::new() },
                spacing: g.fence_spacing,
                join_corners: true,
                close_corners: false,
                follow_slope: true,
                fill_with_shorter: true,
                openings,
                seed: rng.gen(),
                ..Default::default()
            };
            let _ = f_hole;
            let objs = gen::fence_objects(b.w, b.db, &line, &fg);
            let mut placed_fps = Vec::with_capacity(objs.len());
            for o in objs {
                if !b.on_dry_land([o.x, o.z]) {
                    continue;
                }
                let path = b.w.objects.models[o.model as usize].path.clone();
                let info = b.db.get(&path);
                let fp = if info.known { Footprint::of(&o, &info) } else { Footprint::new([o.x, o.z], o.yaw, [seg_len * 0.5, 0.25]) };
                if !b.solids.iter().any(|s| s.gap(&fp) < -0.15) {
                    placed_fps.push(fp);
                    b.out.objects.push(o);
                }
            }
            b.solids.extend(placed_fps);
        }
    }

    // ---------------------------------------------------------------- access road, parking & walkways
    job.stage("Laying access road and camp walkways");
    let inside_gate = [gate_pos[0] - out_x * 9.0, gate_pos[1] - out_z * 9.0];
    let outside_gate = [gate_pos[0] + out_x * 14.0, gate_pos[1] + out_z * 14.0];

    // Parking pull-off & abandoned wrecks near the entrance (left or right side by seed)
    if details > 0.2 {
        let park_side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let park_c = [gate_pos[0] + ex * park_side * rng.gen_range(9.0..13.0) + out_x * rng.gen_range(10.0..15.0), gate_pos[1] + ez * park_side * rng.gen_range(9.0..13.0) + out_z * rng.gen_range(10.0..15.0)];
        let park_foot = Footprint::new(park_c, gate_yaw, [6.5, 5.5]);
        if b.on_dry_land(park_c) {
            b.parking_polys.push(park_foot.corners().to_vec());
            let n_cars = rng.gen_range(1..=if n_cabins >= 8 { 3usize } else { 2 });
            for k in 0..n_cars {
                let offset = (k as f32 - (n_cars as f32 - 1.0) * 0.5) * 4.2;
                let wp = [park_c[0] + ex * offset, park_c[1] + ez * offset + rng.gen_range(-1.4..1.4) * org];
                let wy = gate_yaw + 90.0 + rng.gen_range(-18.0..18.0) * org;
                let wfoot = Footprint::new(wp, wy, [1.5, 3.0]);
                if b.on_dry_land(wp) && b.fits_solid(&wfoot, 0.8) && footprint_slope_deg(b.w, &wfoot) <= g.max_slope {
                    let wm = *WRECKS.choose(&mut rng).unwrap();
                    b.place_obj(wm, wp, wy, [1.5, 3.0], true, false, false);
                    b.place_obj(WRECK_DECAL, wp, wy, [1.2, 2.5], false, false, false);
                }
            }
            if !liv && details > 0.45 && rng.gen_bool(0.75) {
                for s in 0..4 {
                    let d_out = 5.0 + s as f32 * 5.5;
                    for side in [-1.0f32, 1.0] {
                        let bp = [gate_pos[0] + out_x * d_out + ex * side * 4.2, gate_pos[1] + out_z * d_out + ez * side * 4.2];
                        if b.on_dry_land(bp) {
                            b.place_obj(BOUNDARY_STONE, bp, gate_yaw, [0.2, 0.2], false, false, false);
                        }
                    }
                }
            }
        }
    }

    // Real DayZ road route leading through the gate to a nearby road (or curving out ~45 m)
    if g.road {
        let mut road_pts = vec![inside_gate, gate_pos, outside_gate];
        if let Some((rp, d)) = near_road.filter(|(_, d)| *d > 14.0) {
            let mid = [
                (outside_gate[0] + rp[0]) * 0.5 + ex * rng.gen_range(-8.0..8.0) * org,
                (outside_gate[1] + rp[1]) * 0.5 + ez * rng.gen_range(-8.0..8.0) * org,
            ];
            if d > 40.0 {
                road_pts.push(mid);
            }
            road_pts.push(rp);
        } else {
            let curve_dir = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            let p1 = [outside_gate[0] + out_x * 16.0 + ex * curve_dir * 4.0 * org, outside_gate[1] + out_z * 16.0 + ez * curve_dir * 4.0 * org];
            let p2 = [p1[0] + out_x * 18.0 + ex * curve_dir * 10.0 * org, p1[1] + out_z * 18.0 + ez * curve_dir * 10.0 * org];
            if b.on_dry_land(p1) {
                road_pts.push(p1);
            }
            if b.on_dry_land(p2) {
                road_pts.push(p2);
            }
        }
        b.clear_lines.push((road_pts.clone(), 5.0));
        for seg in road_pts.windows(2) {
            b.parking_polys.push(strip_polygon(seg[0], seg[1], 3.4));
        }
        if let Some(family) = pick_road_family(catalog, &g.road_family, liv) {
            let settings = RoutingSettings::default();
            let req = RouteRequest {
                family: family.clone(),
                points: road_pts.clone(),
                terrain_route: false,
                settings: settings.clone(),
                forbidden: Vec::new(),
                roads: Vec::new(),
                start: None,
                laid: Vec::new(),
                decks: Vec::new(),
                water: InlandWater::default(),
                motorway: None,
            };
            if let Ok(road) = gen::build_route(b.w, db, &req, catalog, job) {
                let width = if family.to_ascii_lowercase().starts_with("mud") { 5.2 } else { 6.4 };
                let profile = if g.flatten {
                    road.centerline.iter().map(|&[x, z]| [x, z, b.w.height.sample(x, z)]).collect()
                } else {
                    Vec::new()
                };
                b.out.roads.push(TownRoad {
                    name: "Camp access road".into(),
                    family,
                    points: road_pts,
                    road,
                    settings,
                    profile,
                    width,
                    motorway: None,
                });
            }
        }
    }

    // Internal branching walkways connecting gate -> hub -> glades/campfire -> cabins
    let heart = campfire_pos.unwrap_or(poly_c);
    b.lay_walkway(inside_gate, heart, &mut rng);
    if glade_hearts.len() == 2 {
        b.lay_walkway(glade_hearts[0], glade_hearts[1], &mut rng);
        b.lay_walkway(inside_gate, glade_hearts[0], &mut rng);
    }
    if let Some(ref p) = pub_pose {
        let p_front = to_world_vec(0.0, -(p.foot.half[1] + 2.0), p.yaw);
        let p_door = [p.pos[0] + p_front[0], p.pos[1] + p_front[1]];
        b.lay_walkway(inside_gate, p_door, &mut rng);
        b.lay_walkway(heart, p_door, &mut rng);
    }
    if let Some(ref cl) = clinic_pose {
        let c_front = if liv { to_world_vec(0.0, -(cl.foot.half[1] + 2.0), cl.yaw) } else { to_world_vec(cl.foot.half[0] + 2.0, 0.0, cl.yaw) };
        b.lay_walkway(inside_gate, [cl.pos[0] + c_front[0], cl.pos[1] + c_front[1]], &mut rng);
    }
    for (i, c) in cabins.iter().enumerate() {
        if i % 2 == 0 || cabins.len() <= 5 {
            let porch = to_world_vec(0.0, -5.8, c.yaw);
            let vp = [c.pos[0] + porch[0], c.pos[1] + porch[1]];
            let target = if glade_hearts.len() == 2 {
                let d0 = (vp[0] - glade_hearts[0][0]).hypot(vp[1] - glade_hearts[0][1]);
                let d1 = (vp[0] - glade_hearts[1][0]).hypot(vp[1] - glade_hearts[1][1]);
                if d0 < d1 { glade_hearts[0] } else { glade_hearts[1] }
            } else {
                heart
            };
            if (vp[0] - target[0]).hypot(vp[1] - target[1]) < 45.0 {
                b.lay_walkway(target, vp, &mut rng);
            }
        }
    }

    // ---------------------------------------------------------------- interior shade trees & bushes (natural clumps + singles)
    job.stage("Placing interior trees and painting ground");
    let tree_density = g.trees.clamp(0.0, 1.0);
    if tree_density > 0.01 {
        let trees: &[&str] = if liv { &TREES_LIVONIA } else { &TREES_CHERNO };
        let bushes: &[&str] = if liv { &BUSHES_LIVONIA } else { &BUSHES_CHERNO };
        let (mut px0, mut px1, mut pz0, mut pz1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in &perimeter {
            px0 = px0.min(p[0]);
            px1 = px1.max(p[0]);
            pz0 = pz0.min(p[1]);
            pz1 = pz1.max(p[1]);
        }
        let area_est = ((px1 - px0) * (pz1 - pz0)).max(400.0);
        let attempts = ((area_est / 150.0) * tree_density * rng.gen_range(0.75..1.35)) as usize;
        for _ in 0..attempts.clamp(8, 130) {
            let p = [rng.gen_range(px0..px1), rng.gen_range(pz0..pz1)];
            if !crate::shapes::point_in_polygon(&perimeter, p[0], p[1]) {
                continue;
            }
            if (p[0] - gate_pos[0]).hypot(p[1] - gate_pos[1]) < 12.0 {
                continue;
            }
            if !b.on_dry_land(p) {
                continue;
            }
            if b.clear_lines.iter().any(|(l, r)| l.windows(2).any(|s| crate::footprint::to_segment(p, s[0], s[1]).0 < *r + 1.8)) {
                continue;
            }
            if rng.gen_bool(0.55) {
                let foot = Footprint::new(p, 0.0, [2.8, 2.8]);
                if b.fits_solid(&foot, 2.8) {
                    let tm = *trees.choose(&mut rng).unwrap();
                    let idx = b.place_obj(tm, p, rng.gen_range(0.0..360.0), [2.8, 2.8], true, false, false);
                    b.out.objects[idx].scale = rng.gen_range(0.82..1.18);
                    // Small undergrowth bush beside some shade trees for woodland depth
                    if rng.gen_bool(0.45) {
                        let ba = rng.gen_range(0.0..TAU);
                        let bp = [p[0] + ba.cos() * rng.gen_range(2.2..3.6), p[1] + ba.sin() * rng.gen_range(2.2..3.6)];
                        if b.on_dry_land(bp) && b.fits_solid(&Footprint::new(bp, 0.0, [1.1, 1.1]), 0.8) {
                            let bm = *bushes.choose(&mut rng).unwrap();
                            let bi = b.place_obj(bm, bp, rng.gen_range(0.0..360.0), [1.1, 1.1], false, false, false);
                            b.out.objects[bi].scale = rng.gen_range(0.8..1.15);
                        }
                    }
                }
            } else {
                let foot = Footprint::new(p, 0.0, [1.2, 1.2]);
                if b.fits_solid(&foot, 1.2) {
                    let bm = *bushes.choose(&mut rng).unwrap();
                    let idx = b.place_obj(bm, p, rng.gen_range(0.0..360.0), [1.2, 1.2], false, false, false);
                    b.out.objects[idx].scale = rng.gen_range(0.8..1.18);
                }
            }
        }
    }

    // ---------------------------------------------------------------- ground painting & plant clearing
    if g.paint {
        let find_surf = |name: &str, guesses: &[&str]| -> Option<u8> {
            if !name.trim().is_empty() {
                return b.w.layer_index(name).map(|i| i as u8);
            }
            guesses
                .iter()
                .find_map(|guess| {
                    b.w.layers.iter().position(|l| {
                        l.name.to_ascii_lowercase().contains(guess)
                            || crate::surfaces::layer_stem(&l.texture).to_ascii_lowercase().contains(guess)
                    })
                })
                .map(|i| i as u8)
        };
        let yard = find_surf(&g.yard_surface, &["cp_grass", "en_grass1", "en_grass2", "sa_grass", "grass"]);
        let dirt = find_surf(&g.path_surface, &["cp_dirt", "en_soil", "sa_soil", "dirt", "soil"]);
        let park = find_surf(&g.parking_surface, &["cp_gravel", "cp_dirt", "en_soil", "gravel", "dirt"]);

        if let Some(layer) = yard {
            b.out.paint.push(TownPaint { layer, polygons: vec![offset_polygon(&perimeter, 2.0)] });
        }
        if let Some(layer) = dirt {
            if !b.dirt_polys.is_empty() {
                b.out.paint.push(TownPaint { layer, polygons: std::mem::take(&mut b.dirt_polys) });
            }
        }
        if let Some(layer) = park {
            if !b.parking_polys.is_empty() {
                b.out.paint.push(TownPaint { layer, polygons: std::mem::take(&mut b.parking_polys) });
            }
        }
    }

    if g.clear {
        let clear_poly = offset_polygon(&perimeter, 3.0);
        b.out.cleared = Clearing::new(vec![clear_poly], std::mem::take(&mut b.clear_lines), KeptSurfaces::default());
    }

    b.out.perimeter = perimeter;
    Ok(b.out)
}

// ---------------------------------------------------------------- tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terrain::Heightmap;
    use crate::world::{SurfaceLayer, World, WorldMeta};
    use std::path::PathBuf;

    fn flat_world() -> World {
        let mut w = World::new(WorldMeta::new("TestCamp", 256, 4.0), 50.0);
        w.height = Heightmap::new(256, 256, 4.0, 50.0);
        w.layers = vec![
            SurfaceLayer { name: "cp_grass".into(), color: [80, 140, 60], texture: "cp_grass_co.paa".into(), material: String::new() },
            SurfaceLayer { name: "cp_dirt".into(), color: [130, 100, 70], texture: "cp_dirt_co.paa".into(), material: String::new() },
            SurfaceLayer { name: "cp_gravel".into(), color: [140, 140, 140], texture: "cp_gravel_co.paa".into(), material: String::new() },
        ];
        w
    }

    #[test]
    fn generates_chernarus_and_livonia_camps_without_cabin_overlap() {
        let db = ModelDb::new(PathBuf::from("nonexistent_work_drive"));
        for style in CampStyle::ALL {
            for layout in CampLayout::ALL {
                let mut w = flat_world();
                let mut g = CampGen::preset(style);
                g.layout = layout;
                g.seed = 42;
                let area = Area::round([512.0, 512.0], 95.0);
                let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
                assert!(res.homes >= 3, "expected cabins for {style:?}/{layout:?}, got {}", res.homes);
                assert!(res.objects.len() > 40, "expected rich detail objects, got {}", res.objects.len());
                assert!(!res.pads.is_empty(), "expected terrain pads when flatten=true");
                assert!(!res.paint.is_empty(), "expected ground surface painting");

                let cabins: Vec<Footprint> = res
                    .objects
                    .iter()
                    .filter(|o| w.objects.model_path(o).contains("camp_house_"))
                    .map(|o| Footprint::new([o.x, o.z], o.yaw, [3.85, 5.2]))
                    .collect();
                assert_eq!(cabins.len(), res.homes);
                for i in 0..cabins.len() {
                    for j in (i + 1)..cabins.len() {
                        assert!(cabins[i].gap(&cabins[j]) >= 1.5, "cabins {i} and {j} overlap in {style:?}/{layout:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn livonia_uses_uniform_cabin_color_and_chernarus_mixes() {
        let db = ModelDb::new(PathBuf::from("nonexistent_work_drive"));
        let area = Area::round([512.0, 512.0], 100.0);

        let mut w_liv = flat_world();
        let mut g_liv = CampGen::preset(CampStyle::Livonia);
        g_liv.cabins = 7;
        g_liv.seed = 7;
        let res_liv = build(&mut w_liv, &db, &[], &area, &g_liv, &Job::default()).unwrap();
        let liv_models: std::collections::HashSet<&str> = res_liv
            .objects
            .iter()
            .map(|o| w_liv.objects.model_path(o))
            .filter(|p| p.contains("camp_house_"))
            .collect();
        assert_eq!(liv_models.len(), 1, "Livonia camp should use one uniform cabin color: {liv_models:?}");

        let mut w_ch = flat_world();
        let mut g_ch = CampGen::preset(CampStyle::Chernarus);
        g_ch.cabins = 9;
        g_ch.seed = 7;
        let res_ch = build(&mut w_ch, &db, &[], &area, &g_ch, &Job::default()).unwrap();
        let ch_models: std::collections::HashSet<&str> = res_ch
            .objects
            .iter()
            .map(|o| w_ch.objects.model_path(o))
            .filter(|p| p.contains("camp_house_"))
            .collect();
        assert!(ch_models.len() >= 2, "Chernarus camp should mix cabin colors: {ch_models:?}");
    }

    #[test]
    fn different_seeds_produce_distinct_camp_layouts() {
        let db = ModelDb::new(PathBuf::from("nonexistent_work_drive"));
        let area = Area::round([512.0, 512.0], 100.0);
        // Lock heading so rotation alone cannot make two camps look different.
        let mut pub_offsets: Vec<(f32, f32)> = Vec::new();
        let mut cabin_spreads: Vec<f32> = Vec::new();
        let mut has_football = 0usize;
        let mut has_volleyball = 0usize;
        for seed in 1..=10u64 {
            let mut w = flat_world();
            let mut g = CampGen::preset(CampStyle::Chernarus);
            g.seed = seed;
            g.heading = Some(0.0);
            let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
            let cabins: Vec<[f32; 2]> = res
                .objects
                .iter()
                .filter(|o| w.objects.model_path(o).contains("camp_house_"))
                .map(|o| [o.x, o.z])
                .collect();
            let cx = cabins.iter().map(|p| p[0]).sum::<f32>() / cabins.len().max(1) as f32;
            let cz = cabins.iter().map(|p| p[1]).sum::<f32>() / cabins.len().max(1) as f32;
            let mean_r = cabins.iter().map(|p| (p[0] - cx).hypot(p[1] - cz)).sum::<f32>() / cabins.len().max(1) as f32;
            cabin_spreads.push(mean_r);
            if let Some(pub_obj) = res.objects.iter().find(|o| w.objects.model_path(o).contains("village_pub")) {
                pub_offsets.push((pub_obj.x - cx, pub_obj.z - cz));
            }
            if res.objects.iter().any(|o| w.objects.model_path(o).contains("football_gate")) {
                has_football += 1;
            } else if res.objects.iter().any(|o| w.objects.model_path(o).contains("football_line")) {
                has_volleyball += 1;
            }
        }
        // Canteen should appear both ahead (-Z) and behind/beside (+Z / ±X) across seeds, not always in front.
        assert!(pub_offsets.iter().any(|&(_, dz)| dz < -5.0), "expected some front-hub canteens: {pub_offsets:?}");
        assert!(pub_offsets.iter().any(|&(_, dz)| dz > 5.0), "expected some rear-anchor canteens: {pub_offsets:?}");
        assert!(has_football > 0 && has_volleyball > 0, "expected Auto sport to vary between football ({has_football}) and volleyball ({has_volleyball})");
        let min_r = cabin_spreads.iter().cloned().fold(f32::MAX, f32::min);
        let max_r = cabin_spreads.iter().cloned().fold(0.0f32, f32::max);
        assert!(max_r - min_r > 4.0, "expected noticeably different camp silhouettes across seeds: {cabin_spreads:?}");
    }

    #[test]
    fn stays_inside_polygon_and_skips_steep_cliffs() {
        let db = ModelDb::new(PathBuf::from("nonexistent_work_drive"));
        let mut w = flat_world();
        // Make east half of map a steep 40-deg cliff
        for j in 0..w.height.rows {
            for i in 140..w.height.cols {
                w.height.set(i, j, 50.0 + (i - 140) as f32 * 4.0);
            }
        }
        let poly = vec![[400.0, 400.0], [620.0, 400.0], [620.0, 620.0], [400.0, 620.0]];
        let area = Area::of(vec![poly.clone()]).unwrap();
        let mut g = CampGen::preset(CampStyle::Chernarus);
        g.cabins = 6;
        g.max_slope = 10.0;
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        assert!(res.homes >= 2);
        for o in &res.objects {
            if w.objects.model_path(o).contains("camp_house_") {
                assert!(crate::shapes::point_in_polygon(&poly, o.x, o.z), "cabin outside polygon");
                assert!(terrain_slope_deg(&w, [o.x, o.z]) <= g.max_slope + 0.5, "cabin on steep cliff");
            }
        }
    }

    #[test]
    fn camp_large_custom_prefab_expands_perimeter_without_dropping_it() {
        let db = ModelDb::new(PathBuf::from("nonexistent_work_drive"));
        let mut w = flat_world();
        let mut g = CampGen::preset(CampStyle::Chernarus);
        g.radius = 42.0;
        g.cabins = 2;
        g.canteen = true;
        let big = Prefab {
            id: 999,
            name: "BigHall".into(),
            folder: String::new(),
            place: None,
            front: Default::default(),
            items: vec![
                crate::library::PrefabItem { model: VILLAGE_PUB.into(), x: -24.0, elevation: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 },
                crate::library::PrefabItem { model: VILLAGE_PUB.into(), x: 24.0, elevation: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 },
            ],
        };
        g.presets.canteen = Some(999);
        g.presets.resolve_prefabs(&[big], &[]);
        let area = Area::round([512.0, 512.0], g.radius);
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        assert!(res.perimeter.len() >= 3, "expected fitted perimeter");
        let max_r = res.perimeter.iter().map(|p| (p[0] - 512.0).hypot(p[1] - 512.0)).fold(0.0f32, f32::max);
        assert!(max_r > g.radius, "perimeter ({max_r:.1} m) should expand beyond radius ({:.1} m)", g.radius);
    }
}
