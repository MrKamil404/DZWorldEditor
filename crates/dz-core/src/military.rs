//! Military base generator (`GeneratorKind::Military`).
//!
//! Designed directly from inspecting real DayZ bases on ChernarusPlus (VMC, Kamensk,
//! Tisy Tents, Tisy HQ, Zelenogorsk, Stary Sobor) and Livonia (Swarog, Borek, Polana):
//!
//! - **No concrete deserts**: 70-85% of a real DayZ base is natural grass and woodland;
//!   gravel/dirt is painted locally under roads and building yards, and concrete only on
//!   small HQ aprons / garage hardstands.
//! - **Irregular polygonal perimeters**: 5-7 vertex angled walls or open Hesco / wire
//!   defences (never cookie-cutter rectangles), with damaged panels, breaches, and
//!   optional rear/side gates.
//! - **Real internal road networks**: curved asphalt/gravel/mud roads (`gen::build_route`)
//!   forming loops around an HQ, Y-branches to distinct zones, or winding through-roads
//!   with pull-offs — never a single ruler-straight strip of concrete decals.
//! - **Functional building clusters**: gate guardpost, HQ/radar core, L/U-shaped barracks
//!   courtyards, motor pool garages with parked wrecks, and Hesco-walled tent bays, each
//!   oriented to its local road/clearing rather than uniform rows.
//! - **Woodland integration & contextual props**: natural vanilla tree/bush clumps inside
//!   and along the perimeter, selective clearing around placed assets (preserving existing
//!   forests), plus wall-hugged crates, camp tables, sandbag arcs, gun racks and debris.
//!
//! 100% vanilla DayZ models (`P:\dz\...`) only.

use std::collections::HashMap;
use std::f32::consts::{FRAC_PI_2, PI, TAU};

use anyhow::Result;
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::footprint::{Footprint, Point, Solids};
use crate::gen::{self, InlandWater, RouteRequest};
use crate::library::{FenceGen, FenceOpening, ObjectPreset, OpeningKind, Prefab};
use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::Obj;
use crate::town::{Area, Clearing, KeptSurfaces, Town, TownPaint, TownRoad};
use crate::world::World;
use crate::Job;

/// Default minimal terrain pad margin/falloff so pads do not overwrite roads or neighbours.
const DEFAULT_PAD_MARGIN: f32 = 0.2;
const DEFAULT_PAD_FALLOFF: f32 = 1.4;

// ---------------------------------------------------------------- vanilla model catalogues

const BARRACKS_1: &str = r"dz\structures\military\houses\mil_barracks1.p3d";
const BARRACKS_2: &str = r"dz\structures\military\houses\mil_barracks2.p3d";
const BARRACKS_3: &str = r"dz\structures\military\houses\mil_barracks3.p3d";
const BARRACKS_4: &str = r"dz\structures\military\houses\mil_barracks4.p3d";
const BARRACKS_5: &str = r"dz\structures\military\houses\mil_barracks5.p3d";
const BARRACKS_6: &str = r"dz\structures\military\houses\mil_barracks6.p3d";
const BARRACKS_ROUND: &str = r"dz\structures\military\houses\mil_barracks_round.p3d";
const TISY_BARRACKS: &str = r"dz\structures\military\tisy\tisy_barracks.p3d";
const TISY_HQ: &str = r"dz\structures\military\tisy\tisy_hq.p3d";
const TISY_KITCHEN: &str = r"dz\structures\military\tisy\tisy_kitchenroom.p3d";
const TISY_GARAGES: &str = r"dz\structures\military\tisy\tisy_garages.p3d";
const TISY_AIRSHAFT: &str = r"dz\structures\military\tisy\tisy_airshaft.p3d";
const TISY_COOLER: &str = r"dz\structures\military\tisy\tisy_base_cooler.p3d";
const AIRFIELD_HQ: &str = r"dz\structures\military\airfield\mil_airfield_hq.p3d";
const GUARDHOUSE_1: &str = r"dz\structures\military\houses\mil_guardhouse1.p3d";
const GUARDHOUSE_2: &str = r"dz\structures\military\houses\mil_guardhouse2.p3d";
const GUARDHOUSE_3: &str = r"dz\structures_bliss\military\houses\mil_guardhouse3.p3d";
const GUARDSHED: &str = r"dz\structures\military\improvised\mil_guardshed.p3d";
const GUARDBOX_GREEN: &str = r"dz\structures_bliss\military\houses\mil_guardbox_green.p3d";
const TOWER_SMALL: &str = r"dz\structures\military\houses\mil_tower_small.p3d";
const GUARDTOWER: &str = r"dz\structures\military\houses\mil_guardtower.p3d";
const RADAR_TALL: &str = r"dz\structures\military\airfield\airfield_radar_tall.p3d";
const RADAR_MOB1: &str = r"dz\structures\military\airfield\mil_radar_mobile1.p3d";
const RADAR_MOB2: &str = r"dz\structures\military\airfield\mil_radar_mobile2.p3d";
const ATC_SMALL: &str = r"dz\structures\military\airfield\mil_atc_small.p3d";
const CONTROL_TOWER: &str = r"dz\structures_bliss\military\houses\mil_controltower.p3d";
const BUNKER1_DBL: &str = r"dz\structures_bliss\military\bunkers\bunker1_double.p3d";
const BUNKER2_DBL: &str = r"dz\structures_bliss\military\bunkers\bunker2_double.p3d";
const RADOME_SMALL: &str = r"dz\structures_sakhal\military\radar\mil_radome_small.p3d";
const CONTROL_TOWER_EAST: &str = r"dz\structures_sakhal\military\houses\mil_controltower_east.p3d";
const BUNKER3_1: &str = r"dz\structures_sakhal\military\bunkers\bunker3_1.p3d";
const ANTENA_K7: &str = r"dz\structures_sakhal\military\radar\mil_antena_k7.p3d";

const GARAGE_ROW_BIG: &str = r"dz\structures\industrial\garages\garage_row_big.p3d";
const GARAGE_ROW_SMALL: &str = r"dz\structures\industrial\garages\garage_row_small.p3d";
const GARAGE_BIG: &str = r"dz\structures\industrial\garages\garage_big.p3d";
const HANGAR_GREEN: &str = r"dz\structures\military\airfield\airfield_hangar_green.p3d";
const SHED_OPEN_BIG: &str = r"dz\structures_bliss\industrial\sheds\shed_open_big_complete.p3d";
const SHED_OPEN_SMALL: &str = r"dz\structures_bliss\industrial\sheds\shed_open_small_complete.p3d";
const SHED_CLOSED: &str = r"dz\structures\industrial\sheds\shed_closed.p3d";
const REPAIR_CENTER: &str = r"dz\structures\industrial\houses\repair_center.p3d";
const WORKSHOP_1: &str = r"dz\structures\industrial\houses\workshop1.p3d";
const WORKSHOP_2: &str = r"dz\structures\industrial\houses\workshop2.p3d";
const WORKSHOP_3: &str = r"dz\structures\industrial\houses\workshop3.p3d";
const WORKSHOP_4: &str = r"dz\structures\industrial\houses\workshop4.p3d";
const WORKSHOP_5: &str = r"dz\structures\industrial\houses\workshop5.p3d";

const TENTS_1: [&str; 5] = [
    r"dz\structures\military\improvised\mil_tent_big1_1.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_2.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_3.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_4.p3d",
    r"dz\structures\military\improvised\mil_tent_big1_5.p3d",
];
const TENTS_2: [&str; 5] = [
    r"dz\structures\military\improvised\mil_tent_big2_1.p3d",
    r"dz\structures\military\improvised\mil_tent_big2_2.p3d",
    r"dz\structures\military\improvised\mil_tent_big2_3.p3d",
    r"dz\structures\military\improvised\mil_tent_big2_4.p3d",
    r"dz\structures\military\improvised\mil_tent_big2_5.p3d",
];
const TENT_BIG3: &str = r"dz\structures\military\improvised\mil_tent_big3.p3d";
const TENT_BIG4: &str = r"dz\structures\military\improvised\mil_tent_big4.p3d";
const MED_TENT: &str = r"dz\structures\residential\medical\medical_tent_big.p3d";

const CAMONET_ROOF_E: &str = r"dz\structures\military\improvised\mil_camonet_roof_east.p3d";
const CAMONET_ROOF_N: &str = r"dz\structures\military\improvised\mil_camonet_roof_nato.p3d";
const CAMONET_BIG_E: &str = r"dz\structures\military\improvised\mil_camonet_big_east.p3d";
const CAMONET_BIG_N: &str = r"dz\structures\military\improvised\mil_camonet_big_nato.p3d";
const CAMONET_TENT2: &str = r"dz\structures\military\improvised\mil_camonet_tent2.p3d";
const NEST_TOWER: &str = r"dz\structures\military\improvised\mil_fortified_nest_watchtower.p3d";
const NEST_BIG: &str = r"dz\structures\military\improvised\mil_fortified_nest_big.p3d";
const NEST_SMALL: &str = r"dz\structures\military\improvised\mil_fortified_nest_small.p3d";
const HBARRIER_6M: &str = r"dz\structures\military\improvised\hbarrier_6m.p3d";
const HBARRIER_4M: &str = r"dz\structures\military\improvised\hbarrier_4m.p3d";
const HBARRIER_1M: &str = r"dz\structures\military\improvised\hbarrier_1m.p3d";
const HBARRIER_ROUND: &str = r"dz\structures\military\improvised\hbarrier_round.p3d";
const RB_BAGS_LONG: &str = r"dz\structures\military\improvised\roadblock_bags_long.p3d";
const RB_BAGS_CURVE: &str = r"dz\structures\military\improvised\roadblock_bags_curve.p3d";
const RB_BAGS_ENDL: &str = r"dz\structures\military\improvised\roadblock_bags_endl.p3d";
const RB_BAGS_ENDR: &str = r"dz\structures\military\improvised\roadblock_bags_endr.p3d";
const RB_CNC_BLOCK: &str = r"dz\structures\military\improvised\roadblock_cncblock.p3d";
const RB_CNC_LONG: &str = r"dz\structures\military\improvised\roadblock_cncblocks_long.p3d";
const RB_CNC_SHORT: &str = r"dz\structures\military\improvised\roadblock_cncblocks_short.p3d";
const RB_PILLBOX: &str = r"dz\structures\military\improvised\roadblock_pillbox.p3d";
const RB_TABLE: &str = r"dz\structures\military\improvised\roadblock_table.p3d";
const RB_CRATE: &str = r"dz\structures\military\improvised\roadblock_woodencrate.p3d";
const BAGFENCE_3M: &str = r"dz\structures\military\misc\misc_bagfence_3m.p3d";
const RAZORWIRE: &str = r"dz\structures\military\misc\misc_razorwire.p3d";
const BARBEDWIRE: &str = r"dz\structures\military\misc\misc_barbedwire.p3d";
const HEDGEHOG_IRON: &str = r"dz\structures\military\misc\misc_hedgehog_iron.p3d";
const HEDGEHOG_CONC: &str = r"dz\structures\military\misc\misc_hedgehog_concrete.p3d";
const DRAGON_TEETH: &str = r"dz\structures\military\misc\misc_dragonteeth.p3d";
const DRAGON_TEETH_MULT: &str = r"dz\structures_bliss\military\misc\misc_dragonteeth_multiple.p3d";
const CNC_BLOCK2_STRIPES: &str = r"dz\structures\military\misc\misc_concreteblock2_stripes.p3d";
const FLAGPOLE: &str = r"dz\structures\military\misc\misc_flagpole.p3d";
const ANTENNA: &str = r"dz\structures\military\misc\misc_antenna.p3d";
const GUNRACK: &str = r"dz\structures\military\misc\misc_gunrack.p3d";
const SUPPLY_BOXES: [&str; 3] = [
    r"dz\structures\military\misc\misc_supplybox1.p3d",
    r"dz\structures\military\misc\misc_supplybox2.p3d",
    r"dz\structures\military\misc\misc_supplybox3.p3d",
];
const OBSTACLES: [&str; 5] = [
    r"dz\structures\military\misc\misc_obstacle_ramp.p3d",
    r"dz\structures\military\misc\misc_obstacle_crawl.p3d",
    r"dz\structures\military\misc\misc_obstacle_bridge.p3d",
    r"dz\structures\military\misc\misc_obstacle_pass.p3d",
    r"dz\structures\military\misc\misc_obstacle_cross.p3d",
];
const RANGE_ROOF: &str = r"dz\structures\military\misc\misc_range_roof.p3d";
const RANGE_LINE: &str = r"dz\structures\military\misc\misc_range_line.p3d";
const DECON_SHOWER: &str = r"dz\structures_bliss\military\misc\misc_deconshower_large.p3d";

const WALL_INDCNC_4: &str = r"dz\structures\walls\wall_indcnc_4.p3d";
const WALL_INDFNC_9: &str = r"dz\structures\walls\wall_indfnc_9.p3d";
const WALL_INDCNC3_1: &str = r"dz\structures_bliss\walls\wall_indcnc3_1_4.p3d";
const WALL_INDFNC2_9: &str = r"dz\structures_bliss\walls\wall_indfnc2_9.p3d";
const WALL_MILCNC_4: &str = r"dz\structures_bliss\walls\wall_milcnc_4.p3d";
const GATE_IND2A_L: &str = r"dz\structures\walls\wall_gate_ind2a_l.p3d";
const GATE_IND2A_R: &str = r"dz\structures\walls\wall_gate_ind2a_r.p3d";
const GATE_IND2B_L: &str = r"dz\structures\walls\wall_gate_ind2b_l.p3d";
const GATE_IND2B_R: &str = r"dz\structures\walls\wall_gate_ind2b_r.p3d";
const GATE_IND1_L: &str = r"dz\structures\walls\wall_gate_ind1_l.p3d";
const GATE_IND1_R: &str = r"dz\structures\walls\wall_gate_ind1_r.p3d";
const GATE_OPENDAM: &str = r"dz\structures\walls\wall_gate_opendam.p3d";
const GATE_INDCNC4: &str = r"dz\structures_bliss\walls\wall_gate_indcnc4.p3d";

const MIL_CONTAINERS: [&str; 3] = [
    r"dz\structures\industrial\containers\container_1mo.p3d",
    r"dz\structures\industrial\containers\container_1moh.p3d",
    r"dz\structures\industrial\containers\container_1b.p3d",
];

const LAMP_IND: &str = r"dz\structures\industrial\misc\lamp_ind.p3d";
const SPOTLIGHT: &str = r"dz\structures\industrial\misc\misc_spotlight.p3d";
const TOILET_MOBILE: &str = r"dz\structures\residential\misc\misc_toilet_mobile.p3d";
const TABLE_CAMP: &str = r"dz\structures\residential\misc\misc_table_camp.p3d";
const CHAIR_CAMP: &str = r"dz\structures\residential\misc\misc_chair_camp1.p3d";
const TABLE_OUTDOOR: &str = r"dz\structures\residential\misc\misc_woodtable_outdoor.p3d";
const BOX_WOODEN: &str = r"dz\structures\residential\misc\misc_boxwooden.p3d";
const PALLETS_3: &str = r"dz\structures\industrial\misc\misc_pallets3.p3d";
const PALLETS_2: &str = r"dz\structures\industrial\misc\misc_pallets2.p3d";
const PALLET: &str = r"dz\structures\industrial\misc\misc_pallet.p3d";
const TIREPILE_LARGE: &str = r"dz\structures_bliss\industrial\misc\misc_tirepile_large.p3d";
const TANK_MEDIUM_STAIRS: &str = r"dz\structures\industrial\tanks\tank_medium_stairs.p3d";
const TANK_SMALL_RUSTY: &str = r"dz\structures\industrial\tanks\tank_small_rusty.p3d";
const GARBAGE_CONT: &str = r"dz\structures\residential\misc\garbage_container.p3d";
const GARBAGE_GROUND: &str = r"dz\structures\residential\misc\garbage_groundsq_5m.p3d";
const GARBAGE_PILE_2: &str = r"dz\structures\residential\misc\garbage_pile2.p3d";
const GARBAGE_PILE_6: &str = r"dz\structures\residential\misc\garbage_pile6.p3d";
const RUBBLE_DIRT: &str = r"dz\structures\ruins\rubble_dirtpile_large.p3d";
const DECAL_CONCRETE_PANELS: &str = r"dz\structures\roads\decals\decal_concrete_panels.p3d";
const DECAL_DAMAGE: &str = r"dz\structures\roads\decals\decal_damage_long1.p3d";
const WRECK_DECAL_1: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small1.p3d";
const WRECK_DECAL_2: &str = r"dz\structures\wrecks\vehicles\wreck_decal_small2.p3d";

const WRECK_URAL: &str = r"dz\structures\wrecks\vehicles\wreck_ural.p3d";
const WRECK_UAZ: &str = r"dz\structures\wrecks\vehicles\wreck_uaz.p3d";
const WRECK_TRUCK_GREEN: &str = r"dz\structures\wrecks\vehicles\wreck_truck01_aban1_green.p3d";
const WRECK_HMMWV: &str = r"dz\structures\wrecks\vehicles\wreck_hmmwv.p3d";
const WRECK_BRDM: &str = r"dz\structures\wrecks\vehicles\wreck_brdm.p3d";
const WRECK_BMP2: &str = r"dz\structures\wrecks\vehicles\wreck_bmp2.p3d";
const WRECK_BMP1: &str = r"dz\structures\wrecks\vehicles\wreck_bmp1.p3d";
const WRECK_STRYKER: &str = r"dz\structures\wrecks\vehicles\wreck_stryker.p3d";
const WRECK_MTVR: &str = r"dz\structures\wrecks\vehicles\wreck_mtvr_cargo.p3d";
const WRECK_POWGEN: &str = r"dz\structures\wrecks\vehicles\wreck_powgen.p3d";
const WRECK_T72: &str = r"dz\structures\wrecks\vehicles\wreck_t72_chassis.p3d";

const TREES_CHERNO: [&str; 5] = [
    r"dz\plants\tree\t_piceaabies_2s.p3d",
    r"dz\plants\tree\t_piceaabies_3s.p3d",
    r"dz\plants\tree\t_pinussylvestris_2s.p3d",
    r"dz\plants\tree\t_betulapendula_2s.p3d",
    r"dz\plants\tree\t_betulapendula_3s.p3d",
];
const TREES_LIVONIA: [&str; 5] = [
    r"dz\plants_bliss\tree\t_betulapendulae_2s_summer.p3d",
    r"dz\plants_bliss\tree\t_betulapendulae_3s_summer.p3d",
    r"dz\plants_bliss\tree\t_fagussylvaticae_2s_summer.p3d",
    r"dz\plants_bliss\tree\t_acer_2s_summer.p3d",
    r"dz\plants\tree\t_piceaabies_2s.p3d",
];
const BUSHES_CHERNO: [&str; 4] = [
    r"dz\plants\bush\b_corylusavellana_1f.p3d",
    r"dz\plants\bush\b_corylusavellana_2s.p3d",
    r"dz\plants\bush\b_rosacanina_1s.p3d",
    r"dz\plants\bush\b_sambucusnigra_1s.p3d",
];
const BUSHES_LIVONIA: [&str; 4] = [
    r"dz\plants_bliss\bush\b_corylusheterophylla_1s_summer.p3d",
    r"dz\plants_bliss\bush\b_corylusheterophylla_2s_summer.p3d",
    r"dz\plants_bliss\bush\b_prunusspinosa_1s_summer.p3d",
    r"dz\plants_bliss\bush\b_caraganaarborescens_2s_summer.p3d",
];
const WEEDS: [&str; 2] = [
    r"dz\plants\clutter\p_heracleum.p3d",
    r"dz\plants\clutter\p_urtica.p3d",
];

// ---------------------------------------------------------------- settings

/// Regional architecture, walls, trees and camouflage palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MilitaryStyle {
    Livonia,
    Sakhal,
    #[default]
    #[serde(other)]
    Chernarus,
}

impl MilitaryStyle {
    pub const ALL: [MilitaryStyle; 3] = [MilitaryStyle::Chernarus, MilitaryStyle::Livonia, MilitaryStyle::Sakhal];
    pub fn name(self) -> &'static str {
        match self {
            MilitaryStyle::Chernarus => "Chernarus",
            MilitaryStyle::Livonia => "Livonia",
            MilitaryStyle::Sakhal => "Sakhal",
        }
    }
}

/// Overall scale of the installation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MilitarySize {
    Outpost,
    Complex,
    #[default]
    #[serde(other)]
    Base,
}

impl MilitarySize {
    pub const ALL: [MilitarySize; 3] = [MilitarySize::Outpost, MilitarySize::Base, MilitarySize::Complex];
    pub fn name(self) -> &'static str {
        match self {
            MilitarySize::Outpost => "Small outpost",
            MilitarySize::Base => "Medium base",
            MilitarySize::Complex => "Large complex",
        }
    }
}

/// Primary role and building composition of the military base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MilitaryPurpose {
    /// Woodland field tent camp with Hesco bays, camo nets and sandbag positions (Tisy Tents / Myshkino style).
    FieldCamp,
    /// Open fortified roadside checkpoint with guardhouse, chicane, pillbox and stopped convoy wrecks.
    Checkpoint,
    /// Command, communications and radar base with radar mast, antennas, bunkers and spotlights (Swarog / Tisy style).
    CommandRadar,
    /// Motor pool and training ground with heavy garages, parked wrecks, obstacle course and firing range.
    MotorPool,
    /// Classic irregular-walled barracks garrison with HQ loop, barracks courtyards and motor yard (VMC / Kamensk style).
    #[default]
    #[serde(other)]
    Garrison,
}

impl MilitaryPurpose {
    pub const ALL: [MilitaryPurpose; 5] = [
        MilitaryPurpose::Garrison,
        MilitaryPurpose::FieldCamp,
        MilitaryPurpose::Checkpoint,
        MilitaryPurpose::CommandRadar,
        MilitaryPurpose::MotorPool,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MilitaryPurpose::Garrison => "Barracks garrison",
            MilitaryPurpose::FieldCamp => "Field tent camp",
            MilitaryPurpose::Checkpoint => "Roadblock checkpoint",
            MilitaryPurpose::CommandRadar => "Command and radar",
            MilitaryPurpose::MotorPool => "Motor pool and training",
        }
    }
}

/// Spatial road and perimeter plan of the base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MilitaryLayout {
    /// Irregular walled polygon with central HQ road loop and angled building courtyards (VMC / Tisy HQ).
    Compound,
    /// Multi-zone base linked by a Y-branch road: barracks + separate tents/motor pool (Kamensk / Zeleno).
    TwinZones,
    /// Angled defensive polygon wrapped around an elevated command/radar core (Swarog).
    Perimeter,
    /// Winding through-road with staggered pockets and roadside bays (Borek / Tisy Tents / Checkpoint).
    Linear,
    /// Picks a distinct spatial plan from the seed suited to the base size and role.
    #[default]
    #[serde(other)]
    Auto,
}

impl MilitaryLayout {
    pub const ALL: [MilitaryLayout; 5] = [
        MilitaryLayout::Auto,
        MilitaryLayout::Compound,
        MilitaryLayout::TwinZones,
        MilitaryLayout::Perimeter,
        MilitaryLayout::Linear,
    ];
    pub fn name(self) -> &'static str {
        match self {
            MilitaryLayout::Auto => "Automatic",
            MilitaryLayout::Compound => "Walled compound",
            MilitaryLayout::TwinZones => "Twin zones",
            MilitaryLayout::Perimeter => "Defensive perimeter",
            MilitaryLayout::Linear => "Roadside linear",
        }
    }
}

fn default_true() -> bool { true }
fn default_seed() -> u64 { 1 }
fn default_radius() -> f32 { 102.0 }
fn default_buildings() -> u32 { 10 }
fn default_fortifications() -> f32 { 0.7 }
fn default_tents_and_camo() -> f32 { 0.5 }
fn default_vehicles() -> f32 { 0.55 }
fn default_containers() -> f32 { 0.5 }
fn default_details() -> f32 { 0.85 }
fn default_foliage() -> f32 { 0.75 }
fn default_link_road() -> f32 { 220.0 }
fn default_max_slope() -> f32 { 13.0 }
fn default_road_family() -> String { "asf3".into() }

/// Optional library `Prefab` overrides for individual military base element groups
/// (plus `ObjectPreset` or `Prefab` override for the perimeter fence).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MilitaryPresets {
    pub hq: Option<u64>,
    pub barracks: Option<u64>,
    pub tents: Option<u64>,
    pub watchtowers: Option<u64>,
    pub fortifications: Option<u64>,
    pub vehicles: Option<u64>,
    pub containers: Option<u64>,
    pub details: Option<u64>,
    pub perimeter_fence: Option<u64>,
    #[serde(skip)] pub resolved_hq: Option<Prefab>,
    #[serde(skip)] pub resolved_barracks: Option<Prefab>,
    #[serde(skip)] pub resolved_tents: Option<Prefab>,
    #[serde(skip)] pub resolved_watchtowers: Option<Prefab>,
    #[serde(skip)] pub resolved_fortifications: Option<Prefab>,
    #[serde(skip)] pub resolved_vehicles: Option<Prefab>,
    #[serde(skip)] pub resolved_containers: Option<Prefab>,
    #[serde(skip)] pub resolved_details: Option<Prefab>,
    #[serde(skip)] pub resolved_fence: Vec<(String, f32)>,
}

impl MilitaryPresets {
    pub fn count(&self) -> usize {
        [
            self.hq,
            self.barracks,
            self.tents,
            self.watchtowers,
            self.fortifications,
            self.vehicles,
            self.containers,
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
        self.resolved_hq = lookup(self.hq);
        self.resolved_barracks = lookup(self.barracks);
        self.resolved_tents = lookup(self.tents);
        self.resolved_watchtowers = lookup(self.watchtowers);
        self.resolved_fortifications = lookup(self.fortifications);
        self.resolved_vehicles = lookup(self.vehicles);
        self.resolved_containers = lookup(self.containers);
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

/// Settings for the standalone military base generator.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MilitaryGen {
    pub style: MilitaryStyle,
    pub size: MilitarySize,
    pub purpose: MilitaryPurpose,
    pub layout: MilitaryLayout,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_radius")]
    pub radius: f32,
    #[serde(default = "default_buildings")]
    pub buildings: u32,
    pub heading: Option<f32>,
    #[serde(default = "default_true")]
    pub perimeter: bool,
    /// Extra gap between perimeter fence/wall segments in metres (negative overlaps panels).
    #[serde(default)]
    pub fence_spacing: f32,
    #[serde(default = "default_true")]
    pub watchtowers: bool,
    #[serde(default = "default_fortifications")]
    pub fortifications: f32,
    #[serde(default = "default_tents_and_camo")]
    pub tents_and_camo: f32,
    #[serde(default = "default_vehicles")]
    pub vehicles: f32,
    #[serde(default = "default_containers")]
    pub containers: f32,
    #[serde(default = "default_details")]
    pub details: f32,
    /// Natural trees, bushes and weeds woven inside and around the base (0..1).
    #[serde(default = "default_foliage")]
    pub foliage: f32,
    #[serde(default = "default_true")]
    pub road: bool,
    #[serde(default = "default_road_family")]
    pub road_family: String,
    #[serde(default = "default_link_road")]
    pub link_road: f32,
    #[serde(default = "default_max_slope")]
    pub max_slope: f32,
    #[serde(default = "default_true")]
    pub flatten: bool,
    #[serde(default = "default_true")]
    pub clear: bool,
    #[serde(default = "default_true")]
    pub paint: bool,
    pub concrete_surface: String,
    pub yard_surface: String,
    #[serde(default)]
    pub presets: MilitaryPresets,
    /// Fitted perimeter polygon computed on the last build so outlines match expanded prefabs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fitted_perimeter: Vec<Point>,
}

impl Default for MilitaryGen {
    fn default() -> Self {
        Self::preset(MilitaryStyle::Chernarus, MilitarySize::Base, MilitaryPurpose::Garrison)
    }
}

impl MilitaryGen {
    pub fn default_radius(size: MilitarySize, purpose: MilitaryPurpose) -> f32 {
        match (size, purpose) {
            (MilitarySize::Outpost, MilitaryPurpose::Checkpoint) => 56.0,
            (MilitarySize::Outpost, _) => 68.0,
            (MilitarySize::Base, MilitaryPurpose::Checkpoint) => 78.0,
            (MilitarySize::Base, _) => 102.0,
            (MilitarySize::Complex, _) => 148.0,
        }
    }

    pub fn preset(style: MilitaryStyle, size: MilitarySize, purpose: MilitaryPurpose) -> Self {
        let radius = Self::default_radius(size, purpose);
        let buildings = match (size, purpose) {
            (MilitarySize::Outpost, MilitaryPurpose::Checkpoint) => 4,
            (MilitarySize::Outpost, MilitaryPurpose::FieldCamp) => 7,
            (MilitarySize::Outpost, _) => 6,
            (MilitarySize::Base, MilitaryPurpose::Checkpoint) => 6,
            (MilitarySize::Base, MilitaryPurpose::FieldCamp) => 11,
            (MilitarySize::Base, _) => 10,
            (MilitarySize::Complex, MilitaryPurpose::FieldCamp) => 16,
            (MilitarySize::Complex, _) => 16,
        };
        let (fortifications, tents_and_camo, vehicles, containers, road_family) = match purpose {
            MilitaryPurpose::Garrison => (0.65, 0.35, 0.55, 0.55, "asf3"),
            MilitaryPurpose::FieldCamp => (0.90, 0.95, 0.45, 0.40, "grav"),
            MilitaryPurpose::Checkpoint => (0.95, 0.45, 0.65, 0.25, "asf3"),
            MilitaryPurpose::CommandRadar => (0.75, 0.35, 0.50, 0.45, "asf3"),
            MilitaryPurpose::MotorPool => (0.55, 0.25, 0.90, 0.70, "asf3"),
        };
        let road_family = match style {
            MilitaryStyle::Livonia => if purpose == MilitaryPurpose::FieldCamp { "mudenoch" } else { "asf2enoch" },
            MilitaryStyle::Sakhal => if purpose == MilitaryPurpose::FieldCamp { "gravsakhal" } else { "asf3sakhal" },
            MilitaryStyle::Chernarus => road_family,
        };
        Self {
            style,
            size,
            purpose,
            layout: MilitaryLayout::Auto,
            seed: 1,
            radius,
            buildings,
            heading: None,
            perimeter: purpose != MilitaryPurpose::Checkpoint,
            fence_spacing: 0.0,
            watchtowers: purpose != MilitaryPurpose::Checkpoint || size != MilitarySize::Outpost,
            fortifications,
            tents_and_camo,
            vehicles,
            containers,
            details: 0.85,
            foliage: 0.75,
            road: true,
            road_family: road_family.into(),
            link_road: 220.0,
            max_slope: 13.0,
            flatten: true,
            clear: true,
            paint: true,
            concrete_surface: String::new(),
            yard_surface: String::new(),
            presets: MilitaryPresets::default(),
            fitted_perimeter: Vec::new(),
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        let m = match self.purpose {
            MilitaryPurpose::Garrison => BARRACKS_2,
            MilitaryPurpose::FieldCamp => TENTS_1[0],
            MilitaryPurpose::Checkpoint => GUARDHOUSE_1,
            MilitaryPurpose::CommandRadar => RADAR_MOB1,
            MilitaryPurpose::MotorPool => TISY_GARAGES,
        };
        Some(m.to_string())
    }
}

// ---------------------------------------------------------------- geometry helpers

#[derive(Clone, Copy)]
struct Basis {
    centre: Point,
    /// Unit vector pointing INTO the base from the main gate.
    fwd: Point,
    /// Unit vector to the right when facing into the base.
    right: Point,
    mirror: f32,
}

impl Basis {
    fn new(centre: Point, heading_deg: f32, mirror: f32) -> Self {
        let into = (heading_deg + 180.0).to_radians();
        let (fs, fc) = into.sin_cos();
        Self { centre, fwd: [fs, fc], right: [fc, -fs], mirror }
    }

    fn world(&self, lx: f32, ly: f32) -> Point {
        let mx = lx * self.mirror;
        [
            self.centre[0] + self.right[0] * mx + self.fwd[0] * ly,
            self.centre[1] + self.right[1] * mx + self.fwd[1] * ly,
        ]
    }

    fn dir(&self, dx: f32, dy: f32) -> f32 {
        let mdx = dx * self.mirror;
        let vx = self.right[0] * mdx + self.fwd[0] * dy;
        let vz = self.right[1] * mdx + self.fwd[1] * dy;
        vx.atan2(vz)
    }
}

fn dist2(a: Point, b: Point) -> f32 {
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    dx * dx + dz * dz
}

fn dist(a: Point, b: Point) -> f32 {
    dist2(a, b).sqrt()
}

fn lerp_pt(a: Point, b: Point, t: f32) -> Point {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

fn seg_dir(a: Point, b: Point) -> f32 {
    (b[0] - a[0]).atan2(b[1] - a[1])
}

fn pt_to_seg_dist(p: Point, a: Point, b: Point) -> f32 {
    let abx = b[0] - a[0];
    let abz = b[1] - a[1];
    let len2 = abx * abx + abz * abz;
    if len2 < 1e-6 {
        return dist(p, a);
    }
    let t = (((p[0] - a[0]) * abx + (p[1] - a[1]) * abz) / len2).clamp(0.0, 1.0);
    dist(p, [a[0] + abx * t, a[1] + abz * t])
}

fn point_in_poly(p: Point, poly: &[Point]) -> bool {
    let mut inside = false;
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let mut j = n - 1;
    for i in 0..n {
        let a = poly[i];
        let b = poly[j];
        if ((a[1] > p[1]) != (b[1] > p[1]))
            && (p[0] < (b[0] - a[0]) * (p[1] - a[1]) / ((b[1] - a[1]).abs().max(1e-6) * (b[1] - a[1]).signum()) + a[0])
        {
            inside = !inside;
        }
        j = i;
    }
    inside
}

fn poly_edge_dist(p: Point, poly: &[Point]) -> f32 {
    let n = poly.len();
    let mut best = f32::MAX;
    for i in 0..n {
        best = best.min(pt_to_seg_dist(p, poly[i], poly[(i + 1) % n]));
    }
    best
}

/// Irregular 7-10 vertex blob polygon for natural gravel/dirt patches (never hard rectangles).
fn blob_polygon(centre: Point, rx: f32, rz: f32, angle_rad: f32, rng: &mut StdRng) -> Vec<Point> {
    let n = 10;
    let (sa, ca) = angle_rad.sin_cos();
    (0..n)
        .map(|i| {
            let t = i as f32 / n as f32 * TAU;
            let jitter = rng.gen_range(0.84..1.14);
            let lx = t.cos() * rx * jitter;
            let lz = t.sin() * rz * jitter;
            [centre[0] + lx * ca + lz * sa, centre[1] - lx * sa + lz * ca]
        })
        .collect()
}

fn footprint_poly(f: &Footprint, margin: f32) -> Vec<Point> {
    let g = Footprint {
        centre: f.centre,
        axes: f.axes,
        half: [f.half[0] + margin, f.half[1] + margin],
    };
    g.corners().to_vec()
}

fn strip_polygon(a: Point, b: Point, half_w: f32) -> Vec<Point> {
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    let len = dx.hypot(dz).max(0.01);
    let nx = -dz / len * half_w;
    let nz = dx / len * half_w;
    vec![
        [a[0] + nx, a[1] + nz],
        [b[0] + nx, b[1] + nz],
        [b[0] - nx, b[1] - nz],
        [a[0] - nx, a[1] - nz],
    ]
}

/// Generates an authentic irregular 5-to-7 vertex base perimeter polygon (VMC / Kamensk / Swarog style).
/// Vertex 0 -> Vertex 1 is always the entrance edge (longest clean frontage facing `heading`).
fn make_perimeter_poly(basis: &Basis, r: f32, layout: MilitaryLayout, rng: &mut StdRng) -> Vec<Point> {
    // Local coordinates (x = right, y = into base; entrance sits near y = -ry_front).
    let raw: Vec<(f32, f32)> = match layout {
        MilitaryLayout::Linear => {
            // Elongated angled trapezoid / 6-gon straddling a curving through-road.
            let w = r * rng.gen_range(0.46..0.58);
            let d = r * rng.gen_range(0.76..0.88);
            let skew = r * rng.gen_range(-0.14..0.14);
            vec![
                (-w * rng.gen_range(0.88..1.05), -d * 0.92),
                (w * rng.gen_range(0.88..1.05), -d * 0.92),
                (w * rng.gen_range(0.95..1.15) + skew * 0.5, rng.gen_range(-0.08..0.12) * d),
                (w * rng.gen_range(0.80..1.02) + skew, d * 0.92),
                (-w * rng.gen_range(0.80..1.02) + skew, d * 0.92),
                (-w * rng.gen_range(0.95..1.15) + skew * 0.5, rng.gen_range(-0.12..0.08) * d),
            ]
        }
        MilitaryLayout::TwinZones => {
            // 6-to-7 vertex stepped compound (Kamensk / Tisy HQ feel): narrower entry neck, wider rear.
            let wf = r * rng.gen_range(0.55..0.68);
            let wb = r * rng.gen_range(0.72..0.86);
            let d = r * rng.gen_range(0.74..0.86);
            vec![
                (-wf, -d * 0.88),
                (wf * rng.gen_range(0.92..1.08), -d * 0.88),
                (wb * rng.gen_range(0.95..1.06), -d * rng.gen_range(0.05..0.24)),
                (wb * rng.gen_range(0.80..0.98), d * rng.gen_range(0.68..0.86)),
                (r * rng.gen_range(-0.12..0.12), d * rng.gen_range(0.86..0.96)),
                (-wb * rng.gen_range(0.78..0.96), d * rng.gen_range(0.62..0.84)),
                (-wb * rng.gen_range(0.88..1.04), -d * rng.gen_range(0.10..0.30)),
            ]
        }
        MilitaryLayout::Perimeter => {
            // 6-vertex irregular fortress polygon (Swarog / hilltop radar base).
            let s = r * rng.gen_range(0.76..0.86);
            let mut pts = vec![
                (-s * rng.gen_range(0.46..0.58), -s * 0.86),
                (s * rng.gen_range(0.46..0.58), -s * 0.86),
            ];
            for &(ang_deg, rad_lo, rad_hi) in &[
                (18.0f32, 0.82, 0.96),
                (68.0, 0.84, 0.98),
                (122.0, 0.82, 0.96),
                (168.0, 0.80, 0.95),
            ] {
                let a = (ang_deg + rng.gen_range(-9.0..9.0)).to_radians();
                let rr = s * rng.gen_range(rad_lo..rad_hi);
                pts.push((a.cos() * rr, a.sin() * rr));
            }
            pts
        }
        _ => {
            // Compound (VMC / Borek): unmistakable angled pentagon / clipped hexagon.
            let w = r * rng.gen_range(0.68..0.82);
            let d = r * rng.gen_range(0.68..0.82);
            if rng.gen_bool(0.55) {
                // 5-vertex VMC-style trapezoid with pitched rear apex.
                vec![
                    (-w * rng.gen_range(0.78..0.94), -d * 0.88),
                    (w * rng.gen_range(0.76..0.96), -d * 0.88),
                    (w * rng.gen_range(0.90..1.08), d * rng.gen_range(0.10..0.36)),
                    (w * rng.gen_range(-0.18..0.28), d * rng.gen_range(0.84..0.98)),
                    (-w * rng.gen_range(0.86..1.04), d * rng.gen_range(0.28..0.60)),
                ]
            } else {
                // 6-vertex asymmetrical compound with one clipped flank.
                vec![
                    (-w * rng.gen_range(0.72..0.90), -d * 0.86),
                    (w * rng.gen_range(0.76..0.94), -d * 0.86),
                    (w * rng.gen_range(0.92..1.06), d * rng.gen_range(-0.08..0.18)),
                    (w * rng.gen_range(0.60..0.84), d * rng.gen_range(0.74..0.92)),
                    (-w * rng.gen_range(0.68..0.88), d * rng.gen_range(0.68..0.90)),
                    (-w * rng.gen_range(0.88..1.04), d * rng.gen_range(-0.05..0.25)),
                ]
            }
        }
    };
    raw.into_iter().map(|(x, y)| basis.world(x, y)).collect()
}

// ---------------------------------------------------------------- builder state

#[derive(Clone, Copy)]
struct PlacedBuilding {
    foot: Footprint,
    yaw_rad: f32,
    is_tent: bool,
    is_garage: bool,
}

struct MilBuilder<'a> {
    w: &'a mut World,
    db: &'a ModelDb,
    area: &'a Area,
    g: &'a MilitaryGen,
    poly: Vec<Point>,
    solids: Solids,
    road_keepout: Solids,
    road_lines: Vec<Vec<Point>>,
    out: Town,
    concrete_polys: Vec<Vec<Point>>,
    yard_polys: Vec<Vec<Point>>,
    clear_polys: Vec<Vec<Point>>,
    clear_lines: Vec<(Vec<Point>, f32)>,
    buildings: Vec<PlacedBuilding>,
    model_counts: HashMap<String, usize>,
    forts_placed: usize,
}

/// Intrinsic front correction (degrees) so every model's main entrance aligns with `+Z`
/// (facing out of the Hesco U-bay toward the road/clearing).
/// Verified in 3D at eye level: all `mil_tent_big1_1..5` open toward `-Z` and are closed on `+Z`,
/// so they must be rotated by +180°.
fn model_front_turn(model: &str) -> f32 {
    if TENTS_1.iter().any(|t| model.eq_ignore_ascii_case(t)) { 180.0 } else { 0.0 }
}

impl<'a> MilBuilder<'a> {
    fn new(w: &'a mut World, db: &'a ModelDb, area: &'a Area, g: &'a MilitaryGen, poly: Vec<Point>) -> Self {
        let mut solids = Solids::default();
        let (c, r) = (area.centre, area.radius + g.link_road + 40.0);
        w.objects.for_each_in(c[0] - r, c[1] - r, c[0] + r, c[1] + r, |_, o| {
            let p = w.objects.model_path(o).to_ascii_lowercase();
            if crate::check::is_plant(&p) || p.contains("\\roads\\") || p.contains("decal") {
                return;
            }
            let info = db.get(&p);
            if info.known && info.max[1] > 0.4 {
                solids.push(Footprint::of(o, &info));
            }
        });
        Self {
            w,
            db,
            area,
            g,
            poly,
            solids,
            road_keepout: Solids::default(),
            road_lines: Vec::new(),
            out: Town::default(),
            concrete_polys: Vec::new(),
            yard_polys: Vec::new(),
            clear_polys: Vec::new(),
            clear_lines: Vec::new(),
            buildings: Vec::new(),
            model_counts: HashMap::new(),
            forts_placed: 0,
        }
    }

    fn count_of(&self, model: &str) -> usize {
        self.model_counts.get(model).copied().unwrap_or(0)
    }

    fn info(&self, model: &str) -> Option<ModelInfo> {
        if model.is_empty() {
            return None;
        }
        let i = self.db.get(model);
        i.known.then_some(i)
    }

    fn on_dry_land(&self, p: Point) -> bool {
        let sz = self.w.meta.size_m();
        p[0] > 12.0
            && p[1] > 12.0
            && p[0] < sz - 12.0
            && p[1] < sz - 12.0
            && self.w.height.sample(p[0], p[1]) > self.w.meta.sea_level + 0.8
    }

    fn inside_base(&self, p: Point, edge_margin: f32) -> bool {
        if self.g.purpose == MilitaryPurpose::Checkpoint {
            return self.area.contains(p);
        }
        point_in_poly(p, &self.poly) && poly_edge_dist(p, &self.poly) >= edge_margin
    }

    fn road_dist(&self, p: Point) -> f32 {
        let mut best = f32::MAX;
        for line in &self.road_lines {
            for seg in line.windows(2) {
                best = best.min(pt_to_seg_dist(p, seg[0], seg[1]));
            }
        }
        best
    }

    fn unevenness(&self, f: &Footprint) -> f32 {
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for p in f.corners().into_iter().chain([f.centre]) {
            let h = self.w.height.sample(p[0], p[1]);
            lo = lo.min(h);
            hi = hi.max(h);
        }
        hi - lo
    }

    fn pose(&mut self, model: &str, centre: Point, towards_rad: f32, turn_deg: f32) -> Option<(Obj, Footprint)> {
        let info = self.info(model)?;
        let idx = self.w.objects.intern(model);
        let yaw = (towards_rad.to_degrees() + turn_deg + model_front_turn(model)).rem_euclid(360.0);
        let (cx, cz) = ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5);
        let (s, c) = yaw.to_radians().sin_cos();
        let o = Obj {
            x: centre[0] - (cx * c + cz * s),
            z: centre[1] - (cz * c - cx * s),
            elevation: 0.0,
            yaw,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: idx,
            flags: 0,
        };
        let f = Footprint::of(&o, &info);
        Some((o, f))
    }

    fn reserve_road(&mut self, pts: &[Point], half_w: f32) {
        self.road_lines.push(pts.to_vec());
        self.clear_lines.push((pts.to_vec(), half_w + 1.8));
        for seg in pts.windows(2) {
            let len = dist(seg[0], seg[1]);
            if len < 0.5 {
                continue;
            }
            let mid = lerp_pt(seg[0], seg[1], 0.5);
            let yaw = seg_dir(seg[0], seg[1]).to_degrees();
            self.road_keepout.push(Footprint::new(mid, yaw, [half_w, len * 0.5 + 0.4]));
            self.yard_polys.push(strip_polygon(seg[0], seg[1], half_w + 0.55));
        }
    }

    fn fits_building(&self, f: &Footprint, gap: f32, edge_margin: f32) -> bool {
        let max_drop = self.g.max_slope.clamp(2.0, 45.0).to_radians().tan() * f.reach() * 2.0;
        f.corners()
            .iter()
            .all(|p| self.area.contains(*p) && self.on_dry_land(*p) && self.inside_base(*p, edge_margin))
            && !self.solids.hit(f, gap)
            && !self.road_keepout.hit(f, 0.6)
            && self.unevenness(f) <= max_drop
    }

    fn put_solid(&mut self, o: Obj, f: Footprint) -> usize {
        self.solids.push(f);
        self.out.objects.push(o);
        self.out.objects.len() - 1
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

    /// Places a custom library prefab near `preferred` without overlapping any existing solid or
    /// road. When `allow_expand` is true, searches spirally beyond the initial base radius so
    /// oversized prefabs always fit and trigger dynamic perimeter expansion.
    fn place_prefab(
        &mut self,
        prefab: &Prefab,
        preferred: Point,
        yaw_rad: f32,
        gap: f32,
        allow_expand: bool,
        pad: bool,
        as_building: bool,
    ) -> Option<Footprint> {
        let (lo, hi) = self.prefab_local_bounds(prefab);
        let half = [((hi[0] - lo[0]) * 0.5).max(1.5), ((hi[1] - lo[1]) * 0.5).max(1.5)];
        let mid_l = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
        let yaw_deg = yaw_rad.to_degrees().rem_euclid(360.0);
        let (sy, cy) = yaw_deg.to_radians().sin_cos();
        let step = (half[0].max(half[1]) + gap + 4.0).max(8.0);
        let max_rings = if allow_expand { 12 } else { 4 };
        let max_drop = self.g.max_slope.clamp(2.0, 45.0).to_radians().tan() * half[0].hypot(half[1]) * 2.5;

        let mut chosen: Option<(Point, Footprint)> = None;
        'search: for ring in 0..=max_rings {
            let count = if ring == 0 { 1 } else { 12 };
            let r = ring as f32 * step;
            for k in 0..count {
                let a = k as f32 * TAU / count as f32;
                let p = [preferred[0] + a.cos() * r, preferred[1] + a.sin() * r];
                let fc = [p[0] + mid_l[0] * cy + mid_l[1] * sy, p[1] - mid_l[0] * sy + mid_l[1] * cy];
                let foot = Footprint::new(fc, yaw_deg, half);
                if !foot.corners().iter().all(|&c| self.on_dry_land(c)) {
                    continue;
                }
                if !allow_expand && !foot.corners().iter().all(|&c| self.area.contains(c) && self.inside_base(c, 3.0)) {
                    continue;
                }
                if self.solids.hit(&foot, gap) || self.road_keepout.hit(&foot, 0.6) {
                    continue;
                }
                if ring < max_rings - 2 && self.unevenness(&foot) > max_drop {
                    continue;
                }
                chosen = Some((p, foot));
                break 'search;
            }
        }
        let (p, foot) = chosen?;
        let objs = prefab.objects_at(p[0], p[1], yaw_deg, &self.w.height);
        let mut first_idx = None;
        for (model, mut o) in objs {
            o.model = self.w.objects.intern(&model);
            let info = self.db.get(&model);
            let ifp = if info.known { Footprint::of(&o, &info) } else { Footprint::new([o.x, o.z], o.yaw, [2.0, 2.0]) };
            let idx = self.put_solid(o, ifp);
            first_idx.get_or_insert(idx);
        }
        self.solids.push(foot);
        self.yard_polys.push(foot.grown(2.5).corners().to_vec());
        if pad && self.g.flatten {
            if let Some(idx) = first_idx {
                self.out.plates.push((idx, foot.grown(1.0)));
            }
        }
        if as_building {
            self.buildings.push(PlacedBuilding { foot, yaw_rad, is_tent: false, is_garage: false });
        }
        Some(foot)
    }

    /// Expands `self.poly` to a convex hull enclosing the original perimeter and every placed
    /// building/prefab footprint with at least `margin` metres of clearance.
    fn expand_perimeter_to_fit(&mut self, plan: &mut RoadPlan, margin: f32) {
        if self.buildings.is_empty() || self.poly.len() < 3 {
            return;
        }
        let needs_expand = self.buildings.iter().any(|bld| {
            bld.foot.corners().iter().any(|&c| {
                !point_in_poly(c, &self.poly) || poly_edge_dist(c, &self.poly) < margin * 0.7
            })
        });
        if !needs_expand {
            return;
        }
        let mut pts: Vec<Point> = self.poly.clone();
        for bld in &self.buildings {
            let grown = bld.foot.grown(margin);
            pts.extend_from_slice(&grown.corners());
        }
        let hull = crate::camp::convex_hull(pts);
        if hull.len() >= 3 {
            let old_gate = plan.gate_pt;
            let old_in = plan.gate_in_dir;
            self.poly = crate::camp::simplify_hull(&hull, 12.0);
            // Re-project gate onto the closest point of the expanded polygon facing entrance.
            let mut best = (f32::MAX, 0usize, self.poly[0]);
            for i in 0..self.poly.len() {
                let a = self.poly[i];
                let c = self.poly[(i + 1) % self.poly.len()];
                let mid = lerp_pt(a, c, 0.5);
                let d = dist(mid, old_gate);
                if d < best.0 {
                    best = (d, i, mid);
                }
            }
            plan.gate_pt = best.2;
            plan.gate_in_dir = old_in;
            if let Some((ri, rpt)) = plan.rear_gate {
                let _ = ri;
                let mut rbest = (f32::MAX, 0usize, rpt);
                for i in 0..self.poly.len() {
                    let a = self.poly[i];
                    let c = self.poly[(i + 1) % self.poly.len()];
                    let mid = lerp_pt(a, c, 0.5);
                    let d = dist(mid, rpt);
                    if d < rbest.0 {
                        rbest = (d, i, mid);
                    }
                }
                plan.rear_gate = Some((rbest.1, rbest.2));
            }
        }
    }

    fn place_building(
        &mut self,
        model: &str,
        centre: Point,
        towards_rad: f32,
        gap: f32,
        edge_margin: f32,
        is_main: bool,
        rng: &mut StdRng,
    ) -> Option<Footprint> {
        let (o, f) = self.pose(model, centre, towards_rad, 0.0)?;
        if !self.fits_building(&f, gap, edge_margin) {
            return None;
        }
        let idx = self.put_solid(o, f);
        if self.g.flatten && self.unevenness(&f) > 0.24 {
            self.out.pads.push((idx, f.half));
        }
        // Selectively clear foliage right around the structure and paint a tight dirt/gravel footprint.
        self.clear_polys.push(footprint_poly(&f, 2.4));
        self.yard_polys.push(blob_polygon(
            f.centre,
            f.half[0] + rng.gen_range(1.1..2.1),
            f.half[1] + rng.gen_range(1.1..2.1),
            towards_rad,
            rng,
        ));
        *self.model_counts.entry(model.to_string()).or_insert(0) += 1;
        if is_main {
            let low = model.to_ascii_lowercase();
            let is_tent = low.contains("tent");
            let is_garage = low.contains("garage") || low.contains("shed_open") || low.contains("hangar") || low.contains("workshop");
            self.buildings.push(PlacedBuilding { foot: f, yaw_rad: towards_rad, is_tent, is_garage });
        }
        Some(f)
    }

    fn place_prop(
        &mut self,
        model: &str,
        centre: Point,
        towards_rad: f32,
        turn_deg: f32,
        gap: f32,
        respect_roads: bool,
        clear_margin: f32,
    ) -> Option<Footprint> {
        let (o, f) = self.pose(model, centre, towards_rad, turn_deg)?;
        if !f.corners().iter().all(|p| self.on_dry_land(*p)) {
            return None;
        }
        if self.solids.hit(&f, gap) || (respect_roads && self.road_keepout.hit(&f, 0.25)) || self.unevenness(&f) > 2.6 {
            return None;
        }
        self.put_solid(o, f);
        if clear_margin > 0.0 {
            self.clear_polys.push(footprint_poly(&f, clear_margin));
        }
        Some(f)
    }

    fn place_decal(&mut self, model: &str, centre: Point, towards_rad: f32, turn_deg: f32) {
        if let Some((o, _)) = self.pose(model, centre, towards_rad, turn_deg) {
            self.out.objects.push(o);
        }
    }

    fn place_foliage(&mut self, model: &str, centre: Point, yaw_rad: f32, scale: f32) -> bool {
        let Some(info) = self.info(model) else { return false };
        if !self.on_dry_land(centre) {
            return false;
        }
        let (hx, hz) = info.footprint();
        let rad = hx.max(hz).min(2.2);
        let f = Footprint::new(centre, yaw_rad.to_degrees(), [rad, rad]);
        if self.solids.hit(&f, 2.2) || self.road_keepout.hit(&f, 2.2) {
            return false;
        }
        let idx = self.w.objects.intern(model);
        self.out.objects.push(Obj {
            x: centre[0],
            z: centre[1],
            elevation: 0.0,
            yaw: yaw_rad.to_degrees().rem_euclid(360.0),
            pitch: 0.0,
            roll: 0.0,
            scale,
            model: idx,
            flags: 0,
        });
        self.solids.push(Footprint::new(centre, 0.0, [1.2, 1.2]));
        true
    }
}

// ---------------------------------------------------------------- roads & layout

fn pick_road_family(catalog: &[CatalogPart], preferred: &str, style: MilitaryStyle) -> Option<String> {
    if catalog.is_empty() {
        return None;
    }
    if catalog.iter().any(|c| c.family.eq_ignore_ascii_case(preferred)) {
        return Some(preferred.to_string());
    }
    let fallbacks: &[&str] = match style {
        MilitaryStyle::Livonia => &["asf2enoch", "mudenoch", "asf1enoch"],
        MilitaryStyle::Sakhal => &["gravsakhal", "asf3sakhal", "mudsakhal"],
        MilitaryStyle::Chernarus => &["asf3", "grav", "asf2", "mud"],
    };
    for &f in fallbacks {
        if let Some(c) = catalog.iter().find(|c| c.family.eq_ignore_ascii_case(f)) {
            return Some(c.family.clone());
        }
    }
    Some(catalog[0].family.clone())
}

fn nearest_existing_road(w: &World, from: Point, max_dist: f32) -> Option<(Point, f32)> {
    if max_dist <= 1.0 {
        return None;
    }
    let mut best: Option<(Point, f32)> = None;
    for r in &w.routes {
        for &p in &r.centerline {
            let d = dist(p, from);
            if d <= max_dist && best.is_none_or(|(_, bd)| d < bd) {
                best = Some((p, d));
            }
        }
    }
    best
}

fn pick_layout(g: &MilitaryGen, rng: &mut StdRng) -> MilitaryLayout {
    if g.layout != MilitaryLayout::Auto {
        return g.layout;
    }
    match (g.size, g.purpose) {
        (_, MilitaryPurpose::Checkpoint) => MilitaryLayout::Linear,
        (_, MilitaryPurpose::FieldCamp) => {
            *[MilitaryLayout::Linear, MilitaryLayout::TwinZones, MilitaryLayout::Compound].choose(rng).unwrap()
        }
        (_, MilitaryPurpose::CommandRadar) => {
            if rng.gen_bool(0.65) { MilitaryLayout::Perimeter } else { MilitaryLayout::TwinZones }
        }
        (MilitarySize::Complex, _) => {
            *[MilitaryLayout::TwinZones, MilitaryLayout::Compound, MilitaryLayout::Perimeter].choose(rng).unwrap()
        }
        (MilitarySize::Outpost, _) => {
            *[MilitaryLayout::Compound, MilitaryLayout::Linear, MilitaryLayout::Perimeter].choose(rng).unwrap()
        }
        (MilitarySize::Base, _) => {
            *[MilitaryLayout::Compound, MilitaryLayout::TwinZones, MilitaryLayout::Linear, MilitaryLayout::Perimeter]
                .choose(rng)
                .unwrap()
        }
    }
}

struct RoadPlan {
    gate_pt: Point,
    gate_in_dir: f32,
    rear_gate: Option<(usize, Point)>,
    /// Primary curved road running from outside through the gate into the base.
    main_line: Vec<Point>,
    /// Secondary internal branches (loop halves or side spurs to barracks / motor pool / tents).
    branches: Vec<Vec<Point>>,
    /// Distinct functional zone anchors `(centre, local_heading_rad, role_tag)`.
    zones: Vec<(Point, f32, ZoneRole)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ZoneRole {
    Core,
    Barracks,
    MotorPool,
    Tents,
    Training,
}

fn build_road_and_zone_plan(
    basis: &Basis,
    poly: &[Point],
    r: f32,
    layout: MilitaryLayout,
    purpose: MilitaryPurpose,
    size: MilitarySize,
    rng: &mut StdRng,
) -> RoadPlan {
    // Gate sits on edge 0 (poly[0] -> poly[1]) slightly off-centre for organic feel.
    let gate_t = rng.gen_range(0.38..0.62);
    let gate_pt = lerp_pt(poly[0], poly[1], gate_t);
    let edge_ang = seg_dir(poly[0], poly[1]);
    // Inward normal of edge 0 (points toward basis.centre).
    let n1 = edge_ang - FRAC_PI_2;
    let n2 = edge_ang + FRAC_PI_2;
    let d1 = dist2([gate_pt[0] + n1.sin() * 4.0, gate_pt[1] + n1.cos() * 4.0], basis.centre);
    let d2 = dist2([gate_pt[0] + n2.sin() * 4.0, gate_pt[1] + n2.cos() * 4.0], basis.centre);
    let gate_in_dir = if d1 < d2 { n1 } else { n2 };

    let main_line;
    let mut branches = Vec::new();
    let mut zones = Vec::new();
    let mut rear_gate = None;

    match layout {
        MilitaryLayout::Linear => {
            // Gentle winding through-road entering gate 0 and exiting a rear edge (Borek / Tisy Tents / Checkpoint).
            // Control points stay >= 24 m apart with wide angles so `gen::build_route` renders smoothly.
            let rear_idx = poly.len() / 2;
            let rear_pt = lerp_pt(poly[rear_idx], poly[(rear_idx + 1) % poly.len()], rng.gen_range(0.38..0.62));
            let bend = r * rng.gen_range(0.08..0.15) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            let p_mid1 = basis.world(bend, -r * 0.18);
            let p_mid2 = basis.world(-bend * 0.75, r * 0.24);
            main_line = vec![gate_pt, p_mid1, p_mid2, rear_pt];
            rear_gate = Some((rear_idx, rear_pt));

            if size != MilitarySize::Outpost {
                let side = if bend > 0.0 { -1.0 } else { 1.0 };
                let spur_end = basis.world(side * r * 0.42, r * 0.06);
                branches.push(vec![p_mid1, spur_end]);
            }

            let ang1 = seg_dir(gate_pt, p_mid1);
            let ang2 = seg_dir(p_mid1, p_mid2);
            zones.push((basis.world(-bend - r * 0.26, r * 0.04), ang1 + FRAC_PI_2, ZoneRole::Core));
            zones.push((basis.world(r * 0.30, -r * 0.14), ang1 - FRAC_PI_2, ZoneRole::Barracks));
            zones.push((basis.world(-r * 0.28, r * 0.36), ang2 + FRAC_PI_2, ZoneRole::Tents));
            zones.push((basis.world(r * 0.28, r * 0.34), ang2 - FRAC_PI_2, ZoneRole::MotorPool));
        }
        MilitaryLayout::TwinZones => {
            // Kamensk / Tisy HQ style: smooth curved entrance road splitting in a wide Y into two wings.
            let fork = basis.world(rng.gen_range(-r * 0.07..r * 0.07), -r * 0.22);
            let left_end = basis.world(-r * 0.40, r * 0.38);
            let right_end = basis.world(r * 0.40, r * 0.36);

            main_line = vec![gate_pt, fork, basis.world(r * 0.24, r * 0.08), right_end];
            branches.push(vec![fork, basis.world(-r * 0.24, r * 0.10), left_end]);
            if size == MilitarySize::Complex {
                let top_mid = basis.world(rng.gen_range(-r * 0.06..r * 0.06), r * 0.56);
                branches.push(vec![left_end, top_mid, right_end]);
            }

            let ang_r = seg_dir(fork, right_end);
            let ang_l = seg_dir(fork, left_end);
            zones.push((basis.world(0.0, r * 0.22), basis.dir(0.0, -1.0), ZoneRole::Core));
            zones.push((basis.world(-r * 0.46, r * 0.10), ang_l + FRAC_PI_2, ZoneRole::Barracks));
            zones.push((basis.world(r * 0.46, r * 0.10), ang_r - FRAC_PI_2, ZoneRole::MotorPool));
            zones.push((basis.world(-r * 0.22, r * 0.50), basis.dir(0.2, -1.0), ZoneRole::Tents));
            zones.push((basis.world(r * 0.30, -r * 0.38), basis.dir(-1.0, 0.2), ZoneRole::Training));
        }
        MilitaryLayout::Perimeter => {
            // Swarog style: sweeping wide arc skirting one side of the central HQ/radar hilltop.
            let arc_side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
            let p1 = basis.world(arc_side * r * 0.22, -r * 0.32);
            let p2 = basis.world(arc_side * r * 0.36, r * 0.06);
            let p3 = basis.world(arc_side * r * 0.16, r * 0.44);
            let p4 = basis.world(-arc_side * r * 0.26, r * 0.42);
            main_line = vec![gate_pt, p1, p2, p3, p4];
            if size != MilitarySize::Outpost {
                let p_spur = basis.world(-arc_side * r * 0.38, -r * 0.06);
                branches.push(vec![p1, p_spur]);
            }

            zones.push((basis.world(-arc_side * r * 0.06, r * 0.04), basis.dir(arc_side * 0.4, -1.0), ZoneRole::Core));
            zones.push((basis.world(-arc_side * r * 0.44, r * 0.16), basis.dir(arc_side, -0.2), ZoneRole::Barracks));
            zones.push((basis.world(arc_side * r * 0.52, -r * 0.08), basis.dir(-arc_side, -0.15), ZoneRole::MotorPool));
            zones.push((basis.world(0.0, r * 0.56), basis.dir(0.0, -1.0), ZoneRole::Tents));
            zones.push((basis.world(-arc_side * r * 0.34, -r * 0.36), basis.dir(arc_side, 0.5), ZoneRole::Barracks));
        }
        _ => {
            // Compound (VMC / Tisy HQ): curved main drive into the base + wide side branch
            // (and a spacious HQ loop on Large Complex where radius >= 130 m).
            let bend = r * rng.gen_range(0.08..0.16) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
            if size == MilitarySize::Complex {
                let p1 = basis.world(bend, -r * 0.32);
                let p2 = basis.world(r * 0.34, -r * 0.02);
                let p3 = basis.world(r * 0.04, r * 0.38);
                let p4 = basis.world(-r * 0.34, r * 0.02);
                main_line = vec![gate_pt, p1, p2, p3];
                branches.push(vec![p1, p4, p3]);
                branches.push(vec![p2, basis.world(r * 0.52, -r * 0.24)]);
            } else {
                // VMC-style gentle J-curve with a single wide branch — zero tight hairpins!
                let p1 = basis.world(bend, -r * 0.24);
                let p2 = basis.world(bend * 1.4, r * 0.14);
                let p3 = basis.world(-bend * 0.6, r * 0.44);
                main_line = vec![gate_pt, p1, p2, p3];
                let side = if bend > 0.0 { -1.0 } else { 1.0 };
                branches.push(vec![p1, basis.world(side * r * 0.36, -r * 0.06)]);
            }

            zones.push((basis.world(0.0, r * 0.04), basis.dir(0.15, -1.0), ZoneRole::Core));
            zones.push((basis.world(-r * 0.44, r * 0.20), basis.dir(0.85, -0.5), ZoneRole::Barracks));
            zones.push((basis.world(r * 0.44, r * 0.22), basis.dir(-0.85, -0.45), ZoneRole::MotorPool));
            zones.push((basis.world(-r * 0.36, -r * 0.34), basis.dir(0.75, 0.45), ZoneRole::Tents));
            zones.push((basis.world(r * 0.22, r * 0.52), basis.dir(-0.2, -1.0), ZoneRole::Barracks));
        }
    }

    // Re-tag zone roles to fit the chosen base purpose.
    for (_, _, role) in &mut zones {
        if *role == ZoneRole::Core {
            continue;
        }
        *role = match purpose {
            MilitaryPurpose::FieldCamp => ZoneRole::Tents,
            MilitaryPurpose::Checkpoint => if rng.gen_bool(0.65) { ZoneRole::Tents } else { ZoneRole::Barracks },
            MilitaryPurpose::MotorPool => match *role {
                ZoneRole::Tents => ZoneRole::Training,
                _ => ZoneRole::MotorPool,
            },
            MilitaryPurpose::CommandRadar => match *role {
                ZoneRole::MotorPool => ZoneRole::Barracks,
                other => other,
            },
            MilitaryPurpose::Garrison => *role,
        };
    }

    RoadPlan { gate_pt, gate_in_dir, rear_gate, main_line, branches, zones }
}

// ---------------------------------------------------------------- main build entry

/// Builds a realistic, organic military base inside `area` on a working copy `w`.
pub fn build(
    w: &mut World,
    db: &ModelDb,
    catalog: &[CatalogPart],
    area: &Area,
    g: &MilitaryGen,
    job: &Job,
) -> Result<Town> {
    let mut rng = StdRng::seed_from_u64(g.seed);
    job.stage("Planning the military base");

    let layout = pick_layout(g, &mut rng);
    let road_target = if g.road && g.link_road > 0.0 {
        nearest_existing_road(w, area.centre, g.link_road + area.radius)
    } else {
        None
    };
    let heading = g.heading.unwrap_or_else(|| {
        if let Some((rp, _)) = road_target {
            (rp[0] - area.centre[0]).atan2(rp[1] - area.centre[1]).to_degrees().rem_euclid(360.0)
        } else {
            rng.gen_range(0.0..360.0)
        }
    });

    let r = area.radius.max(42.0);
    let mirror = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
    let basis = Basis::new(area.centre, heading, mirror);

    // Use drawn area outline when available, otherwise generate an irregular 5-7 vertex polygon.
    let poly = if let Some(outline) = area.outlines.first().filter(|o| o.len() >= 4) {
        outline.clone()
    } else {
        make_perimeter_poly(&basis, r, layout, &mut rng)
    };

    let mut plan = build_road_and_zone_plan(&basis, &poly, r, layout, g.purpose, g.size, &mut rng);
    let mut b = MilBuilder::new(w, db, area, g, poly);

    // Reserve internal roads BEFORE placing buildings so structures naturally hug roads & loops.
    let road_half_w = if g.purpose == MilitaryPurpose::FieldCamp { 3.0 } else { 3.3 };
    b.reserve_road(&plan.main_line, road_half_w);
    for br in &plan.branches {
        b.reserve_road(br, road_half_w - 0.2);
    }

    job.check()?;
    job.stage("Building internal road network");

    // 1. Lay real curved internal & access roads via `gen::build_route`.
    build_roads(&mut b, &plan, road_target, catalog, job, &mut rng);

    job.check()?;
    job.stage("Placing entrance, HQ and functional clusters");

    // 2. Entrance checkpoint: guardhouse, sandbag arc, chicane, pillbox, hedgehogs.
    place_entrance(&mut b, &plan, &mut rng);

    // 3. Organic functional clusters (HQ/Radar core, L/U barracks courtyards, Hesco tent bays, motor pool).
    place_all_zones(&mut b, &basis, &plan, &mut rng);

    // Dynamically expand perimeter around any oversized custom prefabs before placing watchtowers and walls.
    b.expand_perimeter_to_fit(&mut plan, 8.0);

    job.check()?;
    job.stage("Building perimeter, watchtowers and fortifications");

    // 4. Irregular perimeter wall / open Hesco & wire defences + watchtowers at vertices.
    if g.watchtowers {
        place_watchtowers(&mut b, &plan, &mut rng);
    }
    if g.perimeter && g.purpose != MilitaryPurpose::Checkpoint {
        place_perimeter(&mut b, &plan, &mut rng);
    }

    // 5. Tactical sandbag arcs & fortified nests at junctions and flanks.
    if g.fortifications > 0.05 {
        place_tactical_fortifications(&mut b, &plan, &mut rng);
    }

    job.check()?;
    job.stage("Placing vehicles, containers, props and woodland");

    // 6. Clustered supply containers (L-shapes and small depots, never long trains).
    if g.containers > 0.05 {
        place_containers(&mut b, &plan, &mut rng);
    }

    // 7. Military vehicle wrecks parked realistically near garages, gates and road pull-offs.
    if g.vehicles > 0.05 {
        place_vehicles(&mut b, &plan, &mut rng);
    }

    // 8. Contextual building-hugged details (tables, chairs, crates, pallets, gun racks, lamps, debris).
    if g.details > 0.05 {
        place_contextual_details(&mut b, &plan, &mut rng);
    }

    // 9. Natural trees, bushes & weeds woven inside empty pockets and along perimeter walls.
    if g.foliage > 0.05 {
        place_woodland(&mut b, r, &mut rng);
    }

    finish(b, g)
}

// ---------------------------------------------------------------- internal & access roads

fn lay_road(
    b: &mut MilBuilder<'_>,
    name: &str,
    pts: Vec<Point>,
    family: &str,
    catalog: &[CatalogPart],
    job: &Job,
) {
    if pts.len() < 2 {
        return;
    }
    let settings = RoutingSettings::default();
    let req = RouteRequest {
        family: family.to_string(),
        points: pts.clone(),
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
    if let Ok(road) = gen::build_route(b.w, b.db, &req, catalog, job) {
        let width = if family.to_ascii_lowercase().starts_with("mud") { 5.0 } else { 6.2 };
        let profile = if b.g.flatten {
            road.centerline.iter().map(|&[x, z]| [x, z, b.w.height.sample(x, z)]).collect()
        } else {
            Vec::new()
        };
        b.out.roads.push(TownRoad {
            name: name.into(),
            family: family.to_string(),
            points: pts,
            road,
            settings,
            profile,
            width,
            motorway: None,
        });
    }
}

fn build_roads(
    b: &mut MilBuilder<'_>,
    plan: &RoadPlan,
    road_target: Option<(Point, f32)>,
    catalog: &[CatalogPart],
    job: &Job,
    rng: &mut StdRng,
) {
    let Some(family) = pick_road_family(catalog, &b.g.road_family, b.g.style) else {
        return;
    };
    let out_dir = plan.gate_in_dir + PI;
    let outside = [
        plan.gate_pt[0] + out_dir.sin() * 14.0,
        plan.gate_pt[1] + out_dir.cos() * 14.0,
    ];

    // Prepend approach road onto the main internal spline so it flows smoothly through the gate.
    let mut full_main = Vec::new();
    if b.g.road {
        if let Some((rp, d)) = road_target {
            full_main.push(rp);
            if d > 28.0 {
                let mid = lerp_pt(rp, outside, 0.5);
                if b.on_dry_land(mid) {
                    full_main.push(mid);
                }
            }
            if b.on_dry_land(outside) {
                full_main.push(outside);
            }
        } else {
            let bend_a = out_dir + rng.gen_range(-0.35..0.35);
            let far = [outside[0] + bend_a.sin() * 34.0, outside[1] + bend_a.cos() * 34.0];
            if b.on_dry_land(far) {
                full_main.push(far);
            }
            if b.on_dry_land(outside) {
                full_main.push(outside);
            }
        }
        if full_main.len() >= 2 {
            b.clear_lines.push((full_main.clone(), 5.0));
        }
    }
    full_main.extend_from_slice(&plan.main_line);

    // If linear with rear gate, extend a short dirt/gravel track out the back gate too.
    if let Some((_, rear_pt)) = plan.rear_gate {
        if let Some(&prev) = plan.main_line.iter().rev().nth(1) {
            let rd = seg_dir(prev, rear_pt);
            let rear_out = [rear_pt[0] + rd.sin() * 24.0, rear_pt[1] + rd.cos() * 24.0];
            if b.on_dry_land(rear_out) {
                full_main.push(rear_out);
                b.clear_lines.push((vec![rear_pt, rear_out], 4.8));
            }
        }
    }

    lay_road(b, "Military main road", full_main, &family, catalog, job);

    // Secondary internal branches (often gravel/dirt for organic contrast on asphalt bases).
    let branch_family = match b.g.style {
        MilitaryStyle::Livonia => pick_road_family(catalog, "mudenoch", b.g.style).unwrap_or_else(|| family.clone()),
        MilitaryStyle::Sakhal => pick_road_family(catalog, "gravsakhal", b.g.style).unwrap_or_else(|| family.clone()),
        MilitaryStyle::Chernarus => {
            if rng.gen_bool(0.55) {
                pick_road_family(catalog, "grav", b.g.style).unwrap_or_else(|| family.clone())
            } else {
                family.clone()
            }
        }
    };
    for (i, br) in plan.branches.iter().enumerate() {
        lay_road(b, &format!("Military branch {}", i + 1), br.clone(), &branch_family, catalog, job);
    }

    // Subtle road wear decals along internal roads (no concrete highway!).
    for seg in plan.main_line.windows(2) {
        let len = dist(seg[0], seg[1]);
        if len > 14.0 && rng.gen_bool(0.55) {
            let p = lerp_pt(seg[0], seg[1], rng.gen_range(0.25..0.75));
            b.place_decal(DECAL_DAMAGE, p, seg_dir(seg[0], seg[1]), rng.gen_range(-10.0..10.0));
        }
    }
}

// ---------------------------------------------------------------- sandbag arc helper

/// Places a connected 3-to-4 piece sandbag firing position (EndL + Long/Curve + EndR).
fn place_sandbag_arc(b: &mut MilBuilder<'_>, centre: Point, face_rad: f32, rng: &mut StdRng) -> bool {
    let side = face_rad + FRAC_PI_2;
    let fwd = face_rad;
    let p_mid = centre;
    let p_l = [centre[0] - side.sin() * 2.1 - fwd.sin() * 0.5, centre[1] - side.cos() * 2.1 - fwd.cos() * 0.5];
    let p_r = [centre[0] + side.sin() * 2.1 - fwd.sin() * 0.5, centre[1] + side.cos() * 2.1 - fwd.cos() * 0.5];
    let mid_model = if rng.gen_bool(0.5) { RB_BAGS_CURVE } else { RB_BAGS_LONG };
    let mut ok = false;
    if b.place_prop(mid_model, p_mid, face_rad, 0.0, 0.15, true, 1.0).is_some() {
        ok = true;
        b.forts_placed += 1;
        if b.place_prop(RB_BAGS_ENDL, p_l, face_rad - 0.35, 0.0, -0.1, true, 0.6).is_some() {
            b.forts_placed += 1;
        }
        if b.place_prop(RB_BAGS_ENDR, p_r, face_rad + 0.35, 0.0, -0.1, true, 0.6).is_some() {
            b.forts_placed += 1;
        }
    }
    ok
}

// ---------------------------------------------------------------- entrance & checkpoint

fn place_entrance(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    let dir_in = plan.gate_in_dir;
    let dir_out = dir_in + PI;
    let right = dir_in + FRAC_PI_2;
    let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };

    let pt = |along: f32, lat: f32| -> Point {
        [
            plan.gate_pt[0] + dir_in.sin() * along + right.sin() * lat,
            plan.gate_pt[1] + dir_in.cos() * along + right.cos() * lat,
        ]
    };

    // Guardhouse / guardbox tucked right inside the entrance facing the lane.
    let guard_model = match (b.g.purpose, b.g.style) {
        (MilitaryPurpose::FieldCamp, _) => GUARDSHED,
        (MilitaryPurpose::Checkpoint, MilitaryStyle::Livonia) => {
            if rng.gen_bool(0.5) { GUARDHOUSE_3 } else { GUARDBOX_GREEN }
        }
        (_, MilitaryStyle::Livonia) => *[GUARDHOUSE_1, GUARDHOUSE_3, GUARDHOUSE_2].choose(rng).unwrap(),
        _ => {
            if b.g.size == MilitarySize::Outpost && rng.gen_bool(0.5) {
                GUARDSHED
            } else if rng.gen_bool(0.55) {
                GUARDHOUSE_1
            } else {
                GUARDHOUSE_2
            }
        }
    };
    let face_lane = if side > 0.0 { right + PI } else { right };
    if b.place_building(guard_model, pt(9.5, side * 9.5), face_lane, 1.2, 2.2, true, rng).is_none() {
        b.place_building(GUARDSHED, pt(7.0, side * 6.8), face_lane, 0.6, 1.5, false, rng);
    }

    // Opposite flank of the gate: pillbox or connected sandbag bunker facing out.
    if b.g.fortifications > 0.15 {
        let opp = pt(7.5, -side * 7.8);
        if matches!(b.g.purpose, MilitaryPurpose::Checkpoint | MilitaryPurpose::CommandRadar) {
            if b.place_prop(RB_PILLBOX, opp, dir_out, 0.0, 0.5, true, 1.5).is_some() {
                b.forts_placed += 1;
            }
        } else {
            place_sandbag_arc(b, opp, dir_out, rng);
        }

        // Inspection desk + wooden crate beside the guardhouse.
        b.place_prop(RB_TABLE, pt(5.5, side * 5.2), face_lane, 0.0, 0.2, false, 0.6);
        b.place_prop(RB_CRATE, pt(7.2, side * 5.4), face_lane, rng.gen_range(-15.0..15.0), 0.2, false, 0.5);

        // Staggered chicane concrete blocks slowing approaching vehicles.
        let chicane = if rng.gen_bool(0.6) { CNC_BLOCK2_STRIPES } else { RB_CNC_BLOCK };
        b.place_prop(chicane, pt(-3.5, -2.0), dir_out, rng.gen_range(-6.0..6.0), 0.2, false, 0.6);
        b.place_prop(chicane, pt(-8.0, 2.0), dir_out, rng.gen_range(-6.0..6.0), 0.2, false, 0.6);

        // Anti-tank hedgehogs flanking the road approach.
        let hedgehog = if b.g.style == MilitaryStyle::Livonia { HEDGEHOG_CONC } else { HEDGEHOG_IRON };
        for s in [-1.0f32, 1.0] {
            for k in 0..2 {
                b.place_prop(
                    hedgehog,
                    pt(-3.0 - k as f32 * 2.2, s * (5.6 + k as f32 * 1.4)),
                    dir_out,
                    rng.gen_range(-25.0..25.0),
                    0.25,
                    false,
                    0.5,
                );
            }
        }
    }

    // Entrance lamp post.
    b.place_prop(LAMP_IND, pt(4.5, side * 4.8), face_lane + FRAC_PI_2, 0.0, 0.25, false, 0.5);

    // Extra roadside checkpoint tent/wreck right along the through-road for Checkpoint purpose.
    if b.g.purpose == MilitaryPurpose::Checkpoint {
        let bay_c = pt(18.0, -side * 12.0);
        place_hesco_tent_bay(b, bay_c, face_lane, 1, rng);
        let wreck = *[WRECK_UAZ, WRECK_HMMWV, WRECK_URAL].choose(rng).unwrap();
        if b.place_prop(wreck, pt(-13.5, -side * 3.8), dir_in + rng.gen_range(-0.35..0.35), 0.0, 0.8, false, 1.5).is_some() {
            b.place_decal(WRECK_DECAL_1, pt(-13.5, -side * 3.8), dir_in, 0.0);
        }
    }
}

// ---------------------------------------------------------------- organic functional clusters

fn place_all_zones(b: &mut MilBuilder<'_>, basis: &Basis, plan: &RoadPlan, rng: &mut StdRng) {
    let target = b.g.buildings.max(1) as usize;

    // 1. Core landmark zone first (HQ, Radar, Command Tent, Main Hangar or Watchtower Nest).
    if let Some(&(core_c, core_ang, _)) = plan.zones.iter().find(|z| z.2 == ZoneRole::Core) {
        place_core_zone(b, core_c, core_ang, rng);
    }

    // 2. Specialized secondary zones in shuffled order so seed varies layout dramatically.
    let mut others: Vec<(Point, f32, ZoneRole)> =
        plan.zones.iter().copied().filter(|z| z.2 != ZoneRole::Core).collect();
    others.shuffle(rng);

    for (zc, zang, role) in others {
        if b.buildings.len() >= target {
            break;
        }
        match role {
            ZoneRole::Barracks => place_barracks_courtyard(b, zc, zang, target, rng),
            ZoneRole::MotorPool => place_motor_pool_cluster(b, zc, zang, target, rng),
            ZoneRole::Tents => {
                let count = if b.g.purpose == MilitaryPurpose::FieldCamp { 3 } else { 2 };
                place_hesco_tent_bay(b, zc, zang, count, rng);
            }
            ZoneRole::Training => place_training_clearing(b, zc, zang, rng),
            ZoneRole::Core => {}
        }
    }

    // 3. Organic road-hugging and clearing fill until we reach `target` buildings,
    // balancing model diversity so no single building repeats endlessly.
    let fill_pool = purpose_fill_pool(b.g);
    let mut anchors: Vec<(Point, f32)> = Vec::new();
    for line in std::iter::once(&plan.main_line).chain(plan.branches.iter()) {
        for seg in line.windows(2) {
            let len = dist(seg[0], seg[1]);
            let steps = (len / 11.0).ceil().max(2.0) as usize;
            let a = seg_dir(seg[0], seg[1]);
            for k in 0..steps {
                let t = (k as f32 + 0.5) / steps as f32;
                let p = lerp_pt(seg[0], seg[1], t);
                for side in [-1.0f32, 1.0] {
                    let norm = a + side * FRAC_PI_2;
                    for dist_out in [10.0f32, 15.0, 21.0, 28.0] {
                        let cand = [p[0] + norm.sin() * dist_out, p[1] + norm.cos() * dist_out];
                        if b.inside_base(cand, 3.6) {
                            anchors.push((cand, norm + PI + rng.gen_range(-0.14..0.14)));
                        }
                    }
                }
            }
        }
    }
    // Add scattered interior clearing candidates so wider pockets of the polygon fill naturally too.
    let r = b.area.radius.max(42.0);
    for _ in 0..140 {
        let a = rng.gen_range(0.0..TAU);
        let rr = r * rng.gen_range(0.10..0.78);
        let cand = [b.area.centre[0] + a.sin() * rr, b.area.centre[1] + a.cos() * rr];
        if b.inside_base(cand, 3.6) && b.road_dist(cand) > 6.5 {
            // Orient roughly toward the base centre or nearest road with slight organic angle.
            let face = seg_dir(cand, b.area.centre) + rng.gen_range(-0.35..0.35);
            anchors.push((cand, face));
        }
    }
    anchors.shuffle(rng);

    for (cand, face) in anchors {
        if b.buildings.len() >= target {
            break;
        }
        // Sort a shuffled slice of `fill_pool` by least-used first for rich architectural variety.
        let mut choices = fill_pool.clone();
        choices.shuffle(rng);
        choices.sort_by_key(|m| b.count_of(m));
        for &model in choices.iter().take(6) {
            let is_tent = model.contains("tent");
            let mut placed = false;
            for rot in [face, face + FRAC_PI_2] {
                if let Some(fp) = b.place_building(model, cand, rot, 2.2, 3.2, true, rng) {
                    if is_tent && b.g.tents_and_camo > 0.3 && rng.gen::<f32>() < b.g.tents_and_camo * 0.7 {
                        let net = if b.g.style == MilitaryStyle::Livonia { CAMONET_ROOF_N } else { CAMONET_ROOF_E };
                        b.place_prop(net, fp.centre, rot, 0.0, -5.0, false, 0.0);
                    }
                    if is_tent && b.g.fortifications > 0.3 && rng.gen_bool(0.65) {
                        wrap_hesco_l_or_u(b, &fp, rot, rng);
                    }
                    placed = true;
                    break;
                }
            }
            if placed {
                break;
            }
        }
    }

    let _ = basis;
}

fn purpose_fill_pool(g: &MilitaryGen) -> Vec<&'static str> {
    let mut pool = match g.purpose {
        MilitaryPurpose::Garrison => vec![
            BARRACKS_1, BARRACKS_2, BARRACKS_3, BARRACKS_4, BARRACKS_6, BARRACKS_ROUND,
            TISY_BARRACKS, TISY_KITCHEN, GARAGE_ROW_SMALL, SHED_OPEN_SMALL, WORKSHOP_2, WORKSHOP_4,
        ],
        MilitaryPurpose::FieldCamp => vec![
            TENTS_1[0], TENTS_1[1], TENTS_1[2], TENTS_1[3], TENTS_1[4],
            TENTS_2[0], TENTS_2[1], TENTS_2[2], TENTS_2[3], TENTS_2[4],
            TENT_BIG4, MED_TENT,
        ],
        MilitaryPurpose::Checkpoint => vec![
            TENTS_1[0], TENTS_1[2], TENTS_2[1], BARRACKS_4, BARRACKS_ROUND, NEST_SMALL, GUARDSHED,
        ],
        MilitaryPurpose::CommandRadar => vec![
            BARRACKS_2, BARRACKS_3, BARRACKS_4, BARRACKS_5, TISY_BARRACKS, RADAR_MOB2,
            TISY_AIRSHAFT, WORKSHOP_3, WORKSHOP_5, SHED_OPEN_SMALL,
        ],
        MilitaryPurpose::MotorPool => vec![
            GARAGE_ROW_BIG, GARAGE_ROW_SMALL, GARAGE_BIG, SHED_OPEN_BIG, SHED_OPEN_SMALL,
            SHED_CLOSED, REPAIR_CENTER, WORKSHOP_1, WORKSHOP_2, WORKSHOP_4, BARRACKS_2, BARRACKS_4,
        ],
    };
    if g.purpose != MilitaryPurpose::FieldCamp && g.tents_and_camo > 0.45 {
        pool.extend([TENTS_1[0], TENTS_1[3], TENTS_2[1], TENTS_2[4]]);
    }
    pool
}

fn place_core_zone(b: &mut MilBuilder<'_>, centre: Point, face: f32, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_hq.clone() {
        if let Some(fp) = b.place_prefab(&prefab, centre, face, 2.5, true, true, true) {
            b.concrete_polys.push(blob_polygon(fp.centre, fp.half[0] + 5.0, fp.half[1] + 5.0, face, rng));
        }
        return;
    }
    // Search a generous spiral around `centre` so the signature HQ / Radar / Hangar always finds room.
    let mut offsets = vec![[0.0f32, 0.0]];
    for ring in [8.0f32, 16.0, 24.0, 32.0] {
        for k in 0..8 {
            let a = k as f32 / 8.0 * TAU;
            offsets.push([a.cos() * ring, a.sin() * ring]);
        }
    }
    let try_place_any = |b: &mut MilBuilder<'_>, pool: &[&str], ang: f32, rng: &mut StdRng| -> Option<Footprint> {
        for &m in pool {
            for &[dx, dz] in &offsets {
                let p = [centre[0] + dx, centre[1] + dz];
                for rot in [ang, ang + FRAC_PI_2] {
                    if let Some(fp) = b.place_building(m, p, rot, 2.2, 3.5, true, rng) {
                        return Some(fp);
                    }
                }
            }
        }
        None
    };

    match b.g.purpose {
        MilitaryPurpose::Garrison => {
            let pool: &[&str] = match b.g.size {
                MilitarySize::Complex => &[TISY_HQ, AIRFIELD_HQ, BARRACKS_5, BARRACKS_6],
                MilitarySize::Base => &[AIRFIELD_HQ, BARRACKS_5, BARRACKS_3, BARRACKS_6],
                MilitarySize::Outpost => &[BARRACKS_3, BARRACKS_2, BARRACKS_1],
            };
            if let Some(fp) = try_place_any(b, pool, face, rng) {
                // Small local concrete apron right in front of the HQ entrance (never the whole base!).
                let apron_c = [
                    fp.centre[0] + face.sin() * (fp.half[1] + 7.0),
                    fp.centre[1] + face.cos() * (fp.half[1] + 7.0),
                ];
                b.concrete_polys.push(blob_polygon(apron_c, 10.5, 7.5, face, rng));
                b.clear_polys.push(blob_polygon(apron_c, 9.5, 6.5, face, rng));
                let flag_p = [
                    apron_c[0] + (face + FRAC_PI_2).sin() * 5.0,
                    apron_c[1] + (face + FRAC_PI_2).cos() * 5.0,
                ];
                b.place_prop(FLAGPOLE, flag_p, face, 0.0, 0.5, true, 1.0);
                // 1-2 worn concrete panels at the HQ apron.
                b.place_decal(DECAL_CONCRETE_PANELS, apron_c, face, 0.0);
            }
        }
        MilitaryPurpose::CommandRadar => {
            let pool: &[&str] = match b.g.style {
                MilitaryStyle::Sakhal => &[RADOME_SMALL, RADAR_TALL, RADAR_MOB1, CONTROL_TOWER_EAST],
                MilitaryStyle::Livonia => &[CONTROL_TOWER, RADAR_MOB1, RADAR_TALL, AIRFIELD_HQ],
                MilitaryStyle::Chernarus => &[RADAR_TALL, RADAR_MOB1, ATC_SMALL, TISY_HQ],
            };
            if let Some(fp) = try_place_any(b, pool, face, rng) {
                b.concrete_polys.push(blob_polygon(fp.centre, fp.half[0] + 5.5, fp.half[1] + 5.5, face, rng));
                let right = face + FRAC_PI_2;
                let p_ant = [fp.centre[0] + right.sin() * (fp.half[0] + 6.5), fp.centre[1] + right.cos() * (fp.half[0] + 6.5)];
                let p_spot = [fp.centre[0] - right.sin() * (fp.half[0] + 6.5), fp.centre[1] - right.cos() * (fp.half[0] + 6.5)];
                b.place_prop(ANTENNA, p_ant, face, 0.0, 0.8, true, 1.5);
                b.place_prop(SPOTLIGHT, p_spot, face, 0.0, 0.8, true, 1.0);
                // Companion bunker or mobile radar tucked beside the core.
                let bunker = match b.g.style {
                    MilitaryStyle::Sakhal => BUNKER3_1,
                    MilitaryStyle::Livonia => if rng.gen_bool(0.5) { BUNKER1_DBL } else { BUNKER2_DBL },
                    MilitaryStyle::Chernarus => if rng.gen_bool(0.5) { TISY_AIRSHAFT } else { TISY_COOLER },
                };
                let pb = [
                    fp.centre[0] - face.sin() * (fp.half[1] + 13.0) + right.sin() * 6.0,
                    fp.centre[1] - face.cos() * (fp.half[1] + 13.0) + right.cos() * 6.0,
                ];
                b.place_building(bunker, pb, face + rng.gen_range(-0.3..0.3), 2.5, 5.5, true, rng);
                if b.g.style == MilitaryStyle::Sakhal {
                    let pa = [fp.centre[0] - face.sin() * 14.0 - right.sin() * 10.0, fp.centre[1] - face.cos() * 14.0 - right.cos() * 10.0];
                    b.place_building(ANTENA_K7, pa, face, 2.0, 5.0, false, rng);
                }
            }
        }
        MilitaryPurpose::MotorPool => {
            let pool: &[&str] = match b.g.size {
                MilitarySize::Complex => &[TISY_GARAGES, HANGAR_GREEN, GARAGE_BIG, GARAGE_ROW_BIG],
                _ => &[GARAGE_BIG, GARAGE_ROW_BIG, SHED_OPEN_BIG, GARAGE_ROW_SMALL],
            };
            if let Some(fp) = try_place_any(b, pool, face, rng) {
                let yard = [
                    fp.centre[0] + face.sin() * (fp.half[1] + 9.0),
                    fp.centre[1] + face.cos() * (fp.half[1] + 9.0),
                ];
                b.concrete_polys.push(blob_polygon(yard, fp.half[0] + 4.0, 9.5, face, rng));
                b.clear_polys.push(blob_polygon(yard, fp.half[0] + 3.0, 8.5, face, rng));
                b.place_decal(DECAL_CONCRETE_PANELS, yard, face, 0.0);
            }
        }
        MilitaryPurpose::FieldCamp => {
            let head = if rng.gen_bool(0.55) { TENT_BIG3 } else { TENT_BIG4 };
            if let Some(fp) = try_place_any(b, &[head, TENT_BIG4, TENT_BIG3], face, rng) {
                wrap_hesco_l_or_u(b, &fp, face, rng);
                let right = face + FRAC_PI_2;
                let med_p = [
                    fp.centre[0] + right.sin() * (fp.half[0] + 10.5),
                    fp.centre[1] + right.cos() * (fp.half[0] + 10.5),
                ];
                if let Some(mfp) = b.place_building(MED_TENT, med_p, face + rng.gen_range(-0.2..0.2), 2.2, 5.0, true, rng) {
                    if b.g.style == MilitaryStyle::Livonia && rng.gen_bool(0.6) {
                        let dp = [mfp.centre[0] + face.sin() * 7.5, mfp.centre[1] + face.cos() * 7.5];
                        b.place_prop(DECON_SHOWER, dp, face, 0.0, 0.8, true, 1.2);
                    }
                }
            }
        }
        MilitaryPurpose::Checkpoint => {
            try_place_any(b, &[NEST_TOWER, NEST_BIG, BARRACKS_4], face, rng);
        }
    }
}

/// Builds an authentic L-shaped or U-shaped barracks courtyard around a grassy/gravel yard
/// (VMC / Kamensk / Borek pattern — never a single long line of identical barracks).
fn place_barracks_courtyard(b: &mut MilBuilder<'_>, centre: Point, face: f32, target: usize, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_barracks.clone() {
        let right = face + FRAC_PI_2;
        for (fwd_d, right_d, ang) in [(-10.5f32, 0.0f32, face), (4.0, -14.0, right), (4.0, 14.0, right + PI)] {
            if b.buildings.len() >= target {
                break;
            }
            let p = [centre[0] + face.sin() * fwd_d + right.sin() * right_d, centre[1] + face.cos() * fwd_d + right.cos() * right_d];
            b.place_prefab(&prefab, p, ang, 2.5, true, true, true);
        }
        return;
    }
    let pool = [
        BARRACKS_1, BARRACKS_2, BARRACKS_3, BARRACKS_4, BARRACKS_6,
        BARRACKS_ROUND, TISY_BARRACKS, TISY_KITCHEN,
    ];
    let right = face + FRAC_PI_2;
    let pt = |fwd_d: f32, right_d: f32| -> Point {
        [
            centre[0] + face.sin() * fwd_d + right.sin() * right_d,
            centre[1] + face.cos() * fwd_d + right.cos() * right_d,
        ]
    };

    // 3 slots forming an L or U courtyard facing inward toward `centre`.
    let slots = [
        (pt(-10.5, 0.0), face),
        (pt(3.5, -13.5), right),
        (pt(3.5, 13.5), right + PI),
    ];
    let mut placed = 0;
    for (p, ang) in slots {
        if b.buildings.len() >= target || placed >= 3 {
            break;
        }
        let mut choices = pool.to_vec();
        choices.shuffle(rng);
        choices.sort_by_key(|m| b.count_of(m));
        'slot: for &m in choices.iter().take(4) {
            for &(ox, oz) in &[(0.0f32, 0.0f32), (5.0, 0.0), (-5.0, 0.0), (0.0, 5.0), (0.0, -5.0)] {
                if b.place_building(m, [p[0] + ox, p[1] + oz], ang + rng.gen_range(-0.08..0.08), 2.2, 3.2, true, rng).is_some() {
                    placed += 1;
                    break 'slot;
                }
            }
        }
    }
    if placed >= 2 {
        // Courtyard furniture: camp table + chairs + mobile toilets tucked on one flank.
        b.place_prop(TABLE_OUTDOOR, pt(0.0, rng.gen_range(-2.5..2.5)), face, rng.gen_range(-20.0..20.0), 0.3, true, 0.8);
        for k in 0..rng.gen_range(2..=3usize) {
            let tp = pt(-4.0 + k as f32 * 1.7, if rng.gen_bool(0.5) { 9.5 } else { -9.5 });
            b.place_prop(TOILET_MOBILE, tp, right, 0.0, 0.15, true, 0.5);
        }
    }
}

/// Builds a motor pool cluster: 1-2 garages/open sheds angled around a compact gravel hardstand
/// with parked military wrecks, fuel tanks and tires.
fn place_motor_pool_cluster(b: &mut MilBuilder<'_>, centre: Point, face: f32, target: usize, rng: &mut StdRng) {
    let pool = [
        GARAGE_ROW_BIG, GARAGE_ROW_SMALL, SHED_OPEN_BIG, SHED_OPEN_SMALL,
        WORKSHOP_2, WORKSHOP_4, REPAIR_CENTER, SHED_CLOSED,
    ];
    let right = face + FRAC_PI_2;
    let mut choices = pool.to_vec();
    choices.shuffle(rng);
    choices.sort_by_key(|m| b.count_of(m));
    let mut fp1 = None;
    'm1: for &m1 in choices.iter().take(4) {
        for &(ox, oz) in &[(0.0f32, 0.0f32), (6.0, 0.0), (-6.0, 0.0), (0.0, 6.0), (0.0, -6.0)] {
            if let Some(fp) = b.place_building(m1, [centre[0] + ox, centre[1] + oz], face, 2.2, 3.2, true, rng) {
                fp1 = Some(fp);
                break 'm1;
            }
        }
    }
    if let Some(fp1) = fp1 {
        let apron = [
            fp1.centre[0] + face.sin() * (fp1.half[1] + 7.5),
            fp1.centre[1] + face.cos() * (fp1.half[1] + 7.5),
        ];
        b.concrete_polys.push(blob_polygon(apron, fp1.half[0] + 3.0, 7.5, face, rng));
        b.clear_polys.push(blob_polygon(apron, fp1.half[0] + 2.5, 6.5, face, rng));

        // Second companion garage/workshop offset at 0° or 90° to create an L-yard.
        if b.buildings.len() < target {
            let m2 = *pool.choose(rng).unwrap();
            let p2 = [
                fp1.centre[0] + right.sin() * (fp1.half[0] + 13.5),
                fp1.centre[1] + right.cos() * (fp1.half[0] + 13.5),
            ];
            let ang2 = if rng.gen_bool(0.5) { face } else { face - FRAC_PI_2 };
            b.place_building(m2, p2, ang2, 2.5, 5.5, true, rng);
        }

        // Fuel tank & tire pile tucked beside the garage flank.
        let flank = [
            fp1.centre[0] - right.sin() * (fp1.half[0] + 5.0),
            fp1.centre[1] - right.cos() * (fp1.half[0] + 5.0),
        ];
        if b.place_prop(TANK_MEDIUM_STAIRS, flank, face, 0.0, 0.6, true, 1.2).is_some() {
            let t2 = [flank[0] - face.sin() * 3.8, flank[1] - face.cos() * 3.8];
            b.place_prop(TANK_SMALL_RUSTY, t2, face, 0.0, 0.3, true, 0.8);
        } else {
            b.place_prop(TIREPILE_LARGE, flank, face, rng.gen_range(0.0..180.0), 0.3, true, 0.8);
        }

        // Park 1-2 military vehicle wrecks cleanly facing out of the garage apron.
        if b.g.vehicles > 0.2 {
            let wrecks = [WRECK_URAL, WRECK_TRUCK_GREEN, WRECK_BRDM, WRECK_BMP2, WRECK_UAZ, WRECK_MTVR];
            for k in 0..2 {
                let wp = [
                    apron[0] + right.sin() * ((k as f32 - 0.5) * 6.5),
                    apron[1] + right.cos() * ((k as f32 - 0.5) * 6.5),
                ];
                let wm = *wrecks.choose(rng).unwrap();
                if b.place_prop(wm, wp, face + rng.gen_range(-0.18..0.18), 0.0, 0.9, true, 1.2).is_some() {
                    b.place_decal(WRECK_DECAL_2, wp, face, 0.0);
                }
            }
        }
    }
}

/// Wraps a tent with an L-shaped or U-shaped Hesco blast bay (`hbarrier_6m` / `4m` / `1m`)
/// just like Tisy Tents and Myshkino.
fn wrap_hesco_l_or_u(b: &mut MilBuilder<'_>, fp: &Footprint, face: f32, rng: &mut StdRng) {
    if b.g.fortifications < 0.25 {
        return;
    }
    let right = face + FRAC_PI_2;
    let back_d = fp.half[1] + 2.4;
    let side_d = fp.half[0] + 2.4;

    // Rear Hesco blast wall behind the tent.
    let rear = [fp.centre[0] - face.sin() * back_d, fp.centre[1] - face.cos() * back_d];
    if b.place_prop(HBARRIER_6M, rear, face, rng.gen_range(-3.0..3.0), -0.1, true, 0.8).is_some() {
        b.forts_placed += 1;
    }

    // One or both flank Hesco walls (L or U bay).
    let sides: &[f32] = if rng.gen_bool(0.55) { &[-1.0, 1.0] } else if rng.gen_bool(0.5) { &[-1.0] } else { &[1.0] };
    for &s in sides {
        let sp = [fp.centre[0] + right.sin() * (s * side_d), fp.centre[1] + right.cos() * (s * side_d)];
        let hm = if fp.half[1] > 4.2 { HBARRIER_6M } else { HBARRIER_4M };
        if b.place_prop(hm, sp, right, rng.gen_range(-3.0..3.0), -0.1, true, 0.8).is_some() {
            b.forts_placed += 1;
        }
        // Small corner bastion block tying rear and flank together.
        let cp = [
            fp.centre[0] - face.sin() * (back_d - 0.2) + right.sin() * (s * (side_d - 0.2)),
            fp.centre[1] - face.cos() * (back_d - 0.2) + right.cos() * (s * (side_d - 0.2)),
        ];
        if b.place_prop(HBARRIER_1M, cp, face, 0.0, -0.2, true, 0.4).is_some() {
            b.forts_placed += 1;
        }
    }
}

/// Places a 1-to-3 tent cluster tucked into Hesco bays with optional camo nets and camp furniture.
fn place_hesco_tent_bay(b: &mut MilBuilder<'_>, centre: Point, face: f32, count: usize, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_tents.clone() {
        let right = face + FRAC_PI_2;
        for &(rx, fy, da) in &[(0.0f32, 0.0f32, 0.0f32), (12.0, 1.5, rng.gen_range(-0.18..0.18)), (-12.0, -1.5, rng.gen_range(-0.18..0.18))][..count.min(3)] {
            let p = [centre[0] + right.sin() * rx + face.sin() * fy, centre[1] + right.cos() * rx + face.cos() * fy];
            if let Some(fp) = b.place_prefab(&prefab, p, face + da, 2.0, true, true, true) {
                wrap_hesco_l_or_u(b, &fp, face + da, rng);
            }
        }
        return;
    }
    let tents = [
        TENTS_1[0], TENTS_1[1], TENTS_1[2], TENTS_1[3], TENTS_1[4],
        TENTS_2[0], TENTS_2[1], TENTS_2[2], TENTS_2[3], TENTS_2[4],
        TENT_BIG4,
    ];
    let right = face + FRAC_PI_2;
    let offsets: &[(f32, f32, f32)] = &[
        (0.0, 0.0, 0.0),
        (11.5, 1.5, rng.gen_range(-0.18..0.18)),
        (-11.5, -1.5, rng.gen_range(-0.18..0.18)),
    ];
    for &(rx, fy, da) in offsets.iter().take(count) {
        let p = [
            centre[0] + right.sin() * rx + face.sin() * fy,
            centre[1] + right.cos() * rx + face.cos() * fy,
        ];
        let m = *tents.choose(rng).unwrap();
        let ang = face + da;
        if let Some(fp) = b.place_building(m, p, ang, 2.0, 3.2, true, rng) {
            if b.g.tents_and_camo > 0.3 && rng.gen::<f32>() < b.g.tents_and_camo * 0.72 {
                let net = if b.g.style == MilitaryStyle::Livonia { CAMONET_ROOF_N } else { CAMONET_ROOF_E };
                b.place_prop(net, fp.centre, ang, 0.0, -5.0, false, 0.0);
            }
            wrap_hesco_l_or_u(b, &fp, ang, rng);
        }
    }
}

fn place_training_clearing(b: &mut MilBuilder<'_>, centre: Point, dir: f32, rng: &mut StdRng) {
    let mut step = -18.0f32;
    for &obs in &OBSTACLES {
        let p = [centre[0] + dir.sin() * step, centre[1] + dir.cos() * step];
        if b.inside_base(p, 6.0) && b.place_prop(obs, p, dir, 0.0, 0.8, true, 1.6).is_some() {
            step += 9.2;
        }
    }
    let roof_p = [centre[0] + dir.sin() * (step + 4.0), centre[1] + dir.cos() * (step + 4.0)];
    if b.inside_base(roof_p, 7.0) && b.place_prop(RANGE_ROOF, roof_p, dir, 0.0, 1.0, true, 2.0).is_some() {
        let line_p = [roof_p[0] + dir.sin() * 10.5, roof_p[1] + dir.cos() * 10.5];
        if b.inside_base(line_p, 4.0) {
            b.place_prop(RANGE_LINE, line_p, dir + PI, 0.0, 0.5, true, 1.2);
        }
    }
    let _ = rng;
}

// ---------------------------------------------------------------- watchtowers & irregular perimeter

fn place_watchtowers(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    let tower_model = match b.g.purpose {
        MilitaryPurpose::FieldCamp | MilitaryPurpose::Checkpoint => NEST_TOWER,
        _ => if rng.gen_bool(0.32) { GUARDTOWER } else { TOWER_SMALL },
    };
    let n = b.poly.len();
    let max_towers = match b.g.size {
        MilitarySize::Outpost => 3,
        MilitarySize::Base => 4,
        MilitarySize::Complex => 6,
    };
    let mut indices: Vec<usize> = (0..n).collect();
    indices.shuffle(rng);
    let mut placed = 0;

    for i in indices {
        if placed >= max_towers {
            break;
        }
        let prev = b.poly[(i + n - 1) % n];
        let curr = b.poly[i];
        let next = b.poly[(i + 1) % n];
        if dist(curr, plan.gate_pt) < 12.0 {
            continue;
        }
        // Inward bisector from vertex `curr` toward polygon centre.
        let to_c = seg_dir(curr, b.area.centre);
        let p = [curr[0] + to_c.sin() * 4.2, curr[1] + to_c.cos() * 4.2];
        let _ = (prev, next);
        if let Some(prefab) = b.g.presets.resolved_watchtowers.clone() {
            if b.place_prefab(&prefab, p, to_c + PI, 1.5, false, true, false).is_some() {
                placed += 1;
                b.forts_placed += 1;
            }
        } else if b.place_prop(tower_model, p, to_c + PI, 0.0, 0.8, true, 2.0).is_some() {
            placed += 1;
            b.forts_placed += 1;
        }
    }
}

fn place_perimeter(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    let mut ring = b.poly.clone();
    if let Some(&first) = ring.first() {
        ring.push(first);
    }
    // Clear a narrow strip along the wall line so trees do not poke through concrete panels.
    b.clear_lines.push((ring.clone(), 2.2));

    // Field tent camps get an organic broken chain-link + razorwire + Hesco outer line (Tisy Tents style),
    // never a sterile solid wall rectangle.
    if b.g.purpose == MilitaryPurpose::FieldCamp {
        lay_field_camp_perimeter(b, plan, rng);
        return;
    }

    let wall_choices: &[&str] = match b.g.style {
        MilitaryStyle::Livonia => &[WALL_INDCNC3_1, WALL_INDFNC2_9, WALL_MILCNC_4, WALL_INDCNC_4],
        MilitaryStyle::Sakhal => &[WALL_INDCNC_4, WALL_INDFNC_9],
        MilitaryStyle::Chernarus => &[WALL_INDCNC_4, WALL_INDCNC_4, WALL_INDFNC_9],
    };
    let avail: Vec<&str> = wall_choices.iter().copied().filter(|m| b.info(m).is_some()).collect();
    let Some(&wall_model) = avail.choose(rng) else { return };

    let use_liv_gate = b.g.style == MilitaryStyle::Livonia && b.info(GATE_INDCNC4).is_some();
    let gate_pairs = [(GATE_IND2A_L, GATE_IND2A_R), (GATE_IND2B_L, GATE_IND2B_R), (GATE_IND1_L, GATE_IND1_R)];
    let avail_pairs: Vec<(&str, &str)> = if use_liv_gate {
        Vec::new()
    } else {
        gate_pairs.into_iter().filter(|(l, r)| b.info(l).is_some() && b.info(r).is_some()).collect()
    };
    let ind_pair = avail_pairs.choose(rng).copied();
    let gap_w = if use_liv_gate { 10.4 } else if ind_pair.is_some() { 8.2 } else { 6.8 };

    // Distance along polygon perimeter for edge 0 gate and optional rear gate.
    let gate_s = dist(b.poly[0], plan.gate_pt);
    let mut openings = Vec::new();
    let mut main_gap = FenceOpening { at: gate_s, width: gap_w, ..Default::default() };
    main_gap.set_kind(OpeningKind::Gap, false);
    openings.push(main_gap);

    // Optional rear gate opening (Linear through-road or large complex back exit).
    let mut rear_gate_pos: Option<(Point, f32)> = None;
    let mut acc = 0.0f32;
    for i in 0..b.poly.len() {
        let a = b.poly[i];
        let c = b.poly[(i + 1) % b.poly.len()];
        let elen = dist(a, c);
        if let Some((ri, rpt)) = plan.rear_gate {
            if i == ri {
                let rs = acc + dist(a, rpt);
                let mut rg = FenceOpening { at: rs, width: gap_w, ..Default::default() };
                rg.set_kind(OpeningKind::Gap, false);
                openings.push(rg);
                rear_gate_pos = Some((rpt, seg_dir(a, c) + FRAC_PI_2));
            }
        }
        acc += elen;
    }

    // Authentic weathering: damaged panels (~22%) and 1-2 walkable breaches on rear flanks.
    let total = acc;
    let mut s = 6.0f32;
    let mut breaches = 0;
    while s < total - 6.0 {
        let near_gate = (s - gate_s).abs() < gap_w + 5.0;
        if !near_gate {
            if breaches < 2 && s > total * 0.35 && s < total * 0.85 && rng.gen_bool(0.05) {
                let mut br = FenceOpening { at: s, width: 4.5, ..Default::default() };
                br.set_kind(OpeningKind::Gap, false);
                openings.push(br);
                breaches += 1;
                s += 10.0;
                continue;
            }
            if rng.gen_bool(0.22) {
                let mut dmg = FenceOpening { at: s, width: 0.0, ..Default::default() };
                dmg.set_kind(OpeningKind::Damaged, false);
                openings.push(dmg);
            }
        }
        s += 5.5;
    }

    let fg = FenceGen {
        model: wall_model.to_string(),
        resolved: b.g.presets.resolved_fence.clone(),
        spacing: b.g.fence_spacing,
        join_corners: true,
        close_corners: true,
        follow_slope: true,
        fill_with_shorter: true,
        openings,
        seed: rng.gen(),
        ..Default::default()
    };
    let all = gen::fence_objects(b.w, b.db, &ring, &fg);
    // Test fence segments only against pre-existing solids so adjacent panels do not drop each other.
    let mut placed_fps: Vec<Footprint> = Vec::with_capacity(all.len());
    for o in all {
        let path = b.w.objects.models[o.model as usize].path.clone();
        let info = b.db.get(&path);
        let fp = Footprint::of(&o, &info);
        if !b.solids.hit(&fp, -0.15) {
            placed_fps.push(fp);
            b.out.objects.push(o);
        }
    }
    for fp in placed_fps {
        b.solids.push(fp);
    }

    // Place the main gate hardware cleanly in the front gap.
    let gate_dir = plan.gate_in_dir + PI;
    if use_liv_gate {
        if let Some((o, fp)) = b.pose(GATE_INDCNC4, plan.gate_pt, gate_dir, 0.0) {
            b.put_solid(o, fp);
        }
    } else if let Some((gl, gr)) = ind_pair {
        if let Some((ol, fl)) = b.pose(gl, plan.gate_pt, gate_dir, 0.0) {
            b.put_solid(ol, fl);
        }
        if let Some((or, _)) = b.pose(gr, plan.gate_pt, gate_dir, 0.0) {
            b.out.objects.push(or);
        }
    }
    if let Some((rpt, rdir)) = rear_gate_pos {
        if b.info(GATE_OPENDAM).is_some() {
            b.place_prop(GATE_OPENDAM, rpt, rdir, 0.0, -0.5, false, 0.0);
        }
    }

    // Outer razorwire & dragon's teeth clusters along selected flanks (not uniform everywhere).
    if b.g.fortifications > 0.2 {
        lay_outer_obstacles(b, plan, rng);
    }
}

/// Broken, organic field-camp perimeter: mixed Hesco bastion segments, wire coils and partial mesh fence.
fn lay_field_camp_perimeter(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    if !b.g.presets.resolved_fence.is_empty() {
        let mut ring = b.poly.clone();
        if let Some(&first) = ring.first() {
            ring.push(first);
        }
        let gate_s = dist(b.poly[0], plan.gate_pt);
        let mut main_gap = FenceOpening { at: gate_s, width: 7.0, ..Default::default() };
        main_gap.set_kind(OpeningKind::Gap, false);
        let fg = FenceGen {
            model: b.g.presets.resolved_fence[0].0.clone(),
            resolved: b.g.presets.resolved_fence.clone(),
            spacing: b.g.fence_spacing,
            join_corners: true,
            close_corners: true,
            follow_slope: true,
            fill_with_shorter: true,
            openings: vec![main_gap],
            seed: rng.gen(),
            ..Default::default()
        };
        let all = gen::fence_objects(b.w, b.db, &ring, &fg);
        let mut placed_fps: Vec<Footprint> = Vec::with_capacity(all.len());
        for o in all {
            let path = b.w.objects.models[o.model as usize].path.clone();
            let info = b.db.get(&path);
            let fp = Footprint::of(&o, &info);
            if !b.solids.hit(&fp, -0.15) {
                placed_fps.push(fp);
                b.out.objects.push(o);
            }
        }
        for fp in placed_fps {
            b.solids.push(fp);
        }
        lay_outer_obstacles(b, plan, rng);
        return;
    }
    let spacing = b.g.fence_spacing;
    let n = b.poly.len();
    for i in 0..n {
        let a = b.poly[i];
        let c = b.poly[(i + 1) % n];
        let len = dist(a, c);
        let edge_dir = seg_dir(a, c);
        // Outward normal away from base centre.
        let mid = lerp_pt(a, c, 0.5);
        let n1 = edge_dir + FRAC_PI_2;
        let n2 = edge_dir - FRAC_PI_2;
        let out_n = if dist2([mid[0] + n1.sin() * 3.0, mid[1] + n1.cos() * 3.0], b.area.centre)
            > dist2([mid[0] + n2.sin() * 3.0, mid[1] + n2.cos() * 3.0], b.area.centre)
        {
            n1
        } else {
            n2
        };

        // Pick a defence style per edge: Hesco line, razorwire line, or mixed broken fence.
        let use_wire_only = i > 0 && rng.gen_bool(0.38);
        let mut s = 3.5f32;
        while s < len - 2.5 {
            let p = lerp_pt(a, c, s / len);
            if dist(p, plan.gate_pt) < 6.8 || plan.rear_gate.is_some_and(|(_, rp)| dist(p, rp) < 6.8) {
                s += 7.0;
                continue;
            }
            // Leave occasional natural footpath gaps in woodland edges.
            if !use_wire_only && rng.gen_bool(0.10) {
                s += 5.5;
                continue;
            }
            if use_wire_only {
                let wm = if rng.gen_bool(0.75) { RAZORWIRE } else { BARBEDWIRE };
                if b.place_prop(wm, p, out_n, rng.gen_range(-8.0..8.0), 0.1, true, 0.6).is_some() {
                    b.forts_placed += 1;
                }
                s += (rng.gen_range(7.8..9.6) + spacing).max(1.5);
            } else {
                let hm = if rng.gen_bool(0.22) { HBARRIER_4M } else { HBARRIER_6M };
                if b.place_prop(hm, p, out_n, rng.gen_range(-4.0..4.0), -0.15, true, 0.7).is_some() {
                    b.forts_placed += 1;
                }
                s += (if hm == HBARRIER_4M { 4.8 } else { 6.8 } + spacing).max(1.5);
            }
        }
    }
    lay_outer_obstacles(b, plan, rng);
}

fn lay_outer_obstacles(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    let wire = if rng.gen_bool(0.72) { RAZORWIRE } else { BARBEDWIRE };
    let teeth = if b.g.style == MilitaryStyle::Livonia && b.info(DRAGON_TEETH_MULT).is_some() {
        DRAGON_TEETH_MULT
    } else {
        DRAGON_TEETH
    };
    let n = b.poly.len();
    for i in 0..n {
        let a = b.poly[i];
        let c = b.poly[(i + 1) % n];
        let len = dist(a, c);
        let mid = lerp_pt(a, c, 0.5);
        let ed = seg_dir(a, c);
        let n1 = ed + FRAC_PI_2;
        let n2 = ed - FRAC_PI_2;
        let out_n = if dist2([mid[0] + n1.sin() * 3.0, mid[1] + n1.cos() * 3.0], b.area.centre)
            > dist2([mid[0] + n2.sin() * 3.0, mid[1] + n2.cos() * 3.0], b.area.centre)
        {
            n1
        } else {
            n2
        };

        let mut s = rng.gen_range(5.0..11.0);
        while s < len - 5.0 {
            let base_p = lerp_pt(a, c, s / len);
            if dist(base_p, plan.gate_pt) < 9.5 || plan.rear_gate.is_some_and(|(_, rp)| dist(base_p, rp) < 9.5) {
                s += 10.0;
                continue;
            }
            if rng.gen::<f32>() < b.g.fortifications * 0.45 {
                let p = [base_p[0] + out_n.sin() * 2.5, base_p[1] + out_n.cos() * 2.5];
                let m = if rng.gen_bool(0.28) { teeth } else { wire };
                if b.place_prop(m, p, out_n, rng.gen_range(-6.0..6.0), 0.2, true, 0.5).is_some() {
                    b.forts_placed += 1;
                }
            }
            s += rng.gen_range(10.0..16.5);
        }
    }
}

// ---------------------------------------------------------------- tactical fortifications

fn place_tactical_fortifications(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_fortifications.clone() {
        for &(zc, zang, _) in &plan.zones {
            let p = [zc[0] + zang.sin() * 14.0, zc[1] + zang.cos() * 14.0];
            if b.place_prefab(&prefab, p, zang, 1.5, true, true, false).is_some() {
                b.forts_placed += 1;
            }
        }
        return;
    }
    // Place sandbag firing arcs near road junctions & key flank sightlines.
    for line in std::iter::once(&plan.main_line).chain(plan.branches.iter()) {
        for &node in line.iter().skip(1).take(3) {
            if rng.gen::<f32>() > b.g.fortifications * 0.75 {
                continue;
            }
            let ang = rng.gen_range(0.0..TAU);
            let p = [node[0] + ang.sin() * 8.5, node[1] + ang.cos() * 8.5];
            if b.inside_base(p, 5.0) {
                place_sandbag_arc(b, p, ang, rng);
            }
        }
    }

    // Scattered Hesco rounds, concrete blocks & small fortified nests at tactical corners.
    let extra = (b.g.fortifications * 6.0).round() as usize;
    let pool = [HBARRIER_ROUND, HBARRIER_1M, BAGFENCE_3M, RB_CNC_LONG, RB_CNC_SHORT, NEST_SMALL];
    for _ in 0..extra {
        let Some(ref bld) = b.buildings.choose(rng).copied() else { break };
        let m = *pool.choose(rng).unwrap();
        let ang = bld.yaw_rad + rng.gen_range(0..4) as f32 * FRAC_PI_2;
        let off = bld.foot.reach() + rng.gen_range(3.5..7.5);
        let p = [bld.foot.centre[0] + ang.sin() * off, bld.foot.centre[1] + ang.cos() * off];
        if b.inside_base(p, 4.0) && b.place_prop(m, p, ang, rng.gen_range(-10.0..10.0), 0.4, true, 0.8).is_some() {
            b.forts_placed += 1;
        }
    }

    // Optional big camo net canopy over an open staging area.
    if b.g.tents_and_camo > 0.45 && rng.gen_bool(0.5) {
        let net = if b.g.style == MilitaryStyle::Livonia { CAMONET_BIG_N } else { CAMONET_BIG_E };
        for _ in 0..10 {
            let a = rng.gen_range(0.0..TAU);
            let rr = b.area.radius * rng.gen_range(0.20..0.55);
            let p = [b.area.centre[0] + a.sin() * rr, b.area.centre[1] + a.cos() * rr];
            if b.inside_base(p, 9.0)
                && (b.place_prop(net, p, rng.gen_range(0.0..TAU), 0.0, 1.2, true, 2.0).is_some()
                    || b.place_prop(CAMONET_TENT2, p, rng.gen_range(0.0..TAU), 0.0, 1.2, true, 2.0).is_some())
            {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------- containers & vehicles

fn place_containers(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_containers.clone() {
        for &(zc, zang, _) in plan.zones.iter().take(2) {
            let p = [zc[0] + (zang + 0.6).sin() * 16.0, zc[1] + (zang + 0.6).cos() * 16.0];
            b.place_prefab(&prefab, p, zang, 1.5, true, true, false);
        }
        return;
    }
    let depots = match b.g.size {
        MilitarySize::Outpost => 1,
        MilitarySize::Base => 2,
        MilitarySize::Complex => 3,
    };
    let mut spots: Vec<(Point, f32)> = Vec::new();
    for &(zc, zang, _) in &plan.zones {
        let off = rng.gen_range(12.0..20.0);
        let a = zang + rng.gen_range(-0.6..0.6);
        let p = [zc[0] + a.sin() * off, zc[1] + a.cos() * off];
        if b.inside_base(p, 7.0) {
            spots.push((p, zang));
        }
    }
    for _ in 0..12 {
        let a = rng.gen_range(0.0..TAU);
        let rr = b.area.radius * rng.gen_range(0.25..0.68);
        let p = [b.area.centre[0] + a.sin() * rr, b.area.centre[1] + a.cos() * rr];
        if b.inside_base(p, 7.0) {
            spots.push((p, rng.gen_range(0.0..TAU)));
        }
    }
    spots.shuffle(rng);

    let mut placed_depots = 0;
    for (p, ang) in spots {
        if placed_depots >= depots {
            break;
        }
        let right = ang + FRAC_PI_2;
        let count = ((b.g.containers * 3.5).round() as usize).clamp(2, 4);
        let mut ok = 0;
        for k in 0..count {
            let m = *MIL_CONTAINERS.choose(rng).unwrap();
            // Place first 2-3 side-by-side and optionally the last one at 90° (natural L-depot).
            let (cp, ca) = if k == count - 1 && count >= 3 && rng.gen_bool(0.55) {
                (
                    [p[0] + right.sin() * (k as f32 * 3.3 + 2.5) + ang.sin() * 2.5, p[1] + right.cos() * (k as f32 * 3.3 + 2.5) + ang.cos() * 2.5],
                    ang + FRAC_PI_2,
                )
            } else {
                ([p[0] + right.sin() * (k as f32 * 3.2), p[1] + right.cos() * (k as f32 * 3.2)], ang)
            };
            if b.inside_base(cp, 4.5) && b.place_prop(m, cp, ca, rng.gen_range(-3.0..3.0), 0.25, true, 1.2).is_some() {
                ok += 1;
            }
        }
        if ok >= 2 {
            b.yard_polys.push(blob_polygon(p, 8.0, 7.0, ang, rng));
            // Supply pallets & garbage ground beside the container cluster.
            let dp = [p[0] - ang.sin() * 4.8, p[1] - ang.cos() * 4.8];
            b.place_prop(PALLETS_3, dp, ang, rng.gen_range(-15.0..15.0), 0.2, true, 0.5);
            b.place_decal(GARBAGE_GROUND, [p[0] + ang.sin() * 4.8, p[1] + ang.cos() * 4.8], ang, 0.0);
            placed_depots += 1;
        }
    }
}

fn place_vehicles(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_vehicles.clone() {
        let want = ((match b.g.size { MilitarySize::Outpost => 2.0, MilitarySize::Base => 3.0, MilitarySize::Complex => 5.0 }) * b.g.vehicles).round().clamp(1.0, 5.0) as usize;
        for i in 0..want {
            let z = plan.zones.get(i % plan.zones.len()).copied().map_or((b.area.centre, 0.0), |(c, a, _)| (c, a));
            let p = [z.0[0] + (z.1 + i as f32).sin() * 12.0, z.0[1] + (z.1 + i as f32).cos() * 12.0];
            b.place_prefab(&prefab, p, z.1, 1.5, true, false, false);
        }
        return;
    }
    let pool: &[&str] = match b.g.purpose {
        MilitaryPurpose::MotorPool => &[WRECK_T72, WRECK_BMP2, WRECK_BMP1, WRECK_BRDM, WRECK_URAL, WRECK_STRYKER, WRECK_MTVR, WRECK_TRUCK_GREEN],
        MilitaryPurpose::Checkpoint => &[WRECK_HMMWV, WRECK_UAZ, WRECK_URAL, WRECK_BMP2, WRECK_BRDM, WRECK_TRUCK_GREEN],
        MilitaryPurpose::FieldCamp => &[WRECK_URAL, WRECK_UAZ, WRECK_BRDM, WRECK_HMMWV, WRECK_TRUCK_GREEN],
        _ => &[WRECK_URAL, WRECK_UAZ, WRECK_TRUCK_GREEN, WRECK_BRDM, WRECK_BMP2, WRECK_HMMWV],
    };

    // Place a mobile field generator (`wreck_powgen`) tucked near the core HQ or tent camp.
    if let Some(core) = b.buildings.first().copied() {
        let ang = core.yaw_rad + FRAC_PI_2;
        let gp = [
            core.foot.centre[0] + ang.sin() * (core.foot.half[0] + 4.8),
            core.foot.centre[1] + ang.cos() * (core.foot.half[0] + 4.8),
        ];
        if b.inside_base(gp, 4.0) {
            b.place_prop(WRECK_POWGEN, gp, ang, rng.gen_range(-8.0..8.0), 0.6, true, 1.0);
        }
    }

    // Park vehicles cleanly on road pull-offs (parallel or slightly angled beside internal roads).
    let want = ((match b.g.size {
        MilitarySize::Outpost => 3.0,
        MilitarySize::Base => 5.0,
        MilitarySize::Complex => 8.0,
    }) * b.g.vehicles)
        .round()
        .clamp(1.0, 9.0) as usize;

    let mut pulloffs: Vec<(Point, f32)> = Vec::new();
    for line in std::iter::once(&plan.main_line).chain(plan.branches.iter()) {
        for seg in line.windows(2) {
            let a = seg_dir(seg[0], seg[1]);
            for t in [0.3f32, 0.7] {
                let p = lerp_pt(seg[0], seg[1], t);
                for side in [-1.0f32, 1.0] {
                    let n = a + side * FRAC_PI_2;
                    let q = [p[0] + n.sin() * 6.8, p[1] + n.cos() * 6.8];
                    if b.inside_base(q, 5.0) {
                        pulloffs.push((q, a + rng.gen_range(-0.28..0.28)));
                    }
                }
            }
        }
    }
    pulloffs.shuffle(rng);

    let mut placed = 0;
    for (p, ang) in pulloffs {
        if placed >= want {
            break;
        }
        let m = *pool.choose(rng).unwrap();
        if b.place_prop(m, p, ang, 0.0, 1.0, true, 1.5).is_some() {
            b.place_decal(if rng.gen_bool(0.5) { WRECK_DECAL_1 } else { WRECK_DECAL_2 }, p, ang, 0.0);
            placed += 1;
        }
    }
}

// ---------------------------------------------------------------- contextual props & woodland

fn place_contextual_details(b: &mut MilBuilder<'_>, plan: &RoadPlan, rng: &mut StdRng) {
    if let Some(prefab) = b.g.presets.resolved_details.clone() {
        let blds = b.buildings.clone();
        for bld in blds.iter().take(4) {
            let p = [bld.foot.centre[0] + bld.yaw_rad.sin() * (bld.foot.half[1] + 5.0), bld.foot.centre[1] + bld.yaw_rad.cos() * (bld.foot.half[1] + 5.0)];
            b.place_prefab(&prefab, p, bld.yaw_rad, 1.0, true, false, false);
        }
        return;
    }
    // 1. Roadway lamp posts spaced organically along internal roads (one side alternating).
    let mut side = 1.0f32;
    for seg in plan.main_line.windows(2) {
        let len = dist(seg[0], seg[1]);
        if len < 14.0 {
            continue;
        }
        let a = seg_dir(seg[0], seg[1]);
        let n = a + side * FRAC_PI_2;
        let p = lerp_pt(seg[0], seg[1], 0.5);
        let lp = [p[0] + n.sin() * 4.6, p[1] + n.cos() * 4.6];
        if b.inside_base(lp, 3.0) && rng.gen::<f32>() < 0.72 * b.g.details {
            b.place_prop(LAMP_IND, lp, a, 0.0, 0.3, false, 0.5);
            side = -side;
        }
    }

    // 2. Wall-hugged details tailored to EVERY placed building/tent/garage (never floating randomly!).
    let blds = b.buildings.clone();
    for bld in &blds {
        if rng.gen::<f32>() > b.g.details * 0.95 + 0.05 {
            continue;
        }
        let yaw = bld.yaw_rad;
        let right = yaw + FRAC_PI_2;
        let hx = bld.foot.half[0];
        let hz = bld.foot.half[1];
        let wall_pt = |lx: f32, lz: f32| -> Point {
            [
                bld.foot.centre[0] + right.sin() * lx + yaw.sin() * lz,
                bld.foot.centre[1] + right.cos() * lx + yaw.cos() * lz,
            ]
        };

        if bld.is_tent {
            // Camp table + 2 chairs + supply crate + gun rack right outside the tent.
            let tp = wall_pt(rng.gen_range(-hx * 0.4..hx * 0.4), hz + 2.2);
            if b.place_prop(TABLE_CAMP, tp, yaw, rng.gen_range(-10.0..10.0), 0.15, true, 0.6).is_some() {
                let c1 = [tp[0] + right.sin() * 1.1, tp[1] + right.cos() * 1.1];
                let c2 = [tp[0] - right.sin() * 1.1, tp[1] - right.cos() * 1.1];
                b.place_prop(CHAIR_CAMP, c1, yaw + FRAC_PI_2, rng.gen_range(-20.0..20.0), 0.05, true, 0.3);
                b.place_prop(CHAIR_CAMP, c2, yaw - FRAC_PI_2, rng.gen_range(-20.0..20.0), 0.05, true, 0.3);
            }
            let sp = wall_pt(hx + 1.4, rng.gen_range(-hz * 0.5..hz * 0.5));
            b.place_prop(*SUPPLY_BOXES.choose(rng).unwrap(), sp, yaw, rng.gen_range(-12.0..12.0), 0.1, true, 0.4);
            if rng.gen_bool(0.55) {
                let gp = wall_pt(-hx - 1.2, rng.gen_range(-hz * 0.4..hz * 0.4));
                b.place_prop(GUNRACK, gp, right, 0.0, 0.1, true, 0.4);
            }
        } else if bld.is_garage {
            // Pallets, wooden crates, tires and rubbish piles hugged to garage walls.
            let p1 = wall_pt(hx + 1.8, rng.gen_range(-hz * 0.5..hz * 0.5));
            b.place_prop(*[PALLETS_3, PALLETS_2, PALLET].choose(rng).unwrap(), p1, yaw, rng.gen_range(-15.0..15.0), 0.15, true, 0.5);
            let p2 = wall_pt(-hx - 1.8, rng.gen_range(-hz * 0.5..hz * 0.5));
            b.place_prop(*[TIREPILE_LARGE, BOX_WOODEN, GARBAGE_CONT].choose(rng).unwrap(), p2, yaw, rng.gen_range(-20.0..20.0), 0.15, true, 0.5);
        } else {
            // Barracks / HQ: stacked crates, pallets, waste skip, camp tables & debris along flanks.
            let p1 = wall_pt(hx + 1.6, rng.gen_range(-hz * 0.5..hz * 0.5));
            b.place_prop(*[BOX_WOODEN, PALLETS_3, SUPPLY_BOXES[0], SUPPLY_BOXES[1]].choose(rng).unwrap(), p1, yaw, rng.gen_range(-12.0..12.0), 0.15, true, 0.4);
            if rng.gen_bool(0.5) {
                let p2 = wall_pt(-hx - 1.7, rng.gen_range(-hz * 0.5..hz * 0.5));
                b.place_prop(*[GARBAGE_CONT, GARBAGE_PILE_2, GARBAGE_PILE_6, PALLETS_2].choose(rng).unwrap(), p2, right, rng.gen_range(-20.0..20.0), 0.15, true, 0.4);
            }
        }

        // Subtle dirt/rubbish decal near one corner of ~55% of buildings.
        if rng.gen_bool(0.55) {
            let corner = wall_pt(
                if rng.gen_bool(0.5) { hx + 1.8 } else { -hx - 1.8 },
                if rng.gen_bool(0.5) { hz + 1.5 } else { -hz - 1.5 },
            );
            b.place_decal(
                if rng.gen_bool(0.65) { GARBAGE_GROUND } else { RUBBLE_DIRT },
                corner,
                rng.gen_range(0.0..TAU),
                0.0,
            );
        }
    }
}

/// Weaves natural vanilla trees, bushes and weeds INSIDE empty pockets of the base and
/// along the outer perimeter — the single biggest visual hallmark of real Chernarus & Livonia bases.
fn place_woodland(b: &mut MilBuilder<'_>, r: f32, rng: &mut StdRng) {
    let trees: &[&str] = match b.g.style {
        MilitaryStyle::Livonia => &TREES_LIVONIA,
        _ => &TREES_CHERNO,
    };
    let bushes: &[&str] = match b.g.style {
        MilitaryStyle::Livonia => &BUSHES_LIVONIA,
        _ => &BUSHES_CHERNO,
    };
    let avail_trees: Vec<&str> = trees.iter().copied().filter(|m| b.info(m).is_some()).collect();
    let avail_bushes: Vec<&str> = bushes.iter().copied().filter(|m| b.info(m).is_some()).collect();
    if avail_trees.is_empty() && avail_bushes.is_empty() {
        return;
    }

    // 1. Internal woodland pockets (clustered trees + understorey bushes in open grass wedges).
    let inner_clumps = ((r / 22.0) * b.g.foliage).round().clamp(2.0, 9.0) as usize;
    for _ in 0..inner_clumps {
        for _ in 0..14 {
            let a = rng.gen_range(0.0..TAU);
            let rr = r * rng.gen_range(0.12..0.72);
            let cx = b.area.centre[0] + a.sin() * rr;
            let cz = b.area.centre[1] + a.cos() * rr;
            let c = [cx, cz];
            if !b.inside_base(c, 4.0) || b.road_dist(c) < 6.0 {
                continue;
            }
            // Place 1-3 trees + 2-4 bushes in an organic clump.
            let mut placed_any = false;
            for _ in 0..rng.gen_range(1..=3usize) {
                if let Some(&tm) = avail_trees.choose(rng) {
                    let ta = rng.gen_range(0.0..TAU);
                    let td = rng.gen_range(0.0..5.5);
                    let tp = [cx + ta.sin() * td, cz + ta.cos() * td];
                    if b.inside_base(tp, 3.2) && b.place_foliage(tm, tp, rng.gen_range(0.0..TAU), rng.gen_range(0.85..1.18)) {
                        placed_any = true;
                    }
                }
            }
            for _ in 0..rng.gen_range(2..=4usize) {
                if let Some(&bm) = avail_bushes.choose(rng) {
                    let ba = rng.gen_range(0.0..TAU);
                    let bd = rng.gen_range(1.5..7.5);
                    let bp = [cx + ba.sin() * bd, cz + ba.cos() * bd];
                    if b.inside_base(bp, 2.2) {
                        b.place_foliage(bm, bp, rng.gen_range(0.0..TAU), rng.gen_range(0.8..1.25));
                    }
                }
            }
            if placed_any {
                break;
            }
        }
    }

    // 2. Perimeter treeline & hedgerow masking the outer flanks (Kamensk / VMC / Swarog feel).
    let n = b.poly.len();
    for i in 0..n {
        let a = b.poly[i];
        let c = b.poly[(i + 1) % n];
        let len = dist(a, c);
        let mid = lerp_pt(a, c, 0.5);
        let ed = seg_dir(a, c);
        let n1 = ed + FRAC_PI_2;
        let n2 = ed - FRAC_PI_2;
        let out_n = if dist2([mid[0] + n1.sin() * 3.0, mid[1] + n1.cos() * 3.0], b.area.centre)
            > dist2([mid[0] + n2.sin() * 3.0, mid[1] + n2.cos() * 3.0], b.area.centre)
        {
            n1
        } else {
            n2
        };

        let mut s = rng.gen_range(3.0..8.0);
        while s < len - 3.0 {
            let p = lerp_pt(a, c, s / len);
            if b.road_dist(p) < 7.5 {
                s += 8.0;
                continue;
            }
            // Outer tree/bush belt (4-14 m outside the wall) + occasional inner bush hugging the fence.
            if rng.gen::<f32>() < b.g.foliage * 0.72 {
                let d_out = rng.gen_range(4.8..13.5);
                let tp = [p[0] + out_n.sin() * d_out, p[1] + out_n.cos() * d_out];
                if let Some(&tm) = avail_trees.choose(rng) {
                    b.place_foliage(tm, tp, rng.gen_range(0.0..TAU), rng.gen_range(0.85..1.22));
                }
                if let Some(&bm) = avail_bushes.choose(rng) {
                    let bp = [p[0] + out_n.sin() * rng.gen_range(2.6..6.5), p[1] + out_n.cos() * rng.gen_range(2.6..6.5)];
                    b.place_foliage(bm, bp, rng.gen_range(0.0..TAU), rng.gen_range(0.8..1.2));
                }
            }
            if rng.gen::<f32>() < b.g.foliage * 0.45 {
                let bp = [p[0] - out_n.sin() * rng.gen_range(2.4..4.5), p[1] - out_n.cos() * rng.gen_range(2.4..4.5)];
                if let Some(&bm) = avail_bushes.choose(rng) {
                    b.place_foliage(bm, bp, rng.gen_range(0.0..TAU), rng.gen_range(0.75..1.15));
                }
            }
            // Overgrown weeds hugging the base of the wall.
            if rng.gen::<f32>() < b.g.details * 0.5 {
                let wp = [p[0] - out_n.sin() * 1.4, p[1] - out_n.cos() * 1.4];
                b.place_decal(*WEEDS.choose(rng).unwrap(), wp, rng.gen_range(0.0..TAU), 0.0);
            }
            s += rng.gen_range(6.5..12.5);
        }
    }
}

fn finish(mut b: MilBuilder<'_>, g: &MilitaryGen) -> Result<Town> {
    if g.paint {
        let find = |name: &str, guesses: &[&str]| {
            if !name.trim().is_empty() {
                return b.w.layer_index(name).map(|i| i as u8);
            }
            guesses
                .iter()
                .find_map(|g| {
                    b.w.layers.iter().position(|l| {
                        l.name.to_ascii_lowercase().contains(g)
                            || crate::surfaces::layer_stem(&l.texture).to_ascii_lowercase().contains(g)
                    })
                })
                .map(|i| i as u8)
        };
        let conc = find(&g.concrete_surface, &["cp_concrete1", "en_tarmac_old", "sa_concrete", "concrete", "tarmac", "asphalt"]);
        let yard = find(&g.yard_surface, &["cp_gravel", "cp_dirt", "en_soil", "sa_soil", "gravel", "dirt", "soil"]);
        if let Some(layer) = yard {
            if !b.yard_polys.is_empty() {
                b.out.paint.push(TownPaint { layer, polygons: std::mem::take(&mut b.yard_polys) });
            }
        }
        if let Some(layer) = conc.or(yard) {
            if !b.concrete_polys.is_empty() {
                b.out.paint.push(TownPaint { layer, polygons: std::mem::take(&mut b.concrete_polys) });
            }
        }
    }
    if g.clear {
        b.out.cleared = Clearing::new(b.clear_polys, b.clear_lines, KeptSurfaces::default());
    }
    b.out.homes = b.buildings.len();
    b.out.others = b.forts_placed;
    b.out.pad_margin = DEFAULT_PAD_MARGIN;
    b.out.pad_falloff = DEFAULT_PAD_FALLOFF;
    b.out.perimeter = b.poly;
    Ok(b.out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn test_drive() -> (tempfile::TempDir, ModelDb) {
        let d = tempfile::tempdir().unwrap();
        let entries: &[(&str, [f32; 2], [f32; 2], f32)] = &[
            (BARRACKS_1, [-9.0, 9.0], [-5.5, 5.5], 7.8),
            (BARRACKS_2, [-10.5, 10.5], [-4.3, 4.3], 6.7),
            (BARRACKS_3, [-9.3, 9.3], [-7.5, 7.5], 7.6),
            (BARRACKS_4, [-8.1, 8.1], [-3.9, 3.9], 6.5),
            (BARRACKS_5, [-16.0, 16.0], [-10.0, 10.0], 15.0),
            (AIRFIELD_HQ, [-9.8, 9.8], [-11.2, 11.2], 11.7),
            (GUARDHOUSE_1, [-6.0, 6.0], [-4.5, 4.5], 5.8),
            (GUARDSHED, [-1.4, 1.4], [-1.0, 1.0], 4.0),
            (TOWER_SMALL, [-1.8, 1.8], [-2.4, 2.4], 9.5),
            (GUARDTOWER, [-2.6, 2.6], [-6.3, 6.3], 13.5),
            (RADAR_TALL, [-9.0, 9.0], [-5.2, 5.2], 46.0),
            (RADAR_MOB1, [-7.0, 7.0], [-9.2, 9.2], 14.8),
            (GARAGE_BIG, [-15.0, 15.0], [-12.0, 12.0], 11.0),
            (GARAGE_ROW_SMALL, [-8.0, 8.0], [-7.0, 7.0], 7.1),
            (TENTS_1[0], [-3.1, 3.1], [-3.8, 3.8], 3.3),
            (TENTS_1[1], [-3.1, 3.1], [-3.8, 3.8], 3.3),
            (TENTS_1[2], [-3.1, 3.1], [-3.8, 3.8], 3.3),
            (TENTS_2[1], [-5.1, 5.1], [-3.0, 3.0], 4.4),
            (TENT_BIG3, [-7.8, 7.8], [-10.5, 10.5], 4.2),
            (TENT_BIG4, [-6.1, 6.1], [-8.8, 8.8], 4.9),
            (MED_TENT, [-5.3, 5.3], [-4.1, 4.1], 4.7),
            (NEST_TOWER, [-3.5, 3.5], [-5.2, 5.2], 5.9),
            (NEST_BIG, [-5.5, 5.5], [-5.5, 5.5], 3.8),
            (NEST_SMALL, [-2.5, 2.5], [-2.3, 2.3], 2.5),
            (HBARRIER_6M, [-3.4, 3.4], [-1.3, 1.3], 1.8),
            (HBARRIER_4M, [-2.3, 2.3], [-1.3, 1.3], 1.6),
            (HBARRIER_1M, [-1.1, 1.1], [-1.2, 1.2], 1.7),
            (RB_BAGS_LONG, [-0.4, 0.4], [-1.7, 1.7], 2.4),
            (RB_BAGS_CURVE, [-1.2, 1.2], [-1.2, 1.2], 2.4),
            (RB_BAGS_ENDL, [-0.5, 0.5], [-1.0, 1.0], 2.4),
            (RB_BAGS_ENDR, [-0.5, 0.5], [-1.0, 1.0], 2.4),
            (RB_CNC_BLOCK, [-0.5, 0.5], [-1.3, 1.3], 0.7),
            (RB_PILLBOX, [-2.8, 2.8], [-2.6, 2.6], 2.2),
            (RB_TABLE, [-1.0, 1.0], [-0.4, 0.4], 0.8),
            (RAZORWIRE, [-4.2, 4.2], [-1.0, 1.0], 2.1),
            (HEDGEHOG_IRON, [-0.7, 0.7], [-0.6, 0.6], 1.5),
            (FLAGPOLE, [-0.25, 0.25], [-0.25, 0.25], 7.1),
            (ANTENNA, [-2.9, 2.9], [-2.2, 2.2], 9.1),
            (WALL_INDCNC_4, [-2.0, 4.0], [-0.15, 0.15], 3.5),
            (GATE_IND2A_L, [-4.1, 4.1], [-1.4, 1.4], 2.5),
            (GATE_IND2A_R, [-4.1, 4.1], [-1.4, 1.4], 2.5),
            (MIL_CONTAINERS[0], [-1.3, 1.3], [-3.2, 3.2], 2.7),
            (WRECK_URAL, [-1.7, 1.7], [-4.0, 4.0], 2.8),
            (WRECK_UAZ, [-1.0, 1.0], [-2.2, 2.2], 2.0),
            (WRECK_POWGEN, [-1.1, 1.1], [-1.8, 1.8], 1.8),
            (LAMP_IND, [-0.6, 0.6], [-0.6, 0.6], 9.2),
            (TABLE_CAMP, [-0.9, 0.9], [-0.5, 0.5], 0.8),
            (CHAIR_CAMP, [-0.3, 0.3], [-0.3, 0.3], 0.9),
            (SUPPLY_BOXES[0], [-0.8, 0.8], [-0.8, 0.8], 0.9),
            (PALLETS_3, [-1.0, 1.0], [-0.8, 0.8], 1.2),
            (TREES_CHERNO[0], [-2.0, 2.0], [-2.0, 2.0], 14.0),
            (BUSHES_CHERNO[0], [-1.2, 1.2], [-1.2, 1.2], 2.4),
        ];
        for &(rel, x, z, h) in entries {
            let p = d.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            // Minimal valid ODOL header parsed by `model_info::parse_odol_header` (n=1, center_at=112).
            let mut b = vec![0u8; 124];
            b[0..4].copy_from_slice(b"ODOL");
            b[4..8].copy_from_slice(&73u32.to_le_bytes());
            b[8..12].copy_from_slice(&1u32.to_le_bytes());
            for (i, v) in [x[0], 0.0, z[0], x[1], h, z[1]].into_iter().enumerate() {
                b[88 + i * 4..92 + i * 4].copy_from_slice(&v.to_le_bytes());
            }
            std::fs::write(&p, b).unwrap();
        }
        let db = ModelDb::new(d.path().to_path_buf());
        (d, db)
    }

    #[test]
    fn every_purpose_and_size_builds_with_seed_variation() {
        let (_dir, db) = test_drive();
        for purpose in MilitaryPurpose::ALL {
            let mut g1 = MilitaryGen::preset(MilitaryStyle::Chernarus, MilitarySize::Base, purpose);
            g1.seed = 11;
            let mut g2 = g1.clone();
            g2.seed = 99;

            let mut w1 = World::new(WorldMeta::new("MilTest", 256, 4.0), 20.0);
            let mut w2 = World::new(WorldMeta::new("MilTest", 256, 4.0), 20.0);
            let area = Area::round([512.0, 512.0], g1.radius);

            let t1 = build(&mut w1, &db, &[], &area, &g1, &Job::default()).unwrap();
            let t2 = build(&mut w2, &db, &[], &area, &g2, &Job::default()).unwrap();
            assert!(!t1.objects.is_empty(), "{purpose:?} placed no objects");
            assert!(t1.homes >= 2, "{purpose:?} placed too few buildings: {}", t1.homes);
            let same = t1.objects.len() == t2.objects.len()
                && t1.objects.iter().zip(&t2.objects).all(|(a, b)| (a.x - b.x).abs() < 0.01 && (a.z - b.z).abs() < 0.01);
            assert!(!same, "{purpose:?} ignored seed");
        }
    }

    #[test]
    fn mil_tent_big1_variants_rotate_180_to_face_out_of_hesco_bay() {
        let (_dir, db) = test_drive();
        let mut w = World::new(WorldMeta::new("MilTest", 256, 4.0), 20.0);
        let g = MilitaryGen::preset(MilitaryStyle::Chernarus, MilitarySize::Base, MilitaryPurpose::FieldCamp);
        let area = Area::round([512.0, 512.0], g.radius);
        let poly = vec![[480.0, 480.0], [544.0, 480.0], [544.0, 544.0], [480.0, 544.0]];
        let mut b = MilBuilder::new(&mut w, &db, &area, &g, poly);
        let expected = (0.7_f32.to_degrees() + 180.0).rem_euclid(360.0);
        for tent in [TENTS_1[0], TENTS_1[1], TENTS_1[2]] {
            let (o, _) = b.pose(tent, [512.0, 512.0], 0.7, 0.0).expect("tent pose");
            let diff = ((o.yaw - expected + 540.0) % 360.0) - 180.0;
            assert!(diff.abs() < 0.01, "expected 180° offset for {tent}, got yaw={:.3} (expected {expected:.3})", o.yaw);
        }
    }

    #[test]
    fn military_gen_serde_compatibility() {
        let g: MilitaryGen = serde_json::from_str("{}").unwrap();
        assert_eq!(g.style, MilitaryStyle::Chernarus);
        assert_eq!(g.size, MilitarySize::Base);
        assert_eq!(g.purpose, MilitaryPurpose::Garrison);
        assert!(g.foliage > 0.5);
        let unknown: MilitaryGen = serde_json::from_str(
            r#"{"style":"Future","size":"Mega","purpose":"Future","layout":"Future","unknown_field":42}"#,
        )
        .unwrap();
        assert_eq!(unknown.style, MilitaryStyle::Chernarus);
        assert_eq!(unknown.layout, MilitaryLayout::Auto);
    }

    #[test]
    fn military_perimeter_walls_are_continuous_and_respect_spacing() {
        let (_dir, db) = test_drive();
        let make = |spacing: f32| {
            let mut w = World::new(WorldMeta::new("MilTest", 256, 4.0), 20.0);
            let mut g = MilitaryGen::preset(MilitaryStyle::Chernarus, MilitarySize::Outpost, MilitaryPurpose::Garrison);
            g.seed = 7;
            g.buildings = 2;
            g.watchtowers = false;
            g.fortifications = 0.0;
            g.details = 0.0;
            g.foliage = 0.0;
            g.fence_spacing = spacing;
            let area = Area::round([512.0, 512.0], 60.0);
            let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
            let walls = res.objects.iter().filter(|o| {
                let p = w.objects.model_path(o);
                p.contains("wall_indcnc_4") || p.contains("wall_indfnc_9")
            }).count();
            (walls, res.perimeter)
        };
        let (tight, perim) = make(0.0);
        let (spaced, _) = make(4.0);
        assert!(tight > 20, "expected continuous perimeter wall segments, got {tight}");
        assert!(spaced < tight, "positive fence_spacing ({spaced}) should place fewer panels than 0.0 ({tight})");
        assert!(perim.len() >= 4, "expected fitted perimeter polygon");
    }

    #[test]
    fn military_large_custom_prefab_expands_perimeter() {
        let (_dir, db) = test_drive();
        let mut w = World::new(WorldMeta::new("MilTest", 256, 4.0), 20.0);
        let mut g = MilitaryGen::preset(MilitaryStyle::Chernarus, MilitarySize::Outpost, MilitaryPurpose::Garrison);
        g.radius = 45.0;
        g.buildings = 2;
        g.watchtowers = false;
        g.foliage = 0.0;
        let huge = Prefab {
            id: 777,
            name: "HugeHQ".into(),
            folder: String::new(),
            place: None,
            front: Default::default(),
            items: vec![
                crate::library::PrefabItem { model: AIRFIELD_HQ.into(), x: -35.0, elevation: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 },
                crate::library::PrefabItem { model: AIRFIELD_HQ.into(), x: 35.0, elevation: 0.0, z: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 },
            ],
        };
        g.presets.hq = Some(777);
        g.presets.resolve_prefabs(&[huge], &[]);
        let area = Area::round([512.0, 512.0], g.radius);
        let res = build(&mut w, &db, &[], &area, &g, &Job::default()).unwrap();
        let max_r = res.perimeter.iter().map(|p| (p[0] - 512.0).hypot(p[1] - 512.0)).fold(0.0f32, f32::max);
        assert!(max_r > g.radius, "expected perimeter ({max_r:.1} m) to expand beyond radius ({:.1} m)", g.radius);
    }
}
