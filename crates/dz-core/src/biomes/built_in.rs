//! The biomes the program comes with. The mixes of Chernarus and Livonia follow the plants
//! counted in their worlds (see the module above).
use crate::ponds::PondStyle;
use crate::satgen::SatGenStyle;
use super::{BeachStyle, Biome, BiomeForest, BiomeStones, BiomeSurface, StonePlace, SurfaceRef};
use crate::analysis::Conditions;
use crate::gen::ScatterRule;
use crate::landscape::CliffGen;
use crate::library::ObjectSet;

type Words = &'static [&'static [&'static str]];

fn surface(role: &str, material: &str, words: Words) -> SurfaceRef {
    SurfaceRef { role: role.into(), layer: String::new(), material: material.into(), keywords: words.iter().map(|g| g.iter().map(|k| k.to_string()).collect()).collect() }
}

/// A rule over heights (above the sea) and slopes, in blotches of `noise` metres over `coverage`.
fn rule(s: SurfaceRef, height: [f32; 2], slope: [f32; 2], noise: f32, coverage: f32) -> BiomeSurface {
    BiomeSurface { surface: s, min_height: height[0], max_height: height[1], min_slope: slope[0], max_slope: slope[1], noise_scale: noise, coverage, ..Default::default() }
}

const ALL: [f32; 2] = [-1000.0, 9000.0];
const ANY: [f32; 2] = [0.0, 90.0];

impl BiomeSurface {
    fn without_forest(mut self) -> Self {
        self.without_forest = true;
        self
    }
    fn when(mut self, conditions: Conditions) -> Self {
        self.conditions = conditions;
        self
    }
    /// Left out when the project has no surface for it, instead of a stand-in.
    fn distinct(mut self) -> Self {
        self.distinct = true;
        self
    }
}

fn hollow(from: f32, edge_noise: f32) -> Conditions {
    Conditions { hollow: Some([from, 100.0]), edge_noise, ..Default::default() }
}
fn crest(from: f32, edge_noise: f32) -> Conditions {
    Conditions { hollow: Some([-100.0, -from]), edge_noise, ..Default::default() }
}
fn wet(from: f32, edge_noise: f32) -> Conditions {
    Conditions { wetness: Some([from, 1.0]), edge_noise, ..Default::default() }
}
fn dry(to: f32) -> Conditions {
    Conditions { wetness: Some([0.0, to]), edge_noise: 14.0, ..Default::default() }
}
fn near_water(metres: f32, edge_noise: f32) -> Conditions {
    Conditions { water_dist: Some([0.0, metres]), edge_noise, ..Default::default() }
}
fn near_road(metres: f32, edge_noise: f32) -> Conditions {
    Conditions { road_dist: Some([0.0, metres]), edge_noise, ..Default::default() }
}

fn plants(list: &[(&str, f32)], end: &str) -> Vec<(String, f32)> {
    list.iter().map(|(m, w)| (format!("{m}{end}"), *w)).collect()
}

/// A forest covering `cover` of the biome with `density` plants a hectare.
fn forest(name: &str, cover: f32, density: f32, plants: Vec<(String, f32)>, floor: SurfaceRef) -> BiomeForest {
    BiomeForest { name: name.into(), plants, density, cover, floor, ..Default::default() }
}

impl BiomeForest {
    /// Scrub and groves in the open: no bushes along the edge.
    fn open(mut self) -> Self {
        self.edge = false;
        self
    }
    fn on(mut self, conditions: Conditions) -> Self {
        self.conditions = conditions;
        self
    }
    fn heights(mut self, from: f32, to: f32) -> Self {
        (self.min_height, self.max_height) = (from, to);
        self
    }
}

fn cliffs(folder: &str, models: &[&str], min_slope: f32, density: f32, min_distance: f32) -> Option<CliffGen> {
    let (slope_align, random_tilt) = match folder {
        "rocks_bliss" => (0.45, 6.0),
        "rocks_sakhal" => (0.70, 8.0),
        _ => (0.65, 8.0),
    };
    Some(CliffGen {
        objects: ObjectSet { models: models.iter().map(|m| (format!("dz\\{folder}\\{m}.p3d"), 1.0)).collect(), scale_min: 0.7, scale_max: 1.25, align: false, ..Default::default() },
        min_slope,
        density,
        min_distance,
        sink: 0.55,
        slope_align,
        random_tilt,
        ..Default::default()
    })
}

/// `density` stones a hectare. Stones with moss or snow on top stay upright, matching Livonia
/// and Sakhal.
fn stones(folder: &str, models: &[(&str, f32)], density: f32, place: StonePlace) -> BiomeStones {
    let keep_upright = models.iter().any(|(m, _)| m.contains("_moss") || m.contains("_snow"));
    BiomeStones {
        rule: ScatterRule { models: models.iter().map(|(m, w)| (format!("dz\\{folder}\\{m}.p3d"), *w)).collect(), density, min_distance: 4.0, max_slope: 30.0, min_height: 0.5, scale_min: 0.7, scale_max: 1.3, align_to_slope: !keep_upright, ..Default::default() },
        place,
    }
}

const GRASS_CP: Words = &[&["cp_grass.", "grass1", "grass_green"], &["grass", "meadow"]];
const ROCK_WORDS: Words = &[&["rock", "stone", "stony", "cliff"]];
const SNOW_WORDS: Words = &[&["sakhal_snow.", "snow"], &["ice"]];

fn chernarus() -> Biome {
    let conifer = || surface("Conifer forest floor", r"dz\surfaces\data\terrain\cp_conifer_common1.rvmat", &[&["conifer", "forest_con", "spruce", "pine"], &["forest", "moss"]]);
    let broadleaf = || surface("Forest floor", r"dz\surfaces\data\terrain\cp_broadleaf_dense1.rvmat", &[&["broadleaf", "forest_dec", "birch"], &["forest"]]);
    Biome {
        name: "Central Europe (Chernarus)".into(),
        summary: "Temperate meadows, mixed woods, wet hollows, cliffs and gravel verges".into(),
        color: [104, 148, 62],
        temperature: [6.0, 12.0],
        moisture: [0.4, 0.7],
        surfaces: vec![
            rule(surface("Grass", r"dz\surfaces\data\terrain\cp_grass.rvmat", GRASS_CP), ALL, ANY, 0.0, 1.0),
            rule(broadleaf(), [12.0, 9000.0], [8.0, 32.0], 220.0, 0.45).without_forest(),
            rule(conifer(), [2.0, 9000.0], [0.0, 30.0], 0.0, 1.0)
                .when(Conditions { hollow: Some([0.5, 100.0]), wetness: Some([0.35, 1.0]), edge_noise: 15.0, ..Default::default() }).without_forest(),
            rule(surface("Rock", r"dz\surfaces\data\terrain\cp_rock.rvmat", ROCK_WORDS), ALL, [32.0, 90.0], 0.0, 1.0),
            rule(surface("Shore", r"dz\surfaces\data\terrain\cp_gravel.rvmat", &[&["gravel", "beach", "sand"], &["stone", "rock"]]), [-1000.0, 1.8], ANY, 0.0, 1.0),
            rule(surface("Road verge", r"dz\surfaces\data\terrain\cp_gravel.rvmat", &[&["gravel"], &["dirt", "soil"]]), [0.5, 9000.0], [0.0, 45.0], 0.0, 1.0).when(near_road(5.0, 2.0)),
        ],
        forests: vec![
            forest("Spruce forest", 0.24, 230.0, plants(&[
                ("t_PiceaAbies_3f", 67.0), ("t_PiceaAbies_1f", 21.0), ("t_PiceaAbies_1sb", 14.0), ("t_PiceaAbies_1s", 14.0), ("t_PiceaAbies_2s", 11.0), ("t_PiceaAbies_2fb", 9.0), ("t_PiceaAbies_2sb", 8.0), ("t_PiceaAbies_2f", 7.0), ("t_piceaabies_2d", 4.0), ("t_piceaabies_3d", 2.5),
                ("b_PiceaAbies_1f", 14.0), ("b_PiceaAbies_1fb", 14.0), ("d_piceaabies_stump", 3.0), ("d_piceaabies_stumpb", 2.0), ("d_piceaabies_fallenc", 2.0), ("d_piceaabies_fallenb", 2.0),
            ], ""), conifer()),
            forest("Beech forest", 0.08, 195.0, plants(&[
                ("t_FagusSylvatica_2sb", 13.4), ("t_FagusSylvatica_2f", 12.4), ("t_FagusSylvatica_3f", 10.1), ("t_FagusSylvatica_1fd", 9.2), ("t_FagusSylvatica_1fc", 9.1), ("t_FagusSylvatica_2fc", 7.4), ("t_FagusSylvatica_1s", 6.5), ("t_FagusSylvatica_1f", 6.5), ("t_FagusSylvatica_1fe", 6.3), ("t_FagusSylvatica_2fb", 4.7), ("t_PiceaAbies_3f", 4.2),
                ("b_prunusSpinosa_2s", 7.1), ("b_prunusSpinosa_1s", 7.1), ("b_crataegusLaevigata_2s", 6.4), ("b_FagusSylvatica_1f", 5.4), ("b_crataegusLaevigata_1s", 3.9), ("d_FagusSylvatica_fallen", 1.0), ("d_FagusSylvatica_stump", 1.0),
            ], ""), broadleaf()),
            forest("Mixed forest", 0.07, 182.0, plants(&[
                ("t_PiceaAbies_3f", 15.0), ("t_FagusSylvatica_2sb", 8.1), ("t_quercusRobur_1fc", 4.7), ("t_PiceaAbies_1f", 4.5), ("t_FagusSylvatica_2f", 4.1), ("t_FagusSylvatica_1s", 4.1), ("t_FagusSylvatica_1fc", 4.1), ("t_FagusSylvatica_3f", 3.5), ("t_quercusRobur_1fd", 3.4), ("t_quercusRobur_2s", 3.4), ("t_quercusRobur_2sb", 3.3), ("t_PiceaAbies_2s", 3.3), ("t_BetulaPendula_2f", 3.0), ("t_BetulaPendula_3f", 3.0),
                ("b_prunusSpinosa_2s", 6.2), ("b_prunusSpinosa_1s", 6.1), ("b_crataegusLaevigata_2s", 5.4), ("b_crataegusLaevigata_1s", 3.4),
            ], ""), broadleaf()),
            forest("Birch grove", 0.03, 177.0, plants(&[
                ("t_BetulaPendula_2fb", 27.8), ("t_BetulaPendula_3f", 20.8), ("t_BetulaPendula_1f", 9.9), ("t_BetulaPendula_1fb", 9.4), ("t_BetulaPendula_3fc", 8.1), ("t_BetulaPendula_2f", 7.8), ("t_BetulaPendula_2s", 7.6), ("t_BetulaPendula_3fb", 5.9), ("t_BetulaPendula_2fc", 5.6), ("t_BetulaPendula_1s", 5.3), ("t_BetulaPendula_3s", 4.7), ("t_PiceaAbies_3f", 7.5),
                ("b_PiceaAbies_1f", 7.3), ("b_PiceaAbies_1fb", 7.3), ("b_BetulaPendula_1f", 4.6), ("b_prunusSpinosa_2s", 3.8),
            ], ""), broadleaf()),
            forest("Oak forest", 0.03, 205.0, plants(&[
                ("t_quercusRobur_1fc", 13.9), ("t_quercusRobur_1fd", 10.8), ("t_quercusRobur_3f", 10.4), ("t_quercusRobur_2fc", 10.0), ("t_quercusRobur_2f", 9.1), ("t_quercusRobur_2fb", 6.7), ("t_quercusRobur_2sb", 6.5), ("t_FagusSylvatica_2sb", 6.0), ("t_quercusRobur_1f", 5.7), ("t_quercusRobur_1fb", 5.7), ("t_quercusRobur_2s", 5.4), ("t_quercusRobur_1s", 4.9),
                ("b_prunusSpinosa_1s", 7.1), ("b_prunusSpinosa_2s", 6.7), ("b_crataegusLaevigata_2s", 6.6), ("b_quercusRobur_1f", 5.1),
            ], ""), broadleaf()),
            forest("Larch forest", 0.02, 222.0, plants(&[
                ("t_LarixDecidua_2f", 49.3), ("t_LarixDecidua_3f", 26.0), ("t_LarixDecidua_1s", 25.6), ("t_LarixDecidua_3fb", 19.3), ("t_LarixDecidua_2s", 15.5), ("t_LarixDecidua_1f", 10.9), ("t_LarixDecidua_2fb", 7.2), ("t_PiceaAbies_3f", 21.0), ("t_PiceaAbies_1f", 6.5), ("t_PiceaAbies_1s", 4.9),
                ("b_PiceaAbies_1f", 4.4), ("b_PiceaAbies_1fb", 4.3),
            ], ""), conifer()),
            forest("Pine forest", 0.02, 212.0, plants(&[
                ("t_PinusSylvestris_3f", 25.9), ("t_PinusSylvestris_2f", 23.1), ("t_PinusSylvestris_1f", 21.6), ("t_PinusSylvestris_1s", 17.8), ("t_PinusSylvestris_2sb", 16.6), ("t_PinusSylvestris_2s", 13.6), ("t_PinusSylvestris_2fb", 8.2), ("t_PinusSylvestris_3fb", 7.1), ("t_PiceaAbies_3f", 10.7),
                ("b_betulaHumilis_1s", 4.7), ("b_prunusSpinosa_1s", 3.2), ("d_PinusSylvestris_stumpb", 3.0),
            ], ""), conifer()),
        ],
        edge: plants(&[("b_prunusSpinosa_2s", 3.0), ("b_prunusSpinosa_1s", 3.0), ("b_crataegusLaevigata_2s", 2.5), ("b_crataegusLaevigata_1s", 1.5), ("b_corylusAvellana_2s", 1.5), ("b_rosaCanina_2s", 1.0), ("t_FagusSylvatica_1s", 0.7)], ""),
        edge_density: 160.0,
        sat_style: Some(SatGenStyle::Chernarus),
        dry_grass: None,
        ponds: Some(1.0),
        pond_style: Some(PondStyle::ChernarusPond),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Chernarus,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks", &["rock_wallh1", "rock_spike1", "rock_monolith1", "rock_apart1", "rock_apart2", "rock_wallh2", "rock_wallh3"], 30.0, 12.0, 20.0),
        stones: vec![stones("rocks", &[("stone5", 14.7), ("stone4", 8.0), ("stones_erosion", 3.2), ("stone3", 1.0), ("stone1", 0.4), ("stone2", 0.3)], 1.6, StonePlace::Anywhere)],
    }
}

fn livonia() -> Biome {
    let conifer = || surface("Conifer forest floor", r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat", &[&["forest_con", "conifer"], &["forest", "moss"]]);
    let deciduous = || surface("Deciduous forest", r"dz\surfaces_bliss\data\terrain\en_forest_dec.rvmat", &[&["forest_dec", "broadleaf", "birch"], &["forest"]]);
    Biome {
        name: "Summer countryside (Livonia)".into(),
        summary: "Lush grass, wildflower meadows, stubble fields and damp conifer hollows".into(),
        color: [150, 190, 70],
        temperature: [9.0, 15.0],
        moisture: [0.5, 0.78],
        surfaces: vec![
            rule(surface("Grass", r"dz\surfaces_bliss\data\terrain\en_grass1.rvmat", &[&["en_grass1", "grass1", "grass_green"], &["grass", "meadow"]]), ALL, ANY, 0.0, 1.0),
            rule(deciduous(), [8.0, 9000.0], [5.0, 30.0], 240.0, 0.40).without_forest(),
            rule(conifer(), [1.0, 9000.0], [0.0, 30.0], 0.0, 1.0).when(wet(0.30, 18.0)).without_forest(),
            rule(surface("Rock", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", &[&["stones", "rock", "stone", "cliff"]]), ALL, [32.0, 90.0], 0.0, 1.0),
            rule(surface("Shore", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", &[&["stones", "gravel", "beach", "sand"], &["stone"]]), [-1000.0, 1.5], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Spruce forest", 0.28, 225.0, plants(&[
                ("t_PiceaAbies_3f_summer", 33.4), ("t_PiceaAbies_2f_summer", 20.2), ("t_PiceaAbies_1s_summer", 18.8), ("t_PiceaAbies_1f_summer", 16.0), ("t_PiceaAbies_2fb_summer", 11.2), ("t_PiceaAbies_2s_summer", 7.1), ("t_LarixDecidua_3f_summer", 5.1), ("t_LarixDecidua_3fb_summer", 5.0), ("t_LarixDecidua_1s_summer", 5.0), ("t_LarixDecidua_2f_summer", 4.3),
                ("b_PiceaAbies_1f_summer", 18.0), ("b_rosaCanina_2s_summer", 6.5), ("b_corylusHeterophylla_1s_summer", 5.6), ("b_betulaNana_1s_summer", 5.3), ("d_piceaabies_fallend", 9.0), ("d_piceaabies_stumpc", 7.5),
            ], ""), conifer()),
            forest("Beech forest", 0.09, 228.0, plants(&[
                ("t_FagusSylvatica_3fb_summer", 20.0), ("t_FagusSylvatica_1fb_summer", 18.6), ("t_FagusSylvaticaE_3f_summer", 17.6), ("t_FagusSylvatica_1f_summer", 13.5), ("t_BetulaPendulaE_1s_summer", 13.3), ("t_BetulaPendulaE_2s_summer", 7.6), ("t_FagusSylvatica_3f_summer", 7.3), ("t_FagusSylvatica_2sb_summer", 7.0), ("t_BetulaPendulaE_2w_summer", 6.2), ("t_FagusSylvatica_3s_summer", 6.1), ("t_FagusSylvatica_2s_summer", 4.8),
                ("b_corylusHeterophylla_1s_summer", 23.4), ("b_betulaNana_1s_summer", 17.4), ("b_rosaCanina_2s_summer", 9.5), ("b_FagusSylvatica_1f_summer", 9.0), ("b_corylusHeterophylla_2s_summer", 8.1),
            ], ""), deciduous()),
            forest("Mixed forest", 0.07, 212.0, plants(&[
                ("t_PiceaAbies_3f_summer", 16.8), ("t_PiceaAbies_2f_summer", 9.5), ("t_FagusSylvaticaE_3f_summer", 8.4), ("t_PiceaAbies_1s_summer", 8.1), ("t_BetulaPendulaE_1s_summer", 7.2), ("t_LarixDecidua_3fb_summer", 7.1), ("t_PiceaAbies_1f_summer", 7.0), ("t_LarixDecidua_3f_summer", 6.9), ("t_LarixDecidua_1s_summer", 5.7), ("t_LarixDecidua_2fb_summer", 4.9),
                ("b_PiceaAbies_1f_summer", 12.4), ("b_corylusHeterophylla_1s_summer", 11.6), ("b_betulaNana_1s_summer", 11.5), ("b_rosaCanina_2s_summer", 7.8), ("d_piceaabies_stumpc", 5.7),
            ], ""), deciduous()),
            forest("Larch forest", 0.03, 218.0, plants(&[
                ("t_LarixDecidua_3fb_summer", 17.3), ("t_LarixDecidua_3f_summer", 17.3), ("t_PiceaAbies_3f_summer", 17.6), ("t_LarixDecidua_1s_summer", 14.0), ("t_LarixDecidua_2f_summer", 12.7), ("t_LarixDecidua_2fb_summer", 12.4), ("t_LarixDecidua_1f_summer", 12.4), ("t_PiceaAbies_1f_summer", 10.4),
                ("b_PiceaAbies_1f_summer", 17.6), ("d_piceaabies_fallend", 10.7),
            ], ""), conifer()),
        ],
        edge: plants(&[("b_corylusHeterophylla_1s_summer", 3.0), ("b_betulaNana_1s_summer", 2.5), ("b_rosaCanina_2s_summer", 2.5), ("b_sambucusNigra_1s_summer", 1.5), ("b_caraganaArborescens_2s_summer", 1.0), ("t_BetulaPendulaE_1s_summer", 0.8)], ""),
        edge_density: 190.0,
        sat_style: Some(SatGenStyle::Livonia),
        dry_grass: None,
        ponds: Some(1.3),
        pond_style: Some(PondStyle::LivoniaPond),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Livonia,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_bliss", &["rock_wallh4", "rock_wallh5", "rock_wallh6"], 26.0, 12.0, 22.0),
        stones: vec![
            stones("rocks_bliss", &[("stone7_moss", 8.4), ("stone6_moss", 8.3), ("stone8_moss", 6.6), ("stone9_moss", 0.7), ("stone10_moss", 0.6)], 20.0, StonePlace::Forest),
            stones("rocks_bliss", &[("stone7", 2.0), ("stone6", 1.4), ("stone8", 1.1), ("stone9", 0.4), ("stone10", 0.3)], 0.6, StonePlace::Open),
        ],
    }
}

/// Spruces of Sakhal: `_winter` with snow, `_frozen` with rime, `_dark` without. The frozen
/// ones have no dead trees.
fn northern_spruce(end: &str) -> Vec<(String, f32)> {
    let mut v = plants(&[("t_PiceaAbies_2f", 40.0), ("t_PiceaAbies_2fb", 34.0), ("t_PiceaAbies_1f", 22.0), ("t_PiceaAbies_2s", 16.0), ("t_PiceaAbies_2sb", 14.0), ("t_PiceaAbies_1s", 16.0), ("t_PiceaAbies_1sb", 15.0), ("b_PiceaAbies_1f", 14.0), ("b_PiceaAbies_1fb", 14.0)], end);
    if end != "_frozen" {
        v.extend(plants(&[("t_piceaabies_3d", 4.0), ("t_piceaabies_2d", 4.0), ("d_piceaabies_stump", 3.0), ("d_piceaabies_fallenb", 2.0), ("d_piceaabies_fallenc", 2.0)], end));
    }
    v
}

fn winter_birch() -> Vec<(String, f32)> {
    plants(&[("t_BetulaPendula_2fb", 27.0), ("t_BetulaPendula_3f", 21.0), ("t_BetulaPendula_1f", 10.0), ("t_BetulaPendula_3fc", 8.0), ("t_BetulaPendula_2f", 8.0), ("t_BetulaPendula_2s", 8.0), ("t_BetulaPendula_1s", 6.0), ("t_PiceaAbies_2f", 7.0), ("b_BetulaPendula_1f", 6.0), ("b_betulaHumilis_1s", 6.0), ("b_PiceaAbies_1f", 5.0)], "_winter")
}

fn snowy_floor() -> SurfaceRef {
    surface("Snowy forest", r"dz\surfaces_sakhal\data\terrain\sakhal_snow_forest.rvmat", &[&["snow_forest", "forest_spruce", "forest_con", "conifer"], &["forest"]])
}

/// The belts of Kamchatka: some spruce low down, birch up to the edge of the forest, dwarf
/// thickets (pine and alder there, low spruces here) above it, then bare volcanic ground.
fn sakhal() -> Biome {
    let volcanic = || surface("Rock", r"dz\surfaces_sakhal\data\terrain\sakhal_volcanic_red.rvmat", &[&["volcanic_red", "volcanic", "rock", "stone", "gravel"]]);
    Biome {
        name: "Arctic and volcanic (Sakhal)".into(),
        summary: "Snow cover, snowy spruce woods, tundra lows, volcanic slopes and dark beaches".into(),
        color: [150, 128, 168],
        temperature: [-7.0, 1.0],
        moisture: [0.5, 0.85],
        surfaces: vec![
            rule(surface("Snow", r"dz\surfaces_sakhal\data\terrain\sakhal_snow.rvmat", SNOW_WORDS), ALL, ANY, 0.0, 1.0),
            rule(volcanic(), [230.0, 9000.0], ANY, 170.0, 0.4),
            rule(snowy_floor(), [5.0, 250.0], [0.0, 28.0], 220.0, 0.45).without_forest(),
            rule(surface("Tundra grass", r"dz\surfaces_sakhal\data\terrain\sakhal_grass_brown.rvmat", &[&["grass_brown", "grass_green", "grass", "moss"]]), [2.0, 50.0], [0.0, 20.0], 180.0, 0.40),
            rule(volcanic(), ALL, [24.0, 90.0], 0.0, 1.0),
            rule(surface("Beach", r"dz\surfaces_sakhal\data\terrain\sakhal_beach.rvmat", &[&["sakhal_beach", "beach", "gravel", "sand"], &["stone"]]), [-1000.0, 2.5], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Snowy spruce forest", 0.13, 210.0, northern_spruce("_winter"), snowy_floor()).heights(1.0, 170.0),
            forest("Snowy birch grove", 0.27, 170.0, winter_birch(), snowy_floor()).heights(1.0, 240.0),
            forest("Dwarf spruces", 0.40, 200.0, plants(&[("b_PiceaAbies_1f_winter", 5.0), ("b_PiceaAbies_1fb_winter", 4.0), ("b_betulaHumilis_1s_winter", 3.0)], ""), SurfaceRef::default()).open().heights(190.0, 330.0),
            forest("Tundra scrub", 0.15, 120.0, plants(&[("b_betulaNana_1s_winter", 4.0), ("b_betulaHumilis_1s_winter", 3.0), ("b_caraganaArborescens_2s_winter", 1.0), ("b_PiceaAbies_1f_winter", 1.5), ("t_BetulaPendula_1s_winter", 0.6)], ""), SurfaceRef::default()).open(),
        ],
        edge: plants(&[("b_betulaNana_1s_winter", 3.0), ("b_betulaHumilis_1s_winter", 3.0), ("b_BetulaPendula_1f_winter", 1.5), ("b_PiceaAbies_1f_winter", 1.5)], ""),
        edge_density: 130.0,
        sat_style: Some(SatGenStyle::Sakhal),
        dry_grass: None,
        ponds: Some(0.7),
        pond_style: Some(PondStyle::SakhalIce),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Sakhal,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_sakhal", &["rock_wallh7_long", "rock_wallh7_round", "rock_wallh7_tall", "rock_monolith5", "rock_spike4", "rock_lava_boulder1", "rock_lava_boulder2"], 30.0, 8.0, 22.0),
        stones: vec![stones("rocks_sakhal", &[("stone14_lava", 3.0), ("stone15_lava", 3.0), ("stones_lava_cluster1", 1.5), ("stones_lava_cluster2", 1.5), ("rock_lava_boulder3", 0.2), ("rock_lava_boulder4", 0.2), ("stone11", 1.0), ("stone12", 1.0)], 2.0, StonePlace::Anywhere)],
    }
}

fn desert() -> Biome {
    Biome {
        name: "Desert and steppe (Takistan)".into(),
        summary: "Desert sand, windswept dunes, rocky canyons and green oases near water".into(),
        color: [218, 142, 76],
        temperature: [18.0, 30.0],
        moisture: [0.0, 0.2],
        surfaces: vec![
            rule(surface("Desert", r"dz\surfaces_takistan\data\terrain\nasdara_desert.rvmat", &[&["desert", "sand"], &["stubble", "soil", "dirt"]]), ALL, ANY, 0.0, 1.0),
            rule(surface("Dry grass", r"dz\surfaces_takistan\data\terrain\nasdara_grass_dry.rvmat", &[&["grass_dry", "stubble", "grass_brown", "grass2"], &["grass"]]), [1.0, 9000.0], [0.0, 22.0], 0.0, 1.0).when(hollow(0.9, 20.0)),
            rule(surface("Oasis", r"dz\surfaces_takistan\data\terrain\nasdara_grass_green.rvmat", &[&["grass_green", "grass1", "mud"], &["grass", "soil"]]), [0.2, 9000.0], [0.0, 25.0], 0.0, 1.0).when(near_water(18.0, 6.0)),
            rule(surface("Rock", r"dz\surfaces_takistan\data\terrain\nasdara_stony.rvmat", &[&["stony", "rock", "stone", "cliff"]]), ALL, [28.0, 90.0], 0.0, 1.0),
        ],
        forests: vec![
            forest("Palm oasis", 0.45, 110.0, plants(&[("t_PhoenixRupicola_3s", 4.0), ("t_PhoenixRupicola_1s", 3.0), ("t_Populus_2s", 1.5), ("t_Populus_2sb", 1.5), ("b_NeriumOleander_1s", 1.0)], ""), SurfaceRef::default()).open().on(near_water(55.0, 15.0)),
            forest("Desert scrub", 0.09, 34.0, plants(&[("b_PeganumHarmala_1s", 4.0), ("b_PeganumHarmala_2s", 2.5), ("b_PeganumHarmala_2sb", 2.0)], ""), SurfaceRef::default()).open(),
        ],
        edge: Vec::new(),
        edge_density: 0.0,
        sat_style: None,
        dry_grass: None,
        ponds: Some(0.05),
        pond_style: Some(PondStyle::Takistan),
        streams: Some(0.0),
        wetlands: None,
        beach_style: BeachStyle::Takistan,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_takistan", &["rock_sand_monolith1", "rock_sand_monolith2", "rock_sand_monolith3", "rock_sand_monolith4", "rock_sand_spike1", "rock_sand_wallh1", "rock_sand_wallh2", "rock_sand_wallh3", "rock_sand_apart1"], 28.0, 10.0, 20.0),
        stones: vec![stones("rocks_takistan", &[("stone5_sand", 10.0), ("stone4_sand", 7.0), ("stone3_sand", 4.0), ("stones_sand_erosion", 4.0), ("stone1_sand", 1.0), ("stone2_sand", 1.0), ("rock_sand_apart2", 0.15)], 2.6, StonePlace::Anywhere)],
    }
}

/// The belts of the Alps and the Tatras, pressed into the few hundred metres a map has: beech
/// with spruce, then spruce and larch, dwarf thickets (low spruces, as the game has no mountain
/// pine), grass above the forest, and rock and snow at the top.
fn alpine() -> Biome {
    let rock = || surface("Rock", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", &[&["stones", "rock", "stone", "cliff", "gravel"]]);
    let beech_floor = || surface("Forest floor", r"dz\surfaces_bliss\data\terrain\en_forest_dec.rvmat", &[&["forest_dec", "broadleaf", "birch"], &["forest"]]);
    let floor = || surface("Mountain forest", r"dz\surfaces_bliss\data\terrain\en_forest_con.rvmat", &[&["forest_con", "conifer", "forest_spruce", "moss"], &["forest"]]);
    Biome {
        name: "Alpine mountains".into(),
        summary: "Valley grass, timberline conifers, rocky scree and high-altitude snow".into(),
        color: [108, 140, 150],
        temperature: [1.0, 7.0],
        moisture: [0.3, 0.6],
        surfaces: vec![
            rule(surface("Valley grass", r"dz\surfaces_bliss\data\terrain\en_grass1.rvmat", &[&["grass1", "grass_green", "grass", "meadow"]]), ALL, ANY, 0.0, 1.0),
            rule(floor(), [40.0, 210.0], [8.0, 32.0], 200.0, 0.55).without_forest(),
            rule(surface("Alpine grass", r"dz\surfaces_bliss\data\terrain\en_grass2.rvmat", &[&["grass2", "grass_dry", "grass_tall"]]), [215.0, 9000.0], [0.0, 90.0], 0.0, 1.0).distinct(),
            rule(rock(), [270.0, 9000.0], ANY, 120.0, 0.4),
            rule(rock(), ALL, [28.0, 90.0], 0.0, 1.0),
            rule(surface("Snow", r"dz\surfaces_sakhal\data\terrain\sakhal_snow.rvmat", &[&["snow", "ice"]]), [330.0, 9000.0], [0.0, 42.0], 180.0, 0.75),
            rule(surface("Shore", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", &[&["stones", "gravel", "sand", "beach"], &["stone", "rock"]]), ALL, [0.0, 40.0], 0.0, 1.0).when(near_water(6.0, 3.0)),
        ],
        forests: vec![
            forest("Beech forest", 0.34, 200.0, plants(&[("t_FagusSylvatica_2sb", 13.0), ("t_FagusSylvatica_2f", 12.0), ("t_FagusSylvatica_3f", 10.0), ("t_FagusSylvatica_1fd", 9.0), ("t_FagusSylvatica_1fc", 9.0), ("t_FagusSylvatica_2fc", 7.0), ("t_FagusSylvatica_1s", 6.0), ("t_FagusSylvatica_1f", 6.0), ("t_PiceaAbies_3f", 12.0), ("t_PiceaAbies_1f", 5.0), ("b_FagusSylvatica_1f", 6.0), ("d_FagusSylvatica_fallen", 1.0), ("d_FagusSylvatica_stump", 1.0)], ""), beech_floor()).heights(1.0, 105.0),
            forest("Mountain spruce forest", 0.36, 220.0, plants(&[("t_PiceaAbies_3f", 50.0), ("t_PiceaAbies_2f", 16.0), ("t_PiceaAbies_2fb", 14.0), ("t_PiceaAbies_1f", 20.0), ("t_PiceaAbies_2s", 12.0), ("t_PiceaAbies_1s", 14.0), ("t_PiceaAbies_1sb", 12.0), ("t_piceaabies_3d", 5.0), ("t_LarixDecidua_2f", 8.0), ("t_LarixDecidua_3f", 8.0), ("b_PiceaAbies_1f", 12.0), ("b_PiceaAbies_1fb", 12.0), ("d_piceaabies_fallenb", 3.0)], ""), floor()).heights(85.0, 230.0),
            forest("Mountain larch forest", 0.10, 170.0, plants(&[("t_LarixDecidua_2f", 49.0), ("t_LarixDecidua_3f", 26.0), ("t_LarixDecidua_1s", 25.0), ("t_LarixDecidua_2s", 15.0), ("t_LarixDecidua_1f", 11.0), ("t_PiceaAbies_2s", 10.0), ("b_PiceaAbies_1f", 8.0)], ""), floor()).heights(110.0, 245.0),
            forest("Dwarf spruces", 0.35, 170.0, plants(&[("b_PiceaAbies_1f", 5.0), ("b_PiceaAbies_1fb", 4.0), ("b_betulaHumilis_1s", 2.0), ("t_PiceaAbies_1s", 0.8)], ""), SurfaceRef::default()).open().heights(205.0, 295.0),
        ],
        edge: plants(&[("b_PiceaAbies_1f", 3.0), ("b_PiceaAbies_1fb", 3.0), ("t_PiceaAbies_1s", 1.5), ("b_betulaHumilis_1s", 1.5)], ""),
        edge_density: 150.0,
        sat_style: None,
        dry_grass: None,
        ponds: Some(0.6),
        pond_style: Some(PondStyle::LivoniaClear),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Chernarus,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks", &["rock_monolith1", "rock_monolith2", "rock_monolith3", "rock_monolith4", "rock_wallh1", "rock_wallh2", "rock_wallh3", "rock_spike1", "rock_spike2", "rock_spike3", "rock_apart1"], 28.0, 16.0, 18.0),
        stones: vec![stones("rocks", &[("stone5", 10.0), ("stone4", 8.0), ("stones_erosion", 5.0), ("stone3", 3.0), ("stone1", 1.0), ("stone2", 1.0), ("rock_apart2", 0.2)], 4.0, StonePlace::Anywhere)],
    }
}

fn winter() -> Biome {
    Biome {
        name: "Winter forest".into(),
        summary: "Deep snow, snowy spruce and birch woods, rime on the heights and snowed-up rocks".into(),
        color: [226, 234, 246],
        temperature: [-9.0, 1.0],
        moisture: [0.35, 0.7],
        surfaces: vec![
            rule(surface("Snow", r"dz\surfaces_sakhal\data\terrain\sakhal_snow.rvmat", SNOW_WORDS), ALL, ANY, 0.0, 1.0),
            rule(surface("Grass under thin snow", r"dz\surfaces_sakhal\data\terrain\sakhal_grass_brown.rvmat", &[&["grass_brown", "grass_dry", "stubble"], &["grass"]]), [2.0, 80.0], [0.0, 25.0], 110.0, 0.22),
            rule(snowy_floor(), [5.0, 9000.0], [0.0, 30.0], 220.0, 0.45).without_forest(),
            rule(surface("Rock", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "rock", "stone", "cliff"]]), ALL, [34.0, 90.0], 0.0, 1.0),
            rule(surface("Beach", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "beach", "sand"], &["stone"]]), [-1000.0, 1.8], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Snowy spruce forest", 0.32, 225.0, northern_spruce("_winter"), snowy_floor()).heights(1.0, 170.0),
            forest("Frozen spruce forest", 0.30, 200.0, northern_spruce("_frozen"), snowy_floor()).heights(120.0, 9000.0),
            forest("Snowy birch grove", 0.08, 170.0, winter_birch(), snowy_floor()).heights(1.0, 220.0),
            forest("Snowy bushes", 0.10, 90.0, plants(&[("b_betulaHumilis_1s_winter", 4.0), ("b_betulaNana_1s_winter", 2.0), ("b_caraganaArborescens_2s_winter", 2.0), ("b_BetulaPendula_1f_winter", 1.5), ("t_PiceaAbies_1s_winter", 0.6)], ""), SurfaceRef::default()).open(),
        ],
        edge: plants(&[("b_betulaHumilis_1s_winter", 3.0), ("b_BetulaPendula_1f_winter", 2.0), ("b_PiceaAbies_1f_winter", 2.0), ("b_caraganaArborescens_2s_winter", 1.5), ("t_PiceaAbies_1s_winter", 1.0)], ""),
        edge_density: 140.0,
        sat_style: Some(SatGenStyle::Sakhal),
        dry_grass: None,
        ponds: Some(0.8),
        pond_style: Some(PondStyle::SakhalIce),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Sakhal,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_sakhal", &["rock_wallh7_long_snow", "rock_wallh7_round_snow", "rock_wallh7_tall_snow", "rock_monolith5_snow", "rock_spike4_snow"], 30.0, 9.0, 22.0),
        stones: vec![stones("rocks_sakhal", &[("stone6_snow", 4.0), ("stone7_snow", 4.0), ("stone8_snow", 3.0), ("stone9_snow", 1.0), ("stone10_snow", 1.0), ("stones_erosion2_snow", 1.5)], 2.2, StonePlace::Anywhere)],
    }
}

fn needles() -> SurfaceRef {
    surface("Spruce forest floor", r"dz\surfaces_sakhal\data\terrain\sakhal_forest_spruce.rvmat", &[&["forest_spruce", "forest_con", "conifer"], &["forest", "moss"]])
}
fn birch_floor() -> SurfaceRef {
    surface("Birch forest floor", r"dz\surfaces_sakhal\data\terrain\sakhal_forest_birch.rvmat", &[&["forest_birch", "broadleaf", "forest_dec"], &["forest"]])
}
/// Birches and poplars of Sakhal without leaves.
fn latefall_birch() -> Vec<(String, f32)> {
    plants(&[("t_BetulaPendula_2fb", 27.0), ("t_BetulaPendula_3f", 21.0), ("t_BetulaPendula_1f", 10.0), ("t_BetulaPendula_1fb", 9.0), ("t_BetulaPendula_3fc", 8.0), ("t_BetulaPendula_2f", 8.0), ("t_BetulaPendula_2s", 8.0), ("t_BetulaPendula_1s", 6.0), ("t_populusAlba_2s", 4.0), ("b_BetulaPendula_1f", 6.0), ("b_betulaHumilis_1s", 6.0), ("d_BetulaPendula_fallen", 2.0)], "_latefall")
}
fn bare_bushes() -> BiomeForest {
    forest("Bare bushes", 0.12, 100.0, plants(&[("b_betulaHumilis_1s_latefall", 4.0), ("b_betulaNana_1s_latefall", 4.0), ("b_caraganaArborescens_2s_leafless", 2.0), ("b_BetulaPendula_1f_latefall", 1.5), ("t_PiceaAbies_1s_dark", 0.6)], ""), SurfaceRef::default()).open()
}
fn latefall_edge() -> Vec<(String, f32)> {
    plants(&[("b_betulaHumilis_1s_latefall", 3.0), ("b_BetulaPendula_1f_latefall", 2.0), ("b_PiceaAbies_1f_dark", 2.0), ("b_caraganaArborescens_2s_leafless", 1.5), ("t_PiceaAbies_1s_dark", 1.0)], "")
}

fn bog_moss() -> SurfaceRef {
    surface("Wet moss", r"dz\surfaces\data\terrain\cp_conifer_moss1.rvmat", &[&["moss"], &["mud", "forest"]])
}

/// Spruce, pine and birch as in the European taiga, with a mean of -5 to 5 °C. A third of
/// Finland is peatland: small pines and dwarf birch on moss, with pools between. The brown
/// grass of Sakhal has snow in its texture, so the dry grass of Livonia stands for it.
fn taiga() -> Biome {
    // Where the ground gathers this much water there is a bog instead of forest.
    const BOG: f32 = 0.35;
    Biome {
        name: "Taiga in late autumn".into(),
        summary: "Dark spruce forests, bare birches and poplars, brown grass and mossy boulders".into(),
        color: [126, 98, 62],
        temperature: [-5.0, 5.0],
        moisture: [0.5, 0.8],
        surfaces: vec![
            rule(surface("Dry grass", r"dz\surfaces_bliss\data\terrain\en_grass2.rvmat", &[&["grass2", "grass_dry", "grass_tall"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(needles(), [5.0, 9000.0], [0.0, 30.0], 240.0, 0.5).without_forest(),
            rule(needles(), [1.0, 9000.0], [0.0, 25.0], 0.0, 1.0).when(wet(0.42, 14.0)).without_forest(),
            rule(bog_moss(), [0.5, 9000.0], [0.0, 12.0], 0.0, 1.0).when(wet(BOG, 14.0)),
            rule(surface("Rock", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "rock", "stone", "cliff"]]), ALL, [32.0, 90.0], 0.0, 1.0),
            rule(surface("Beach", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "beach", "sand"], &["stone"]]), [-1000.0, 1.8], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Dark spruce forest", 0.31, 240.0, northern_spruce("_dark"), needles()).on(dry(BOG)),
            forest("Pine forest", 0.14, 210.0, plants(&[("t_PinusSylvestris_3f", 26.0), ("t_PinusSylvestris_2f", 23.0), ("t_PinusSylvestris_1f", 16.0), ("t_PinusSylvestris_1s", 14.0), ("t_PinusSylvestris_2sb", 14.0), ("t_PinusSylvestris_2s", 12.0), ("t_PinusSylvestris_3fb", 7.0), ("t_PiceaAbies_2f_dark", 8.0), ("b_betulaNana_1s_latefall", 6.0), ("d_PinusSylvestris_stumpb", 3.0)], ""), needles()).on(dry(BOG)),
            forest("Bare birch grove", 0.11, 180.0, latefall_birch(), birch_floor()).on(dry(BOG)),
            forest("Pine bog", 0.45, 110.0, plants(&[("t_PinusSylvestris_1s", 5.0), ("t_PinusSylvestris_2s", 2.0), ("t_PinusSylvestris_3d", 0.5), ("b_betulaNana_1s_latefall", 6.0), ("t_BetulaPendula_1s_latefall", 1.0)], ""), bog_moss()).open().on(wet(BOG, 14.0)),
            bare_bushes(),
        ],
        edge: latefall_edge(),
        edge_density: 150.0,
        sat_style: Some(SatGenStyle::Sakhal),
        dry_grass: Some(0.4),
        ponds: Some(1.0),
        pond_style: Some(PondStyle::ChernarusLake),
        streams: None,
        wetlands: Some(0.12),
        beach_style: BeachStyle::Sakhal,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_sakhal", &["rock_wallh7_long", "rock_wallh7_round", "rock_wallh7_tall", "rock_monolith5", "rock_spike4"], 30.0, 9.0, 22.0),
        stones: vec![
            stones("rocks_bliss", &[("stone7_moss", 4.0), ("stone6_moss", 4.0), ("stone8_moss", 3.0), ("stone9_moss", 0.8), ("stone10_moss", 0.8)], 9.0, StonePlace::Forest),
            stones("rocks_sakhal", &[("stone11", 2.0), ("stone12", 2.0), ("stone13", 2.0), ("stones_erosion2", 1.0)], 1.0, StonePlace::Open),
        ],
    }
}

/// Between Central Europe and the winter: brown grass under a thin, broken snow cover that
/// lies whole only on the heights, dark spruces below and snowy ones above, bare birches.
fn first_snow() -> Biome {
    let snow = || surface("Snow", r"dz\surfaces_sakhal\data\terrain\sakhal_snow.rvmat", SNOW_WORDS);
    Biome {
        name: "First snow (early winter)".into(),
        summary: "Brown grass under thin snow in patches, snow on the heights, dark spruces and bare birches".into(),
        color: [182, 172, 150],
        temperature: [-3.0, 3.0],
        moisture: [0.4, 0.75],
        surfaces: vec![
            // Its texture has patches of melting snow in it: the thin cover itself.
            rule(surface("Brown grass", r"dz\surfaces_sakhal\data\terrain\sakhal_grass_brown.rvmat", &[&["grass_brown", "grass_dry", "stubble"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(snow(), ALL, [0.0, 30.0], 90.0, 0.16),
            rule(snow(), ALL, [0.0, 30.0], 0.0, 1.0).when(hollow(1.6, 10.0)),
            rule(snow(), [280.0, 9000.0], [0.0, 38.0], 200.0, 0.6),
            rule(needles(), [5.0, 9000.0], [0.0, 30.0], 240.0, 0.45).without_forest(),
            rule(surface("Rock", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "rock", "stone", "cliff"]]), ALL, [32.0, 90.0], 0.0, 1.0),
            rule(surface("Beach", r"dz\surfaces_sakhal\data\terrain\sakhal_gravel.rvmat", &[&["gravel", "beach", "sand"], &["stone"]]), [-1000.0, 1.8], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Dark spruce forest", 0.28, 235.0, northern_spruce("_dark"), needles()).heights(1.0, 260.0),
            forest("Snowy spruce forest", 0.14, 215.0, northern_spruce("_winter"), snowy_floor()).heights(200.0, 9000.0),
            forest("Bare birch grove", 0.12, 180.0, latefall_birch(), birch_floor()).heights(1.0, 240.0),
            bare_bushes(),
        ],
        edge: latefall_edge(),
        edge_density: 150.0,
        sat_style: Some(SatGenStyle::Sakhal),
        dry_grass: None,
        ponds: Some(0.9),
        pond_style: Some(PondStyle::ChernarusLake),
        streams: None,
        wetlands: None,
        beach_style: BeachStyle::Sakhal,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_sakhal", &["rock_wallh7_long", "rock_wallh7_round", "rock_wallh7_long_snow", "rock_wallh7_tall_snow", "rock_monolith5", "rock_spike4_snow"], 30.0, 9.0, 22.0),
        stones: vec![
            stones("rocks_bliss", &[("stone7_moss", 4.0), ("stone6_moss", 4.0), ("stone8_moss", 3.0)], 6.0, StonePlace::Forest),
            stones("rocks_sakhal", &[("stone11", 2.0), ("stone12", 2.0), ("stone6_snow", 2.0), ("stone7_snow", 2.0), ("stones_erosion2", 1.0)], 1.2, StonePlace::Open),
        ],
    }
}

/// The steppe of Nasdara. See [`plains_steppe`] for what a dry steppe is like.
fn steppe() -> Biome {
    Biome {
        name: "Dry steppe".into(),
        summary: "Yellow grass to the horizon, bare soil on the slopes, poplars along the water".into(),
        color: [204, 196, 92],
        temperature: [10.0, 17.0],
        moisture: [0.15, 0.38],
        surfaces: vec![
            rule(surface("Dry grass", r"dz\surfaces_takistan\data\terrain\nasdara_grass_dry.rvmat", &[&["grass_dry", "stubble", "grass_brown"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(surface("Soil", r"dz\surfaces_takistan\data\terrain\nasdara_soil.rvmat", &[&["soil", "dirt"]]), [1.0, 9000.0], [0.0, 12.0], 60.0, 0.15).distinct(),
            rule(surface("Soil", r"dz\surfaces_takistan\data\terrain\nasdara_soil.rvmat", &[&["soil", "dirt"]]), [1.0, 9000.0], [12.0, 28.0], 45.0, 0.45).distinct(),
            rule(surface("Gravel", r"dz\surfaces_takistan\data\terrain\nasdara_desert_gravel.rvmat", &[&["gravel"]]), [1.0, 9000.0], [0.0, 28.0], 50.0, 0.5).when(crest(0.6, 12.0)).distinct(),
            rule(surface("Green grass", r"dz\surfaces_takistan\data\terrain\nasdara_grass_green.rvmat", &[&["grass_green", "grass1"], &["grass"]]), [0.2, 9000.0], [0.0, 25.0], 0.0, 1.0).when(hollow(0.7, 12.0)),
            rule(surface("Green grass", r"dz\surfaces_takistan\data\terrain\nasdara_grass_green.rvmat", &[&["grass_green", "grass1"], &["grass"]]), [0.2, 9000.0], [0.0, 25.0], 0.0, 1.0).when(near_water(35.0, 12.0)),
            rule(surface("Rock", r"dz\surfaces_takistan\data\terrain\nasdara_stony.rvmat", &[&["stony", "rock", "stone", "cliff"]]), ALL, [28.0, 90.0], 0.0, 1.0),
            rule(surface("Shore", r"dz\surfaces_takistan\data\terrain\nasdara_sand.rvmat", &[&["sand", "beach"], &["gravel", "mud", "stone"]]), [-1000.0, 1.8], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Poplars by the water", 0.35, 80.0, plants(&[("t_Populus_2s", 4.0), ("t_Populus_2sb", 4.0), ("t_FraxinusExcelsior_2s_spring", 1.5), ("t_FraxinusExcelsior_2w_spring", 1.0)], ""), SurfaceRef::default()).open().on(near_water(70.0, 20.0)),
            forest("Ash grove", 0.35, 120.0, plants(&[("t_FraxinusExcelsior_2s_spring", 4.0), ("t_FraxinusExcelsior_2w_spring", 3.0), ("t_PrunusDomestica_1s", 1.5), ("t_PrunusDomestica_2s", 1.0), ("b_PeganumHarmala_1s", 2.0)], ""), SurfaceRef::default()).on(hollow(0.9, 12.0)),
            forest("Steppe scrub", 0.07, 90.0, plants(&[("b_PeganumHarmala_1s", 4.0), ("b_PeganumHarmala_2s", 2.5), ("b_PeganumHarmala_2sb", 2.0)], ""), SurfaceRef::default()).open(),
        ],
        edge: plants(&[("b_PeganumHarmala_2s", 3.0), ("b_PeganumHarmala_1s", 2.0)], ""),
        edge_density: 60.0,
        sat_style: None,
        dry_grass: None,
        ponds: Some(0.3),
        pond_style: Some(PondStyle::ChernarusPond),
        streams: Some(0.5),
        wetlands: None,
        beach_style: BeachStyle::Takistan,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks_takistan", &["rock_sand_monolith1", "rock_sand_monolith2", "rock_sand_wallh1", "rock_sand_wallh2", "rock_sand_apart1", "rock_sand_spike2"], 30.0, 8.0, 22.0),
        stones: vec![stones("rocks_takistan", &[("stone5_sand", 10.0), ("stone4_sand", 7.0), ("stone3_sand", 2.0), ("stones_sand_erosion", 2.0), ("stone1_sand", 0.5)], 1.2, StonePlace::Anywhere)],
    }
}

/// The steppe north of the Black Sea, with the plants and surfaces of Chernarus and Livonia.
///
/// Dry steppe gets 250 to 400 mm of rain a year at a mean of about 10 °C (Askania-Nova: 9.8).
/// Tufts of feather grass and fescue cover 50 to 70 % of the ground and bare soil shows between
/// them, most of all on patches of salty soil, while the grass is taller and greener in the
/// hollows. Woods take some 3 % of the land: oak with ash and wild pear in the ravines, thickets
/// of blackthorn and pea shrub round them, willows and poplars along the rivers. The flat land
/// between has no trees.
fn plains_steppe() -> Biome {
    // The hollows and patches of taller grass share a surface, and the pond style takes the soil
    // and the dry grass, so that a texture tile has room for all of them.
    let tall = || surface("Tall grass", r"dz\surfaces\data\terrain\cp_grass_tall.rvmat", &[&["grass_tall"], &["grass1", "grass_green"]]);
    let soil = || surface("Soil", r"dz\surfaces_bliss\data\terrain\en_soil.rvmat", &[&["soil", "dirt"]]);
    let floor = || surface("Forest floor", r"dz\surfaces\data\terrain\cp_broadleaf_sparse1.rvmat", &[&["broadleaf", "forest_dec"], &["forest"]]);
    let stones_floor = || surface("Rock", r"dz\surfaces_bliss\data\terrain\en_stones.rvmat", &[&["stones", "stony", "rock", "stone", "cliff", "gravel"]]);
    Biome {
        name: "Dry steppe (Chernarus and Livonia)".into(),
        summary: "Dry grass with patches of bare soil, oaks and blackthorn only in the ravines, willows along the water".into(),
        color: [176, 168, 74],
        temperature: [7.0, 13.0],
        moisture: [0.18, 0.42],
        surfaces: vec![
            rule(surface("Dry grass", r"dz\surfaces_bliss\data\terrain\en_grass2.rvmat", &[&["grass2", "grass_dry", "grass_brown"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(tall(), [1.0, 9000.0], [0.0, 25.0], 170.0, 0.2).distinct(),
            rule(soil(), [1.0, 9000.0], [0.0, 12.0], 50.0, 0.1).distinct(),
            rule(soil(), [1.0, 9000.0], [12.0, 30.0], 45.0, 0.35).distinct(),
            rule(stones_floor(), [1.0, 9000.0], [0.0, 30.0], 40.0, 0.35).when(crest(0.8, 12.0)),
            rule(tall(), [0.2, 9000.0], [0.0, 30.0], 0.0, 1.0).when(hollow(0.6, 12.0)),
            rule(tall(), [0.2, 9000.0], [0.0, 25.0], 0.0, 1.0).when(near_water(35.0, 12.0)),
            rule(stones_floor(), ALL, [32.0, 90.0], 0.0, 1.0),
            rule(stones_floor(), [-1000.0, 1.6], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Oak wood in the ravines", 0.5, 170.0, plants(&[
                ("t_quercusRobur_2s", 5.0), ("t_quercusRobur_2sb", 5.0), ("t_quercusRobur_1s", 5.0), ("t_quercusRobur_1f", 3.0), ("t_quercusRobur_2f", 3.0), ("t_quercusRobur_2fb", 3.0), ("t_FraxinusExcelsior_2s", 3.0), ("t_FraxinusExcelsior_2f", 2.0), ("t_pyrusCommunis_2s", 1.5), ("t_pyrusCommunis_3s", 0.5),
                ("b_crataegusLaevigata_1s", 2.5), ("b_crataegusLaevigata_2s", 2.5), ("b_prunusSpinosa_2s", 3.0), ("b_sambucusNigra_1s", 1.0),
            ], ""), floor()).on(hollow(1.0, 12.0)),
            forest("Willows and poplars by the water", 0.30, 90.0, plants(&[("t_salixAlba_2s", 5.0), ("t_salixAlba_2sb", 4.0), ("t_populusAlba_2s", 2.0), ("t_populusAlba_3s", 1.5), ("t_populusAlba_1f", 1.5), ("b_sambucusNigra_2s", 1.0), ("b_rosaCanina_2s", 1.0)], ""), SurfaceRef::default()).open().on(near_water(60.0, 18.0)),
            forest("Reeds", 0.20, 260.0, plants(&[("b_phragmitesAustralis_summer", 1.0)], ""), SurfaceRef::default()).open().heights(-0.6, 9000.0).on(near_water(12.0, 5.0)),
            forest("Blackthorn thickets", 0.30, 190.0, plants(&[("b_prunusSpinosa_1s", 5.0), ("b_prunusSpinosa_2s", 5.0), ("b_rosaCanina_1s", 1.5), ("b_rosaCanina_2s", 1.5), ("b_crataegusLaevigata_1s", 1.5), ("b_caraganaArborescens_2s_summer", 2.0)], ""), SurfaceRef::default()).open().on(hollow(0.5, 15.0)),
            forest("Steppe shrubs", 0.025, 60.0, plants(&[("b_caraganaArborescens_2s_summer", 3.0), ("b_prunusSpinosa_1s", 2.0), ("b_rosaCanina_1s", 2.0), ("t_pyrusCommunis_2s", 0.05)], ""), SurfaceRef::default()).open(),
        ],
        edge: plants(&[("b_prunusSpinosa_1s", 3.0), ("b_prunusSpinosa_2s", 3.0), ("b_caraganaArborescens_2s_summer", 1.5), ("b_rosaCanina_2s", 1.5), ("b_crataegusLaevigata_1s", 1.0)], ""),
        edge_density: 170.0,
        sat_style: Some(SatGenStyle::Livonia),
        dry_grass: Some(1.0),
        ponds: Some(0.3),
        pond_style: Some(PondStyle::LivoniaPond),
        streams: Some(0.5),
        wetlands: None,
        beach_style: BeachStyle::Chernarus,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks", &["rock_wallh1", "rock_wallh2", "rock_wallh3", "rock_apart1", "rock_apart2", "rock_monolith1"], 32.0, 6.0, 24.0),
        stones: vec![stones("rocks", &[("stone5", 12.0), ("stone4", 6.0), ("stones_erosion", 2.0), ("stone3", 0.6)], 0.5, StonePlace::Open)],
    }
}

fn mediterranean() -> Biome {
    let needles = || surface("Pine forest floor", r"dz\surfaces_takistan\data\terrain\nasdara_forest_pine.rvmat", &[&["forest_pine", "conifer", "forest_con"], &["forest"]]);
    Biome {
        name: "Mediterranean coast".into(),
        summary: "Pine woods, olive groves, oleanders and prickly pears on dry flowering grass".into(),
        color: [168, 176, 64],
        temperature: [14.0, 21.0],
        moisture: [0.3, 0.55],
        surfaces: vec![
            rule(surface("Dry grass", r"dz\surfaces_takistan\data\terrain\nasdara_grass_dry.rvmat", &[&["grass_dry", "stubble"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(needles(), [3.0, 9000.0], [0.0, 32.0], 220.0, 0.4).without_forest(),
            rule(surface("Rock", r"dz\surfaces_takistan\data\terrain\nasdara_stony.rvmat", &[&["stony", "rock", "stone", "cliff"]]), ALL, [28.0, 90.0], 0.0, 1.0),
            rule(surface("Beach", r"dz\surfaces_takistan\data\terrain\nasdara_sand.rvmat", &[&["sand", "beach"], &["gravel", "stone"]]), [-1000.0, 2.2], ANY, 0.0, 1.0),
        ],
        forests: vec![
            forest("Pine wood", 0.26, 170.0, plants(&[("t_PinusBrutia_2s", 4.0), ("t_PinusBrutia_2sb", 4.0), ("t_PinusBrutia_1s", 2.5), ("b_PinusBrutia_1s", 2.0), ("b_PeganumHarmala_2s", 0.7)], ""), needles()),
            forest("Olive grove", 0.10, 90.0, plants(&[("t_OleaEuropaea_2s", 5.0), ("t_OleaEuropaea_1s", 3.0), ("t_PrunusDomestica_1s", 0.5), ("b_PeganumHarmala_1s", 1.0)], ""), SurfaceRef::default()).open(),
            forest("Dry scrub and prickly pears", 0.16, 70.0, plants(&[("b_PinusBrutia_1s", 3.0), ("t_OleaEuropaea_1s", 1.5), ("b_PeganumHarmala_1s", 2.0), ("b_PeganumHarmala_2s", 1.0), ("b_OpuntiaFicusIndica_1s", 0.6), ("b_OpuntiaFicusIndica_1sb", 0.6), ("b_OpuntiaFicusIndica_2s", 0.5), ("b_OpuntiaFicusIndica_3s", 0.3)], ""), SurfaceRef::default()).open(),
            forest("Oleanders and poplars by the water", 0.35, 90.0, plants(&[("b_NeriumOleander_1s", 4.0), ("b_NeriumOleander_1sb", 4.0), ("t_Populus_2s", 1.5), ("t_Populus_2sb", 1.0), ("t_PhoenixRupicola_1s", 0.4)], ""), SurfaceRef::default()).open().on(near_water(45.0, 15.0)),
        ],
        edge: plants(&[("b_PinusBrutia_1s", 3.0), ("t_OleaEuropaea_1s", 1.0), ("b_PeganumHarmala_2s", 1.5)], ""),
        edge_density: 100.0,
        sat_style: None,
        dry_grass: None,
        ponds: Some(0.25),
        pond_style: Some(PondStyle::LivoniaClear),
        streams: Some(0.6),
        wetlands: None,
        beach_style: BeachStyle::Takistan,
        beach_objects: Default::default(),
        relief: None,
        cliffs: cliffs("rocks", &["rock_bright_monolith1", "rock_bright_monolith2", "rock_bright_monolith3", "rock_bright_wallh1", "rock_bright_wallh2", "rock_bright_wallh3", "rock_bright_spike1", "rock_bright_apart1"], 30.0, 10.0, 20.0),
        stones: vec![stones("rocks_takistan", &[("stone5_sand", 8.0), ("stone4_sand", 6.0), ("stone3_sand", 2.0), ("stone2_sand", 0.6)], 1.4, StonePlace::Anywhere)],
    }
}

/// After the marshes of the Biebrza: more than half is open fen of sedges and reeds, the rest
/// bog wood and willow. Moss lies under the trees. The game has no alder.
fn swamp() -> Biome {
    let moss = || surface("Wet moss", r"dz\surfaces\data\terrain\cp_conifer_moss1.rvmat", &[&["moss"], &["mud", "forest"]]);
    Biome {
        name: "Swamp".into(),
        summary: "Tall grass, moss and mud, willows, birches, reeds and dead trees".into(),
        color: [78, 92, 62],
        temperature: [5.0, 14.0],
        moisture: [0.8, 1.0],
        surfaces: vec![
            rule(surface("Tall grass", r"dz\surfaces\data\terrain\cp_grass_tall.rvmat", &[&["grass_tall", "grass2"], &["grass"]]), ALL, ANY, 0.0, 1.0),
            rule(moss(), ALL, [0.0, 26.0], 60.0, 0.08),
            rule(surface("Mud", r"dz\surfaces\data\terrain\cp_dirt.rvmat", &[&["mud", "swamp", "dirt", "soil"]]), ALL, [0.0, 20.0], 0.0, 1.0).when(wet(0.5, 12.0)),
            rule(surface("Soil", r"dz\surfaces\data\terrain\cp_dirt.rvmat", &[&["dirt", "soil"]]), ALL, [26.0, 38.0], 0.0, 1.0),
            rule(surface("Rock", r"dz\surfaces\data\terrain\cp_rock.rvmat", ROCK_WORDS), ALL, [38.0, 90.0], 0.0, 1.0),
        ],
        forests: vec![
            forest("Pine and birch bog", 0.12, 175.0, plants(&[("t_PinusSylvestris_2s", 3.5), ("t_PinusSylvestris_3s", 2.5), ("t_PinusSylvestris_1s", 1.5), ("t_BetulaPendula_2s", 2.0), ("t_BetulaPendula_2f", 1.5), ("t_BetulaPendula_1f", 1.5), ("t_PinusSylvestris_3d", 0.6), ("b_betulaHumilis_1s", 3.0), ("d_PinusSylvestris_fallen", 0.6), ("d_PinusSylvestris_stump", 0.7)], ""), moss()).heights(0.2, 9000.0),
            forest("Willow and poplar swamp", 0.13, 130.0, plants(&[("t_salixAlba_2sb_swamp", 4.0), ("t_salixAlba_2s", 2.0), ("t_BetulaPendula_2f", 1.5), ("t_BetulaPendula_1f", 1.5), ("b_sambucusNigra_2s", 2.0), ("b_betulaHumilis_1s", 3.0), ("d_BetulaPendula_fallen", 0.6), ("d_BetulaPendula_stump", 0.6)], ""), moss()).heights(0.2, 9000.0),
            forest("Drowned forest", 0.04, 110.0, plants(&[("t_naked_1s", 3.0), ("t_naked_2s", 3.0), ("b_naked_2s", 2.0), ("t_piceaabies_2d", 1.8), ("t_piceaabies_3d", 1.2), ("t_PinusSylvestris_3d", 1.5), ("d_piceaabies_stump", 1.6), ("d_PinusSylvestris_stump", 1.2), ("d_piceaabies_fallenb", 1.1), ("d_PinusSylvestris_fallen", 1.0), ("b_betulaHumilis_1s", 2.5)], ""), moss()).heights(0.2, 9000.0).open(),
            forest("Reeds", 0.40, 260.0, plants(&[("b_phragmitesAustralis_summer", 8.0), ("b_betulaHumilis_1s", 0.8)], ""), SurfaceRef::default()).open().heights(-0.6, 9000.0).on(near_water(45.0, 15.0)),
            forest("Reed beds", 0.22, 260.0, plants(&[("b_phragmitesAustralis_summer", 1.0)], ""), SurfaceRef::default()).open().heights(0.2, 9000.0).on(wet(0.45, 15.0)),
            forest("Birch scrub", 0.12, 160.0, plants(&[("b_betulaHumilis_1s", 5.0), ("t_BetulaPendula_1s", 1.5), ("t_BetulaPendula_1f", 1.0), ("b_BetulaPendula_1f", 1.5)], ""), SurfaceRef::default()).open(),
        ],
        edge: plants(&[("b_betulaHumilis_1s", 4.0), ("b_sambucusNigra_1s", 2.0), ("b_BetulaPendula_1f", 1.5)], ""),
        edge_density: 170.0,
        sat_style: Some(SatGenStyle::Chernarus),
        dry_grass: None,
        ponds: Some(3.0),
        pond_style: Some(PondStyle::ChernarusPond),
        streams: None,
        wetlands: Some(0.35),
        beach_style: BeachStyle::Chernarus,
        beach_objects: Default::default(),
        relief: None,
        cliffs: None,
        stones: vec![stones("rocks_bliss", &[("stone7_moss", 4.0), ("stone6_moss", 4.0), ("stone8_moss", 2.0)], 1.5, StonePlace::Forest)],
    }
}

/// The first five are the presets of the surface painting generator of older versions; their
/// names are kept in the favourites of users. A biome is known by its place here, so new ones
/// go at the end.
pub(super) fn all() -> Vec<Biome> {
    let mut out = vec![chernarus(), livonia(), sakhal(), desert(), alpine(), winter(), taiga(), steppe(), mediterranean(), swamp(), first_snow(), plains_steppe()];
    for b in &mut out {
        b.relief = super::relief::built_in(&b.name);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_populus_nigra_in_default_forests_and_moss_snow_stones_stay_upright() {
        for b in all() {
            for f in &b.forests {
                for (model, _) in &f.plants {
                    assert!(!model.to_ascii_lowercase().contains("populusnigra"), "{} / {}: {model}", b.name, f.name);
                }
            }
            for (model, _) in &b.edge {
                assert!(!model.to_ascii_lowercase().contains("populusnigra"), "{} edge: {model}", b.name);
            }
            for s in &b.stones {
                if s.rule.models.iter().any(|(m, _)| m.contains("_moss") || m.contains("_snow")) {
                    assert!(!s.rule.align_to_slope, "{} stones with moss/snow should stay upright", b.name);
                }
            }
        }
    }

    /// Garden plants belong to no wild country, and oleanders grow by the water.
    #[test]
    fn wild_biomes_have_no_garden_plants_and_oleanders_only_by_the_water() {
        for b in all() {
            let edge = b.edge.iter().map(|p| (&p.0, false));
            for (model, by_water) in b.forests.iter().flat_map(|f| f.plants.iter().map(|p| (&p.0, f.conditions.water_dist.is_some()))).chain(edge) {
                let m = model.to_ascii_lowercase();
                assert!(!["cycas", "ficus", "gardenia"].iter().any(|g| m.contains(g) && !m.contains("opuntia")), "{}: {model}", b.name);
                assert!(by_water || !m.contains("oleander"), "{}: {model}", b.name);
            }
        }
    }

    /// A dry steppe has no trees on the flat land: they stand in hollows or by the water, and
    /// what grows anywhere is thin scrub.
    #[test]
    fn trees_of_the_dry_steppes_keep_to_hollows_and_water() {
        for b in [steppe(), plains_steppe()] {
            for f in &b.forests {
                let anywhere = f.conditions.hollow.is_none() && f.conditions.water_dist.is_none();
                let all: f32 = f.plants.iter().map(|p| p.1).sum();
                let trees: f32 = f.plants.iter().filter(|p| p.0.starts_with("t_")).map(|p| p.1).sum();
                assert!(!anywhere || (f.cover <= 0.1 && trees < all * 0.02), "{} / {}", b.name, f.name);
            }
            assert!(b.surfaces.iter().any(|s| s.surface.role == "Soil"), "{}", b.name);
        }
        assert!(plains_steppe().expansions().is_empty());
    }
}
