//! What the game's own models are and how they stand on Chernarus and Livonia. Models are named
//! by their file name without the extension.
use super::{TownBuilding, TownFence, TownFront, TownRegion, TownRole, TownSize};

const HOUSES: &str = r"dz\structures\residential\houses";
const BLOCKS: &str = r"dz\structures\residential\houseblocks";
const FLATS: &str = r"dz\structures\residential\tenements";
const STORES: &str = r"dz\structures\residential\stores";
const MISC: &str = r"dz\structures\residential\misc";
const SHEDS: &str = r"dz\structures\residential\sheds";
const POWER: &str = r"dz\structures\industrial\power";
const FARMS: &str = r"dz\structures\industrial\farms";
const WALLS: &str = r"dz\structures\walls";
const CHURCHES: &str = r"dz\structures\specific\churches";
const L_POWER: &str = r"dz\structures_bliss\industrial\power";
const L_WALLS: &str = r"dz\structures_bliss\walls";
const L_MISC: &str = r"dz\structures_bliss\residential\misc";
const L_CULTURE: &str = r"dz\structures_bliss\specific\cultural";
const S_HOUSES: &str = r"dz\structures_sakhal\residential\houses";
const S_WALLS: &str = r"dz\structures_sakhal\walls";
const S_FLATS: &str = r"dz\structures_sakhal\residential\tenements";

/// The models the generator knows by name, with their folders.
const MODELS: &[(&str, &[&str])] = &[
    (MISC, &["garbage_bin", "garbage_container", "garbage_container_glass", "garbage_container_paper", "garbage_container_plastic", "garbage_pile1", "garbage_pile3", "garbage_pile5", "garbage_pile6", "garbage_ground_6m", "garbage_groundsq_3m", "lamp_city1", "lamp_city2", "lamp_city3", "misc_advertcolumn", "misc_bench1", "misc_bench2", "misc_bench3", "misc_bench4", "misc_carousel_small", "misc_chair_plastic", "misc_chickencoop", "misc_doghouse", "misc_fountain", "misc_greenhouse", "misc_haystack", "misc_hutch", "misc_noticeboard1", "misc_noticeboard2", "misc_polytunnel", "misc_postbox1", "misc_sandbox", "misc_seesaw", "misc_sunshade", "misc_table", "misc_toilet_dry", "misc_tree_pavement1", "misc_tree_pavement2", "misc_well", "misc_well_pump_blue", "misc_well_pump_yellow", "misc_woodblock", "misc_woodpile1", "misc_woodreserve", "misc_woodtable_outdoor", "misc_boogieman", "misc_boxwooden", "misc_football_line", "misc_football_line_hcircle", "misc_football_gate", "misc_tree_protector", "misc_stadiumbenches"]),
    (L_MISC, &["misc_woodencrate", "garbage_bin2", "garbage_container2_closed", "garbage_container2_open", "misc_bench6", "misc_bench7", "misc_gasmetercabinet", "misc_table_large", "lamp_decorative"]),
    (SHEDS, &["shed_m1", "shed_m2", "shed_m3", "shed_m4", "shed_w1", "shed_w2", "shed_w3", "shed_w4", "shed_w5", "shed_w6"]),
    (r"dz\structures\industrial\containers", &["container_1a", "container_1b", "container_1c", "container_1d", "container_1bo", "container_2a", "container_2b", "container_2c", "container_2d", "container_2e"]),
    (r"dz\structures\industrial\houses", &["factory_lathes", "factory_small", "repair_center", "guardhouse", "water_station", "workshop1", "workshop2", "workshop3", "workshop4", "workshop5", "workshop_box"]),
    (r"dz\structures\industrial\cementworks", &["cementworks_hall1", "cementworks_hall2_brick", "cementworks_hall2_grey"]),
    (r"dz\structures\industrial\sheds", &["shed_closed", "shed_open_sawmill"]),
    (r"dz\structures_bliss\industrial\sheds", &["shed_closed2", "shed_open_big_complete", "shed_open_small_complete"]),
    (r"dz\structures\industrial\sawmills", &["sawmill_building", "sawmill_illuminanttower"]),
    (r"dz\structures\industrial\smokestacks", &["smokestack_big", "smokestack_brick", "smokestack_medium", "smokestack_metal"]),
    (r"dz\structures\industrial\construction", &["construction_crane"]),
    (r"dz\structures\industrial\pipes", &["pipe_big_18m", "pipe_big_9m", "pipe_med_9m", "pipe_small_20m"]),
    (r"dz\structures_bliss\industrial\pipes", &["pipe_small2_8m", "pipe_small2_24m"]),
    (r"dz\structures\military\houses", &["mil_guardhouse1"]),
    (r"dz\structures\residential\medical", &["medical_tent_big", "medical_tent_shower"]),
    (r"dz\structures\roads\sidewalks", &["sidewalk3_border", "sidewalk3_wideb_4m", "sidewalk3_wide_12m", "sidewalk3_narrow_12m"]),
    (r"dz\structures\roads\decals", &["decal_crosswalk", "decal_damage_long1", "decal_manhole", "decal_concrete_panels", "decal_concrete_panel"]),
    (r"dz\structures_bliss\roads\decals", &["decal_damage_long6"]),
    (r"dz\structures\roads\panels", &["path_panels_damaged"]),
    (r"dz\structures\ruins", &["rubble_glass", "rubble_bricks1"]),
    (r"dz\structures\industrial\garages", &["garage_small", "garage_row_small", "garage_row_big", "garage_big", "garage_office"]),
    (r"dz\structures\industrial\tanks", &["tank_small_gas", "tank_small_rusty", "tank_small_white", "tank_medium", "tank_medium_stairs", "tank_big"]),
    (r"dz\structures\industrial\misc", &["lamp_ind", "lamp_rail", "misc_haybale", "misc_pallets1", "misc_pallets2", "misc_timbers1", "misc_timbers2", "misc_timbers3", "misc_timbers4", "misc_timbers_log1", "misc_timbers_log2", "misc_timbers_log3", "misc_through_static", "misc_pallet", "misc_pallets3", "misc_gcontainer_big", "misc_boardspack1", "misc_boardspack2", "misc_boardspack3", "misc_concretepanels", "misc_concretepipe", "misc_coil", "misc_pipes", "misc_pipes_2", "misc_tirepile", "misc_weldingtrolley_01"]),
    (r"dz\structures_bliss\industrial\misc", &["misc_tire", "misc_tirepile_large"]),
    (r"dz\structures\military\improvised", &["roadblock_bags_long", "roadblock_bags_curve", "roadblock_bags_endl", "roadblock_bags_endr", "roadblock_cncblock", "roadblock_cncblocks_long", "roadblock_table", "roadblock_pillbox"]),
    (r"dz\structures\military\misc", &["misc_concreteblock1", "misc_flagpole", "misc_barbedwire"]),
    (POWER, &["power_pole_wood1", "power_pole_wood1_lamp", "power_pole_conc4", "power_pole_conc4_lamp", "power_station", "power_transformer_build", "power_transformer_small"]),
    (L_POWER, &["power_pole_wood4", "power_pole_wood4_end", "power_pole_wood4_a_j", "power_pole_wood4_lamp", "power_pole_wood5", "power_pole_wood5_end", "power_pole_wood5_j", "power_pole_wood5_rus", "power_pole_wood5_end_rus", "power_pole_wood5_j_rus", "power_pole_wood6_h", "power_pole_wood6_end", "power_pole_wood6_j"]),
    (r"dz\structures\residential\bus", &["busstop_village", "busstop_village_sign", "busstop_city", "busstop_city_sign"]),
    (r"dz\structures_bliss\residential\bus", &["busstop_village2", "busstop_village2_sign"]),
    (r"dz\structures\signs\traffic", &["sign_main", "sign_priority", "sign_stop", "sign_blindway", "sign_pedcrossing", "sign_bus", "sign_speed50", "sign_parking", "sign_priority_new", "sign_stop_new"]),
    (r"dz\structures_sakhal\specific\monuments", &["monument_workcamp"]),
    (r"dz\structures_sakhal\residential\misc", &["misc_fountain_frozen"]),
    (r"dz\structures\specific\statues", &["statue_general", "monument_war1", "monument_war2", "monument_soldiers"]),
    (r"dz\structures\specific\cemeteries", &["cemetery_grave1", "cemetery_grave2", "cemetery_tombstone1", "cemetery_tombstone6", "cemetery_smallcross", "cemetery_fence1", "cemetery_fence2"]),
    (CHURCHES, &["chapel"]),
    (L_CULTURE, &["misc_calvary1", "misc_calvary2", "monument_enoch1", "monument_enoch2", "statue_enoch1"]),
    (FARMS, &["barn_brick1", "barn_brick2", "barn_wood1", "barn_wood2", "barn_metal_big", "farm_cowsheda", "farm_cowshedb", "farm_cowshedc", "farm_hopper", "farm_strawstack", "farm_watertower_small"]),
    (r"dz\structures_bliss\industrial\farms", &["farm_manurepile", "farm_hopper2"]),
    (FLATS, &["tenement_big", "tenement_big_entry", "tenement_small", "tenement_small_entry"]),
    (r"dz\structures\signs\misc", &["sign_pub_village", "sign_roadblock_stop"]),
    (WALLS, &["wall_garbcont", "wall_cgry_5", "wall_gate_cgry", "wall_gate_feng", "wall_gate_feng_big", "wall_gate_ind2a_l", "wall_gate_ind2a_r", "wall_gate_ind2b_l", "wall_gate_ind2b_r", "wall_railing_1", "wall_railing_2", "wall_railing_2_slope", "wall_railing_endl", "wall_railing_endr", "wall_cncsmall_8", "wall_tincom_3", "wall_tin_4", "wall_cbrk_5", "wall_indcnc_4", "wall_indvar1_5", "wall_indfnc_9", "wall_fen1_5"]),
    (L_WALLS, &["wall_indvar3_5", "wall_indcnc4_4", "wall_indfnc2_9", "wall_gate_indcnc4"]),
    (r"dz\structures\specific\fuelstation", &["fuelstation_build", "fuelstation_shed", "fuelstation_feed", "fuelstation_sign"]),
    (r"dz\structures_bliss\specific\fuelstation", &["fuelstation_build_enoch", "fuelstation_shed_enoch", "fuelstation_feed_enoch", "fuelstation_sign_enoch"]),
    (r"dz\structures\wrecks\vehicles", &["wreck_sed01_aban1_white", "wreck_sed01_aban1_wine", "wreck_sed01_aban2_black", "wreck_sed02_aban1_red", "wreck_sed02_aban2_grey", "wreck_hb01_aban1_blue", "wreck_hb01_aban2_green", "wreck_hb02_aban1_red", "wreck_hb02_aban2_blue", "wreck_uaz", "wreck_trailer_flat", "wreck_trailer_cistern", "wreck_sed02_aban1_yellow", "wreck_hb01_aban2_white", "wreck_hb02_aban1_black", "wreck_volha_blue", "wreck_lada_red", "wreck_s1023_beige", "wreck_s1023_medic", "wreck_volha_police", "wreck_sed01_aban1_police", "wreck_sed01_aban2_police", "wreck_hb01_aban1_police", "wreck_truck01_aban1_firetruck", "wreck_truck01_aban2_firetruck", "wreck_truck01_aban1_blue", "wreck_truck01_aban2_orange", "wreck_truck01_aban1_green", "wreck_decal_small1", "wreck_decal_small2", "wreck_decal_big", "wreck_v3s", "wreck_bulldozer", "wreck_digger"]),
    (r"dz\structures_bliss\wrecks\vehicles", &["wreck_tractor"]),
    (r"dz\structures\wrecks\vehicles", &["wreck_ikarus", "wreck_hmmwv", "wreck_ural", "wreck_bmp1"]),
    (r"dz\structures\specific\deadbodies", &["dead_massgrave_8m", "dead_massgrave_15m", "dead_pile2"]),
    (r"dz\plants\tree", &["t_malusdomestica_1s", "t_malusdomestica_2s", "t_malusdomestica_3s", "t_pyruscommunis_2s", "t_pyruscommunis_3s", "t_prunusdomestica_2s", "t_juglansregia_2s", "t_fagussylvatica_2s", "t_fraxinusexcelsior_2s", "t_betulapendula_2s", "t_town_1s", "t_town_1sb", "t_quercusrobur_2s"]),
    (r"dz\plants_bliss\tree", &["t_malusdomestica_2s_summer", "t_fagussylvatica_2s_summer", "t_juglansregia_2s_summer"]),
    (r"dz\plants\bush", &["b_prunusspinosa_1s", "b_corylusavellana_1f", "b_sambucusnigra_1s", "b_rosacanina_2s"]),
    (r"dz\plants\clutter", &["p_heracleum", "p_urtica", "l_plane", "l_long_pile_a"]),
];

/// The whole path of a model [`MODELS`] knows by its name.
pub fn path(name: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static PATHS: OnceLock<HashMap<&'static str, String>> = OnceLock::new();
    let all = PATHS.get_or_init(|| MODELS.iter().flat_map(|(folder, names)| names.iter().map(move |n| (*n, format!("{folder}\\{n}.p3d")))).collect());
    all.get(name).map_or("", String::as_str)
}

/// The whole paths of all models of the tables.
pub fn all() -> impl Iterator<Item = &'static str> {
    MODELS.iter().flat_map(|(_, names)| names.iter().map(|n| path(n)))
}

/// File name without its folder and extension, in lower case.
pub fn stem(model: &str) -> String {
    let file = model.rsplit(['\\', '/']).next().unwrap_or(model).to_ascii_lowercase();
    file.strip_suffix(".p3d").map(str::to_string).unwrap_or(file)
}

/// How often each side of a model faces the road: north, east, south, west, in percent. Sides
/// that got under a quarter of them are left out: those are houses beside a second road.
const FRONTS: &[(&str, [u8; 4])] = &[
    ("fuelstation_build", [0, 0, 90, 0]), ("fuelstation_build_enoch", [0, 0, 90, 0]),
    ("house_1w01", [0, 0, 77, 0]), ("house_1w02", [0, 0, 72, 0]), ("house_1w03", [0, 60, 0, 0]), ("house_1w04", [0, 61, 0, 0]),
    ("house_1w05", [0, 0, 0, 64]), ("house_1w06", [0, 0, 0, 66]), ("house_1w07", [26, 0, 43, 0]), ("house_1w08", [0, 0, 68, 0]),
    ("house_1w09", [0, 38, 28, 0]), ("house_1w09_yellow", [31, 43, 0, 0]), ("house_1w10", [67, 0, 0, 0]), ("house_1w11", [55, 0, 0, 0]),
    ("house_1w12", [0, 0, 0, 73]), ("house_1w13_dam", [50, 25, 0, 0]), ("house_1b01_pub", [0, 0, 0, 69]), ("house_2b01", [0, 0, 0, 54]),
    ("house_2b02", [0, 0, 52, 0]), ("house_2b03", [0, 33, 32, 27]), ("house_2b04", [0, 0, 52, 0]), ("house_2w01", [0, 0, 71, 0]),
    ("house_2w02", [0, 0, 49, 39]), ("house_2w03", [0, 0, 78, 0]), ("house_2w04", [0, 0, 73, 0]), ("village_pub", [0, 0, 76, 0]),
    ("houseblock", [0, 0, 100, 0]), ("houseblock_1f_corner", [0, 50, 45, 0]), ("houseblock_3f_corner1", [0, 0, 16, 83]), ("houseblock_3f_corner2", [0, 0, 18, 81]),
    ("tenement_big", [65, 0, 0, 0]), ("tenement_small", [74, 0, 0, 0]), ("village_store", [0, 0, 53, 0]), ("city_store", [77, 0, 0, 0]),
    ("city_stand", [0, 0, 57, 0]), ("village_healthcare", [0, 58, 0, 0]), ("village_healthcare_enoch", [80, 0, 0, 0]), ("city_hospital", [0, 0, 50, 0]),
    ("village_policestation", [0, 0, 76, 0]), ("city_policestation", [0, 0, 85, 0]), ("city_firestation", [0, 0, 57, 0]), ("office1", [0, 33, 66, 0]),
    ("office2", [0, 0, 66, 0]), ("city_school", [0, 0, 60, 0]), ("chapel", [0, 77, 0, 0]), ("chapel2", [0, 0, 80, 0]), ("church1", [0, 0, 50, 40]),
    ("garage_row_small", [47, 0, 0, 0]), ("garage_row_big", [0, 0, 39, 0]), ("garage_small", [0, 0, 73, 0]),
    // Farm buildings, by the side that opens to the yard.
    ("barn_brick1", [0, 50, 0, 28]), ("barn_brick2", [0, 50, 0, 0]), ("barn_wood1", [0, 0, 0, 40]), ("barn_wood2", [0, 25, 0, 25]), ("farm_cowsheda", [0, 65, 0, 0]), ("farm_cowshedb", [0, 0, 0, 41]), ("farm_cowshedc", [37, 0, 0, 0]),
    // By the street.
    ("busstop_city", [0, 0, 90, 0]), ("busstop_village", [0, 0, 92, 0]), ("busstop_village2", [0, 0, 90, 0]), ("busstop_village_sign", [0, 0, 0, 95]), ("busstop_village2_sign", [0, 0, 0, 84]), ("busstop_city_sign", [0, 0, 0, 52]),
    ("lamp_city1", [0, 0, 0, 80]), ("lamp_city2", [0, 0, 0, 47]), ("lamp_ind", [0, 0, 0, 80]), ("lamp_rail", [0, 0, 0, 80]), ("guardhouse", [0, 0, 80, 0]), ("repair_center", [0, 0, 80, 0]), ("garage_big", [0, 0, 80, 0]), ("garage_office", [0, 80, 0, 0]), ("shed_closed", [0, 0, 80, 0]), ("shed_closed2", [0, 0, 80, 0]), ("shed_open_big_complete", [0, 0, 80, 0]), ("shed_open_small_complete", [0, 0, 80, 0]), ("power_pole_wood1", [34, 0, 53, 0]), ("power_pole_wood1_lamp", [73, 0, 0, 0]), ("power_pole_wood4", [0, 45, 0, 47]), ("power_pole_wood5", [0, 45, 0, 47]), ("power_pole_wood6", [0, 49, 0, 42]), ("power_pole_conc4", [0, 57, 0, 0]), ("power_pole_conc4_lamp", [0, 0, 0, 82]),
    ("misc_postbox1", [0, 0, 0, 86]), ("misc_noticeboard1", [0, 0, 74, 0]), ("misc_noticeboard2", [0, 0, 66, 0]), ("sign", [0, 0, 0, 90]), ("misc_calvary1", [0, 0, 82, 0]), ("misc_calvary2", [0, 0, 85, 0]),
    // In yards, by the side that faces the house.
    ("shed_m1", [0, 0, 60, 0]), ("shed_m2", [0, 0, 0, 60]), ("shed_m3", [0, 60, 0, 0]), ("shed_m4", [0, 0, 60, 0]), ("shed_w1", [0, 0, 60, 0]), ("shed_w2", [0, 0, 0, 60]),
    ("shed_w3", [0, 0, 60, 0]), ("shed_w4", [0, 0, 60, 0]), ("shed_w5", [0, 0, 0, 60]), ("shed_w6", [0, 0, 58, 0]), ("misc_toilet_dry", [0, 0, 56, 0]), ("misc_chickencoop", [0, 0, 47, 0]), ("misc_hutch", [0, 0, 49, 0]),
    ("misc_greenhouse", [0, 0, 0, 48]), ("misc_polytunnel", [0, 0, 0, 41]), ("tank_small_gas", [0, 0, 0, 46]), ("misc_woodreserve", [0, 42, 0, 0]), ("misc_bench3", [40, 0, 0, 0]), ("misc_bench4", [51, 0, 0, 0]), ("misc_bench2", [47, 0, 0, 0]),
    ("misc_gasmetercabinet", [90, 0, 0, 0]), ("garbage_bin", [0, 0, 100, 0]), ("misc_stadiumbenches", [0, 0, 90, 0]), ("misc_doghouse", [0, 0, 60, 0]),
    // Tents stand side by side with their open ends in line.
    ("medical_tent_big", [0, 20, 0, 0]),
    // The side to the other goal of the pitch.
    ("misc_football_gate", [77, 0, 0, 0]),
];

/// The sides a model of the game turns to the road, with their shares.
pub fn fronts(model: &str) -> Option<[u8; 4]> {
    let stem = stem(model);
    // The most telling name wins: `village_healthcare_enoch` before `village_healthcare`.
    FRONTS.iter().filter(|(n, _)| stem.strip_prefix(n).is_some_and(|rest| rest.is_empty() || rest.starts_with('_') || rest.starts_with(|c: char| c.is_ascii_digit()))).max_by_key(|(n, _)| n.len()).map(|(_, f)| *f)
}

/// How a terraced house joins its neighbours, seen with its front to the south: metres from
/// the middle of the model to the wall it shares on the east and on the west, and how far north
/// of the line of the row its middle stands. Only the sum of the east of one and the west of the
/// next can be measured, so all have to be measured against the same houses.
pub struct Terrace {
    pub east: f32,
    pub west: f32,
    pub north: f32,
}

pub const TERRACES: &[(&str, [f32; 3])] = &[
    ("houseblock_1f1", [5.08, 6.92, 0.28]), ("houseblock_1f2", [7.38, 8.60, -0.45]), ("houseblock_1f3", [3.31, 4.69, 0.46]), ("houseblock_1f4", [4.40, 5.63, 0.40]),
    ("houseblock_2f1", [5.27, 6.67, 0.29]), ("houseblock_2f2", [6.95, 9.03, 1.17]), ("houseblock_2f3", [9.87, 11.41, 0.15]), ("houseblock_2f4", [5.78, 6.99, 0.30]),
    ("houseblock_2f5", [3.58, 4.89, -2.28]), ("houseblock_2f6", [5.65, 7.11, 0.29]), ("houseblock_2f7", [10.23, 10.94, -1.91]), ("houseblock_2f8", [9.37, 10.56, 0.44]),
    ("houseblock_3f1", [5.10, 6.90, 0.27]), ("houseblock_3f2", [6.88, 9.08, 0.21]),
];

pub fn terrace(model: &str) -> Option<Terrace> {
    let stem = stem(model);
    TERRACES.iter().find(|(n, _)| *n == stem).map(|(_, [east, west, north])| Terrace { east: *east, west: *west, north: *north })
}

/// How a city house on a street corner joins its two rows, from the middle of the model, measured
/// on the game's maps. Seen with its first front to the south, the second one looks east, or west
/// when `west` is set, and the second row runs north. For each row: how far away the wall it
/// shares with the corner is, and how far behind the line of the row's joints the middle lies.
pub struct Corner {
    pub west: bool,
    pub row: [f32; 2],
    pub arm: [f32; 2],
}

const CORNERS: &[(&str, bool, [f32; 2], [f32; 2])] = &[
    ("houseblock_1f_corner", false, [8.81, 3.06], [7.38, 2.98]), ("houseblock_2f_corner", false, [9.83, -0.96], [8.61, -0.99]),
    ("houseblock_3f_corner1", true, [10.24, 3.45], [9.33, 5.60]), ("houseblock_3f_corner2", true, [10.24, 3.45], [9.33, 5.60]),
];

pub fn corner(model: &str) -> Option<Corner> {
    let stem = stem(model);
    CORNERS.iter().find(|(n, ..)| *n == stem).map(|(_, west, row, arm)| Corner { west: *west, row: *row, arm: *arm })
}

/// Metres from the middle of one block of flats to that of the next where they are joined into a
/// slab, for those the game's maps join.
pub fn joined(model: &str) -> Option<f32> {
    match stem(model).as_str() {
        "tenement_small" => Some(22.58),
        "tenement_big" => Some(22.59),
        _ => None,
    }
}

/// Parts that belong to a building and stand at a fixed place in its own axes: (the building,
/// the part, x, z, share of buildings that have it). Of the parts of one building one is taken.
pub const ATTACHED: &[(&str, &str, [f32; 2], f32)] = &[
    ("tenement_big", "tenement_big_entry", [0.10, 10.64], 0.74),
    ("tenement_big", "tenement_small_entry", [0.16, 9.16], 0.26),
    ("tenement_small", "tenement_small_entry", [-0.29, 9.08], 0.52),
    ("tenement_small", "tenement_big_entry", [-0.29, 10.57], 0.48),
    ("village_pub", "sign_pub_village", [-5.35, -5.42], 0.5),
];

/// Road types of the main street, the side streets and the lanes.
pub fn roads(region: TownRegion, size: TownSize) -> [&'static str; 3] {
    use TownSize::*;
    match (region, size) {
        (TownRegion::ChernarusSakhal, _) => roads(TownRegion::Chernarus, size),
        (TownRegion::Chernarus, City) => ["city", "asf3", "grav"],
        (TownRegion::Chernarus, SmallTown) => ["city", "asf3", "mud"],
        (TownRegion::Chernarus, Village) => ["asf3", "asf2", "mud"],
        (TownRegion::Chernarus, Hamlet) => ["asf3", "grav", "mud"],
        (TownRegion::Livonia, City | SmallTown) => ["asf1enoch", "asf2enoch", "mudenoch"],
        (TownRegion::Livonia, Village) => ["asf2enoch", "asf2enoch", "mudenoch"],
        (TownRegion::Livonia, Hamlet) => ["asf2enoch", "mudenoch", "mudenoch"],
        (TownRegion::Sakhal, City | SmallTown) => ["asf2sakhal", "asf3sakhal", "gravsakhal"],
        (TownRegion::Sakhal, Village) => ["asf3sakhal", "asf3sakhal", "gravsakhal"],
        (TownRegion::Sakhal, Hamlet) => ["asf3sakhal", "gravsakhal", "mudsakhal"],
    }
}

/// Whether a road type has a hard surface, by the names of the game's.
pub fn paved(family: &str) -> bool {
    let f = family.to_ascii_lowercase();
    !["mud", "grav", "dirt", "path", "forest", "trail", "track", "field", "sand", "soil"].iter().any(|n| f.contains(n))
}

/// The pieces of a wide and of a narrow pavement.
pub fn pavements(region: TownRegion) -> [String; 2] {
    match region {
        TownRegion::Livonia => ["wide", "narrow"].map(|n| format!(r"dz\structures_bliss\roads\sidewalks\sidewalk5_{n}.p3d")),
        _ => ["wide", "narrow"].map(|n| format!(r"dz\structures\roads\sidewalks\sidewalk3_{n}_4m.p3d")),
    }
}

/// Where wires fasten on a pole, in its own axes.
pub fn joints(pole: &str) -> &'static [[f32; 3]] {
    // The insulators of `wood1` are measured on the model; the others are those of the power
    // line settings that come with DayZ Tools, checked against where the wires of Chernarus and
    // Livonia end (`settlement_survey wires`).
    match stem(pole).as_str() {
        "power_pole_wood1" => &[[0.0, 7.85, 0.19], [0.0, 7.85, -0.15]],
        "power_pole_wood1_lamp" => &[[0.0, 7.8, 0.22], [0.0, 7.8, -0.18]],
        "power_pole_wood4" => &[[0.808, 9.132, 0.15], [-0.013, 9.246, 0.15], [-0.832, 9.132, 0.15]],
        "power_pole_wood4_lamp" => &[[0.628, 9.132, 0.15], [-0.193, 9.246, 0.15], [-1.012, 9.132, 0.15]],
        "power_pole_wood4_end" => &[[0.808, 9.132, 0.15], [-0.013, 9.246, 0.15], [-0.832, 9.132, 0.15]],
        "power_pole_wood5" | "power_pole_wood5_rus" | "power_pole_wood5_end" | "power_pole_wood5_end_rus" => &[[1.4, 9.17, 0.09], [0.0, 9.17, 0.09], [-1.4, 9.17, 0.09]],
        "power_pole_wood6_h" => &[[0.26, 7.9, 0.0]],
        "power_pole_wood6_end" => &[[0.0, 7.82, 0.04]],
        _ => &[],
    }
}

/// The pole for the end of a line and the one where lines meet, for the poles that have them.
pub fn line_poles(pole: &str) -> Option<[&'static str; 2]> {
    let stem = stem(pole);
    Some(match stem.as_str() {
        "power_pole_wood4" | "power_pole_wood4_a" | "power_pole_wood4_lamp" => ["power_pole_wood4_end", "power_pole_wood4_a_j"],
        "power_pole_wood5" => ["power_pole_wood5_end", "power_pole_wood5_j"],
        "power_pole_wood5_rus" => ["power_pole_wood5_end_rus", "power_pole_wood5_j_rus"],
        "power_pole_wood6_h" => ["power_pole_wood6_end", "power_pole_wood6_j"],
        _ => return None,
    }.map(path))
}

/// Where wires fasten on a pole where lines meet, in its own axes: those of the line that goes
/// on through it, along x or along z, and those of a branch on its positive side. For a branch on
/// the other side these are mirrored.
pub struct Junction {
    pub along_x: bool,
    pub through: &'static [[f32; 3]],
    pub branch: &'static [[f32; 3]],
}

pub fn junction(pole: &str) -> Option<Junction> {
    Some(match stem(pole).as_str() {
        "power_pole_wood4_a_j" => Junction { along_x: true, through: &[[-0.175, 11.233, -0.834], [-0.175, 11.344, -0.017], [-0.175, 11.233, 0.806]], branch: &[[0.808, 8.881, 0.276], [-0.013, 8.881, 0.276], [-0.832, 8.881, 0.276]] },
        "power_pole_wood5_j" | "power_pole_wood5_j_rus" => Junction { along_x: false, through: &[[1.4, 9.17, 0.16], [0.0, 9.17, 0.16], [-1.4, 9.17, 0.16]], branch: &[[0.38, 7.38, 1.16], [0.38, 7.38, 0.09], [0.38, 7.38, -1.0]] },
        "power_pole_wood6_j" => Junction { along_x: false, through: &[[0.0, 7.82, 0.0]], branch: &[[0.0, 7.82, 0.0]] },
        _ => return None,
    })
}

/// The wires strung between poles, 50 m long: the one of telephone lines, and the middle one and
/// the outer ones of three.
pub const WIRES: [&str; 3] = [r"dz\structures_bliss\industrial\power\power_wiretel_50_main.p3d", r"dz\structures_bliss\industrial\power\power_wire_50_main.p3d", r"dz\structures_bliss\industrial\power\power_wire_50.p3d"];
/// How long they are, and how far their ends lie above their middle.
pub const WIRE_SIZE: [f32; 2] = [50.0, 0.4];

/// The trees that grow in the pavements.
pub fn pavement_trees(region: TownRegion) -> &'static [&'static str] {
    match region {
        TownRegion::Livonia => &["t_malusdomestica_2s_summer", "t_fagussylvatica_2s_summer", "t_juglansregia_2s_summer"],
        _ => &["t_town_1s", "t_town_1sb"],
    }
}

/// The model a region has in place of the one that is asked for: Livonia has its own benches,
/// bins and signs, and none of them stand on Chernarus or Sakhal.
pub fn like_on(region: TownRegion, name: &str) -> &str {
    if region == TownRegion::Livonia {
        match name {
            "misc_bench1" => "misc_bench6",
            "misc_bench2" => "misc_bench7",
            "misc_boxwooden" => "misc_woodencrate",
            "misc_table" => "misc_table_large",
            "garbage_bin" => "garbage_bin2",
            "garbage_container" | "garbage_container_glass" | "garbage_container_plastic" => "garbage_container2_closed",
            "garbage_container_paper" => "garbage_container2_open",
            "sign_priority" => "sign_priority_new",
            "sign_stop" => "sign_stop_new",
            _ => name,
        }
    } else {
        match name {
            "garbage_bin2" => "garbage_bin",
            "garbage_container2_closed" | "garbage_container2_open" => "garbage_container",
            "decal_damage_long6" => "decal_damage_long1",
            "wall_indvar3_5" => "wall_indcnc_4",
            _ => name,
        }
    }
}

/// The town halls among the offices: `office_municipal1` and the like.
pub fn is_town_hall(model: &str) -> bool {
    stem(model).contains("municipal")
}

/// What stands in the middle of a square.
pub fn monuments(region: TownRegion) -> &'static [&'static str] {
    match region {
        TownRegion::Chernarus => &["monument_war1", "statue_general", "misc_fountain", "monument_war2"],
        TownRegion::Livonia => &["monument_enoch1", "monument_enoch2", "statue_enoch1", "misc_calvary1", "misc_fountain"],
        TownRegion::Sakhal => &["monument_workcamp", "statue_general", "misc_fountain_frozen", "monument_war2"],
        TownRegion::ChernarusSakhal => &["monument_war1", "statue_general", "misc_fountain", "monument_war2", "monument_workcamp"],
    }
}

/// The lamp of squares, where the map has one of its own for them.
pub fn square_lamp(region: TownRegion) -> Option<&'static str> {
    (region == TownRegion::Livonia).then(|| path("lamp_decorative"))
}

/// The power pole and the one with a lamp. On all maps of the game the poles that carry wires are
/// `wood4`, `wood5` and `wood6`; `wood1`, the usual one in the villages of Chernarus, stands there
/// without any. Of the others only `wood4` has a lamp.
pub const POLES: [&str; 2] = [r"dz\structures_bliss\industrial\power\power_pole_wood4.p3d", r"dz\structures_bliss\industrial\power\power_pole_wood4_lamp.p3d"];

/// The buildings of a region with their roles and the parts of the place they stand in.
pub fn buildings(region: TownRegion) -> Vec<TownBuilding> {
    use TownRole::*;
    if region == TownRegion::ChernarusSakhal {
        let mut both = buildings(TownRegion::Chernarus);
        for b in buildings(TownRegion::Sakhal) {
            if !both.iter().any(|o| o.role == b.role && o.model.eq_ignore_ascii_case(&b.model)) {
                both.push(b);
            }
        }
        return both;
    }
    const ALL: [bool; 3] = [true; 3];
    const IN: [bool; 3] = [true, true, false];
    const OUT: [bool; 3] = [false, true, true];
    const MIDDLE: [bool; 3] = [true, false, false];
    let mut out = Vec::new();
    let mut add = |folder: &str, names: &[(&str, f32)], role: TownRole, zones: [bool; 3]| {
        out.extend(names.iter().map(|(n, weight)| TownBuilding { prefab: None, group: None, model: format!("{folder}\\{n}.p3d"), role, weight: *weight, zones, roads: role.usual_roads(), front: TownFront::Auto }));
    };
    // Weights are how many of each stand on Chernarus, or for Livonia on Livonia.
    let homes: &[(&str, f32)] = &[("house_1w01", 1.6), ("house_1w02", 1.6), ("house_1w03", 2.2), ("house_1w04", 2.1), ("house_1w05", 0.9), ("house_1w05_yellow", 0.9), ("house_1w06", 1.6), ("house_1w07", 1.4), ("house_1w08", 0.9), ("house_1w08_brown", 0.9), ("house_1w09", 1.0), ("house_1w09_yellow", 1.0), ("house_1w10", 1.1), ("house_1w10_brown", 1.0), ("house_1w11", 2.0)];
    let big: &[(&str, f32)] = &[("house_1w12", 0.4), ("house_1w12_brown", 0.4), ("house_2b01", 1.4), ("house_2b02", 0.4), ("house_2b03", 0.5), ("house_2b04", 0.7), ("house_2w01", 1.6), ("house_2w02", 1.3), ("house_2w03", 0.4), ("house_2w03_brown", 0.4), ("house_2w04", 0.4), ("house_2w04_yellow", 0.4)];
    match region {
        TownRegion::Chernarus => {
            add(HOUSES, homes, Home, OUT);
            add(HOUSES, big, Home, IN);
            add(HOUSES, &[("house_1w09", 0.5), ("house_1w10", 0.5), ("house_1w11", 0.6), ("house_1w03", 0.6)], Home, MIDDLE);
        }
        TownRegion::Livonia => {
            add(HOUSES, homes, Home, OUT);
            add(HOUSES, big, Home, IN);
            add(HOUSES, &[("house_1w10", 0.8), ("house_1w11", 1.0), ("house_1w03", 0.8), ("house_1w04", 0.8)], Home, MIDDLE);
            add(r"dz\structures_bliss\residential\houses", &[("house_1w13_dam", 0.8)], Home, OUT);
        }
        TownRegion::Sakhal | TownRegion::ChernarusSakhal => {
            add(S_HOUSES, &[("house_1w01_red", 1.6), ("house_1w02_blue", 1.6), ("house_1w03_yellow", 2.0), ("house_1w04_yellow", 2.0), ("house_1w06_blue", 1.5), ("house_1w07_green", 1.4), ("house_1w08_blue", 1.4), ("house_1w11_blue", 1.8)], Home, ALL);
            add(S_HOUSES, &[("house_2w01_yellow", 1.5), ("house_2w04_blue", 0.7)], Home, IN);
        }
    }
    if region != TownRegion::Sakhal {
        add(BLOCKS, &[("houseblock_1f1", 1.5), ("houseblock_1f2", 1.2), ("houseblock_1f3", 1.4), ("houseblock_1f4", 1.0)], Terrace, [false, true, false]);
        add(BLOCKS, &[("houseblock_2f1", 1.5), ("houseblock_2f2", 1.5), ("houseblock_2f3", 0.9), ("houseblock_2f4", 1.5), ("houseblock_2f5", 1.6), ("houseblock_2f6", 1.4), ("houseblock_2f7", 0.7), ("houseblock_2f8", 1.0), ("houseblock_1f1", 0.4), ("houseblock_1f3", 0.4)], Terrace, MIDDLE);
        add(BLOCKS, &[("houseblock_3f1", 0.6), ("houseblock_3f2", 0.6)], Terrace, MIDDLE);
        add(BLOCKS, &[("houseblock_1f_corner", 1.0)], TerraceCorner, IN);
        add(BLOCKS, &[("houseblock_2f_corner", 1.6), ("houseblock_3f_corner1", 0.5), ("houseblock_3f_corner2", 0.5)], TerraceCorner, MIDDLE);
        add(FLATS, &[("tenement_small", 1.6), ("tenement_big", 0.5)], Flats, ALL);
    } else {
        add(S_FLATS, &[("tenement_small_brick", 1.0), ("tenement_small_brown", 1.0), ("tenement_small_yellow", 1.0), ("tenement_medium", 0.7)], Flats, ALL);
    }
    add(HOUSES, &[("village_pub", 1.0), ("house_1b01_pub", 1.0)], Pub, IN);
    add(STORES, &[("city_store", 0.4)], Shop, MIDDLE);
    add(STORES, &[("city_stand_news1", 1.0), ("city_stand_news2", 1.0), ("city_stand_grocery", 1.0), ("city_stand_fastfood", 1.0)], Kiosk, IN);
    match region {
        TownRegion::Chernarus => {
            add(STORES, &[("village_store", 1.0)], Shop, IN);
            add(CHURCHES, &[("church1_yellow", 1.0), ("church2_1", 0.7), ("church2_2", 0.7), ("church3", 0.6)], Church, IN);
            add(r"dz\structures\residential\medical", &[("village_healthcare", 1.0), ("city_hospital", 0.7)], Clinic, IN);
            add(r"dz\structures\residential\police", &[("village_policestation", 1.0), ("city_policestation", 0.6)], Police, IN);
        }
        TownRegion::Livonia => {
            add(r"dz\structures_bliss\residential\stores", &[("village_store_enoch", 1.0)], Shop, IN);
            add(L_CULTURE, &[("church4", 1.0), ("church4_white", 1.0), ("church5", 1.0), ("church5_white", 1.0)], Church, IN);
            add(r"dz\structures_bliss\residential\medical", &[("village_healthcare_enoch", 1.0)], Clinic, IN);
            add(r"dz\structures_bliss\residential\police", &[("village_policestation_enoch", 1.0), ("city_policestation_enoch", 0.6)], Police, IN);
        }
        TownRegion::Sakhal | TownRegion::ChernarusSakhal => {
            add(r"dz\structures_sakhal\residential\stores", &[("village_store_east", 1.0)], Shop, IN);
            add(CHURCHES, &[("church2_1", 1.0), ("church2_2", 1.0)], Church, IN);
            add(r"dz\structures_sakhal\residential\medical", &[("village_healthcare_east", 1.0), ("city_hospital_east", 0.7)], Clinic, IN);
            add(r"dz\structures_sakhal\residential\police", &[("village_policestation_east", 1.0)], Police, IN);
        }
    }
    add(r"dz\structures\residential\firedep", &[("city_firestation", 1.0)], FireStation, IN);
    if region == TownRegion::Sakhal {
        add(r"dz\structures_sakhal\residential\schools", &[("city_school_east", 1.0)], School, IN);
    } else {
        add(r"dz\structures\residential\schools", &[("city_school", 1.0)], School, IN);
    }
    add(r"dz\structures\residential\offices", &[("office_municipal1", 1.0), ("office_municipal2", 1.0), ("office1", 0.5), ("office2", 0.5)], Office, IN);
    if region == TownRegion::Livonia {
        add(r"dz\structures_bliss\specific\fuelstation", &[("fuelstation_build_enoch", 1.0)], PetrolStation, ALL);
    } else {
        add(r"dz\structures\specific\fuelstation", &[("fuelstation_build", 1.0)], PetrolStation, ALL);
    }
    add(r"dz\structures\industrial\garages", &[("garage_row_small", 1.0), ("garage_row_big", 0.3)], Garage, OUT);
    add(r"dz\structures\industrial\houses", &[("factory_lathes", 1.1), ("factory_small", 0.7), ("repair_center", 0.6), ("workshop1", 0.4), ("workshop2", 0.4), ("workshop3", 0.4), ("workshop4", 0.4), ("workshop5", 0.4)], Works, OUT);
    add(r"dz\structures\industrial\cementworks", &[("cementworks_hall2_grey", 0.7), ("cementworks_hall2_brick", 0.7), ("cementworks_hall1", 0.6)], Works, OUT);
    add(r"dz\structures\industrial\garages", &[("garage_big", 1.0), ("garage_office", 0.5)], Works, OUT);
    add(r"dz\structures\industrial\sheds", &[("shed_closed", 1.2)], Works, OUT);
    if region == TownRegion::Livonia {
        add(r"dz\structures_bliss\industrial\sheds", &[("shed_closed2", 1.0), ("shed_open_big_complete", 0.8), ("shed_open_small_complete", 0.7)], Works, OUT);
    }
    add(FARMS, &[("barn_brick1", 0.8), ("barn_brick2", 1.4), ("barn_wood2", 1.2), ("barn_wood1", 0.6), ("farm_cowsheda", 0.8), ("farm_cowshedb", 0.9), ("farm_cowshedc", 0.7)], Farm, OUT);
    out
}

/// A fence with the gates that go with it.
fn fence(folder: &str, model: &str, weight: f32, street: bool, gate: &str) -> TownFence {
    // The game has gates for cars only of wire mesh, green and red; its maps use them in wooden
    // fences too.
    let big = match model {
        "wall_fen4_4" => "wall_gate_fen4",
        "wall_tin6_1_4" => "wall_gate_tin6_1",
        _ if model.contains("feng") || model.contains("cbrk") || model.contains("cnc") || model.contains("fen1") || model.contains("green") => "wall_gate_feng_big",
        _ => "wall_gate_fenr_big",
    };
    let part = |name: &str| match name {
        "" => String::new(),
        "wall_gate_fen4" | "wall_gate_tin6_1" => format!("{L_WALLS}\\{name}.p3d"),
        "wall_gate_village_green" | "wall_gate_village_red" => format!("{S_WALLS}\\{name}.p3d"),
        _ => format!("{WALLS}\\{name}.p3d"),
    };
    TownFence { model: format!("{folder}\\{model}.p3d"), weight, street, gate: part(gate), wide_gate: part(big) }
}

/// The fences round shops, hospitals and stations: wire mesh, brick and concrete, as round the
/// big ones on the game's maps and on those of players.
pub fn service_fences(region: TownRegion) -> Vec<TownFence> {
    let mut out = vec![fence(WALLS, "wall_fen1_5", 1.0, true, "wall_gate_feng"), fence(WALLS, "wall_cbrk_5", 0.8, true, "wall_gate_feng"), fence(WALLS, "wall_feng_3", 0.6, true, "wall_gate_feng")];
    out.push(match region {
        TownRegion::Livonia => fence(L_WALLS, "wall_indcnc4_4", 0.8, false, ""),
        _ => fence(WALLS, "wall_indcnc_4", 0.6, false, ""),
    });
    out
}

/// The fences round plots, by how much of them runs near homes.
pub fn fences(region: TownRegion) -> Vec<TownFence> {
    let f = fence;
    let mut out = vec![
        f(WALLS, "wall_wood2_5", 1.3, true, "wall_gate_wood2"),
        f(WALLS, "wall_wood1_5", 1.2, true, "wall_gate_wood1"),
        f(WALLS, "wall_vilvar2_4", 1.4, true, "wall_gate_village"),
        f(WALLS, "wall_woodvil_4", 0.8, true, "wall_gate_village"),
        f(WALLS, "wall_wood1d_5", 0.5, false, "wall_gate_wood1"),
        f(WALLS, "wall_fenr_3", 0.35, true, "wall_gate_fenr"),
        f(WALLS, "wall_feng_3", 0.35, true, "wall_gate_feng"),
    ];
    if region == TownRegion::Livonia {
        out.extend([f(L_WALLS, "wall_fen4_4", 0.6, false, ""), f(L_WALLS, "wall_fen7_4", 0.7, true, "wall_gate_village"), f(L_WALLS, "wall_fen5_5", 0.4, false, ""), f(L_WALLS, "wall_tin6_1_4", 0.4, false, ""), f(WALLS, "wall_cbrk_5", 0.4, false, "")]);
        return out;
    }
    out.push(f(WALLS, "wall_fen1_5", 0.7, false, ""));
    if region != TownRegion::Sakhal {
        out.extend([f(WALLS, "wall_vilvar1_6", 0.8, true, "wall_gate_village"), f(WALLS, "wall_cbrk_5", 0.3, false, "")]);
    }
    if region != TownRegion::Chernarus {
        out.extend([
            f(S_WALLS, "wall_vilvar2_green_4", 0.7, true, "wall_gate_village_green"), f(S_WALLS, "wall_vilvar2_red_4", 0.5, true, "wall_gate_village_red"),
            f(S_WALLS, "wall_tin7_blue_4", 0.3, false, ""), f(S_WALLS, "wall_tin7_green_4", 0.3, false, ""), f(S_WALLS, "wall_tin7_red_4", 0.2, false, ""), f(WALLS, "wall_tin_5", 0.5, false, ""),
        ]);
    }
    out
}
