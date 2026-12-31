//! Civilian and military airfield generator (`GeneratorKind::Airfield`).
//!
//! Built directly from WRP and ODOL measurements of real DayZ airfields on ChernarusPlus
//! (NWAF, NEAF Krasnostav, Balota), Livonia (Gliniska) and Sakhal (Nogovo / Burukan):
//!
//! * **Shared runway engine**: delegates the 6-layer runway, parallel taxiway, connectors,
//!   markings, decay, grass tufts, and edge/PAPI/approach lights to [`crate::runway`].
//! * **Verified composite assemblies**:
//!   - `airfield_servicehangar_l` + `airfield_servicehangar_r` fused at `local(right=0, dir=+49.95 m, dyaw=0)`.
//!   - `airfield_hangar_green` oriented with its `-Z` gate facing the apron and runway.
//!   - `mil_aircraftshelter` full 5-part kit with `door_l/r` and `grass_l/r` offset at exact
//!     `local(dir=-22.00 m)` (verified across all 19 NWAF shelters) and doors facing the taxiway.
//!   - `airfield_small_control` + `airfield_small_hangar` (Krasnostav NEAF & Balota) placed at
//!     exact shared origin & yaw facing the runway.
//! * **Perimeter fences** built with [`crate::gen::fence_objects`] (proper axis detection, corner
//!   joining, slope following, gate gaps, breaches, damaged panels, custom fence presets).
//! * **Seed-driven variation**: `seed` flips the airfield side relative to the runway, selects
//!   between distinct zone layouts, shifts buildings, varies HAS herringbone angles and door
//!   openings, swaps barracks/tent/vehicle models, and repositions gates and breaches.
//! * **Natural grass ground**: automatic `yard_surface` selects grass (`cp_grass*`, `en_grass*`,
//!   `sa_grass*`, `grass`), never bare brown `soil`.
//! * **Per-element presets**: [`AirfieldPresets`] lets users plug library `ObjectPreset`s into
//!   hangars, shelters, barracks, camps, vehicles, details, and the perimeter fence.

use anyhow::Result;
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::footprint::{Footprint, Point, Solids};
use crate::gen::{self, InlandWater, RouteRequest};
use crate::keypoints::KeyPoint;
use crate::library::{new_id, FenceGen, FenceOpening, ObjectPreset, OpeningKind, Prefab};
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::runway::{self, RunwayFrame, RunwayGen, TaxiwaySide, CONCRETE_HINTS, GRASS_HINTS};
use crate::town::{Area, Clearing, KeptSurfaces, Town, TownPaint, TownRoad};
use crate::world::{ModMode, ModShape, TerrainModifier, World};
use crate::Job;

pub use crate::runway::RunwaySurface as AirfieldSurface;

// ---------------------------------------------------------------- vanilla model catalogue

const AIRFIELD_LAMP: &str = r"dz\structures\specific\airfields\airfield_lamp.p3d";
const LIGHT_REFLECTOR: &str = r"dz\structures\specific\airfields\airfield_light_reflector.p3d";

const MIL_ATC_BIG: &str = r"dz\structures\military\airfield\mil_atc_big.p3d";
const MIL_ATC_SMALL: &str = r"dz\structures\military\airfield\mil_atc_small.p3d";
const MIL_AIRFIELD_HQ: &str = r"dz\structures\military\airfield\mil_airfield_hq.p3d";
const MIL_FIRESTATION: &str = r"dz\structures\residential\firedep\mil_firestation.p3d";
const RADAR_TALL: &str = r"dz\structures\military\airfield\airfield_radar_tall.p3d";
const SERVICE_HANGAR_L: &str = r"dz\structures\military\airfield\airfield_servicehangar_l.p3d";
const SERVICE_HANGAR_R: &str = r"dz\structures\military\airfield\airfield_servicehangar_r.p3d";
const HANGAR_GREEN: &str = r"dz\structures\military\airfield\airfield_hangar_green.p3d";
const HAS_BODY: &str = r"dz\structures\military\airfield\mil_aircraftshelter.p3d";
const HAS_DOOR_L: &str = r"dz\structures\military\airfield\mil_aircraftshelter_door_l.p3d";
const HAS_DOOR_R: &str = r"dz\structures\military\airfield\mil_aircraftshelter_door_r.p3d";
const HAS_GRASS_L: &str = r"dz\structures\military\airfield\mil_aircraftshelter_grass_l.p3d";
const HAS_GRASS_R: &str = r"dz\structures\military\airfield\mil_aircraftshelter_grass_r.p3d";
const BLAST_COVER_2: &str = r"dz\structures\military\airfield\mil_blastcover2.p3d";
const BLAST_COVER_2_G: &str = r"dz\structures\military\airfield\mil_blastcover2_grass.p3d";
const BLAST_COVER_4: &str = r"dz\structures\military\airfield\mil_blastcover4.p3d";
const BLAST_COVER_4_GL: &str = r"dz\structures\military\airfield\mil_blastcover4_grass_l.p3d";
const BLAST_COVER_4_GR: &str = r"dz\structures\military\airfield\mil_blastcover4_grass_r.p3d";
const TANK_1: &str = r"dz\structures\military\airfield\mil_reinforcedtank1.p3d";
const TANK_1_G: &str = r"dz\structures\military\airfield\mil_reinforcedtank1_grass.p3d";
const TANK_2: &str = r"dz\structures\military\airfield\mil_reinforcedtank2.p3d";
const TANK_2_GL: &str = r"dz\structures\military\airfield\mil_reinforcedtank2_grass_l.p3d";
const TANK_2_GR: &str = r"dz\structures\military\airfield\mil_reinforcedtank2_grass_r.p3d";
const TANK_2_GT: &str = r"dz\structures\military\airfield\mil_reinforcedtank2_grass_top.p3d";

const BARRACKS: &[&str] = &[
    r"dz\structures\military\houses\mil_barracks1.p3d",
    r"dz\structures\military\houses\mil_barracks2.p3d",
    r"dz\structures\military\houses\mil_barracks3.p3d",
    r"dz\structures\military\houses\mil_barracks4.p3d",
    r"dz\structures\military\houses\mil_barracks5.p3d",
];
const MIL_TENTS: &[&str] = &[
    r"dz\structures\military\improvised\mil_tent_big1_1.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_2.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_3.p3d",
    r"dz\structures\military\improvised\mil_tent_big2_1.p3d",
    r"dz\structures\military\improvised\mil_tent_big3.p3d",
    r"dz\structures\military\improvised\mil_tent_big4.p3d",
];
const CAMONET_ROOF: &str = r"dz\structures\military\improvised\mil_camonet_roof_east.p3d";
const CAMONET_BIG: &str = r"dz\structures\military\improvised\mil_camonet_big_east.p3d";
const HBARRIER_6M: &str = r"dz\structures\military\improvised\hbarrier_6m.p3d";
const HBARRIER_4M: &str = r"dz\structures\military\improvised\hbarrier_4m.p3d";
const HBARRIER_1M: &str = r"dz\structures\military\improvised\hbarrier_1m.p3d";
const HBARRIER_ROUND: &str = r"dz\structures\military\improvised\hbarrier_round.p3d";
const RB_CNC_BLOCK: &str = r"dz\structures\military\improvised\roadblock_cncblock.p3d";
const RB_PILLBOX: &str = r"dz\structures\military\improvised\roadblock_pillbox.p3d";
const RB_BAGS_LONG: &str = r"dz\structures\military\improvised\roadblock_bags_long.p3d";
const BAGFENCE_3M: &str = r"dz\structures\military\misc\misc_bagfence_3m.p3d";
const RAZORWIRE: &str = r"dz\structures\military\misc\misc_razorwire.p3d";
const NEST_WATCHTOWER: &str = r"dz\structures\military\improvised\mil_fortified_nest_watchtower.p3d";
const NEST_SMALL: &str = r"dz\structures\military\improvised\mil_fortified_nest_small.p3d";
const GUNRACK: &str = r"dz\structures\military\misc\misc_gunrack.p3d";
const FLAGPOLE: &str = r"dz\structures\military\misc\misc_flagpole.p3d";
const ANTENNA: &str = r"dz\structures\military\misc\misc_antenna.p3d";
const CNC_BLOCK_STRIPES: &str = r"dz\structures\military\misc\misc_concreteblock2_stripes.p3d";
const CNC_BLOCK: &str = r"dz\structures\military\misc\misc_concreteblock2.p3d";
const TOWER_SMALL: &str = r"dz\structures\military\houses\mil_tower_small.p3d";

const MIL_VEHICLES: &[&str] = &[
    r"dz\structures\wrecks\vehicles\wreck_ural.p3d",
    r"dz\structures\wrecks\vehicles\wreck_uaz.p3d",
    r"dz\structures\wrecks\vehicles\wreck_brdm.p3d",
    r"dz\structures\wrecks\vehicles\wreck_bmp1.p3d",
    r"dz\structures\wrecks\vehicles\wreck_bmp2.p3d",
    r"dz\structures\wrecks\vehicles\wreck_t72_chassis.p3d",
    r"dz\structures\wrecks\vehicles\wreck_truck01_aban1_green.p3d",
    r"dz\structures\wrecks\vehicles\wreck_offroad02_aban1.p3d",
    r"dz\structures\wrecks\vehicles\wreck_offroad02_aban2.p3d",
    r"dz\structures\wrecks\vehicles\wreck_trailer_closed.p3d",
];
const WRECK_FIRETRUCK_1: &str = r"dz\structures\wrecks\vehicles\wreck_truck01_aban1_firetruck.p3d";
const WRECK_FIRETRUCK_2: &str = r"dz\structures\wrecks\vehicles\wreck_truck01_aban2_firetruck.p3d";
const WRECK_CISTERN: &str = r"dz\structures\wrecks\vehicles\wreck_trailer_cistern.p3d";
const WRECK_POWGEN: &str = r"dz\structures\wrecks\vehicles\wreck_powgen.p3d";
const WRECK_C130J: &str = r"dz\structures\wrecks\aircraft\wreck_c130j_cargo.p3d";
const WRECK_MI8: &str = r"dz\structures\wrecks\aircraft\wreck_mi8.p3d";
const WRECK_DECAL_1: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small1.p3d";
const WRECK_DECAL_2: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small2.p3d";

const CIV_VEHICLES: &[&str] = &[
    r"dz\structures\wrecks\vehicles\wreck_sed01_aban1_white.p3d",
    r"dz\structures\wrecks\vehicles\wreck_sed01_aban1_black.p3d",
    r"dz\structures\wrecks\vehicles\wreck_sed02_aban1_yellow.p3d",
    r"dz\structures\wrecks\vehicles\wreck_sed02_aban2_grey.p3d",
    r"dz\structures\wrecks\vehicles\wreck_hb01_aban1_white.p3d",
    r"dz\structures\wrecks\vehicles\wreck_hb02_aban1_red.p3d",
    r"dz\structures\wrecks\vehicles\wreck_hb02_aban1_blue.p3d",
    r"dz\structures\wrecks\vehicles\wreck_uaz.p3d",
    r"dz\structures\wrecks\vehicles\wreck_ural.p3d",
    r"dz\structures\wrecks\vehicles\wreck_offroad02_aban2.p3d",
];
const WRECK_IKARUS: &str = r"dz\structures\wrecks\vehicles\wreck_ikarus.p3d";

const MED_TENT_BIG: &str = r"dz\structures\residential\medical\medical_tent_big.p3d";
const MED_TENT_SHOWER: &str = r"dz\structures\residential\medical\medical_tent_shower.p3d";
const STRETCHER_GREEN: &str = r"dz\structures\furniture\beds\stretcher_green.p3d";
const STRETCHER_RED: &str = r"dz\structures\furniture\beds\stretcher_red.p3d";
const HOSPITAL_BED: &str = r"dz\structures\furniture\hospital_transport_bed\hospital_transport_bed.p3d";
const PATIENT_MONITOR: &str = r"dz\structures\furniture\medical\patient_monitor\patient_monitor.p3d";
const MEDICAL_TABLE: &str = r"dz\structures\furniture\medical\medical_table\medical_table.p3d";
const WINDBREAK: &str = r"dz\structures\residential\misc\misc_windbreak.p3d";
const TABLE_CAMP: &str = r"dz\structures\residential\misc\misc_table_camp.p3d";
const CHAIR_CAMP: &str = r"dz\structures\residential\misc\misc_chair_camp1.p3d";
const TOILET_MOBILE: &str = r"dz\structures\residential\misc\misc_toilet_mobile.p3d";
const BOUNDARYSTONE: &str = r"dz\structures\residential\misc\misc_boundarystone_plastic.p3d";

const MIL_DETAILS: &[&str] = &[
    r"dz\structures\industrial\misc\misc_pallet.p3d",
    r"dz\structures\industrial\misc\misc_pallets3.p3d",
    r"dz\structures\residential\misc\misc_boxwooden.p3d",
    r"dz\structures\military\misc\misc_supplybox1.p3d",
    r"dz\structures\military\misc\misc_supplybox2.p3d",
    r"dz\structures\industrial\misc\misc_tirepile.p3d",
    r"dz\structures\industrial\misc\misc_tirepile_group.p3d",
    r"dz\structures\residential\misc\garbage_groundsq_5m.p3d",
    r"dz\structures\residential\misc\garbage_pile2.p3d",
];
const CIV_DETAILS: &[&str] = &[
    r"dz\structures\industrial\misc\misc_pallet.p3d",
    r"dz\structures\industrial\misc\misc_pallets3.p3d",
    r"dz\structures\residential\misc\misc_boxwooden.p3d",
    r"dz\structures\industrial\misc\misc_tirepile.p3d",
    r"dz\structures\residential\misc\garbage_pile5.p3d",
    r"dz\structures\industrial\misc\misc_haybale.p3d",
    r"dz\structures\industrial\misc\misc_haybale_decayed.p3d",
];
const LAMP_IND: &str = r"dz\structures\industrial\misc\lamp_ind.p3d";
const PIPE_20M: &str = r"dz\structures\industrial\pipes\pipe_small_20m.p3d";
const SHED_OPEN_SMALL: &str = r"dz\structures\industrial\sheds\shed_open_small.p3d";
const TANK_SMALL_RUSTY: &str = r"dz\structures\industrial\tanks\tank_small_rusty.p3d";
const TANK_MEDIUM: &str = r"dz\structures\industrial\tanks\tank_medium.p3d";
const TANK_SMALL_GAS: &str = r"dz\structures\industrial\tanks\tank_small_gas.p3d";
const CONTAINER_1C: &str = r"dz\structures\industrial\containers\container_1c.p3d";
const CONTAINER_1D: &str = r"dz\structures\industrial\containers\container_1d.p3d";
const CONTAINER_1MO: &str = r"dz\structures\industrial\containers\container_1mo.p3d";
const CONTAINER_1MOH: &str = r"dz\structures\industrial\containers\container_1moh.p3d";
const CONTAINER_1BO: &str = r"dz\structures\industrial\containers\container_1bo.p3d";
const HELI_ARMY: &str = r"dz\structures\roads\decals\decal_heli_army.p3d";

const SMALL_CONTROL: &str = r"dz\structures\specific\airfields\airfield_small_control.p3d";
const SMALL_HANGAR: &str = r"dz\structures\specific\airfields\airfield_small_hangar.p3d";
const SAKHAL_MAIN: &str = r"dz\structures_sakhal\specific\airport\airport_small_main.p3d";
const SAKHAL_HANGAR: &str = r"dz\structures_sakhal\specific\airport\airport_small_hangar.p3d";
const SAKHAL_HANGAR2: &str = r"dz\structures_sakhal\specific\airport\airport_small_hangar2.p3d";
const STATIC_AN2: &str = r"dz\structures_sakhal\wrecks\static_an2.p3d";
const STATIC_MI8_CIV: &str = r"dz\structures_sakhal\wrecks\static_mi8_civilian.p3d";
const GARAGE_ROW_BIG: &str = r"dz\structures\industrial\garages\garage_row_big.p3d";
const WORKSHOP_1: &str = r"dz\structures\industrial\houses\workshop1.p3d";
const GUARDHOUSE: &str = r"dz\structures\industrial\houses\guardhouse.p3d";

const WALL_CNC_4: &str = r"dz\structures\walls\wall_indcnc_4.p3d";
const WALL_FNC_9: &str = r"dz\structures\walls\wall_indfnc_9.p3d";
const WALL_FNC_9_BLISS: &str = r"dz\structures_bliss\walls\wall_indfnc2_9.p3d";
const GATE_IND2A_L: &str = r"dz\structures\walls\wall_gate_ind2a_l.p3d";
const GATE_IND2A_R: &str = r"dz\structures\walls\wall_gate_ind2a_r.p3d";
const GATE_IND2B_L: &str = r"dz\structures\walls\wall_gate_ind2b_l.p3d";
const GATE_IND2B_R: &str = r"dz\structures\walls\wall_gate_ind2b_r.p3d";
const GATE_INDCNC4: &str = r"dz\structures_bliss\walls\wall_gate_indcnc4.p3d";

const AIRFIELD_TREES: [&str; 4] = [
    r"dz\plants\tree\t_betulapendula_2s.p3d",
    r"dz\plants\tree\t_piceaabies_2s.p3d",
    r"dz\plants\tree\t_piceaabies_3s.p3d",
    r"dz\plants\bush\b_corylusavellana_2s.p3d",
];

/// Exact measured offset of `airfield_servicehangar_r` relative to `_l` (NWAF, Gliniska, Sakhal).
pub const SERVICE_HANGAR_R_DIR: f32 = 49.95;
/// Exact measured offset of `mil_aircraftshelter_{door_l,door_r,grass_l,grass_r}` relative to body (19 NWAF shelters).
pub const HAS_ATTACHMENT_DIR: f32 = -22.00;

// ---------------------------------------------------------------- settings & presets

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AirfieldKind {
    Civilian,
    #[default]
    #[serde(other)]
    Military,
}

impl AirfieldKind {
    pub const ALL: [AirfieldKind; 2] = [AirfieldKind::Civilian, AirfieldKind::Military];
    pub fn name(self) -> &'static str {
        match self {
            AirfieldKind::Civilian => "Civilian airfield",
            AirfieldKind::Military => "Military airfield",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AirfieldStyle {
    Livonia,
    Sakhal,
    #[default]
    #[serde(other)]
    Chernarus,
}

impl AirfieldStyle {
    pub const ALL: [AirfieldStyle; 3] = [AirfieldStyle::Chernarus, AirfieldStyle::Livonia, AirfieldStyle::Sakhal];
    pub fn name(self) -> &'static str {
        match self {
            AirfieldStyle::Chernarus => "Chernarus",
            AirfieldStyle::Livonia => "Livonia",
            AirfieldStyle::Sakhal => "Sakhal",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AirfieldSize {
    Airstrip,
    Regional,
    Major,
    #[default]
    #[serde(other)]
    Base,
}

impl AirfieldSize {
    pub const ALL: [AirfieldSize; 4] = [AirfieldSize::Airstrip, AirfieldSize::Regional, AirfieldSize::Base, AirfieldSize::Major];
    pub fn name(self) -> &'static str {
        match self {
            AirfieldSize::Airstrip => "Bush airstrip",
            AirfieldSize::Regional => "Regional",
            AirfieldSize::Base => "Airbase",
            AirfieldSize::Major => "Major airbase",
        }
    }
}

/// Optional library `Prefab` overrides for individual airfield element groups
/// (plus `ObjectPreset` or `Prefab` override for the perimeter fence).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AirfieldPresets {
    pub hangars: Option<u64>,
    pub shelters: Option<u64>,
    pub barracks: Option<u64>,
    pub camps: Option<u64>,
    pub vehicles: Option<u64>,
    pub details: Option<u64>,
    pub perimeter_fence: Option<u64>,
    #[serde(skip)] pub resolved_hangars: Option<Prefab>,
    #[serde(skip)] pub resolved_shelters: Option<Prefab>,
    #[serde(skip)] pub resolved_barracks: Option<Prefab>,
    #[serde(skip)] pub resolved_camps: Option<Prefab>,
    #[serde(skip)] pub resolved_vehicles: Option<Prefab>,
    #[serde(skip)] pub resolved_details: Option<Prefab>,
    #[serde(skip)] pub resolved_fence: Vec<(String, f32)>,
}

impl AirfieldPresets {
    pub fn count(&self) -> usize {
        [
            self.hangars,
            self.shelters,
            self.barracks,
            self.camps,
            self.vehicles,
            self.details,
            self.perimeter_fence,
        ]
        .into_iter()
        .flatten()
        .count()
    }

    pub fn resolve_prefabs(&mut self, prefabs: &[Prefab], obj_presets: &[ObjectPreset]) {
        let lookup_prefab = |id: Option<u64>| -> Option<Prefab> {
            let id = id?;
            prefabs.iter().find(|p| p.id == id && !p.items.is_empty()).cloned()
        };
        self.resolved_hangars = lookup_prefab(self.hangars);
        self.resolved_shelters = lookup_prefab(self.shelters);
        self.resolved_barracks = lookup_prefab(self.barracks);
        self.resolved_camps = lookup_prefab(self.camps);
        self.resolved_vehicles = lookup_prefab(self.vehicles);
        self.resolved_details = lookup_prefab(self.details);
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

fn pick_model<'a>(fallback: &'a [&'a str], rng: &mut StdRng) -> &'a str {
    fallback.choose(rng).copied().unwrap_or_default()
}

fn default_true() -> bool { true }
fn default_seed() -> u64 { 1 }
fn default_len() -> f32 { 1100.0 }
fn default_width() -> f32 { 45.0 }
fn default_decay() -> f32 { 0.6 }
fn default_shelters() -> f32 { 0.7 }
fn default_med() -> f32 { 0.4 }
fn default_foliage() -> f32 { 0.65 }
fn default_link_road() -> f32 { 320.0 }
fn default_road_family() -> String { "asf3".into() }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AirfieldGen {
    pub kind: AirfieldKind,
    pub style: AirfieldStyle,
    pub size: AirfieldSize,
    pub surface: AirfieldSurface,
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Runway heading in degrees (0 = north). `None` picks the flattest axis automatically.
    pub heading: Option<f32>,
    /// Optional explicit runway designator (`0..=99`) for the primary threshold. `None` derives it from heading.
    #[serde(default)]
    pub runway_number: Option<u8>,
    /// Optional explicit runway designator (`0..=99`) for the opposite threshold.
    #[serde(default)]
    pub runway_number_end: Option<u8>,
    #[serde(default = "default_len")]
    pub runway_length: f32,
    #[serde(default = "default_width")]
    pub runway_width: f32,
    #[serde(default = "default_decay")]
    pub decay: f32,
    #[serde(default = "default_shelters")]
    pub shelters: f32,
    #[serde(default = "default_med")]
    pub medical_evac: f32,
    #[serde(default = "default_foliage")]
    pub foliage: f32,
    #[serde(default = "default_true")]
    pub perimeter: bool,
    /// Extra gap between perimeter fence segments in metres (negative overlaps panels).
    #[serde(default)]
    pub fence_spacing: f32,
    #[serde(default = "default_true")]
    pub lights: bool,
    #[serde(default = "default_true")]
    pub road: bool,
    #[serde(default = "default_road_family")]
    pub road_family: String,
    #[serde(default = "default_link_road")]
    pub link_road: f32,
    #[serde(default = "default_true")]
    pub flatten: bool,
    #[serde(default = "default_true")]
    pub clear: bool,
    #[serde(default = "default_true")]
    pub paint: bool,
    #[serde(default = "default_true")]
    pub add_keypoint: bool,
    pub concrete_surface: String,
    /// Default auto-picks grass (`GRASS_HINTS`), never bare `soil`.
    pub yard_surface: String,
    #[serde(default)]
    pub presets: AirfieldPresets,
    /// Fitted non-rectangular perimeter polygon computed on the last build so the editor
    /// outline and road keep-outs match the exact generated fence and prefabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fitted_perimeter: Vec<Point>,
}

impl Default for AirfieldGen {
    fn default() -> Self {
        Self::preset(AirfieldKind::Military, AirfieldStyle::Chernarus, AirfieldSize::Base)
    }
}

impl AirfieldGen {
    pub fn preset(kind: AirfieldKind, style: AirfieldStyle, size: AirfieldSize) -> Self {
        let (runway_length, runway_width, surface, decay, shelters, medical_evac, perimeter, lights) = match (kind, size) {
            (AirfieldKind::Military, AirfieldSize::Major) => (1450.0, 45.0, AirfieldSurface::ConcretePanels, 0.65, 0.85, 0.35, true, true),
            (AirfieldKind::Military, AirfieldSize::Base) => (1050.0, 30.0, AirfieldSurface::ConcretePanels, 0.55, 0.65, 0.45, true, true),
            (AirfieldKind::Military, AirfieldSize::Regional) => (850.0, 30.0, AirfieldSurface::ConcretePanels, 0.70, 0.35, 0.65, true, style != AirfieldStyle::Livonia),
            (AirfieldKind::Military, AirfieldSize::Airstrip) => (650.0, 30.0, AirfieldSurface::GrassDirt, 0.50, 0.30, 0.40, false, false),
            (AirfieldKind::Civilian, AirfieldSize::Airstrip) => (540.0, 30.0, AirfieldSurface::GrassDirt, 0.40, 0.20, 0.20, false, false),
            (AirfieldKind::Civilian, AirfieldSize::Regional) => (680.0, 30.0, AirfieldSurface::ConcretePanels, 0.55, 0.45, 0.65, true, true),
            (AirfieldKind::Civilian, _) => (840.0, 30.0, AirfieldSurface::ConcretePanels, 0.45, 0.60, 0.50, true, true),
        };
        let road_family = match style {
            AirfieldStyle::Livonia => "asf2enoch",
            AirfieldStyle::Sakhal => "asf3sakhal",
            AirfieldStyle::Chernarus => "asf3",
        };
        Self {
            kind,
            style,
            size,
            surface,
            seed: 1,
            heading: None,
            runway_number: None,
            runway_number_end: None,
            runway_length,
            runway_width,
            decay,
            shelters,
            medical_evac,
            foliage: 0.65,
            perimeter,
            fence_spacing: 0.0,
            lights,
            road: true,
            road_family: road_family.into(),
            link_road: 320.0,
            flatten: true,
            clear: true,
            paint: true,
            add_keypoint: true,
            concrete_surface: String::new(),
            yard_surface: String::new(),
            presets: AirfieldPresets::default(),
            fitted_perimeter: Vec::new(),
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        let m = match (self.kind, self.style) {
            (AirfieldKind::Military, _) => MIL_ATC_BIG,
            (AirfieldKind::Civilian, AirfieldStyle::Sakhal) => SAKHAL_MAIN,
            (AirfieldKind::Civilian, _) => SMALL_CONTROL,
        };
        Some(m.to_string())
    }

    /// Deterministic apron side (`+1.0` = right of heading, `-1.0` = left) derived from `seed`.
    pub fn apron_side_sign(&self) -> f32 {
        let h = self.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x517C_C1B7_2722_0A95;
        if (h >> 63) == 0 { 1.0 } else { -1.0 }
    }

    pub fn designators(heading_deg: f32) -> (u8, u8) {
        runway::designators(heading_deg)
    }

    pub fn taxiway_dist(&self) -> f32 {
        let base = if self.kind == AirfieldKind::Military { 98.0 } else { 62.0 };
        self.runway_width * 0.5 + base
    }

    pub fn plateau_extents(&self) -> (f32, f32, f32) {
        let hu = self.runway_length * 0.5 + 85.0;
        let vn = self.runway_width * 0.5 + 45.0;
        let vp = self.taxiway_dist() + if self.kind == AirfieldKind::Military { 225.0 } else { 135.0 };
        (hu, vn, vp)
    }

    /// Organic non-rectangular 8-vertex polygonal contour hugging the runway ends and bulging
    /// outward in a chamfered lobe around the apron/building side.
    pub fn perimeter_polygon_for(&self, frame: &RunwayFrame, lobe_u0: f32, lobe_u1: f32, lobe_v: f32, margin: f32) -> Vec<Point> {
        let l = self.runway_length.clamp(380.0, 2000.0);
        let rw_h = self.runway_width.clamp(15.0, 60.0) * 0.5;
        let is_mil = self.kind == AirfieldKind::Military;
        let end_u = l * 0.5 + if is_mil { 32.0 } else { 24.0 } + margin;
        let far_v = -(rw_h + if is_mil { 62.0 } else { 28.0 } + margin);
        let near_end_v = rw_h + if is_mil { 34.0 } else { 24.0 } + margin;
        let lu0 = (lobe_u0 - margin).max(-end_u + 12.0);
        let lu1 = (lobe_u1 + margin).min(end_u - 12.0);
        let neck_u0 = (lu0 - if is_mil { 95.0 } else { 75.0 }).max(-end_u + 4.0);
        let neck_u1 = (lu1 + if is_mil { 95.0 } else { 75.0 }).min(end_u - 4.0);
        let lv = (lobe_v + margin).max(near_end_v + 12.0);
        vec![
            frame.world(lu0, lv),
            frame.world(lu1, lv),
            frame.world(neck_u1, near_end_v),
            frame.world(end_u, near_end_v),
            frame.world(end_u, far_v),
            frame.world(-end_u, far_v),
            frame.world(-end_u, near_end_v),
            frame.world(neck_u0, near_end_v),
        ]
    }

    pub fn perimeter_polygon(&self, frame: &RunwayFrame, margin: f32) -> Vec<Point> {
        let l = self.runway_length.clamp(380.0, 2000.0);
        let is_mil = self.kind == AirfieldKind::Military;
        let taxi_d = self.taxiway_dist();
        let (lu0, lu1, lv) = if is_mil {
            ((-l * 0.46).min(-260.0), (l * 0.46).max(260.0), taxi_d + 225.0)
        } else {
            (-(l * 0.38).max(220.0), (l * 0.38).max(220.0), taxi_d + 135.0)
        };
        self.perimeter_polygon_for(frame, lu0, lu1, lv, margin)
    }

    pub fn keepout_polygon(&self, centre: Point, heading: f32, margin: f32) -> Vec<Point> {
        if !self.fitted_perimeter.is_empty() {
            return expand_polygon(&self.fitted_perimeter, margin);
        }
        let frame = RunwayFrame::new(centre, heading, self.apron_side_sign());
        self.perimeter_polygon(&frame, margin)
    }
}

/// Offsets a closed simple polygon outward by `margin` metres using clamped miter joins.
fn expand_polygon(poly: &[Point], margin: f32) -> Vec<Point> {
    let n = poly.len();
    if margin <= 0.0 || n < 3 {
        return poly.to_vec();
    }
    let mut area2 = 0.0f32;
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        area2 += a[0] * b[1] - b[0] * a[1];
    }
    let sign = if area2 >= 0.0 { 1.0f32 } else { -1.0 };
    let mut normals = Vec::with_capacity(n);
    for i in 0..n {
        let a = poly[i];
        let b = poly[(i + 1) % n];
        let dx = b[0] - a[0];
        let dz = b[1] - a[1];
        let len = dx.hypot(dz).max(1e-6);
        normals.push([sign * dz / len, -sign * dx / len]);
    }
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let n_prev = normals[(i + n - 1) % n];
        let n_next = normals[i];
        let bis = [n_prev[0] + n_next[0], n_prev[1] + n_next[1]];
        let denom = (1.0 + n_prev[0] * n_next[0] + n_prev[1] * n_next[1]).max(0.25);
        let scale = (margin / denom).min(margin * 2.5);
        out.push([poly[i][0] + bis[0] * scale, poly[i][1] + bis[1] * scale]);
    }
    out
}

/// Collects keep-out polygons for all existing Airfield and Runway generators (plus Planner
/// airfield shape layers) so generated road networks route cleanly around them.
pub fn existing_keepouts(w: &World) -> Vec<Vec<Point>> {
    use crate::library::{GenTarget, GeneratorKind};
    use crate::shapes::ShapeKind;
    let mut out = Vec::new();
    for g in &w.generators {
        match &g.kind {
            GeneratorKind::Airfield(af) => {
                let centre = match &g.target {
                    GenTarget::Point(p) => Some(*p),
                    GenTarget::Map => {
                        let s = w.meta.size_m() * 0.5;
                        Some([s, s])
                    }
                    _ => Area::of(g.target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()).map(|a| a.centre),
                };
                if let Some(c) = centre {
                    out.push(af.keepout_polygon(c, af.heading.unwrap_or(0.0), 24.0));
                }
            }
            GeneratorKind::Runway(rw) => {
                let resolved = match &g.target {
                    GenTarget::Point(p) => Some((*p, rw.length, rw.heading.unwrap_or(0.0))),
                    GenTarget::Map => {
                        let s = w.meta.size_m() * 0.5;
                        Some(([s, s], rw.length, rw.heading.unwrap_or(0.0)))
                    }
                    _ => g
                        .target
                        .shapes(w, ShapeKind::Polyline)
                        .into_iter()
                        .next()
                        .and_then(|s| runway::resolve_line(&s.points)),
                };
                if let Some((c, len, hdg)) = resolved {
                    let frame = RunwayFrame::new(c, hdg, rw.taxiway_side.sign());
                    let (hu, vn, vp) = rw.plateau_extents(Some(len));
                    out.push(frame.rect(-hu + 40.0, -vn + 8.0, hu - 40.0, vp - 8.0));
                }
            }
            _ => {}
        }
    }
    for l in &w.shape_layers {
        if l.name.to_ascii_lowercase().starts_with("airfield") {
            for s in &l.shapes {
                if s.kind == ShapeKind::Polygon && s.points.len() >= 3 {
                    out.push(s.points.clone());
                }
            }
        }
    }
    out
}

pub struct AirfieldBuilt {
    pub town: Town,
    pub plateau: Option<TerrainModifier>,
    pub keypoint: Option<KeyPoint>,
    pub runway_designators: (u8, u8),
    pub perimeter: Vec<Point>,
}

// ---------------------------------------------------------------- geometry helpers

pub fn best_heading(w: &World, centre: Point, length: f32) -> f32 {
    runway::best_heading(w, centre, length)
}

fn pick_road_family(catalog: &[CatalogPart], preferred: &str, style: AirfieldStyle) -> Option<String> {
    if !preferred.is_empty() && catalog.iter().any(|p| p.family.eq_ignore_ascii_case(preferred)) {
        return catalog.iter().find(|p| p.family.eq_ignore_ascii_case(preferred)).map(|p| p.family.clone());
    }
    let fallbacks: &[&str] = match style {
        AirfieldStyle::Livonia => &["asf2enoch", "asf3enoch", "asf3", "grav"],
        AirfieldStyle::Sakhal => &["asf3sakhal", "asf3", "gravsakhal", "grav"],
        AirfieldStyle::Chernarus => &["asf3", "asf2", "grav"],
    };
    for f in fallbacks {
        if let Some(hit) = catalog.iter().find(|p| p.family.eq_ignore_ascii_case(f)) {
            return Some(hit.family.clone());
        }
    }
    catalog.first().map(|p| p.family.clone())
}

fn nearest_road_outside(
    w: &World,
    gate_out: Point,
    max_dist: f32,
    keepout: &[Point],
    frame: &RunwayFrame,
    gate_v: f32,
    rwy_half_len: f32,
) -> Option<Vec<Point>> {
    let mut best: Option<(Point, f32)> = None;
    for r in w.road_lines() {
        for seg in r.line.windows(2) {
            let (d, t) = crate::footprint::to_segment(gate_out, seg[0], seg[1]);
            if d > max_dist {
                continue;
            }
            let q = [seg[0][0] + (seg[1][0] - seg[0][0]) * t, seg[0][1] + (seg[1][1] - seg[0][1]) * t];
            if crate::shapes::point_in_polygon(keepout, q[0], q[1]) {
                continue;
            }
            // Prefer roads on the gate side over roads across the runway.
            let sv = ((q[0] - frame.centre[0]) * frame.cos_h - (q[1] - frame.centre[1]) * frame.sin_h) * frame.side;
            let penalty = if sv < 0.0 { rwy_half_len * 0.9 } else { 0.0 };
            let score = d + penalty;
            if best.is_none_or(|b| score < b.1) {
                best = Some((q, score));
            }
        }
    }
    let (rp, _) = best?;
    let sv = ((rp[0] - frame.centre[0]) * frame.cos_h - (rp[1] - frame.centre[1]) * frame.sin_h) * frame.side;
    let pts = if sv < gate_v * 0.25 {
        let su = (rp[0] - frame.centre[0]) * frame.sin_h + (rp[1] - frame.centre[1]) * frame.cos_h;
        let end_sgn = if su >= 0.0 { 1.0f32 } else { -1.0 };
        let eu = end_sgn * (rwy_half_len + 85.0);
        vec![rp, frame.world(eu, 0.0), frame.world(eu, gate_v + 24.0), gate_out]
    } else {
        vec![rp, gate_out]
    };
    Some(pts)
}

struct Builder<'a> {
    w: &'a mut World,
    db: &'a ModelDb,
    frame: RunwayFrame,
    solids: Solids,
    out: Town,
    concrete_polys: Vec<Vec<Point>>,
    grass_polys: Vec<Vec<Point>>,
    clear_polys: Vec<Vec<Point>>,
    buildings: usize,
    others: usize,
}

/// Intrinsic yaw correction (degrees) so `mil_tent_big1_*` entrances align with local `+Z`.
fn model_yaw_offset(model: &str) -> f32 {
    let low = model.to_ascii_lowercase();
    if low.contains("mil_tent_big1_") { 180.0 } else { 0.0 }
}

impl<'a> Builder<'a> {
    fn local_uv(&self, p: Point) -> (f32, f32) {
        let dx = p[0] - self.frame.centre[0];
        let dz = p[1] - self.frame.centre[1];
        let u = dx * self.frame.sin_h + dz * self.frame.cos_h;
        let sv = (dx * self.frame.cos_h - dz * self.frame.sin_h) * self.frame.side;
        (u, sv)
    }

    fn obj_footprint(&self, o: &Obj, model: &str, fallback_half: [f32; 2]) -> Footprint {
        let info = self.db.get(model);
        let sx = info.max[0] - info.min[0];
        let sz = info.max[2] - info.min[2];
        if info.known && sx > 0.2 && sz > 0.2 {
            Footprint::of(o, &info)
        } else {
            Footprint::new([o.x, o.z], o.yaw, fallback_half)
        }
    }

    fn reserve_rect(&mut self, u0: f32, v0: f32, u1: f32, v1: f32) {
        let c = self.frame.world((u0 + u1) * 0.5, (v0 + v1) * 0.5);
        self.solids.push(Footprint::new(c, self.frame.heading_deg, [(v1 - v0).abs() * 0.5, (u1 - u0).abs() * 0.5]));
    }

    fn put_world(&mut self, model: &str, x: f32, z: f32, world_yaw: f32) -> usize {
        let id = self.w.objects.intern(model);
        let idx = self.out.objects.len();
        self.out.objects.push(Obj {
            x,
            z,
            elevation: 0.0,
            yaw: (world_yaw + model_yaw_offset(model)).rem_euclid(360.0),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: id,
            flags: 0,
        });
        idx
    }

    fn put_decal(&mut self, model: &str, u: f32, v: f32, world_yaw: f32) -> usize {
        let p = self.frame.world(u, v);
        self.others += 1;
        self.put_world(model, p[0], p[1], world_yaw)
    }

    /// Places a child part in a parent's exact local `(right, dir)` coordinate frame (zero mirroring bug).
    fn put_attached(&mut self, bx: f32, bz: f32, base_world_yaw: f32, local_right: f32, local_dir: f32, dyaw: f32, model: &str) -> usize {
        let (sy, cy) = base_world_yaw.to_radians().sin_cos();
        let cx = bx + local_right * cy + local_dir * sy;
        let cz = bz - local_right * sy + local_dir * cy;
        self.put_world(model, cx, cz, base_world_yaw + dyaw)
    }

    fn put_solid_raw(&mut self, model: &str, u: f32, v: f32, world_yaw: f32, fallback_half: [f32; 2], gap: f32) -> bool {
        let p = self.frame.world(u, v);
        let yaw = (world_yaw + model_yaw_offset(model)).rem_euclid(360.0);
        let o = Obj { x: p[0], z: p[1], elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let foot = self.obj_footprint(&o, model, fallback_half);
        if self.solids.hit(&foot, gap) {
            return false;
        }
        self.solids.push(foot);
        self.put_world(model, p[0], p[1], world_yaw);
        self.others += 1;
        true
    }

    fn put_building_yaw(&mut self, model: &str, u: f32, v: f32, world_yaw: f32, fallback_half: [f32; 2], gap: f32) -> Option<(Point, f32)> {
        let p = self.frame.world(u, v);
        let yaw = (world_yaw + model_yaw_offset(model)).rem_euclid(360.0);
        let o = Obj { x: p[0], z: p[1], elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let foot = self.obj_footprint(&o, model, fallback_half);
        if self.solids.hit(&foot, gap) {
            return None;
        }
        self.solids.push(foot);
        self.put_world(model, p[0], p[1], world_yaw);
        self.buildings += 1;
        Some((p, world_yaw))
    }

    fn put_prop(&mut self, model: &str, u: f32, v: f32, world_yaw: f32, fallback_half: [f32; 2], gap: f32) -> bool {
        self.put_solid_raw(model, u, v, world_yaw, fallback_half, gap)
    }

    fn put_vehicle(&mut self, model: &str, u: f32, v: f32, world_yaw: f32, oil_stain: bool, rng: &mut StdRng) -> bool {
        if self.put_solid_raw(model, u, v, world_yaw, [2.2, 4.2], 0.8) {
            if oil_stain {
                let d = if rng.gen_bool(0.5) { WRECK_DECAL_1 } else { WRECK_DECAL_2 };
                self.put_decal(d, u, v, rng.gen_range(0.0..360.0));
            }
            return true;
        }
        false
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

    fn put_prefab(&mut self, prefab: &Prefab, u: f32, v: f32, world_yaw: f32, gap: f32, add_concrete_pad: bool) -> Option<(Point, Footprint)> {
        let (lo, hi) = self.prefab_local_bounds(prefab);
        let half = [((hi[0] - lo[0]) * 0.5).max(1.5), ((hi[1] - lo[1]) * 0.5).max(1.5)];
        let mid_l = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let step = half[0].max(half[1]) + gap + 6.0;
        let mut offsets: Vec<(f32, f32)> = vec![
            (0.0, 0.0),
            (step, 0.0),
            (-step, 0.0),
            (0.0, step),
            (step, step),
            (-step, step),
            (0.0, step * 1.8),
        ];
        // Expanding outward rings so arbitrarily large custom prefabs always find a clear spot.
        for ring in 2..=6 {
            let r = step * ring as f32;
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::TAU / 8.0;
                offsets.push((a.cos() * r, a.sin() * r));
            }
        }
        let (sy, cy) = world_yaw.to_radians().sin_cos();
        for (du, dv) in offsets {
            let p = self.frame.world(u + du, v + dv);
            let fc = [p[0] + mid_l[0] * cy + mid_l[1] * sy, p[1] - mid_l[0] * sy + mid_l[1] * cy];
            let foot = Footprint::new(fc, world_yaw, half);
            if self.solids.hit(&foot, gap) {
                continue;
            }
            self.solids.push(foot);
            let objs = prefab.objects_at(p[0], p[1], world_yaw, &self.w.height);
            for (model, mut o) in objs {
                o.model = self.w.objects.intern(&model);
                let item_fp = self.obj_footprint(&o, &model, [2.0, 2.0]);
                self.solids.push(item_fp);
                self.out.objects.push(o);
            }
            self.buildings += 1;
            if add_concrete_pad {
                let pad_foot = Footprint::new(fc, world_yaw, [half[0] + 4.0, half[1] + 4.0]);
                self.concrete_polys.push(pad_foot.corners().to_vec());
            }
            return Some((p, foot));
        }
        None
    }

    fn put_fence_polyline(&mut self, line: &[Point], model: &str, resolved: &[(String, f32)], spacing: f32, openings: Vec<FenceOpening>, rng: &mut StdRng, check_solids: bool) {
        let fg = FenceGen {
            model: model.to_string(),
            resolved: resolved.to_vec(),
            spacing,
            join_corners: true,
            close_corners: true,
            follow_slope: true,
            fill_with_shorter: true,
            openings,
            seed: rng.gen(),
            ..Default::default()
        };
        let objs = gen::fence_objects(self.w, self.db, line, &fg);
        // Test fence panels only against pre-existing solids so adjacent panels do not block each other.
        let mut placed_fps: Vec<Footprint> = Vec::with_capacity(objs.len());
        for o in objs {
            let path = self.w.objects.models[o.model as usize].path.clone();
            let fp = self.obj_footprint(&o, &path, [1.5, 1.5]);
            if check_solids && self.solids.hit(&fp, -0.15) {
                continue;
            }
            placed_fps.push(fp);
            self.out.objects.push(o);
            self.others += 1;
        }
        for fp in placed_fps {
            self.solids.push(fp);
        }
    }

    /// Computes a tight, non-rectangular 8-vertex perimeter polygon strictly enclosing 100% of
    /// placed concrete polygons and solid footprints with at least `margin` metres clearance.
    fn fit_perimeter(&self, g: &AirfieldGen, l: f32, width: f32, margin: f32) -> (Vec<Point>, f32, f32, f32, f32) {
        let is_mil = g.kind == AirfieldKind::Military;
        let rw_h = width * 0.5;
        let mut end_u = l * 0.5 + if is_mil { 32.0 } else { 24.0 };
        let mut far_v = -(rw_h + if is_mil { 62.0 } else { 28.0 });
        let near_end_v = rw_h + if is_mil { 34.0 } else { 24.0 };
        let mut lobe_v = g.taxiway_dist() + if is_mil { 190.0 } else { 112.0 };
        let mut lobe_u0 = if is_mil { (-l * 0.34).min(-210.0) } else { -(l * 0.24).max(150.0) };
        let mut lobe_u1 = if is_mil { (l * 0.34).max(210.0) } else { (l * 0.24).max(150.0) };

        let mut pts_uv: Vec<(f32, f32)> = Vec::new();
        for poly in &self.concrete_polys {
            for &p in poly {
                pts_uv.push(self.local_uv(p));
            }
        }
        for fp in &self.solids.items {
            for p in fp.corners() {
                pts_uv.push(self.local_uv(p));
            }
        }

        for &(u, sv) in &pts_uv {
            end_u = end_u.max(u.abs() + margin);
            far_v = far_v.min(sv - margin);
            lobe_v = lobe_v.max(sv + margin);
        }

        let chamfer = if is_mil { 90.0 } else { 72.0 };
        let mut neck_u0 = (lobe_u0 - chamfer).max(-end_u + 8.0);
        let mut neck_u1 = (lobe_u1 + chamfer).min(end_u - 8.0);

        for &(u, sv) in &pts_uv {
            if sv <= near_end_v - margin {
                continue;
            }
            if sv > near_end_v + margin {
                lobe_u0 = lobe_u0.min(u - margin);
                lobe_u1 = lobe_u1.max(u + margin);
            } else {
                neck_u0 = neck_u0.min(u - margin);
                neck_u1 = neck_u1.max(u + margin);
            }
        }
        neck_u0 = neck_u0.min(lobe_u0 - 12.0);
        neck_u1 = neck_u1.max(lobe_u1 + 12.0);
        end_u = end_u.max((-neck_u0).max(neck_u1) + 8.0);

        // Final exact chamfer-edge containment pass (guarantees zero points poke outside angled walls).
        let span_v = (lobe_v - near_end_v).max(1.0);
        for &(u, sv) in &pts_uv {
            if sv <= near_end_v {
                continue;
            }
            let t = ((sv - near_end_v) / span_v).clamp(0.0, 1.0);
            let l_edge = neck_u0 + t * (lobe_u0 - neck_u0);
            if u - margin < l_edge {
                let need = (l_edge - (u - margin)) + 2.0;
                if t > 0.25 {
                    lobe_u0 -= need;
                }
                neck_u0 -= need;
            }
            let r_edge = neck_u1 + t * (lobe_u1 - neck_u1);
            if u + margin > r_edge {
                let need = ((u + margin) - r_edge) + 2.0;
                if t > 0.25 {
                    lobe_u1 += need;
                }
                neck_u1 += need;
            }
        }
        end_u = end_u.max((-neck_u0).max(neck_u1) + 6.0);
        end_u = end_u.max((-lobe_u0).max(lobe_u1) + 6.0);

        let poly = vec![
            self.frame.world(lobe_u0, lobe_v),
            self.frame.world(lobe_u1, lobe_v),
            self.frame.world(neck_u1, near_end_v),
            self.frame.world(end_u, near_end_v),
            self.frame.world(end_u, far_v),
            self.frame.world(-end_u, far_v),
            self.frame.world(-end_u, near_end_v),
            self.frame.world(neck_u0, near_end_v),
        ];
        (poly, lobe_u0, lobe_u1, lobe_v, end_u)
    }
}

fn poly_perimeter(ring: &[Point]) -> f32 {
    ring.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum()
}

/// Builds perimeter fence openings: main gate gap + decay-scaled breaches and damaged panels.
fn fence_openings(ring: &[Point], gate_at: f32, gate_w: f32, decay: f32, rng: &mut StdRng) -> Vec<FenceOpening> {
    let mut openings = Vec::new();
    let mut main_gap = FenceOpening { at: gate_at, width: gate_w, ..Default::default() };
    main_gap.set_kind(OpeningKind::Gap, false);
    openings.push(main_gap);

    let total = poly_perimeter(ring);
    let mut s = 8.0f32;
    let mut breaches = 0usize;
    let max_breaches = (1.0 + decay * 3.0).round() as usize;
    while s < total - 8.0 {
        if (s - gate_at).abs() < gate_w + 6.0 {
            s += 7.0;
            continue;
        }
        if breaches < max_breaches && rng.gen::<f32>() < decay * 0.035 {
            let mut br = FenceOpening { at: s, width: rng.gen_range(4.5..6.5), ..Default::default() };
            br.set_kind(OpeningKind::Gap, false);
            openings.push(br);
            breaches += 1;
            s += 14.0;
            continue;
        }
        if rng.gen::<f32>() < decay * 0.25 {
            let mut dmg = FenceOpening { at: s, width: 0.0, ..Default::default() };
            dmg.set_kind(OpeningKind::Damaged, false);
            openings.push(dmg);
        }
        s += 6.5;
    }
    openings
}

// ---------------------------------------------------------------- main build

pub fn build(
    w: &mut World,
    db: &ModelDb,
    catalog: &[CatalogPart],
    area: &Area,
    g: &AirfieldGen,
    job: &Job,
) -> Result<AirfieldBuilt> {
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(7919) ^ if g.kind == AirfieldKind::Military { 11 } else { 29 });
    job.stage("Planning the airfield");

    let l = g.runway_length.clamp(380.0, 2000.0);
    let width = g.runway_width.clamp(15.0, 60.0);
    let is_mil = g.kind == AirfieldKind::Military;
    let is_sakhal = g.style == AirfieldStyle::Sakhal;
    let is_livonia = g.style == AirfieldStyle::Livonia;
    let heading = g.heading.unwrap_or_else(|| best_heading(w, area.centre, l));
    let side_sign = g.apron_side_sign();
    let frame = RunwayFrame::new(area.centre, heading, side_sign);
    let taxi_dist = g.taxiway_dist();
    let taxi_w = if is_mil { 22.5 } else { 15.0 };
    let taxi_span_ratio = if is_mil { 0.90 } else { (230.0 / l).min(0.45) };
    let connectors_n = if is_mil {
        if g.size == AirfieldSize::Major { 5 } else { 4 }
    } else if g.size == AirfieldSize::Airstrip {
        1
    } else {
        2
    };
    let apron_v = taxi_dist + taxi_w * 0.5 + 38.0;

    // 1. Levelled terrain plateau modifier covering runway + taxiway + aprons.
    let (hu, vn, vp) = g.plateau_extents();
    let mut plateau = if g.flatten {
        let mut sum = 0.0f32;
        for i in 0..11 {
            let u = (i as f32 / 10.0 - 0.5) * l;
            let p = frame.world(u, 0.0);
            sum += w.height.sample(p[0], p[1]);
        }
        let target_y = sum / 11.0;
        let vc = (vp - vn) * 0.5;
        let hv = (vp + vn) * 0.5;
        let centre = frame.world(0.0, vc);
        let m = TerrainModifier {
            id: new_id(),
            name: if is_mil { "Military airfield plateau".into() } else { "Civilian airfield plateau".into() },
            enabled: true,
            x: centre[0],
            z: centre[1],
            yaw: frame.heading_deg,
            shape: ModShape::Rect { half_x: hv, half_z: hu },
            mode: ModMode::Flatten,
            target: Some(target_y),
            amount: 0.0,
            falloff: 35.0,
            attached: None,
            follow: false,
        };
        let rect = w.modifier_rect(&m);
        w.modifiers.push(m.clone());
        w.recompose(rect);
        Some(m)
    } else {
        None
    };

    job.check()?;
    job.stage("Laying runway panels, markings and lights");

    // 2. Delegate runway, taxiway, connectors, decals & lighting to the shared runway engine.
    let rw_cfg = RunwayGen {
        surface: g.surface,
        seed: g.seed,
        length: l,
        width,
        heading: Some(heading),
        runway_number: g.runway_number,
        runway_number_end: g.runway_number_end,
        decay: g.decay,
        lights: g.lights,
        dense_lights: !is_mil,
        taxiway: g.surface != AirfieldSurface::GrassDirt,
        taxiway_side: if side_sign < 0.0 { TaxiwaySide::Left } else { TaxiwaySide::Right },
        taxiway_dist: taxi_dist,
        taxiway_width: taxi_w,
        taxiway_span_ratio: taxi_span_ratio,
        // Civilian paved airfields build angled diagonal Krasnostav-style connectors below.
        connectors: if is_mil { connectors_n } else { 0 },
        flatten: false,
        clear: false,
        paint: false,
        concrete_surface: String::new(),
        grass_surface: String::new(),
    };
    let rw = runway::build_parts(w, frame, l, &rw_cfg, &mut rng);

    let mut b = Builder {
        w,
        db,
        frame,
        solids: Solids::default(),
        out: Town::default(),
        concrete_polys: rw.concrete_polys,
        grass_polys: rw.grass_polys,
        clear_polys: rw.clear_polys,
        buildings: 0,
        others: rw.objects.len(),
    };
    b.out.objects = rw.objects;

    // Reserve runway corridor & parallel taxiway so no building, prop or tree ever spawns on them.
    b.reserve_rect(-l * 0.5, -width * 0.5 - 3.0, l * 0.5, width * 0.5 + 3.0);
    if g.surface != AirfieldSurface::GrassDirt {
        let t_span = (l * taxi_span_ratio).min(l - 20.0).max(60.0);
        b.reserve_rect(-t_span * 0.5, taxi_dist - taxi_w * 0.5 - 1.0, t_span * 0.5, taxi_dist + taxi_w * 0.5 + 1.0);
    }

    job.check()?;
    job.stage("Building airfield zones and structures");

    // Facing conventions:
    // - `yaw_toward_rwy`: +Z faces runway (`-v`)
    // - `yaw_away_from_rwy`: +Z faces away from runway (`+v`), so `-Z` gates/doors face runway (`-v`)!
    let yaw_toward_rwy = b.frame.yaw_dir(0.0, -1.0);
    let yaw_away_from_rwy = b.frame.yaw_dir(0.0, 1.0);

    // 3. Functional zones (seed-varied, non-rectangular organic layouts).
    let (gate_u, perim_poly, gate_v) = if is_mil {
        let layout = rng.gen_range(0..3);
        let jitter_u = rng.gen_range(-0.05..0.05) * l;
        let (core_u, srv_u, disp_regions): (f32, f32, Vec<(f32, f32)>) = match layout {
            0 => {
                let cu = -25.0 + jitter_u;
                let su = cu + 165.0;
                (cu, su, vec![(-l * 0.44, cu - 115.0)])
            }
            1 => {
                let cu = 25.0 + jitter_u;
                let su = cu - 220.0;
                (cu, su, vec![(cu + 115.0, l * 0.44)])
            }
            _ => {
                let cu = -35.0 + jitter_u * 0.5;
                let su = cu + 165.0;
                (cu, su, vec![(-l * 0.44, cu - 115.0), (su + 175.0, l * 0.46)])
            }
        };

        // Localized concrete aprons strictly under core & service hangars (NOT under tanks or HAS bunkers!).
        b.concrete_polys.push(b.frame.rect(core_u - 78.0, taxi_dist - taxi_w * 0.5, core_u + 88.0, apron_v + 48.0));
        b.concrete_polys.push(b.frame.rect(srv_u - 52.0, taxi_dist - taxi_w * 0.5, srv_u + 82.0, apron_v + 68.0));
        b.concrete_polys.push(b.frame.rect(core_u - 82.0, apron_v + 82.0, core_u + 4.0, apron_v + 138.0));

        // --- ATC & Command Core ---
        let atc = if g.size == AirfieldSize::Major { MIL_ATC_BIG } else { MIL_ATC_SMALL };
        b.put_building_yaw(atc, core_u, apron_v - 4.0, yaw_away_from_rwy, [14.2, 21.3], 2.0);
        b.put_building_yaw(MIL_AIRFIELD_HQ, core_u + 48.0, apron_v + 6.0, yaw_away_from_rwy, [9.9, 11.3], 2.0);
        if b.put_building_yaw(MIL_FIRESTATION, core_u - 48.0, apron_v + 8.0, yaw_away_from_rwy, [20.5, 10.2], 2.0).is_some() {
            b.put_vehicle(WRECK_FIRETRUCK_1, core_u - 56.0, apron_v - 18.0, yaw_toward_rwy + rng.gen_range(-8.0..8.0), true, &mut rng);
            b.put_vehicle(WRECK_FIRETRUCK_2, core_u - 42.0, apron_v - 19.0, yaw_toward_rwy + rng.gen_range(-10.0..10.0), false, &mut rng);
        }
        b.put_building_yaw(RADAR_TALL, core_u + 24.0, apron_v + 44.0, b.frame.yaw(rng.gen_range(-20.0..20.0)), [9.0, 5.3], 2.0);
        b.put_solid_raw(FLAGPOLE, core_u + 34.0, apron_v - 14.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
        b.put_solid_raw(ANTENNA, core_u + 64.0, apron_v + 38.0, yaw_toward_rwy, [2.5, 2.5], 1.2);
        if g.lights {
            b.put_solid_raw(AIRFIELD_LAMP, core_u - 24.0, apron_v - 18.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
            b.put_solid_raw(AIRFIELD_LAMP, core_u + 70.0, apron_v - 18.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
        }

        // --- Service Apron: fused ServiceHangar L+R (exact +49.95 m local dir offset, clear of taxiway!) ---
        {
            let svc_yaw = yaw_toward_rwy;
            let lp = b.frame.world(srv_u, apron_v + 42.0);
            let (sy, cy) = svc_yaw.to_radians().sin_cos();
            let mid_x = lp[0] + sy * (SERVICE_HANGAR_R_DIR * 0.5);
            let mid_z = lp[1] + cy * (SERVICE_HANGAR_R_DIR * 0.5);
            let combined = Footprint::new([mid_x, mid_z], svc_yaw, [22.0, 50.0]);
            if !b.solids.hit(&combined, 1.5) {
                b.solids.push(combined);
                b.put_world(SERVICE_HANGAR_L, lp[0], lp[1], svc_yaw);
                b.put_attached(lp[0], lp[1], svc_yaw, 0.0, SERVICE_HANGAR_R_DIR, 0.0, SERVICE_HANGAR_R);
                b.buildings += 2;
            }
        }
        // Green hangar (or user Prefab) with `-Z` gate facing the runway (`-v`)!
        if g.size != AirfieldSize::Regional {
            if let Some(prefab) = g.presets.resolved_hangars.clone() {
                b.put_prefab(&prefab, srv_u + 58.0, apron_v + 20.0, yaw_away_from_rwy, 3.0, true);
            } else {
                b.put_building_yaw(HANGAR_GREEN, srv_u + 56.0, apron_v + 20.0, yaw_away_from_rwy, [15.9, 25.8], 2.0);
            }
        }
        if g.lights {
            b.put_solid_raw(AIRFIELD_LAMP, srv_u - 26.0, apron_v - 16.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
            b.put_solid_raw(AIRFIELD_LAMP, srv_u + 78.0, apron_v - 16.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
            b.put_solid_raw(LAMP_IND, srv_u + 32.0, apron_v - 20.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
        }

        // Reinforced fuel tanks on PURE GRASS outside the service apron, with narrow concrete access strips only!
        let tank_outer = if srv_u >= core_u { 1.0f32 } else { -1.0 };
        let apron_edge_u = if tank_outer > 0.0 { srv_u + 82.0 } else { srv_u - 52.0 };
        let tank_u = apron_edge_u + tank_outer * 46.0;
        if let Some((tp, ty)) = b.put_building_yaw(TANK_2, tank_u, apron_v + 44.0, b.frame.yaw(rng.gen_range(-10.0..10.0)), [20.5, 20.5], 2.5) {
            b.put_attached(tp[0], tp[1], ty, 0.0, 0.0, 0.0, TANK_2_GL);
            b.put_attached(tp[0], tp[1], ty, 0.0, 0.0, 0.0, TANK_2_GR);
            b.put_attached(tp[0], tp[1], ty, 0.0, 0.0, 0.0, TANK_2_GT);
            b.others += 3;
            let d0 = apron_edge_u.min(tank_u - tank_outer * 19.5);
            let d1 = apron_edge_u.max(tank_u - tank_outer * 19.5);
            b.concrete_polys.push(b.frame.rect(d0, apron_v + 40.0, d1, apron_v + 48.0));
        }
        if let Some((tp, ty)) = b.put_building_yaw(TANK_1, tank_u, apron_v + 4.0, b.frame.yaw(rng.gen_range(-10.0..10.0)), [12.0, 12.0], 2.5) {
            b.put_attached(tp[0], tp[1], ty, 0.0, 0.0, 0.0, TANK_1_G);
            b.others += 1;
            let d0 = apron_edge_u.min(tank_u - tank_outer * 11.0);
            let d1 = apron_edge_u.max(tank_u - tank_outer * 11.0);
            b.concrete_polys.push(b.frame.rect(d0, apron_v + 0.0, d1, apron_v + 8.0));
        }
        b.put_vehicle(WRECK_CISTERN, apron_edge_u + tank_outer * 14.0, apron_v + 24.0, yaw_toward_rwy + rng.gen_range(-12.0..12.0), true, &mut rng);
        b.put_solid_raw(PIPE_20M, apron_edge_u + tank_outer * 16.0, apron_v + 39.0, b.frame.yaw(0.0), [1.0, 10.0], 0.6);
        b.put_solid_raw(PIPE_20M, apron_edge_u + tank_outer * 16.0, apron_v + 12.0, b.frame.yaw(90.0), [1.0, 10.0], 0.6);

        // --- HAS Aircraft Shelters: shared main spine + non-crossing branching driveways, ZERO concrete under bunkers! ---
        let max_shelters: usize = match g.size { AirfieldSize::Major => 12, AirfieldSize::Base => 7, _ => 3 };
        let n_shelters = (max_shelters as f32 * g.shelters.clamp(0.0, 1.0)).round() as usize;
        let mut placed_has = 0usize;
        for (ri, &(u_lo, u_hi)) in disp_regions.iter().enumerate() {
            if u_hi - u_lo < 95.0 || placed_has >= n_shelters {
                continue;
            }
            let spine_v = apron_v + 56.0;
            let spine_u0 = u_lo + 14.0;
            let spine_u1 = u_hi - 14.0;
            let entry_u = (spine_u0 + spine_u1) * 0.5;
            // Shared main taxiway spine + entry link from parallel taxiway, reserved BEFORE placing shelters.
            b.concrete_polys.push(b.frame.rect(entry_u - 8.0, taxi_dist, entry_u + 8.0, spine_v + 8.0));
            b.concrete_polys.push(b.frame.rect(spine_u0, spine_v - 8.0, spine_u1, spine_v + 8.0));
            b.reserve_rect(entry_u - 9.0, taxi_dist, entry_u + 9.0, spine_v + 9.0);
            b.reserve_rect(spine_u0, spine_v - 9.0, spine_u1, spine_v + 9.0);

            if let Some(prefab) = g.presets.resolved_shelters.clone() {
                let (lo, hi) = b.prefab_local_bounds(&prefab);
                let pw = (hi[0] - lo[0]).max(12.0);
                let pd = (hi[1] - lo[1]).max(12.0);
                let pitch = pw + 22.0;
                let row_off = pd * 0.5 + 22.0;
                let slots = ((spine_u1 - spine_u0) / pitch).floor().max(1.0) as usize;
                for row in 0..2 {
                    let sv = if row == 0 { spine_v - row_off } else { spine_v + row_off };
                    if row == 0 && sv - pd * 0.5 < taxi_dist + 22.0 {
                        continue;
                    }
                    let yaw_dir = if row == 0 { b.frame.yaw_dir(0.0, -1.0) } else { b.frame.yaw_dir(0.0, 1.0) };
                    for s_idx in 0..slots {
                        if placed_has >= n_shelters {
                            break;
                        }
                        let su = spine_u0 + pitch * 0.5 + s_idx as f32 * pitch;
                        if row == 0 && (su - entry_u).abs() < pw * 0.5 + 14.0 {
                            continue;
                        }
                        if b.put_prefab(&prefab, su, sv, yaw_dir, 3.0, false).is_some() {
                            let edge_v = if row == 0 { sv + pd * 0.5 } else { sv - pd * 0.5 };
                            let (v0, v1) = (edge_v.min(spine_v), edge_v.max(spine_v));
                            b.concrete_polys.push(b.frame.rect(su - 7.0, v0, su + 7.0, v1));
                            placed_has += 1;
                        }
                    }
                }
                continue;
            }

            let pitch = 70.0f32;
            let slots = ((spine_u1 - spine_u0) / pitch).floor().max(1.0) as usize;
            for row in 0..2 {
                // Row 0 sits between taxiway and spine facing +v; Row 1 sits behind spine facing -v.
                let sv = if row == 0 { spine_v - 48.0 } else { spine_v + 48.0 };
                if row == 0 && sv < taxi_dist + 36.0 {
                    continue;
                }
                for s_idx in 0..slots {
                    if placed_has >= n_shelters {
                        break;
                    }
                    let stagger = if row == 1 { pitch * 0.45 } else { 0.0 };
                    let su = spine_u0 + 34.0 + s_idx as f32 * pitch + stagger;
                    if su > spine_u1 - 24.0 {
                        continue;
                    }
                    if row == 0 && (su - entry_u).abs() < 34.0 {
                        continue;
                    }
                    let hb_u = if (s_idx + ri) % 2 == 0 { 0.28 } else { -0.28 };
                    let has_yaw = if row == 0 {
                        b.frame.yaw_dir(hb_u, -1.0)
                    } else {
                        b.frame.yaw_dir(hb_u, 1.0)
                    };
                    if let Some((hp, hy)) = b.put_building_yaw(HAS_BODY, su, sv, has_yaw, [21.5, 26.5], 3.0) {
                        let slide_l = rng.gen_range(0.0..3.6);
                        let slide_r = rng.gen_range(0.0..4.2);
                        b.put_attached(hp[0], hp[1], hy, -slide_l, HAS_ATTACHMENT_DIR, 0.0, HAS_DOOR_L);
                        b.put_attached(hp[0], hp[1], hy, slide_r, HAS_ATTACHMENT_DIR, 0.0, HAS_DOOR_R);
                        b.put_attached(hp[0], hp[1], hy, 0.0, HAS_ATTACHMENT_DIR, 0.0, HAS_GRASS_L);
                        b.put_attached(hp[0], hp[1], hy, 0.0, HAS_ATTACHMENT_DIR, 0.0, HAS_GRASS_R);
                        b.others += 4;

                        // Branch driveway starts strictly at the front door threshold (`local_dir = -22.00`) to `spine_v`!
                        let (sy, cy) = hy.to_radians().sin_cos();
                        let door_c = [hp[0] + HAS_ATTACHMENT_DIR * sy, hp[1] + HAS_ATTACHMENT_DIR * cy];
                        let d_l = [door_c[0] - cy * 7.0, door_c[1] + sy * 7.0];
                        let d_r = [door_c[0] + cy * 7.0, door_c[1] - sy * 7.0];
                        let (ul, _) = b.local_uv(d_l);
                        let (ur, _) = b.local_uv(d_r);
                        let s_l = b.frame.world(ul, spine_v);
                        let s_r = b.frame.world(ur, spine_v);
                        b.concrete_polys.push(vec![d_l, d_r, s_r, s_l]);
                        placed_has += 1;
                    }
                }
            }
        }

        // Blast covers opposite side of runway
        let n_blast = (g.shelters.clamp(0.0, 1.0) * 4.0).round() as usize;
        for i in 0..n_blast {
            let bu = l * 0.28 - i as f32 * 76.0 + rng.gen_range(-8.0..8.0);
            if bu < -l * 0.35 { break; }
            let byaw = b.frame.yaw(rng.gen_range(-10.0..10.0));
            if i % 2 == 0 {
                if let Some((bp, by)) = b.put_building_yaw(BLAST_COVER_4, bu, -width * 0.5 - 38.0, byaw, [26.5, 8.0], 2.0) {
                    b.put_attached(bp[0], bp[1], by, 0.0, 0.0, 0.0, BLAST_COVER_4_GL);
                    b.put_attached(bp[0], bp[1], by, 0.0, 0.0, 0.0, BLAST_COVER_4_GR);
                    b.others += 2;
                }
            } else if let Some((bp, by)) = b.put_building_yaw(BLAST_COVER_2, bu, -width * 0.5 - 38.0, byaw, [17.3, 8.0], 2.0) {
                b.put_attached(bp[0], bp[1], by, 0.0, 0.0, 0.0, BLAST_COVER_2_G);
                b.others += 1;
            }
        }

        // --- Barracks, Fortified Military Tent Camp & Med-Evac ---
        let bar_u = core_u - 28.0;
        let bar_v = apron_v + 92.0;
        if let Some(prefab) = g.presets.resolved_barracks.clone() {
            b.put_prefab(&prefab, bar_u - 24.0, bar_v + 16.0, b.frame.yaw(0.0), 3.0, false);
        } else {
            for &(du, dv, dyaw) in &[(-42.0, 0.0, 0.0), (4.0, 6.0, 0.0), (-42.0, 32.0, 0.0), (6.0, 34.0, 180.0)] {
                let bm = pick_model(BARRACKS, &mut rng);
                b.put_building_yaw(bm, bar_u + du, bar_v + dv, b.frame.yaw(dyaw + rng.gen_range(-3.0..3.0)), [14.0, 5.8], 2.0);
            }
        }

        // Fortified Hesco tent compound using `gen::fence_objects` (proper `hbarrier_6m` end-to-end alignment!)
        let camp_u = core_u + 42.0;
        let camp_v = bar_v + 6.0;
        let (cu0, cu1, cv0, cv1) = if let Some(prefab) = g.presets.resolved_camps.clone() {
            if let Some((_, fp)) = b.put_prefab(&prefab, camp_u + 16.0, camp_v + 12.0, b.frame.yaw(0.0), 3.5, false) {
                let mut umin = f32::MAX;
                let mut umax = f32::MIN;
                let mut vmin = f32::MAX;
                let mut vmax = f32::MIN;
                for c in fp.corners() {
                    let (cu, cv) = b.local_uv(c);
                    umin = umin.min(cu);
                    umax = umax.max(cu);
                    vmin = vmin.min(cv);
                    vmax = vmax.max(cv);
                }
                (umin - 5.0, umax + 5.0, vmin - 5.0, vmax + 5.0)
            } else {
                (camp_u - 10.0, camp_u + 46.0, camp_v - 10.0, camp_v + 36.0)
            }
        } else {
            let n_tents = (3.0 + g.shelters.clamp(0.0, 1.0) * 3.0).round() as usize;
            for i in 0..n_tents {
                let tm = pick_model(MIL_TENTS, &mut rng);
                let tu = camp_u + (i % 3) as f32 * 18.0 + rng.gen_range(-1.0..1.0);
                let tv = camp_v + (i / 3) as f32 * 16.0 + rng.gen_range(-1.0..1.0);
                b.put_building_yaw(tm, tu, tv, b.frame.yaw(90.0), [6.0, 4.3], 1.5);
            }
            (camp_u - 12.0, camp_u + 46.0, camp_v - 10.0, camp_v + 32.0)
        };
        let hesco_u = vec![
            b.frame.world(cu0, cv1),
            b.frame.world(cu0, cv0),
            b.frame.world(cu1, cv0),
            b.frame.world(cu1, cv1),
        ];
        b.put_fence_polyline(&hesco_u, HBARRIER_6M, &[], 0.0, Vec::new(), &mut rng, true);
        b.put_decal(CAMONET_ROOF, (cu0 + cu1) * 0.5, (cv0 + cv1) * 0.5 - 4.0, b.frame.yaw(0.0));
        b.put_decal(CAMONET_BIG, cu0 + 12.0, cv1 - 6.0, b.frame.yaw(90.0));
        b.put_solid_raw(NEST_WATCHTOWER, cu1 + 4.0, cv0 - 2.0, yaw_toward_rwy, [2.8, 2.8], 1.2);
        b.put_solid_raw(NEST_SMALL, cu0 - 4.0, cv1, yaw_away_from_rwy, [2.4, 2.4], 1.0);
        b.put_solid_raw(GUNRACK, cu0 + 16.0, cv0 + 4.5, b.frame.yaw(0.0), [1.2, 0.8], 0.6);
        b.put_solid_raw(TABLE_CAMP, cu0 + 24.0, cv0 + 4.5, b.frame.yaw(0.0), [1.0, 0.6], 0.6);
        b.put_solid_raw(CHAIR_CAMP, cu0 + 24.0, cv0 + 6.0, b.frame.yaw(180.0), [0.5, 0.5], 0.5);
        b.put_solid_raw(TOILET_MOBILE, cu0 + 6.0, cv1 + 2.5, b.frame.yaw(0.0), [0.9, 0.9], 0.6);
        b.put_solid_raw(TOILET_MOBILE, cu0 + 9.0, cv1 + 2.5, b.frame.yaw(0.0), [0.9, 0.9], 0.6);
        b.put_solid_raw(WRECK_POWGEN, cu1 - 6.0, cv1 + 2.5, b.frame.yaw(rng.gen_range(0.0..360.0)), [1.6, 2.0], 0.8);
        b.put_solid_raw(RAZORWIRE, cu0 - 6.0, (cv0 + cv1) * 0.5, b.frame.yaw(90.0), [4.2, 1.2], 0.8);
        b.put_solid_raw(BAGFENCE_3M, cu1 - 12.0, cv1 + 4.0, b.frame.yaw(0.0), [1.8, 0.8], 0.6);

        // Medical evacuation tents & stretchers
        let n_med = (g.medical_evac.clamp(0.0, 1.0) * 4.0).round() as usize;
        for i in 0..n_med {
            let mu = cu0 + 8.0 + (i % 2) as f32 * 22.0;
            let mv = cv1 + 16.0 + (i / 2) as f32 * 14.0;
            if b.put_building_yaw(MED_TENT_BIG, mu, mv, b.frame.yaw(0.0), [6.3, 3.8], 1.5).is_some() {
                b.put_solid_raw(STRETCHER_GREEN, mu + 5.0, mv + 5.0, b.frame.yaw(90.0), [1.2, 0.6], 0.4);
                if i == 0 {
                    b.put_building_yaw(MED_TENT_SHOWER, mu + 22.0, mv, b.frame.yaw(90.0), [3.3, 2.3], 1.2);
                }
            }
        }

        // --- Parked Military Vehicle Motor Pool & Supply Yard ---
        let pool_u = srv_u - 10.0;
        let pool_v = apron_v + 86.0;
        if let Some(prefab) = g.presets.resolved_vehicles.clone() {
            b.put_prefab(&prefab, pool_u + 16.0, pool_v + 6.0, yaw_toward_rwy, 2.5, false);
        } else {
            let n_veh = if g.size == AirfieldSize::Major { 10 } else { 7 };
            for i in 0..n_veh {
                let vm = pick_model(MIL_VEHICLES, &mut rng);
                let vu = pool_u + (i % 5) as f32 * 11.5 + rng.gen_range(-1.0..1.0);
                let vv = pool_v + (i / 5) as f32 * 14.0 + rng.gen_range(-1.0..1.0);
                b.put_vehicle(vm, vu, vv, yaw_toward_rwy + rng.gen_range(-14.0..14.0), rng.gen_bool(0.55), &mut rng);
            }
        }
        for i in 0..3 {
            let vm = pick_model(MIL_VEHICLES, &mut rng);
            b.put_vehicle(vm, bar_u - 58.0 - i as f32 * 10.0, bar_v + 16.0, yaw_toward_rwy + rng.gen_range(-20.0..20.0), true, &mut rng);
        }

        // Containers & scattered airfield details
        for i in 0..6 {
            let cm = match i % 3 { 0 => CONTAINER_1MO, 1 => CONTAINER_1MOH, _ => CONTAINER_1BO };
            b.put_building_yaw(cm, srv_u - 34.0 + i as f32 * 8.5, apron_v + 120.0, b.frame.yaw(90.0), [3.1, 1.3], 0.8);
        }
        b.put_building_yaw(SHED_OPEN_SMALL, srv_u + 32.0, apron_v + 120.0, yaw_toward_rwy, [4.0, 2.5], 1.2);
        if let Some(prefab) = g.presets.resolved_details.clone() {
            for _ in 0..3 {
                let du = rng.gen_range(-l * 0.30..l * 0.30);
                let dv = apron_v + rng.gen_range(0.0..120.0);
                b.put_prefab(&prefab, du, dv, b.frame.yaw(rng.gen_range(0.0..360.0)), 2.0, false);
            }
        } else {
            for _ in 0..24 {
                let dm = pick_model(MIL_DETAILS, &mut rng);
                let du = rng.gen_range(-l * 0.36..l * 0.38);
                let dv = apron_v + rng.gen_range(-6.0..120.0);
                b.put_prop(dm, du, dv, b.frame.yaw(rng.gen_range(0.0..360.0)), [1.2, 1.2], 0.6);
            }
        }
        // Aircraft wrecks on apron/taxiway
        if g.size != AirfieldSize::Regional {
            let c130_u = if layout == 1 { l * 0.16 } else { -l * 0.14 } + rng.gen_range(-25.0..25.0);
            b.put_building_yaw(WRECK_C130J, c130_u, taxi_dist - 2.0, b.frame.yaw(rng.gen_range(-35.0..35.0)), [17.0, 13.0], 2.0);
        }
        b.put_building_yaw(WRECK_MI8, core_u + rng.gen_range(58.0..95.0), taxi_dist + 20.0, b.frame.yaw(rng.gen_range(0.0..360.0)), [9.0, 2.8], 1.5);

        // --- Dynamically-fitted non-rectangular perimeter enclosing 100% of concrete & solid objects! ---
        let (perim, lobe_u0, lobe_u1, gate_v, _) = b.fit_perimeter(g, l, width, 16.0);
        let gate_u = (core_u + rng.gen_range(-18.0..18.0)).clamp(lobe_u0 + 28.0, lobe_u1 - 28.0);
        b.grass_polys.push(perim.clone());

        if g.perimeter {
            let mut ring = perim.clone();
            ring.push(perim[0]);
            let lobe_span = (perim[1][0] - perim[0][0]).hypot(perim[1][1] - perim[0][1]);
            let p_gate = b.frame.world(gate_u, gate_v);
            let gate_at = (p_gate[0] - perim[0][0]).hypot(p_gate[1] - perim[0][1]).clamp(18.0, (lobe_span - 18.0).max(18.0));
            let fence_model = if is_livonia { WALL_FNC_9_BLISS } else { WALL_CNC_4 };
            let openings = fence_openings(&ring, gate_at, 10.5, g.decay, &mut rng);
            b.put_fence_polyline(&ring, fence_model, &g.presets.resolved_fence, g.fence_spacing, openings, &mut rng, false);

            // Gate hardware & checkpoint
            if is_livonia {
                b.put_solid_raw(GATE_INDCNC4, gate_u, gate_v, yaw_toward_rwy, [5.0, 1.0], 0.0);
            } else {
                let (gl, gr) = if rng.gen_bool(0.5) { (GATE_IND2A_L, GATE_IND2A_R) } else { (GATE_IND2B_L, GATE_IND2B_R) };
                b.put_solid_raw(gl, gate_u - 4.2, gate_v, yaw_toward_rwy, [2.0, 1.0], 0.0);
                b.put_solid_raw(gr, gate_u + 4.2, gate_v, yaw_toward_rwy, [2.0, 1.0], 0.0);
            }
            b.put_building_yaw(GUARDHOUSE, gate_u + 16.0, gate_v - 8.0, yaw_away_from_rwy, [4.3, 3.0], 1.0);
            b.put_solid_raw(RB_CNC_BLOCK, gate_u - 8.0, gate_v - 12.0, yaw_toward_rwy, [1.2, 0.8], 0.4);
            b.put_solid_raw(CNC_BLOCK_STRIPES, gate_u + 8.0, gate_v - 12.0, yaw_toward_rwy, [1.2, 0.8], 0.4);
            b.put_solid_raw(RB_PILLBOX, gate_u - 16.0, gate_v - 10.0, yaw_away_from_rwy, [2.8, 2.6], 0.8);
            b.put_solid_raw(RB_BAGS_LONG, gate_u - 14.0, gate_v - 6.0, yaw_toward_rwy, [2.0, 0.8], 0.4);
            b.put_solid_raw(HBARRIER_4M, gate_u + 10.0, gate_v - 16.0, yaw_toward_rwy, [2.4, 1.3], 0.4);
            b.put_solid_raw(HBARRIER_ROUND, gate_u - 10.0, gate_v - 16.0, yaw_toward_rwy, [3.4, 1.8], 0.4);
            b.put_solid_raw(HBARRIER_1M, gate_u - 5.5, gate_v - 6.0, yaw_toward_rwy, [1.2, 1.2], 0.3);
            b.put_solid_raw(HBARRIER_1M, gate_u + 5.5, gate_v - 6.0, yaw_toward_rwy, [1.2, 1.2], 0.3);

            // Corner watchtowers inset safely inside the non-rectangular perimeter vertices!
            for vtx in &perim {
                let dx = b.frame.centre[0] - vtx[0];
                let dz = b.frame.centre[1] - vtx[1];
                let dist = dx.hypot(dz).max(1.0);
                let ix = vtx[0] + dx / dist * 9.0;
                let iz = vtx[1] + dz / dist * 9.0;
                let tower_yaw = dx.atan2(dz).to_degrees().rem_euclid(360.0);
                let (tu, tv) = b.local_uv([ix, iz]);
                b.put_solid_raw(TOWER_SMALL, tu, tv, tower_yaw, [2.2, 2.6], 0.8);
            }
        }

        // Wooded buffer groves in grassy spaces between shelters and near the outer perimeter (NWAF style).
        if g.foliage > 0.05 {
            let n_trees = (g.foliage.clamp(0.0, 1.0) * 55.0).round() as usize;
            for _ in 0..n_trees {
                let tu = rng.gen_range(-l * 0.48..l * 0.48);
                let tv = rng.gen_range(taxi_dist + 26.0..gate_v - 10.0);
                let p = b.frame.world(tu, tv);
                if !crate::shapes::point_in_polygon(&perim, p[0], p[1]) {
                    continue;
                }
                if b.concrete_polys.iter().any(|cp| crate::shapes::point_in_polygon(cp, p[0], p[1])) {
                    continue;
                }
                let tm = AIRFIELD_TREES[rng.gen_range(0..AIRFIELD_TREES.len())];
                b.put_prop(tm, tu, tv, rng.gen_range(0.0..360.0), [2.6, 2.6], 1.5);
            }
        }
        (gate_u, perim, gate_v)
    } else {
        // CIVILIAN AIRFIELD (Krasnostav NEAF / Balota / Sakhal Nogovo)
        let term_u = rng.gen_range(-0.14..0.14) * l;
        let flip_side = rng.gen_bool(0.5);
        let sgn = if flip_side { -1.0f32 } else { 1.0 };
        let term_v = if g.surface == AirfieldSurface::GrassDirt { width * 0.5 + 38.0 } else { apron_v - 4.0 };

        if g.surface != AirfieldSurface::GrassDirt {
            // Two angled diagonal taxiway links creating the iconic grassy triangle infield.
            let t_span_h = (l * taxi_span_ratio).min(l - 20.0) * 0.5;
            for side_s in [-1.0f32, 1.0] {
                let r_u = (side_s * (t_span_h * 0.92)).clamp(-l * 0.45, l * 0.45);
                let t_u = (side_s * (t_span_h * 0.48)).clamp(-l * 0.40, l * 0.40);
                b.concrete_polys.push(vec![
                    b.frame.world(r_u - 8.5, width * 0.5),
                    b.frame.world(r_u + 8.5, width * 0.5),
                    b.frame.world(t_u + 8.5, taxi_dist),
                    b.frame.world(t_u - 8.5, taxi_dist),
                ]);
            }
            // Localized terminal courtyard, med-evac camp pad & technical yard (no giant concrete box!).
            b.concrete_polys.push(b.frame.rect(term_u - 68.0, taxi_dist - taxi_w * 0.5, term_u + 74.0, term_v + 30.0));
            let (mu0, mu1) = ((term_u - 135.0 * sgn - 16.0).min(term_u - 78.0 * sgn + 16.0), (term_u - 135.0 * sgn - 16.0).max(term_u - 78.0 * sgn + 16.0));
            b.concrete_polys.push(b.frame.rect(mu0, term_v - 26.0, mu1, term_v + 24.0));
            let (tu0, tu1) = ((term_u + 86.0 * sgn - 16.0).min(term_u + 124.0 * sgn + 16.0), (term_u + 86.0 * sgn - 16.0).max(term_u + 124.0 * sgn + 16.0));
            b.concrete_polys.push(b.frame.rect(tu0, term_v - 14.0, tu1, term_v + 40.0));
        }

        if is_sakhal {
            b.put_building_yaw(SAKHAL_MAIN, term_u, term_v + 18.0, yaw_away_from_rwy, [19.1, 16.9], 2.0);
            if let Some(prefab) = g.presets.resolved_hangars.clone() {
                b.put_prefab(&prefab, term_u - 56.0 * sgn, term_v + 18.0, yaw_away_from_rwy, 3.0, true);
            } else {
                b.put_building_yaw(SAKHAL_HANGAR, term_u - 48.0 * sgn, term_v + 16.0, yaw_away_from_rwy, [16.1, 15.1], 2.0);
            }
            b.put_building_yaw(SAKHAL_HANGAR2, term_u + 56.0 * sgn, term_v + 18.0, yaw_away_from_rwy, [21.0, 16.4], 2.0);
            b.put_building_yaw(STATIC_AN2, term_u - 44.0 * sgn, term_v - 16.0, b.frame.yaw(rng.gen_range(-25.0..25.0)), [9.1, 6.2], 1.5);
            b.put_building_yaw(STATIC_MI8_CIV, term_u + 44.0 * sgn, term_v - 14.0, b.frame.yaw(rng.gen_range(-40.0..40.0)), [9.1, 2.8], 1.5);
        } else {
            // Exact Krasnostav NEAF & Balota assembly: BOTH models share the exact SAME origin & yaw!
            let pair_p = b.frame.world(term_u, term_v + 14.0);
            let pair_yaw = yaw_away_from_rwy;
            let (sy, cy) = pair_yaw.to_radians().sin_cos();
            let mid_x = pair_p[0] + cy * 15.5;
            let mid_z = pair_p[1] - sy * 15.5;
            let combined = Footprint::new([mid_x, mid_z], pair_yaw, [34.0, 22.0]);
            if !b.solids.hit(&combined, 1.5) {
                b.solids.push(combined);
                b.put_world(SMALL_CONTROL, pair_p[0], pair_p[1], pair_yaw);
                b.put_world(SMALL_HANGAR, pair_p[0], pair_p[1], pair_yaw);
                b.buildings += 2;
            }
            if let Some(prefab) = g.presets.resolved_hangars.clone() {
                b.put_prefab(&prefab, term_u - 64.0 * sgn, term_v + 18.0, yaw_away_from_rwy, 3.0, true);
            }
            if g.surface == AirfieldSurface::GrassDirt {
                b.put_decal(HELI_ARMY, term_u + 56.0 * sgn, term_v - 10.0, yaw_toward_rwy);
                b.put_decal(HELI_ARMY, term_u - 82.0 * sgn, term_v - 6.0, yaw_toward_rwy);
            }
        }

        // Technical / support structures & fuel tanks (NEAF style)
        b.put_building_yaw(GARAGE_ROW_BIG, term_u + 104.0 * sgn, term_v + 30.0, b.frame.yaw(0.0), [17.0, 4.3], 1.5);
        b.put_building_yaw(WORKSHOP_1, term_u - 90.0 * sgn, term_v + 34.0, yaw_away_from_rwy, [9.0, 5.5], 1.5);
        b.put_building_yaw(TANK_MEDIUM, term_u + 96.0 * sgn, term_v - 4.0, b.frame.yaw(0.0), [4.5, 4.5], 1.5);
        b.put_building_yaw(TANK_SMALL_RUSTY, term_u + 108.0 * sgn, term_v - 4.0, b.frame.yaw(90.0), [2.5, 2.5], 1.2);
        b.put_building_yaw(TANK_SMALL_GAS, term_u + 116.0 * sgn, term_v - 4.0, b.frame.yaw(0.0), [2.0, 2.0], 1.2);
        b.put_building_yaw(CONTAINER_1C, term_u - 78.0 * sgn, term_v + 12.0, b.frame.yaw(90.0), [3.1, 1.3], 0.8);
        b.put_building_yaw(CONTAINER_1D, term_u - 86.0 * sgn, term_v + 12.0, b.frame.yaw(90.0), [3.1, 1.3], 0.8);
        b.put_building_yaw(CONTAINER_1MOH, term_u - 94.0 * sgn, term_v + 12.0, b.frame.yaw(90.0), [3.1, 1.3], 0.8);

        // Bus & parked evacuation vehicles
        if let Some(prefab) = g.presets.resolved_vehicles.clone() {
            b.put_prefab(&prefab, term_u + 42.0 * sgn, term_v + 52.0, yaw_toward_rwy, 2.0, false);
        } else {
            b.put_vehicle(WRECK_IKARUS, term_u - 16.0 * sgn, term_v + 52.0, b.frame.yaw(90.0 + rng.gen_range(-8.0..8.0)), true, &mut rng);
            for i in 0..6 {
                let vm = pick_model(CIV_VEHICLES, &mut rng);
                let vu = term_u + (32.0 + i as f32 * 8.5) * sgn;
                let vv = term_v + 50.0 + rng.gen_range(-2.0..2.0);
                b.put_vehicle(vm, vu, vv, yaw_toward_rwy + rng.gen_range(-10.0..10.0), rng.gen_bool(0.4), &mut rng);
            }
        }

        // Evacuation medical camp (rich Krasnostav NEAF signature!)
        let med_base_u = term_u - 112.0 * sgn;
        if let Some(prefab) = g.presets.resolved_camps.clone() {
            b.put_prefab(&prefab, med_base_u, term_v - 6.0, b.frame.yaw(0.0), 3.0, g.surface != AirfieldSurface::GrassDirt);
        } else {
            let n_med = (g.medical_evac.clamp(0.0, 1.0) * 6.0).round() as usize;
            for i in 0..n_med {
                let mu = med_base_u + ((i % 3) as f32 * 16.0) * sgn;
                let mv = term_v - 14.0 + (i / 3) as f32 * 14.0;
                if b.put_building_yaw(MED_TENT_BIG, mu, mv, b.frame.yaw(0.0), [6.3, 3.8], 1.5).is_some() {
                    b.put_solid_raw(STRETCHER_RED, mu + 5.0, mv + 4.0, b.frame.yaw(90.0), [1.2, 0.6], 0.4);
                    b.put_solid_raw(HOSPITAL_BED, mu - 4.0, mv + 4.0, b.frame.yaw(0.0), [1.2, 0.6], 0.4);
                    b.put_solid_raw(PATIENT_MONITOR, mu - 2.0, mv + 5.5, b.frame.yaw(0.0), [0.5, 0.5], 0.3);
                    b.put_solid_raw(MEDICAL_TABLE, mu + 1.5, mv + 5.5, b.frame.yaw(0.0), [0.8, 0.5], 0.3);
                    if i % 2 == 0 {
                        b.put_building_yaw(MED_TENT_SHOWER, mu + 2.0, mv - 11.0, b.frame.yaw(0.0), [3.3, 2.3], 1.0);
                    }
                }
            }
            if n_med > 0 {
                for k in 0..4 {
                    b.put_solid_raw(WINDBREAK, med_base_u - 10.0 * sgn + (k as f32 * 8.0) * sgn, term_v - 26.0, b.frame.yaw(0.0), [1.8, 0.6], 0.4);
                    b.put_solid_raw(TABLE_CAMP, med_base_u + (k as f32 * 7.5) * sgn, term_v + 12.0, b.frame.yaw(0.0), [1.0, 0.6], 0.4);
                    b.put_solid_raw(CHAIR_CAMP, med_base_u + (k as f32 * 7.5) * sgn, term_v + 14.0, b.frame.yaw(180.0), [0.5, 0.5], 0.3);
                    b.put_solid_raw(CNC_BLOCK_STRIPES, med_base_u + (k as f32 * 10.0) * sgn, term_v - 29.0, b.frame.yaw(0.0), [1.2, 0.6], 0.4);
                }
                b.put_solid_raw(TOILET_MOBILE, med_base_u - 14.0 * sgn, term_v + 10.0, b.frame.yaw(90.0), [0.9, 0.9], 0.5);
                b.put_solid_raw(TOILET_MOBILE, med_base_u - 14.0 * sgn, term_v + 13.0, b.frame.yaw(90.0), [0.9, 0.9], 0.5);
            }
        }

        // Reflectors, lamps, boundary stones & airfield props
        if g.lights {
            for du in [-36.0, 0.0, 36.0] {
                b.put_solid_raw(AIRFIELD_LAMP, term_u + du, term_v - 4.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
                b.put_solid_raw(LIGHT_REFLECTOR, term_u + du * 1.8, term_v - 10.0, yaw_toward_rwy, [1.0, 1.0], 0.8);
            }
            b.put_solid_raw(LAMP_IND, term_u + 80.0 * sgn, term_v + 12.0, yaw_toward_rwy, [0.8, 0.8], 0.8);
        }
        for k in 0..8 {
            b.put_solid_raw(BOUNDARYSTONE, term_u - 105.0 + k as f32 * 30.0, term_v - 18.0, yaw_toward_rwy, [0.6, 0.6], 0.5);
        }
        if let Some(prefab) = g.presets.resolved_details.clone() {
            for _ in 0..2 {
                let du = term_u + rng.gen_range(-110.0..110.0);
                let dv = term_v + rng.gen_range(-14.0..48.0);
                b.put_prefab(&prefab, du, dv, b.frame.yaw(rng.gen_range(0.0..360.0)), 2.0, false);
            }
        } else {
            for _ in 0..16 {
                let dm = pick_model(CIV_DETAILS, &mut rng);
                let du = term_u + rng.gen_range(-130.0..130.0);
                let dv = term_v + rng.gen_range(-18.0..60.0);
                b.put_prop(dm, du, dv, b.frame.yaw(rng.gen_range(0.0..360.0)), [1.2, 1.2], 0.6);
            }
        }

        // Bush airstrip tents
        if g.surface == AirfieldSurface::GrassDirt && g.shelters > 0.1 {
            b.put_building_yaw(pick_model(MIL_TENTS, &mut rng), term_u + 86.0 * sgn, term_v - 8.0, b.frame.yaw(90.0), [6.0, 4.3], 1.5);
            b.put_building_yaw(pick_model(MIL_TENTS, &mut rng), term_u + 104.0 * sgn, term_v - 8.0, b.frame.yaw(90.0), [6.0, 4.3], 1.5);
        }

        // --- Dynamically-fitted non-rectangular perimeter enclosing 100% of taxiways, concrete & prefabs! ---
        let (perim, lobe_u0, lobe_u1, gate_v, _) = b.fit_perimeter(g, l, width, 14.0);
        let gate_u = (term_u + 20.0 * sgn).clamp(lobe_u0 + 24.0, lobe_u1 - 24.0);
        b.grass_polys.push(perim.clone());
        b.put_building_yaw(GUARDHOUSE, gate_u + 16.0 * sgn, gate_v - 10.0, yaw_away_from_rwy, [4.3, 3.0], 1.0);

        if g.perimeter {
            let mut ring = perim.clone();
            ring.push(perim[0]);
            let lobe_span = (perim[1][0] - perim[0][0]).hypot(perim[1][1] - perim[0][1]);
            let p_gate = b.frame.world(gate_u, gate_v);
            let gate_at = (p_gate[0] - perim[0][0]).hypot(p_gate[1] - perim[0][1]).clamp(16.0, (lobe_span - 16.0).max(16.0));
            let fence_model = if is_livonia { WALL_FNC_9_BLISS } else { WALL_FNC_9 };
            let openings = fence_openings(&ring, gate_at, 9.5, g.decay, &mut rng);
            b.put_fence_polyline(&ring, fence_model, &g.presets.resolved_fence, g.fence_spacing, openings, &mut rng, false);
            b.put_solid_raw(CNC_BLOCK, gate_u - 7.0, gate_v - 4.0, yaw_toward_rwy, [1.2, 0.6], 0.3);
            b.put_solid_raw(CNC_BLOCK, gate_u + 7.0, gate_v - 4.0, yaw_toward_rwy, [1.2, 0.6], 0.3);
        }

        // Subtle vanilla tree & bush fringes in outer grassy corners (clear of runway/taxiway/aprons).
        if g.foliage > 0.05 {
            let n_trees = (g.foliage.clamp(0.0, 1.0) * 28.0).round() as usize;
            for _ in 0..n_trees {
                let tu = term_u + rng.gen_range(-210.0..210.0);
                let tv = rng.gen_range(taxi_dist + 22.0..gate_v - 10.0);
                let p = b.frame.world(tu, tv);
                if !crate::shapes::point_in_polygon(&perim, p[0], p[1]) {
                    continue;
                }
                if b.concrete_polys.iter().any(|cp| crate::shapes::point_in_polygon(cp, p[0], p[1])) {
                    continue;
                }
                let tm = AIRFIELD_TREES[rng.gen_range(0..AIRFIELD_TREES.len())];
                b.put_prop(tm, tu, tv, rng.gen_range(0.0..360.0), [2.5, 2.5], 1.5);
            }
        }
        (gate_u, perim, gate_v)
    };

    // Expand terrain plateau modifier if fitted perimeter (e.g. large prefabs) exceeded initial guess.
    if let Some(m) = &mut plateau {
        let (mut min_u, mut max_u, mut min_v, mut max_v) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &p in &perim_poly {
            let (u, sv) = b.local_uv(p);
            min_u = min_u.min(u);
            max_u = max_u.max(u);
            min_v = min_v.min(sv);
            max_v = max_v.max(sv);
        }
        let need_hu = (max_u - min_u) * 0.5 + 32.0;
        let need_hv = (max_v - min_v) * 0.5 + 32.0;
        let old_c = b.local_uv([m.x, m.z]);
        let need_c = b.frame.world((min_u + max_u) * 0.5, (min_v + max_v) * 0.5);
        if let ModShape::Rect { half_x, half_z } = &mut m.shape {
            if need_hv > *half_x || need_hu > *half_z || (old_c.0 - (min_u + max_u) * 0.5).abs() > 10.0 {
                *half_x = (*half_x).max(need_hv);
                *half_z = (*half_z).max(need_hu);
                m.x = need_c[0];
                m.z = need_c[1];
                let rect = b.w.modifier_rect(m);
                if let Some(existing) = b.w.modifiers.iter_mut().find(|x| x.id == m.id) {
                    *existing = m.clone();
                }
                b.w.recompose(rect);
            }
        }
    }

    // 4. Optional access road linking main gate to nearest road OUTSIDE the fitted airfield keep-out polygon.
    let airfield_keepout = perim_poly.clone();
    if g.road && g.link_road > 0.0 {
        if let Some(family) = pick_road_family(catalog, &g.road_family, g.style) {
            let gate_out = b.frame.world(gate_u, gate_v + 18.0);
            if let Some(pts) = nearest_road_outside(b.w, gate_out, g.link_road + l * 0.5, &airfield_keepout, &b.frame, gate_v, l * 0.5) {
                let settings = RoutingSettings::default();
                let req = RouteRequest {
                    family: family.clone(),
                    points: pts.clone(),
                    terrain_route: true,
                    settings: settings.clone(),
                    forbidden: vec![airfield_keepout.clone()],
                    roads: Vec::new(),
                    start: None,
                    laid: Vec::new(),
                    decks: Vec::new(),
                    water: InlandWater::default(),
                    motorway: None,
                };
                if let Ok(road) = gen::build_route(b.w, b.db, &req, catalog, job) {
                    // Post-validation: never accept an access road that slices across the airfield polygon.
                    let n_pts = road.centerline.len();
                    let crosses_airfield = road.centerline.iter().enumerate().any(|(idx, &[x, z])| {
                        let d_gate = (x - gate_out[0]).hypot(z - gate_out[1]);
                        idx + 1 < n_pts && d_gate > 8.0 && crate::shapes::point_in_polygon(&perim_poly, x, z)
                    });
                    if !crosses_airfield {
                        let profile = if g.flatten {
                            road.centerline.iter().map(|&[x, z]| [x, z, b.w.height.sample(x, z)]).collect()
                        } else {
                            Vec::new()
                        };
                        b.out.roads.push(TownRoad {
                            name: "Airfield access road".into(),
                            family,
                            points: pts,
                            road,
                            settings,
                            profile,
                            width: 6.2,
                            motorway: None,
                        });
                    }
                }
            }
        }
    }

    // 5. Clearing plants inside the fitted airfield perimeter + runway approach ends.
    if g.clear {
        b.clear_polys.push(perim_poly.clone());
        b.clear_polys.push(b.frame.rect(-hu - 40.0, -vn, hu + 40.0, vn));
        b.out.cleared = Clearing::new(b.clear_polys.clone(), Vec::new(), KeptSurfaces::default());
    }

    // 6. Surface painting: grass ground first (NEVER bare soil!), concrete strictly on runways/aprons!
    if g.paint {
        if let Some(grass) = runway::find_layer(b.w, &g.yard_surface, GRASS_HINTS) {
            let polys = std::mem::take(&mut b.grass_polys);
            if !polys.is_empty() {
                b.out.paint.push(TownPaint { layer: grass, polygons: polys });
            }
        }
        if g.surface != AirfieldSurface::GrassDirt {
            if let Some(conc) = runway::find_layer(b.w, &g.concrete_surface, CONCRETE_HINTS) {
                if !b.concrete_polys.is_empty() {
                    b.out.paint.push(TownPaint { layer: conc, polygons: std::mem::take(&mut b.concrete_polys) });
                }
            }
        }
    }

    let keypoint = g.add_keypoint.then(|| {
        let name = if is_mil { format!("Airbase_{}", g.seed) } else { format!("Airfield_{}", g.seed) };
        KeyPoint {
            name: name.clone(),
            kind: "Airport".into(),
            properties: String::new(),
            x: area.centre[0],
            z: area.centre[1],
            angle: heading,
            width: l * 0.5,
            height: width * 2.0,
            show: true,
            text: if is_mil { "Military Airbase".into() } else { "Airfield".into() },
        }
    });

    b.out.homes = b.buildings;
    b.out.others = b.others;
    Ok(AirfieldBuilt {
        town: b.out,
        plateau,
        keypoint,
        runway_designators: rw.designators,
        perimeter: perim_poly,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{SurfaceLayer, WorldMeta};

    fn flat_world() -> World {
        let mut w = World::new(WorldMeta::new("airfield_test", 512, 6.0), 100.0);
        let sl = |name: &str| SurfaceLayer { name: name.into(), texture: String::new(), material: String::new(), color: [0, 0, 0] };
        w.layers = vec![sl("en_soil"), sl("cp_concrete1"), sl("cp_grass_tall")];
        w
    }

    #[test]
    fn runway_designators_follow_heading() {
        assert_eq!(AirfieldGen::designators(90.0), (9, 27));
        assert_eq!(AirfieldGen::designators(0.0), (36, 18));
        assert_eq!(AirfieldGen::designators(180.0), (18, 36));
        assert_eq!(AirfieldGen::designators(331.0), (33, 15));
    }

    #[test]
    fn military_service_hangar_pair_and_has_attachments_align() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 700.0);
        let g = AirfieldGen { heading: Some(0.0), ..AirfieldGen::preset(AirfieldKind::Military, AirfieldStyle::Chernarus, AirfieldSize::Base) };
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();

        let sh_l = res.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == SERVICE_HANGAR_L).expect("ServiceHangar_L");
        let sh_r = res.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == SERVICE_HANGAR_R).expect("ServiceHangar_R");
        let (sy, cy) = sh_l.yaw.to_radians().sin_cos();
        let dx = sh_r.x - sh_l.x;
        let dz = sh_r.z - sh_l.z;
        let local_right = dx * cy - dz * sy;
        let local_dir = dx * sy + dz * cy;
        assert!(local_right.abs() < 0.05 && (local_dir - SERVICE_HANGAR_R_DIR).abs() < 0.05, "ServiceHangar R offset=({local_right:.2},{local_dir:.2})");

        let has_list: Vec<_> = res.town.objects.iter().filter(|o| w.objects.models[o.model as usize].path == HAS_BODY).collect();
        let grass_l: Vec<_> = res.town.objects.iter().filter(|o| w.objects.models[o.model as usize].path == HAS_GRASS_L).collect();
        assert!(!has_list.is_empty() && has_list.len() == grass_l.len());
        for (body, gl) in has_list.iter().zip(grass_l.iter()) {
            let (sy, cy) = body.yaw.to_radians().sin_cos();
            let d_dir = (gl.x - body.x) * sy + (gl.z - body.z) * cy;
            assert!((d_dir - HAS_ATTACHMENT_DIR).abs() < 0.05, "HAS grass_l dir offset={d_dir:.2}");
        }

        // First paint layer must be grass (index 2), NOT soil (index 0)!
        assert_eq!(res.town.paint.first().map(|p| p.layer), Some(2), "auto yard_surface must pick grass, not soil");
    }

    #[test]
    fn civilian_control_and_hangar_share_origin_and_seed_varies_layout() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 700.0);

        let g1 = AirfieldGen { seed: 1, heading: Some(0.0), ..AirfieldGen::preset(AirfieldKind::Civilian, AirfieldStyle::Chernarus, AirfieldSize::Regional) };
        let g2 = AirfieldGen { seed: 2, heading: Some(0.0), ..g1.clone() };
        let r1 = build(&mut w, &db, &[], &area, &g1, &Job::default()).unwrap();
        let r2 = build(&mut w, &db, &[], &area, &g2, &Job::default()).unwrap();

        let ctrl = r1.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == SMALL_CONTROL).expect("control");
        let hang = r1.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == SMALL_HANGAR).expect("hangar");
        assert!((ctrl.x - hang.x).hypot(ctrl.z - hang.z) < 0.05 && (ctrl.yaw - hang.yaw).abs() < 0.05);

        let c2 = r2.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == SMALL_CONTROL).expect("control2");
        assert!((ctrl.x - c2.x).hypot(ctrl.z - c2.z) > 10.0, "seed must move airfield layout");
    }

    #[test]
    fn custom_prefabs_inject_and_expand_perimeter_without_overlap() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 700.0);
        let mut g = AirfieldGen { heading: Some(0.0), ..AirfieldGen::preset(AirfieldKind::Military, AirfieldStyle::Chernarus, AirfieldSize::Base) };
        let mk_item = |m: &str, x: f32, z: f32| crate::library::PrefabItem { model: m.into(), x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 };
        g.presets.resolved_hangars = Some(Prefab {
            id: 901, name: "BigHangar".into(), folder: String::new(), place: None, front: Default::default(),
            items: vec![mk_item(r"dz\custom\big_hangar.p3d", 0.0, 0.0), mk_item(r"dz\custom\big_hangar_side.p3d", 42.0, 0.0)],
        });
        g.presets.resolved_camps = Some(Prefab {
            id: 902, name: "BigCamp".into(), folder: String::new(), place: None, front: Default::default(),
            items: vec![mk_item(r"dz\custom\camp_tent_a.p3d", -25.0, 0.0), mk_item(r"dz\custom\camp_tent_b.p3d", 25.0, 22.0)],
        });
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        assert!(res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == r"dz\custom\big_hangar.p3d"));
        assert!(res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == r"dz\custom\camp_tent_b.p3d"));

        // Every concrete polygon vertex must lie inside the dynamically-fitted grass perimeter polygon!
        let grass_poly = res.town.paint[0].polygons.last().expect("perimeter grass poly");
        for cp in &res.town.paint[1].polygons {
            for &[x, z] in cp {
                assert!(crate::shapes::point_in_polygon(grass_poly, x, z), "concrete vertex ({x:.1},{z:.1}) spilled outside perimeter polygon");
            }
        }
    }

    #[test]
    fn has_bunkers_and_tanks_have_no_concrete_underneath_and_stay_inside_fence() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 900.0);
        let g = AirfieldGen { heading: Some(0.0), ..AirfieldGen::preset(AirfieldKind::Military, AirfieldStyle::Chernarus, AirfieldSize::Major) };
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        let grass_poly = res.town.paint[0].polygons.last().expect("perimeter grass poly");
        let conc_polys = &res.town.paint[1].polygons;

        for cp in conc_polys {
            for &[x, z] in cp {
                assert!(crate::shapes::point_in_polygon(grass_poly, x, z), "military concrete vertex ({x:.1},{z:.1}) spilled outside perimeter polygon");
            }
        }

        let mut checked_bunkers = 0usize;
        let mut checked_tanks = 0usize;
        for o in &res.town.objects {
            let p = &w.objects.models[o.model as usize].path;
            if p == HAS_BODY || p == TANK_1 || p == TANK_2 {
                for cp in conc_polys {
                    assert!(
                        !crate::shapes::point_in_polygon(cp, o.x, o.z),
                        "{p} at ({:.1},{:.1}) must NOT sit on concrete",
                        o.x,
                        o.z
                    );
                }
                if p == HAS_BODY { checked_bunkers += 1; } else { checked_tanks += 1; }
            }
        }
        assert!(checked_bunkers >= 2, "expected HAS bunkers placed");
        assert!(checked_tanks >= 2, "expected Tank 1 & Tank 2 placed");
    }

    #[test]
    fn civilian_concrete_stays_inside_fitted_perimeter() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 700.0);
        let g = AirfieldGen { heading: Some(0.0), ..AirfieldGen::preset(AirfieldKind::Civilian, AirfieldStyle::Chernarus, AirfieldSize::Regional) };
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        let grass_poly = res.town.paint[0].polygons.last().expect("perimeter grass poly");
        for cp in &res.town.paint[1].polygons {
            for &[x, z] in cp {
                assert!(crate::shapes::point_in_polygon(grass_poly, x, z), "civilian concrete vertex ({x:.1},{z:.1}) spilled outside perimeter polygon");
            }
        }
    }

    #[test]
    fn grass_airstrip_skips_concrete_panels_and_edge_lights() {
        let mut w = flat_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([1536.0, 1536.0], 500.0);
        let g = AirfieldGen::preset(AirfieldKind::Civilian, AirfieldStyle::Livonia, AirfieldSize::Airstrip);
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        let has_panel = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == runway::RUNWAY_PANEL_2);
        let has_light = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == runway::LIGHT_EDGE);
        assert!(!has_panel && !has_light);
    }

    #[test]
    fn keepout_polygon_is_non_rectangular_and_covers_existing_generators() {
        let mut w = flat_world();
        let g = AirfieldGen { heading: Some(0.0), runway_number: Some(15), ..AirfieldGen::preset(AirfieldKind::Civilian, AirfieldStyle::Chernarus, AirfieldSize::Regional) };
        let poly = g.keepout_polygon([1536.0, 1536.0], 0.0, 20.0);
        assert_eq!(poly.len(), 8, "organic airfield keepout polygon must have 8 chamfered vertices");
        assert!(crate::shapes::point_in_polygon(&poly, 1536.0, 1536.0));
        w.generators.push(crate::library::GeneratorInstance::new(
            1,
            "Test AF".into(),
            crate::library::GeneratorKind::Airfield(Box::new(g)),
            crate::library::GenTarget::Point([1536.0, 1536.0]),
        ));
        let ko = existing_keepouts(&w);
        assert_eq!(ko.len(), 1);
        assert_eq!(ko[0].len(), 8);
    }

    #[test]
    fn fitted_perimeter_matches_fence_and_encloses_keepout() {
        for (kind, size) in [(AirfieldKind::Military, AirfieldSize::Base), (AirfieldKind::Civilian, AirfieldSize::Regional)] {
            let mut w = flat_world();
            let db = ModelDb::new(std::path::PathBuf::new());
            let area = Area::round([1536.0, 1536.0], 700.0);
            let mut g = AirfieldGen { heading: Some(0.0), ..AirfieldGen::preset(kind, AirfieldStyle::Chernarus, size) };
            let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
            assert_eq!(res.perimeter.len(), 8);
            g.fitted_perimeter = res.perimeter.clone();
            assert_eq!(g.keepout_polygon(area.centre, 0.0, 0.0), res.perimeter);
            let expanded = g.keepout_polygon(area.centre, 0.0, 24.0);
            assert_eq!(expanded.len(), 8);
            for &[x, z] in &res.perimeter {
                assert!(crate::shapes::point_in_polygon(&expanded, x, z), "expanded keepout must enclose fitted vertex ({x:.1},{z:.1})");
            }
        }
    }
}
