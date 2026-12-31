//! The edited map: project settings, rasters, objects and non-destructive height modifiers.
use crate::objects::{Obj, ObjectStore};
use crate::terrain::{Heightmap, MaskMap, Rect, RgbImage};
use serde::{Deserialize, Serialize};

fn default_tile() -> u32 {
    512
}
fn default_cells() -> u32 {
    8
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}
fn default_true() -> bool {
    true
}

/// A new id for [`WorldMeta::project_id`].
pub fn new_project_id() -> String {
    format!("{:016x}", crate::library::new_id())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct WorldMeta {
    /// Display name.
    pub name: String,
    /// Class and folder name used by the game (`P:\<map_id>`).
    pub map_id: String,
    pub author: String,
    /// Heightmap vertices per side.
    pub terrain_size: u32,
    /// Heightmap cell in metres.
    pub terrain_cell: f32,
    /// Sea level; the game's ocean is at 0, everything else is offset on export.
    pub sea_level: f32,
    /// Terrain Builder easting offset, used when reading and writing TB files.
    pub easting: f64,
    pub northing: f64,
    #[serde(default = "default_tile")]
    pub tile_px: u32,
    /// Terrain cells per land grid cell. The name is older than its meaning: it once also set
    /// the land cells per satellite tile, which `tile_cells` does now. Versions before 0.5.3 still
    /// read it for both.
    #[serde(default = "default_cells")]
    pub cells_per_tile: u32,
    /// Land grid cells per side of a satellite tile; 0 leaves it to `tile_cells()`. Kept apart
    /// from `cells_per_tile` so a map imported with a fine land grid (4 terrain cells per land
    /// cell) does not get 65536 tiles, more than a WRP can name.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub tile_cells: u32,
    /// Player spawn on the map (x, z).
    #[serde(default)]
    pub spawn: [f32; 2],
    #[serde(default)]
    pub latitude: f32,
    #[serde(default)]
    pub longitude: f32,
    #[serde(default = "default_true")]
    pub write_underground_flag: bool,
    /// Most surfaces one texture tile may use.
    #[serde(default = "default_tile_surfaces")]
    pub max_tile_surfaces: u8,
    /// What the world config (CfgWorlds) of the map says beyond what the project gives it.
    #[serde(default)]
    pub config: MapConfig,
    /// Folders of the work drive built into the map's mod besides the map itself.
    #[serde(default)]
    pub build_folders: Vec<crate::build::BuildFolder>,
    /// Places of the camera kept to go back to.
    #[serde(default)]
    pub views: Vec<SavedView>,
    /// Model paths, or parts of them, left out when objects are baked into the satellite image
    /// (see `satmod::bake_skipped`): wrecks, rubbish, fences.
    #[serde(default)]
    pub bake_skip: Vec<String>,
    /// Tells this project apart from others that build the same map (`map_id`), so that one does
    /// not delete the generated models another uses. Made when a project has none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub project_id: String,
    /// Model paths, or parts of them, that the generator "Snow on buildings" puts no snow on
    /// (see [`model_listed`]). They still keep snow off what is under them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub snow_skip: Vec<String>,
    /// Model paths, or parts of them, that the generator "Ivy on buildings" puts no ivy on
    /// (see [`model_listed`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ivy_skip: Vec<String>,
    /// What the signs with the names of places were made from (see `town_signs`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signs: Vec<crate::town_signs::SignModel>,
    /// The steps of the planner and how far they are (see `planner`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub planner: Option<crate::planner::Planner>,
    /// The real place the map was made from, when it was (see `real_terrain`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geo: Option<crate::real_terrain::GeoArea>,
    /// The world of the game the project is laid on, when it is one (see `game_map`): the
    /// world stays as the game has it and what is added goes to the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub game_map: Option<crate::game_map::GameMap>,
    /// Last 3D viewport camera position saved with the project so reopening starts at the same spot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_camera: Option<SavedView>,
}

/// A place of the 3D camera: where it stands and which way it looks, in degrees.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SavedView {
    pub name: String,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

/// The world class of the game a map builds on: its class, and the addon that brings it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum BaseWorld {
    Enoch,
    ChernarusPlus,
    /// Another world class, from the given addon.
    Custom { class: String, addon: String },
}

impl BaseWorld {
    /// Sakhal (Frostline DLC), kept as `Custom` so older editor versions still open the project.
    pub fn sakhal() -> Self {
        Self::Custom { class: "Sakhal".into(), addon: "DZ_Worlds_Sakhal".into() }
    }
    /// Nasdara (Takistan / Badlands DLC), kept as `Custom` so older editor versions still open the project.
    pub fn nasdara() -> Self {
        Self::Custom { class: "Nasdara".into(), addon: "DZ_Worlds_Nasdara".into() }
    }
    pub fn is_sakhal(&self) -> bool {
        matches!(self, Self::Custom { class, addon } if class.eq_ignore_ascii_case("Sakhal") && addon.eq_ignore_ascii_case("DZ_Worlds_Sakhal"))
    }
    pub fn is_nasdara(&self) -> bool {
        matches!(self, Self::Custom { class, addon } if class.eq_ignore_ascii_case("Nasdara") && addon.eq_ignore_ascii_case("DZ_Worlds_Nasdara"))
    }
    pub fn class(&self) -> &str {
        match self {
            BaseWorld::Enoch => "Enoch",
            BaseWorld::ChernarusPlus => "ChernarusPlus",
            BaseWorld::Custom { class, .. } => class,
        }
    }
    pub fn addon(&self) -> &str {
        match self {
            BaseWorld::Enoch => "DZ_Worlds_Enoch",
            BaseWorld::ChernarusPlus => "DZ_Worlds_Chernarusplus_World",
            BaseWorld::Custom { addon, .. } => addon,
        }
    }
}

/// Official DayZ maps whose surface layers and world config (`CfgWorlds`) can be used as a
/// starting preset when creating a new project.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum VanillaMap {
    #[default]
    Livonia,
    ChernarusPlus,
    Sakhal,
    Nasdara,
}

impl VanillaMap {
    pub const ALL: [VanillaMap; 4] = [VanillaMap::Livonia, VanillaMap::ChernarusPlus, VanillaMap::Sakhal, VanillaMap::Nasdara];

    pub fn label(self) -> &'static str {
        match self {
            VanillaMap::Livonia => "Enoch (Livonia)",
            VanillaMap::ChernarusPlus => "ChernarusPlus",
            VanillaMap::Sakhal => "Sakhal",
            VanillaMap::Nasdara => "Nasdara (Takistan)",
        }
    }

    pub fn base_world(self) -> BaseWorld {
        match self {
            VanillaMap::Livonia => BaseWorld::Enoch,
            VanillaMap::ChernarusPlus => BaseWorld::ChernarusPlus,
            VanillaMap::Sakhal => BaseWorld::sakhal(),
            VanillaMap::Nasdara => BaseWorld::nasdara(),
        }
    }

    /// Starting terrain surface layers from this vanilla map (`P:\DZ\surfaces*\data\terrain\`).
    pub fn layers(self) -> Vec<SurfaceLayer> {
        let l = |dir: &str, name: &str, tex: &str, color: [u8; 3]| SurfaceLayer {
            name: name.into(),
            texture: format!("dz\\{dir}\\data\\terrain\\{tex}_ca.paa"),
            material: format!("dz\\{dir}\\data\\terrain\\{tex}.rvmat"),
            color,
        };
        match self {
            VanillaMap::Livonia => vec![
                l("surfaces_bliss", "grass1", "en_grass1", [108, 142, 66]),
                l("surfaces_bliss", "grass2", "en_grass2", [136, 156, 74]),
                l("surfaces_bliss", "forest_dec", "en_forest_dec", [70, 88, 44]),
                l("surfaces_bliss", "forest_con", "en_forest_con", [52, 66, 40]),
                l("surfaces_bliss", "soil", "en_soil", [120, 96, 70]),
                l("surfaces_bliss", "stubble", "en_stubble", [176, 160, 104]),
                l("surfaces_bliss", "stones", "en_stones", [140, 138, 132]),
                l("surfaces_bliss", "tarmac_old", "en_tarmac_old", [84, 84, 86]),
            ],
            VanillaMap::ChernarusPlus => vec![
                l("surfaces", "cp_grass", "cp_grass", [84, 102, 52]),
                l("surfaces", "cp_grass_tall", "cp_grass_tall", [118, 136, 64]),
                l("surfaces", "cp_broadleaf_dense1", "cp_broadleaf_dense1", [62, 76, 40]),
                l("surfaces", "cp_conifer_common1", "cp_conifer_common1", [48, 62, 36]),
                l("surfaces", "cp_conifer_moss1", "cp_conifer_moss1", [58, 72, 42]),
                l("surfaces", "cp_dirt", "cp_dirt", [112, 92, 66]),
                l("surfaces", "cp_gravel", "cp_gravel", [124, 114, 96]),
                l("surfaces", "cp_rock", "cp_rock", [112, 108, 98]),
                l("surfaces", "cp_concrete1", "cp_concrete1", [118, 114, 106]),
            ],
            VanillaMap::Sakhal => vec![
                l("surfaces_sakhal", "sakhal_grass_green", "sakhal_grass_green", [84, 102, 52]),
                l("surfaces_sakhal", "sakhal_grass_brown", "sakhal_grass_brown", [112, 98, 64]),
                l("surfaces_sakhal", "sakhal_forest_birch", "sakhal_forest_birch", [62, 76, 40]),
                l("surfaces_sakhal", "sakhal_forest_spruce", "sakhal_forest_spruce", [48, 62, 36]),
                l("surfaces_sakhal", "sakhal_snow", "sakhal_snow", [222, 226, 232]),
                l("surfaces_sakhal", "sakhal_snow_forest", "sakhal_snow_forest", [176, 184, 188]),
                l("surfaces_sakhal", "sakhal_beach", "sakhal_beach", [140, 128, 104]),
                l("surfaces_sakhal", "sakhal_gravel", "sakhal_gravel", [124, 114, 96]),
                l("surfaces_sakhal", "sakhal_volcanic_red", "sakhal_volcanic_red", [94, 78, 66]),
                l("surfaces_sakhal", "sakhal_concrete", "sakhal_concrete", [118, 114, 106]),
            ],
            VanillaMap::Nasdara => vec![
                l("surfaces_takistan", "nasdara_desert", "nasdara_desert", [160, 138, 100]),
                l("surfaces_takistan", "nasdara_grass_dry", "nasdara_grass_dry", [128, 122, 72]),
                l("surfaces_takistan", "nasdara_grass_green", "nasdara_grass_green", [84, 102, 52]),
                l("surfaces_takistan", "nasdara_forest_pine", "nasdara_forest_pine", [48, 62, 36]),
                l("surfaces_takistan", "nasdara_soil", "nasdara_soil", [112, 92, 66]),
                l("surfaces_takistan", "nasdara_sand", "nasdara_sand", [172, 156, 118]),
                l("surfaces_takistan", "nasdara_desert_gravel", "nasdara_desert_gravel", [124, 114, 96]),
                l("surfaces_takistan", "nasdara_stony", "nasdara_stony", [112, 108, 98]),
                l("surfaces_takistan", "nasdara_asphalt", "nasdara_asphalt", [62, 62, 60]),
            ],
        }
    }
}

/// Settings of the world config (CfgWorlds) of the map.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MapConfig {
    /// Shown in the game; empty takes the name of the project.
    pub description: String,
    pub base: BaseWorld,
    pub has_ocean: bool,
    /// The middle of the map for the game (x, z); `None` takes the middle of the terrain.
    pub center: Option<[f32; 2]>,
    /// Grid of the in-game map: steps of its three zoom levels in metres.
    pub grid_steps: [u32; 3],
    /// Addons loaded before the map, besides DZ_Data and the base world.
    pub required_addons: Vec<String>,
    /// Lines written into the world class as they are.
    pub extra_world: String,
    /// Lines written at the end of the file as they are.
    pub extra_file: String,
    /// Places the main menu shows behind the character (cfgCharacterScenes).
    pub scenes: Vec<CharacterScene>,
    /// Intro missions (`cutscenes[]`); empty keeps those of the base world.
    pub cutscenes: Vec<String>,
    /// `startTime`, as "9:00"; empty keeps the base world's.
    pub start_time: String,
    /// `startDate`, as "25/8/2015"; empty keeps the base world's.
    pub start_date: String,
    /// Folder of the Central Economy files (`ceFiles`).
    pub ce_files: String,
    /// The map item: keys of its name and description, its textures and the user map.
    pub map_display_name_key: String,
    pub map_description_key: String,
    pub map_texture_closed: String,
    pub map_texture_opened: String,
    pub map_texture_legend: String,
    pub user_map_path: String,
    /// The terrain drawn beyond the edge of the map.
    pub outside_satellite: String,
    pub outside_synth: Option<bool>,
    pub outside_texture: String,
    pub outside_nopx: String,
    pub mid_detail_texture: String,
    pub terrain_normal_texture: String,
    /// The material of the sea, for calm, nice and stormy weather alike.
    pub ocean_material: String,
    /// Optional separate sea materials for calm (`oceanNiceMaterial`) and stormy (`oceanStormMaterial`) weather.
    pub ocean_nice_material: String,
    pub ocean_storm_material: String,
    /// Ocean tide and wave settings (`CAWorld` defaults: 1.5, 0.25, 0.081, 9, 6, 0.745).
    pub max_tide: Option<f32>,
    pub max_wave: Option<f32>,
    pub wave_amplitude: Option<f32>,
    pub wave_frequency: Option<f32>,
    pub wave_octaves: Option<u32>,
    pub wave_persistence: Option<f32>,
    /// Atmosphere, reflection, fog and terrain normal blending (`CAWorld`).
    pub env_texture: String,
    pub atmosphere_texture: String,
    pub stars_intensity: Option<f32>,
    pub haze_dist_coef: Option<f32>,
    pub haze_fog_coef: Option<f32>,
    pub vol_fog_offset: Option<f32>,
    pub satellite_normal_blend_start: Option<f32>,
    pub satellite_normal_blend_end: Option<f32>,
    pub terrain_normal_power: Option<f32>,
    pub height_blending_mode: Option<bool>,
    pub bicubic_mode: Option<bool>,
    /// Ambient sound map attenuation and weights (`soundMapAttenCoef`, `class SoundMapValues`).
    pub sound_map_atten_coef: Option<f32>,
    pub sound_map: Option<SoundMapConfig>,
    /// Navmesh generation overrides (`class Navmesh`).
    pub navmesh_filter_islands: Option<bool>,
    pub navmesh_tile_width: Option<f32>,
    pub navmesh_max_slope: Option<f32>,
    pub navmesh_max_step: Option<f32>,
    /// Grass and detail distances; `None` keeps the base world's.
    pub clutter_grid: Option<f32>,
    pub clutter_dist: Option<f32>,
    pub no_detail_dist: Option<f32>,
    pub full_detail_dist: Option<f32>,
    pub min_trees_in_forest_square: Option<u32>,
    pub min_rocks_in_rock_square: Option<u32>,
    /// The map's own surfaces and its changes to those of the game (CfgSurfaces).
    pub surfaces: Vec<crate::surfaces::MapSurface>,
}

/// Weights of `class SoundMapValues` in `CfgWorlds` (vanilla defaults from `P:\dz\data\config.cpp`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SoundMapConfig {
    pub treehard: f32,
    pub treesoft: f32,
    pub bushhard: f32,
    pub bushsoft: f32,
    pub forest: f32,
    pub house: f32,
    pub church: f32,
}

impl Default for SoundMapConfig {
    fn default() -> Self {
        Self { treehard: 0.03, treesoft: 0.03, bushhard: 0.0, bushsoft: 0.0, forest: 1.0, house: 0.3, church: 0.5 }
    }
}

/// A place of the main menu: the camera stands at `position` (x, z, height over the ground)
/// and looks at `target` (x, z, height above the sea), at the time and weather given.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CharacterScene {
    pub name: String,
    pub position: [f32; 3],
    pub target: [f32; 3],
    /// Field of view in radians.
    pub fov: f32,
    /// Year, month, day, hour, minute.
    pub date: [i32; 5],
    pub overcast: f32,
    pub rain: f32,
    pub fog: f32,
}

impl Default for CharacterScene {
    fn default() -> Self {
        Self { name: "loc1".into(), position: [0.0, 0.0, 1.0], target: [0.0, 0.0, 0.0], fov: 0.5236, date: [1984, 10, 28, 9, 0], overcast: 0.2, rain: 0.0, fog: 0.0 }
    }
}

impl Default for MapConfig {
    fn default() -> Self {
        Self {
            description: String::new(), base: BaseWorld::Enoch, has_ocean: true, center: None, grid_steps: [100, 1000, 10000], required_addons: Vec::new(), extra_world: String::new(), extra_file: String::new(),
            scenes: Vec::new(), cutscenes: Vec::new(), start_time: String::new(), start_date: String::new(), ce_files: String::new(),
            map_display_name_key: String::new(), map_description_key: String::new(), map_texture_closed: String::new(), map_texture_opened: String::new(), map_texture_legend: String::new(), user_map_path: String::new(),
            outside_satellite: String::new(), outside_synth: None, outside_texture: String::new(), outside_nopx: String::new(),
            mid_detail_texture: String::new(), terrain_normal_texture: String::new(), ocean_material: String::new(),
            ocean_nice_material: String::new(), ocean_storm_material: String::new(),
            max_tide: None, max_wave: None, wave_amplitude: None, wave_frequency: None, wave_octaves: None, wave_persistence: None,
            env_texture: String::new(), atmosphere_texture: String::new(),
            stars_intensity: None, haze_dist_coef: None, haze_fog_coef: None, vol_fog_offset: None,
            satellite_normal_blend_start: None, satellite_normal_blend_end: None, terrain_normal_power: None,
            height_blending_mode: None, bicubic_mode: None,
            sound_map_atten_coef: None, sound_map: None,
            navmesh_filter_islands: None, navmesh_tile_width: None, navmesh_max_slope: None, navmesh_max_step: None,
            clutter_grid: None, clutter_dist: None, no_detail_dist: None, full_detail_dist: None, min_trees_in_forest_square: None, min_rocks_in_rock_square: None,
            surfaces: Vec::new(),
        }
    }
}

impl WorldMeta {
    pub fn new(name: &str, size: u32, cell: f32) -> Self {
        let map_id: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
        let map_id = if map_id.is_empty() { "NewMap".to_string() } else { map_id };
        let side = size as f32 * cell;
        Self {
            max_tile_surfaces: 6, project_id: new_project_id(), geo: None, game_map: None, last_camera: None, planner: None, build_folders: Vec::new(), views: Vec::new(), bake_skip: Vec::new(), snow_skip: Vec::new(), ivy_skip: Vec::new(), signs: Vec::new(), name: name.to_string(), map_id, author: String::new(), terrain_size: size, terrain_cell: cell,
            sea_level: 0.0, easting: 200000.0, northing: 0.0, tile_px: 512, cells_per_tile: 8, tile_cells: 0,
            spawn: [side / 2.0, side / 2.0], latitude: 54.0, longitude: 23.0, write_underground_flag: true, config: MapConfig::default(),
        }
    }
    pub fn size_m(&self) -> f32 {
        self.terrain_size as f32 * self.terrain_cell
    }
    /// Gives the project an id when it has none: see `project_id`.
    pub fn ensure_project_id(&mut self) {
        if self.project_id.is_empty() {
            self.project_id = new_project_id();
        }
    }
    /// Land grid cells per side.
    pub fn land_size(&self) -> u32 {
        self.terrain_size / self.cells_per_tile
    }
    pub fn land_cell(&self) -> f32 {
        self.size_m() / self.land_size() as f32
    }
    pub fn tiles(&self) -> u32 {
        self.land_size() / self.tile_cells()
    }
    /// Distance between tile origins in metres.
    pub fn tile_step(&self) -> f32 {
        self.land_cell() * self.tile_cells() as f32
    }
    /// Land grid cells per side of a satellite tile. Unless chosen, it is `cells_per_tile` as it
    /// always was, and `auto_tile_cells` only where that would not export.
    pub fn tile_cells(&self) -> u32 {
        let fits = |n: u32| n > 0 && self.land_size() % n == 0 && ((self.land_size() / n) as usize).pow(2) <= crate::export::MAX_MATERIALS;
        if fits(self.tile_cells) {
            self.tile_cells
        } else if fits(self.cells_per_tile) {
            self.cells_per_tile
        } else {
            self.auto_tile_cells()
        }
    }
    /// The land cells per tile that the map can use: they divide the land grid and give no more
    /// tiles than a WRP can name.
    pub fn tile_cell_choices(&self) -> Vec<u32> {
        let land = self.land_size().max(1);
        (0..16).map(|k| 1u32 << k).filter(|&n| n <= land && land % n == 0 && ((land / n) as usize).pow(2) <= crate::export::MAX_MATERIALS).collect()
    }
    /// The land cells per tile that make a tile cover about as much ground as the vanilla maps,
    /// whose 512 px tiles step 400-480 m at about 1 m a pixel.
    pub fn auto_tile_cells(&self) -> u32 {
        let want = self.tile_px.max(64) as f32 - 32.0;
        let cell = self.land_cell();
        self.tile_cell_choices()
            .into_iter()
            .min_by(|a, b| ((*a as f32 * cell) - want).abs().total_cmp(&((*b as f32 * cell) - want).abs()).then(a.cmp(b)))
            .unwrap_or(1)
    }
}

/// One surface type of the terrain.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SurfaceLayer {
    pub name: String,
    /// `_ca.paa` detail texture, relative to P:\.
    pub texture: String,
    /// Surface `.rvmat`, relative to P:\.
    pub material: String,
    /// Colour in the mask image.
    pub color: [u8; 3],
}

impl SurfaceLayer {
    /// What a choice of this layer is kept as outside the project (in the library, in tables of
    /// plants): its texture, which the game knows the surface by, else its material, else its
    /// name. [`find_surface`] finds the layer again from any of them.
    pub fn key(&self) -> String {
        [&self.texture, &self.material, &self.name].into_iter().find(|s| !s.trim().is_empty()).cloned().unwrap_or_default()
    }
}

/// A texture or material path as it is compared: lower case, backslashes, without the work
/// drive, the leading backslash, the extension and the `_ca`/`_co` of a colour texture. So
/// `P:\DZ\x\cp_grass_ca.paa`, `dz/x/cp_grass_ca.paa` and `dz\x\cp_grass.rvmat` are the same.
pub fn surface_path_key(path: &str) -> String {
    let p = path.trim().replace('/', "\\").to_ascii_lowercase();
    let p = p.strip_prefix("p:").unwrap_or(&p).trim_start_matches('\\');
    let p = p.rsplit_once('.').filter(|(_, e)| !e.contains('\\') && e.len() <= 5).map_or(p, |(s, _)| s);
    p.strip_suffix("_ca").or_else(|| p.strip_suffix("_co")).unwrap_or(p).to_string()
}

/// The file name a surface is known by, from its texture or material: `cp_grass` for
/// `dz\surfaces\data\terrain\cp_grass_ca.paa` and for `...\cp_grass.rvmat`; a name stays.
pub fn surface_file(path: &str) -> String {
    surface_path_key(path).rsplit('\\').next().unwrap_or_default().to_string()
}

/// Whether `what` is a path (texture or material) and not the name of a layer.
fn is_surface_path(what: &str) -> bool {
    let w = what.to_ascii_lowercase();
    w.contains(['\\', '/']) || w.ends_with(".paa") || w.ends_with(".rvmat")
}

/// The layer `what` stands for: a texture or `.rvmat` path, or the name of a layer.
///
/// The game knows a surface by the file name of its texture (`files` of `CfgSurfaces`), so a
/// path is matched with the texture of each layer first, then with its material. A name is
/// matched with the name of a layer (any case) first, then with the file name of a texture or
/// material, so "cp_grass" also finds a layer called otherwise whose texture is
/// `...\cp_grass_ca.paa`. When layers share a texture the first of them is taken.
pub fn find_surface(layers: &[SurfaceLayer], what: &str) -> Option<usize> {
    let what = what.trim();
    if what.is_empty() {
        return None;
    }
    let filled = |s: &str| !s.trim().is_empty();
    if is_surface_path(what) {
        let key = surface_path_key(what);
        return layers.iter().position(|l| filled(&l.texture) && surface_path_key(&l.texture) == key)
            .or_else(|| layers.iter().position(|l| filled(&l.material) && surface_path_key(&l.material) == key));
    }
    let file = |p: &str| surface_path_key(p).rsplit('\\').next().unwrap_or_default().to_string();
    let lower = what.to_ascii_lowercase();
    layers.iter().position(|l| l.name.trim().eq_ignore_ascii_case(what))
        .or_else(|| layers.iter().position(|l| filled(&l.texture) && file(&l.texture) == lower))
        .or_else(|| layers.iter().position(|l| filled(&l.material) && file(&l.material) == lower))
}

/// Groups of layers that are the same surface in the game: two or more with one texture.
pub fn shared_textures(layers: &[SurfaceLayer]) -> Vec<Vec<usize>> {
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, l) in layers.iter().enumerate().filter(|(_, l)| !l.texture.trim().is_empty()) {
        let key = surface_path_key(&l.texture);
        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, g)) => g.push(i),
            None => groups.push((key, vec![i])),
        }
    }
    groups.into_iter().map(|(_, g)| g).filter(|g| g.len() > 1).collect()
}

/// Gives every layer whose mask colour an earlier layer already has a colour of its own.
/// Returns how many changed.
pub fn separate_layer_colours(layers: &mut [SurfaceLayer]) -> usize {
    let mut changed = 0;
    for i in 1..layers.len() {
        if layers[..i].iter().any(|l| l.color == layers[i].color) {
            let used: Vec<[u8; 3]> = layers.iter().map(|l| l.color).collect();
            layers[i].color = free_layer_colour(&used);
            changed += 1;
        }
    }
    changed
}

/// A colour for a new layer on the mask, far from the colours `used` already, so each layer
/// can be told apart there and in the exported mask image.
pub fn free_layer_colour(used: &[[u8; 3]]) -> [u8; 3] {
    let gap = |c: [u8; 3]| used.iter().map(|u| (0..3).map(|k| (c[k] as i32 - u[k] as i32).abs()).sum::<i32>()).min().unwrap_or(i32::MAX);
    // Hues round the circle by the golden angle, in a few shades.
    let candidates = (0..240).map(|k| {
        let hue = (k as f64 * 0.618_033_988_7).fract();
        let (s, v) = [(0.55, 0.80), (0.70, 0.60), (0.35, 0.90), (0.80, 0.45)][(k / 60) % 4];
        forest_core::species::hsv_to_rgb(hue, s, v)
    });
    let mut best = ([128, 128, 128], -1);
    for c in candidates {
        let g = gap(c);
        if g >= 90 {
            return c;
        }
        if g > best.1 {
            best = (c, g);
        }
    }
    best.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ModShape {
    /// Radius in metres.
    Circle { radius: f32 },
    /// Half extents in metres, rotated by the modifier's yaw.
    Rect { half_x: f32, half_z: f32 },
    /// A strip along a polyline, levelled to `heights` at its points.
    Line {
        points: Vec<[f32; 2]>,
        heights: Vec<f32>,
        half_width: f32,
        /// Segments left alone, such as the gap under a bridge.
        #[serde(default)]
        gaps: Vec<u32>,
        /// Slopes for the sides; without it they follow the blend distance.
        #[serde(default)]
        bank: Option<LineBank>,
        /// The cross-section of a river bed. Older versions do not know it and level a flat
        /// strip to `heights` instead.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        channel: Option<Channel>,
    },
    /// A form of the ground laid as a square of `size` metres: its relief (-1..1) times
    /// `height` metres; see `terrain_stamps`.
    Stamp {
        stamp: crate::edit::Stamp,
        size: f32,
        height: f32,
    },
    /// Basins dug under water standing at their own level.
    Pond {
        areas: Vec<PondArea>,
        /// Depth of the floor under the water, in metres.
        depth: f32,
        /// Width of the slope from the shore down to the floor, in metres.
        blend: f32,
        /// Width of the strip around a basin raised to hold the water, in metres.
        bank: f32,
    },
}

/// The outline of one pond and the level of its water.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PondArea {
    pub points: Vec<[f32; 2]>,
    pub level: f32,
    /// Optional per-area basin depth override (older projects omit this and use `ModShape::Pond::depth`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f32>,
    /// Optional per-area rim blend override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blend: Option<f32>,
    /// Optional per-area bank width override (`0.0` disables raised dikes around swamp pools).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank: Option<f32>,
}

impl PondArea {
    fn contains(&self, x: f32, z: f32) -> bool {
        let mut inside = false;
        let mut b = *self.points.last().unwrap_or(&[0.0, 0.0]);
        for a in &self.points {
            if (a[1] > z) != (b[1] > z) && x < a[0] + (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]) {
                inside = !inside;
            }
            b = *a;
        }
        inside
    }
    /// Distance to the outline: negative inside.
    fn signed_distance(&self, x: f32, z: f32) -> f32 {
        let mut d = f32::MAX;
        let mut b = *self.points.last().unwrap_or(&[0.0, 0.0]);
        for a in &self.points {
            d = d.min(segment_distance(b, *a, x, z).0);
            b = *a;
        }
        if self.contains(x, z) { -d } else { d }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub enum ModMode {
    /// Level the shape to one height.
    Flatten,
    /// Move the terrain by `amount` metres, keeping its shape.
    Offset,
    /// Only raise terrain that lies below the target.
    Fill,
    /// Only lower terrain that lies above the target.
    Cut,
}

/// Non-destructive height change, usually attached to an object.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct TerrainModifier {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub shape: ModShape,
    pub mode: ModMode,
    /// Target height for flatten, fill and cut; `None` uses the base height at the centre.
    pub target: Option<f32>,
    /// Metres added to the target, or moved in offset mode.
    pub amount: f32,
    /// Width of the blend to the untouched terrain in metres.
    pub falloff: f32,
    /// Id of the object the modifier follows.
    pub attached: Option<u32>,
    /// Levels the ground to the height the object stands at, which moves with it.
    #[serde(default)]
    pub follow: bool,
}

impl TerrainModifier {
    /// Half size of the bounding square including the falloff.
    pub fn reach(&self) -> f32 {
        self.falloff + match &self.shape {
            ModShape::Circle { radius } => *radius,
            ModShape::Rect { half_x, half_z } => (half_x * half_x + half_z * half_z).sqrt(),
            ModShape::Stamp { size, .. } => size * std::f32::consts::FRAC_1_SQRT_2,
            ModShape::Pond { areas, bank, .. } => bank * 1.15 + self.falloff * 0.15 + areas.iter().flat_map(|a| &a.points).map(|p| (p[0] - self.x).abs().max((p[1] - self.z).abs())).fold(0.0, f32::max) * std::f32::consts::SQRT_2,
            ModShape::Line { points, half_width, channel, .. } => half_width + channel.as_ref().and_then(|c| c.levee.as_ref()).map_or(0.0, |l| (l.reach() - self.falloff).max(0.0)) + points.iter().map(|p| (p[0] - self.x).abs().max((p[1] - self.z).abs())).fold(0.0, f32::max),
        }
    }
    /// A terrain stamp, which shapes the land other modifiers are laid on.
    pub fn is_form(&self) -> bool {
        matches!(self.shape, ModShape::Stamp { .. })
    }
    /// The height a stamp adds at a world position: its relief there times its height; 0 for
    /// other shapes and outside the stamp.
    #[inline]
    pub fn relief(&self, x: f32, z: f32, sin: f32, cos: f32) -> f32 {
        let ModShape::Stamp { stamp, size, height } = &self.shape else { return 0.0 };
        let (dx, dz) = (x - self.x, z - self.z);
        let half = (size * 0.5).max(0.01);
        let (u, v) = (dx * cos - dz * sin, dx * sin + dz * cos);
        // The raster runs east and south.
        stamp.sample(u / half, -v / half) * height
    }
    /// Blend weight at a world position: 1 inside the shape, down to 0 at the falloff edge.
    #[inline]
    pub fn weight(&self, x: f32, z: f32, sin: f32, cos: f32) -> f32 {
        let (dx, dz) = (x - self.x, z - self.z);
        let d = match &self.shape {
            ModShape::Circle { radius } => (dx * dx + dz * dz).sqrt() - radius,
            ModShape::Pond { areas, .. } => areas.iter().map(|a| a.signed_distance(x, z)).fold(f32::MAX, f32::min),
            ModShape::Line { points, half_width, .. } => points.windows(2).map(|w| segment_distance(w[0], w[1], x, z).0).fold(f32::MAX, f32::min) - half_width,
            ModShape::Rect { half_x, half_z } => rect_distance(dx, dz, sin, cos, *half_x, *half_z),
            ModShape::Stamp { size, .. } => rect_distance(dx, dz, sin, cos, size * 0.5, size * 0.5),
        };
        if d <= 0.0 {
            1.0
        } else if d >= self.falloff || self.falloff <= 0.0 {
            0.0
        } else {
            let t = 1.0 - d / self.falloff;
            t * t * (3.0 - 2.0 * t)
        }
    }
}

fn default_tile_surfaces() -> u8 {
    6
}

/// Resamples terrain data in place (usable on a worker thread without cloning the whole world).
pub fn resize_terrain_data(
    meta: &mut WorldMeta,
    base: &mut Heightmap,
    height: &mut Heightmap,
    holes: &mut std::collections::BTreeSet<[u32; 2]>,
    modifiers: &[TerrainModifier],
    new_size: u32,
    smooth: bool,
) {
    let new_size = new_size.max(64);
    let old_cell = meta.terrain_cell.max(1e-6);
    let size_m = meta.size_m();
    let new_cell = size_m / new_size as f32;
    let resampled = base.resample(new_size as usize, smooth);
    *base = resampled;
    *height = base.clone();

    // Remap terrain holes so each old hole cell covers the matching world area on the new grid.
    if !holes.is_empty() {
        let mut next_holes = std::collections::BTreeSet::new();
        let max_c = new_size.saturating_sub(1);
        for &[hx, hz] in holes.iter() {
            let x0 = ((hx as f32 * old_cell) / new_cell).floor().max(0.0) as u32;
            let x1 = ((((hx + 1) as f32 * old_cell) / new_cell).ceil() as u32).saturating_sub(1).min(max_c);
            let z0 = ((hz as f32 * old_cell) / new_cell).floor().max(0.0) as u32;
            let z1 = ((((hz + 1) as f32 * old_cell) / new_cell).ceil() as u32).saturating_sub(1).min(max_c);
            for z in z0..=z1.max(z0).min(max_c) {
                for x in x0..=x1.max(x0).min(max_c) {
                    next_holes.insert([x, z]);
                }
            }
        }
        *holes = next_holes;
    }

    meta.terrain_size = new_size;
    meta.terrain_cell = new_cell;
    // Keep `cells_per_tile` valid for WRP export (`terrain_size % cpt == 0 && land_size % cpt == 0`).
    let mut cpt = meta.cells_per_tile.max(1);
    while cpt > 1 && (new_size % cpt != 0 || (new_size / cpt) % cpt != 0) {
        cpt /= 2;
    }
    meta.cells_per_tile = cpt.max(1);
    // A chosen tile size that no longer divides the land grid goes back to the automatic one.
    if meta.tile_cells != 0 && !meta.tile_cell_choices().contains(&meta.tile_cells) {
        meta.tile_cells = 0;
    }

    let area = base.full_rect();
    apply_all_modifiers(height, base, modifiers, area);
}

/// Applies all enabled modifiers in order: terrain stamps first, then general modifiers and pond
/// banks (which never raise ground inside another pond), then pond basins carved last so adjacent
/// ponds never bury each other.
pub fn apply_all_modifiers(height: &mut Heightmap, base: &Heightmap, modifiers: &[TerrainModifier], area: Rect) {
    let forms = modifiers.iter().filter(|m| m.enabled && m.is_form());
    let rest = modifiers.iter().filter(|m| m.enabled && !m.is_form());
    let mut ponds: Vec<&TerrainModifier> = Vec::new();
    for m in forms.chain(rest) {
        if matches!(m.shape, ModShape::Pond { .. }) {
            ponds.push(m);
        } else {
            apply_modifier(height, base, m, area);
        }
    }
    if !ponds.is_empty() {
        apply_ponds(height, &ponds, area);
    }
}

/// Lays one modifier over `height` within `area`; `base` is the terrain targets are read from.
pub(crate) fn apply_modifier(height: &mut Heightmap, base: &Heightmap, m: &TerrainModifier, area: Rect) {
    let cell = base.cell;
    let Some(r) = base.rect_around(m.x, m.z, m.reach()) else { return };
    let (x0, y0, x1, y1) = (r.x0.max(area.x0), r.y0.max(area.y0), r.x1.min(area.x1), r.y1.min(area.y1));
    if x0 > x1 || y0 > y1 {
        return;
    }
    if matches!(m.shape, ModShape::Line { .. }) {
        apply_line(height, m, Rect { x0, y0, x1, y1 }, false);
        return;
    }
    if matches!(m.shape, ModShape::Pond { .. }) {
        apply_ponds(height, &[m], Rect { x0, y0, x1, y1 });
        return;
    }
    let (sin, cos) = m.yaw.to_radians().sin_cos();
    let target = m.target.unwrap_or_else(|| base.sample(m.x, m.z)) + m.amount;
    let cols = height.cols;
    let apply_row = |j: usize, row: &mut [f32]| {
        let wz = j as f32 * cell;
        for i in x0..=x1 {
            let wx = i as f32 * cell;
            let w = m.weight(wx, wz, sin, cos);
            if w <= 0.0 {
                continue;
            }
            let h = row[i];
            // A stamp lays its relief on the level, or on the ground as it is.
            let relief = m.relief(wx, wz, sin, cos);
            let goal = match m.mode {
                ModMode::Flatten => target + relief,
                ModMode::Offset => h + m.amount + relief,
                ModMode::Fill => h.max(target + relief),
                ModMode::Cut => h.min(target + relief),
            };
            row[i] = h + (goal - h) * w;
        }
    };
    if y1 - y0 >= 32 {
        use rayon::prelude::*;
        height.data[y0 * cols..(y1 + 1) * cols]
            .par_chunks_mut(cols)
            .enumerate()
            .for_each(|(off, row)| apply_row(y0 + off, row));
    } else {
        for j in y0..=y1 {
            let start = j * cols;
            apply_row(j, &mut height.data[start..start + cols]);
        }
    }
}

/// Distance from a point to a rectangle of half sides `hx` and `hz` turned by the angle of
/// `sin` and `cos`; less than 0 inside.
fn rect_distance(dx: f32, dz: f32, sin: f32, cos: f32, hx: f32, hz: f32) -> f32 {
    let u = dx * cos - dz * sin;
    let v = dx * sin + dz * cos;
    let (a, b) = (u.abs() - hx, v.abs() - hz);
    let out = (a.max(0.0).powi(2) + b.max(0.0).powi(2)).sqrt();
    out + a.max(b).min(0.0)
}

/// Distance from a point to a segment, and how far along the segment its nearest point is.
pub(crate) fn segment_distance(a: [f32; 2], b: [f32; 2], x: f32, z: f32) -> (f32, f32) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-4)).clamp(0.0, 1.0);
    (((a[0] + dx * t - x).powi(2) + (a[1] + dz * t - z).powi(2)).sqrt(), t)
}

/// Quintic smootherstep (zero first and second derivative at both ends) for natural terrain blends.
#[inline]
fn smootherstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

/// Smooth deterministic world-space variation in `[0.86, 1.14]` so pond banks look organic rather
/// than ruler-straight on slopes.
#[inline]
fn bank_variation(x: f32, z: f32) -> f32 {
    let n = (x * 0.047 + z * 0.031).sin() * 0.55
        + (x * 0.023 - z * 0.059 + 1.7).sin() * 0.45;
    1.0 + n * 0.14
}

struct PondEntry<'a> {
    area: &'a PondArea,
    bounds: [f32; 4],
    min_extent: f32,
    depth: f32,
    blend: f32,
    bank: f32,
    falloff: f32,
}

/// Shapes terrain for all ponds in two passes:
/// 1. Gentle banks around low shores (fading smoothly out before any neighbouring pond's basin).
/// 2. Basin carving inside each pond, so adjacent ponds never bury one another and small ponds
///    still reach their full depth.
fn apply_ponds(height: &mut Heightmap, mods: &[&TerrainModifier], area: Rect) {
    let cell = height.cell;
    let mut entries: Vec<PondEntry<'_>> = Vec::new();
    for m in mods {
        let ModShape::Pond { areas, depth, blend, bank } = &m.shape else { continue };
        for a in areas.iter().filter(|a| a.points.len() >= 3) {
            let bounds = a.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
            });
            let min_extent = (bounds[2] - bounds[0]).min(bounds[3] - bounds[1]).max(cell);
            entries.push(PondEntry {
                area: a,
                bounds,
                min_extent,
                depth: a.depth.unwrap_or(*depth),
                blend: a.blend.unwrap_or(*blend),
                bank: a.bank.unwrap_or(*bank),
                falloff: m.falloff,
            });
        }
    }
    if entries.is_empty() {
        return;
    }

    let lo = |v: f32, min: usize| (((v) / cell).floor().max(min as f32)) as usize;
    let hi = |v: f32, max: usize| (((v) / cell).ceil().max(0.0) as usize).min(max);

    // Pass 1: raise low ground around shores with a narrow rim and a long, smooth slope.
    for (idx, e) in entries.iter().enumerate() {
        if e.bank <= 0.0 {
            continue;
        }
        let outer = e.bank + e.falloff;
        if outer <= 0.0 {
            continue;
        }
        let max_reach = outer * 1.15;
        let x0 = lo(e.bounds[0] - max_reach, area.x0);
        let x1 = hi(e.bounds[2] + max_reach, area.x1);
        let y0 = lo(e.bounds[1] - max_reach, area.y0);
        let y1 = hi(e.bounds[3] + max_reach, area.y1);
        if x0 > x1 || y0 > y1 {
            continue;
        }
        let shore = e.area.level + 0.25;
        // Keep only a narrow crest right at the shoreline so the bank slopes naturally into hillsides.
        let rim_width = (e.bank * 0.15).clamp(0.0, 2.5).min(outer * 0.25);

        // Pre-filter other ponds whose bounding box can touch this bank.
        let neighbours: Vec<&PondEntry<'_>> = entries
            .iter()
            .enumerate()
            .filter(|&(j, o)| {
                j != idx
                    && o.bounds[2] + 6.0 >= e.bounds[0] - max_reach
                    && o.bounds[0] - 6.0 <= e.bounds[2] + max_reach
                    && o.bounds[3] + 6.0 >= e.bounds[1] - max_reach
                    && o.bounds[1] - 6.0 <= e.bounds[3] + max_reach
            })
            .map(|(_, o)| o)
            .collect();

        for j in y0..=y1 {
            let wz = j as f32 * cell;
            for i in x0..=x1 {
                let wx = i as f32 * cell;
                let v = height.at(i, j);
                if v >= shore {
                    continue;
                }
                let d = e.area.signed_distance(wx, wz);
                let varied_outer = rim_width + (outer - rim_width) * bank_variation(wx, wz);
                if d >= varied_outer {
                    continue;
                }
                let mut k = if d <= rim_width {
                    1.0
                } else {
                    let span = (varied_outer - rim_width).max(1e-4);
                    smootherstep(1.0 - (d - rim_width) / span)
                };
                // Never raise ground inside another pond; fade smoothly to zero at its shore.
                for other in &neighbours {
                    if wx < other.bounds[0] - 6.0 || wx > other.bounds[2] + 6.0 || wz < other.bounds[1] - 6.0 || wz > other.bounds[3] + 6.0 {
                        continue;
                    }
                    let od = other.area.signed_distance(wx, wz);
                    if od <= 0.0 {
                        k = 0.0;
                        break;
                    }
                    let fade = (other.blend * 0.5).clamp(2.0, 6.0);
                    if od < fade {
                        k *= smootherstep(od / fade);
                    }
                }
                if k > 0.0 {
                    height.set(i, j, v + (shore - v) * k);
                }
            }
        }
    }

    // Pass 2: carve every pond's basin so neighbouring banks never fill a pond and small ponds reach full depth.
    for e in &entries {
        let x0 = lo(e.bounds[0], area.x0);
        let x1 = hi(e.bounds[2], area.x1);
        let y0 = lo(e.bounds[1], area.y0);
        let y1 = hi(e.bounds[3], area.y1);
        if x0 > x1 || y0 > y1 {
            continue;
        }
        let floor = e.area.level - e.depth;
        // Scale down the shore-to-floor blend on small ponds so the middle still reaches `floor`.
        let eff_blend = e.blend.min((e.min_extent * 0.4).max(cell));
        for j in y0..=y1 {
            let wz = j as f32 * cell;
            for i in x0..=x1 {
                let wx = i as f32 * cell;
                let d = e.area.signed_distance(wx, wz);
                if d > 0.0 {
                    continue;
                }
                let v = height.at(i, j);
                let k = if eff_blend > 0.0 { smootherstep(-d / eff_blend) } else { 1.0 };
                let goal = v + (v.min(floor) - v) * k;
                height.set(i, j, v.min(goal));
            }
        }
    }
}

/// Levels the terrain along a strip. Walks the segments, so a long road costs no more than
/// the ground it actually covers.
fn apply_line(height: &mut Heightmap, m: &TerrainModifier, area: Rect, bed_only: bool) {
    let ModShape::Line { points, heights, half_width, gaps, bank, channel } = &m.shape else { return };
    let (x0, y0) = (area.x0, area.y0);
    let (w, h) = (area.x1 - x0 + 1, area.y1 - y0 + 1);
    // Distance to the line, and where along it: the segment and how far along that.
    let mut best = vec![(f32::MAX, 0u32, 0.0f32); w * h];
    let cell = height.cell;
    let levee = channel.as_ref().and_then(|c| c.levee.as_ref());
    let reach = half_width + m.falloff.max(levee.map_or(0.0, |l| l.reach()));
    for (index, (seg, _)) in points.windows(2).zip(heights.windows(2)).enumerate() {
        if gaps.contains(&(index as u32)) {
            continue;
        }
        let bounds = |lo: f32, hi: f32, min: usize, max: usize| (((lo - reach) / cell).floor().max(min as f32) as usize, ((hi + reach) / cell).ceil().min(max as f32) as usize);
        let (i0, i1) = bounds(seg[0][0].min(seg[1][0]), seg[0][0].max(seg[1][0]), area.x0, area.x1);
        let (j0, j1) = bounds(seg[0][1].min(seg[1][1]), seg[0][1].max(seg[1][1]), area.y0, area.y1);
        for j in j0..=j1 {
            for i in i0..=i1 {
                let (d, t) = segment_distance(seg[0], seg[1], i as f32 * cell, j as f32 * cell);
                let slot = &mut best[(j - y0) * w + i - x0];
                if d < slot.0 {
                    *slot = (d, index as u32, t);
                }
            }
        }
    }
    for j in 0..h {
        for i in 0..w {
            let (d, index, t) = best[j * w + i];
            if d >= reach {
                continue;
            }
            let k = index as usize;
            let along = |v: &[f32]| v.get(k).map_or(0.0, |a| a + (v.get(k + 1).unwrap_or(a) - a) * t);
            if let Some(c) = channel {
                if !bed_only {
                    let half = along(&c.half);
                    let v = height.at(x0 + i, y0 + j);
                    let here = c.at((x0 + i) as f32 * cell, (y0 + j) as f32 * cell);
                    let mut goal = channel_height(v, d, along(&c.level), half, &here, half + m.falloff, cell);
                    if let Some(l) = &c.levee {
                        // Not round the ends of the river, where it starts and where it runs
                        // into other water.
                        let segments = points.len() - 1;
                        let start = t <= 0.0 && (k == 0 || gaps.contains(&(k as u32 - 1)));
                        let end = t >= 1.0 && (k + 1 == segments || gaps.contains(&(k as u32 + 1)));
                        let (a, b) = (points[k], points[k + 1]);
                        let (px, pz) = ((x0 + i) as f32 * cell - a[0], (y0 + j) as f32 * cell - a[1]);
                        let right = px * (b[1] - a[1]) - pz * (b[0] - a[0]) > 0.0;
                        let side = l.side == 0 || (l.side > 0) == right;
                        if !start && !end && side && d > half {
                            let ridge = l.ridge(d - half, along(&c.level));
                            if ridge > goal {
                                goal += (ridge - goal) * l.share((x0 + i) as f32 * cell, (y0 + j) as f32 * cell);
                            }
                        }
                    }
                    height.set(x0 + i, y0 + j, goal);
                }
                continue;
            }
            let goal = along(heights);
            if bed_only {
                // Laid again after every other line, so that no bank covers a road or a track.
                if d <= *half_width + bank.as_ref().map_or(0.0, |b| b.shoulder) {
                    height.set(x0 + i, y0 + j, goal + m.amount);
                }
                continue;
            }
            let v = height.at(x0 + i, y0 + j);
            height.set(x0 + i, y0 + j, strip_height(v, goal + m.amount, d, *half_width, m.falloff, bank));
        }
    }
}

/// What ground at height `v` becomes `d` metres from the middle of a strip levelled to `level`,
/// with banks or else a blend over `falloff` metres beside it.
pub(crate) fn strip_height(v: f32, level: f32, d: f32, half_width: f32, falloff: f32, bank: &Option<LineBank>) -> f32 {
    let Some(b) = bank else {
        let k = if d <= half_width || falloff <= 0.0 { 1.0 } else { let t = 1.0 - (d - half_width) / falloff; t * t * (3.0 - 2.0 * t) };
        return v + (level - v) * k;
    };
    let reach = half_width + falloff;
    let bed = half_width + b.shoulder;
    // A ditch only makes sense where the road does not stand above the ground.
    let width = if b.ditch_depth > 0.0 && v >= level - 0.3 { b.ditch_width } else { 0.0 };
    if d <= bed {
        level
    } else if d < bed + width {
        level - b.ditch_depth * (std::f32::consts::PI * (d - bed) / width).sin()
    } else {
        let run = d - bed - width;
        let side = if v < level { (level - b.fill * run).max(v) } else { (level + b.cut * run).min(v) };
        // Far banks fade out instead of ending in a step.
        let fade = ((reach - d) / (0.3 * (reach - bed - width)).max(0.01)).clamp(0.0, 1.0);
        v + (side - v) * fade
    }
}

/// The bed of a river along a line strip: rounded under the water, with banks rising from its
/// edge at a slope and a low bank raised where the ground lies lower than the water.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Channel {
    /// Water level at each point of the line.
    pub level: Vec<f32>,
    /// Half the width of the water at each point.
    pub half: Vec<f32>,
    /// Depth of the water in the middle, in metres.
    pub depth: f32,
    /// Tangent of the slope of the banks.
    pub bank: f32,
    /// Fords, where a road runs through the water: x, z and how far round they reach. There the
    /// banks are gentle and the water shallow, so a car can drive through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fords: Vec<[f32; 3]>,
    /// Earth banks raised along the river. Older versions leave them out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub levee: Option<Levee>,
}

/// An earth bank along a river that keeps its floods in: a ridge with a flat top and sloped
/// faces, following the water at a distance, its top a set height above the water.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Levee {
    /// Height of the top above the water, in metres.
    pub height: f32,
    /// From the edge of the water to the middle of the top, in metres.
    pub gap: f32,
    /// Width of the top, in metres.
    pub top: f32,
    /// Tangent of the slope of the faces.
    pub slope: f32,
    /// On the left bank looking downstream (-1), the right (1) or both (0).
    pub side: i8,
    /// Where roads cross the river: x, z and how far round the levee is left out, so the road
    /// keeps its way. It comes down gently over 10 m beyond that.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub gaps: Vec<[f32; 3]>,
}

impl Levee {
    /// How far past the edge of the water it may reach.
    pub fn reach(&self) -> f32 {
        self.gap + self.top * 0.5 + (self.height + 6.0) / self.slope.max(0.05)
    }
    /// The height of the levee `d` metres from the edge of water at `level`; the ground is
    /// raised to it where it is lower.
    pub fn ridge(&self, d: f32, level: f32) -> f32 {
        level + self.height - ((d - self.gap).abs() - self.top * 0.5).max(0.0) * self.slope
    }
    /// How much of the levee stands at `x`, `z`: 0 in a gap for a road, 1 away from them.
    pub fn share(&self, x: f32, z: f32) -> f32 {
        self.gaps.iter().map(|g| (((g[0] - x).hypot(g[1] - z) - g[2]) / 10.0).clamp(0.0, 1.0)).fold(1.0, f32::min)
    }
}

/// Tangent of the banks at a ford, and the deepest its water is.
pub const FORD_BANK: f32 = 0.12;
pub const FORD_DEPTH: f32 = 0.35;

impl Channel {
    /// The channel as it is at `x`, `z`: at a ford gentle and shallow, fading to the usual
    /// over the last quarter of the ford's reach.
    fn at(&self, x: f32, z: f32) -> std::borrow::Cow<'_, Channel> {
        let near = self.fords.iter().map(|f| 1.0 - (((f[0] - x).hypot(f[1] - z) / f[2].max(0.1) - 0.75) / 0.25).clamp(0.0, 1.0)).fold(0.0f32, f32::max);
        if near <= 0.0 {
            return std::borrow::Cow::Borrowed(self);
        }
        let mix = |a: f32, b: f32| a + (b - a) * near;
        std::borrow::Cow::Owned(Channel { level: Vec::new(), half: Vec::new(), depth: mix(self.depth, self.depth.min(FORD_DEPTH)), bank: mix(self.bank, self.bank.min(FORD_BANK)), fords: Vec::new(), levee: None })
    }
}

/// What ground at height `v` becomes `d` metres from the middle of a river with its water at
/// `level`, `half` metres wide each way; the banks fade out at `reach`. Only carves down into
/// the terrain (never raises artificial levees above the original ground). At the waterline
/// (`d = half`), the bank starts with the same slope as the bed (`C¹` continuous) and ramps up
/// to `c.bank` over ~1.5 terrain cells so diagonal rivers do not form stepped grid sawteeth.
pub(crate) fn channel_height(v: f32, d: f32, level: f32, half: f32, c: &Channel, reach: f32, cell: f32) -> f32 {
    if d <= half {
        let u = d / half.max(0.01);
        return v.min(level - c.depth * (1.0 - u * u));
    }
    let run = d - half;
    let s0 = (2.0 * c.depth / half.max(0.5)).min(c.bank);
    let ramp = (cell * 1.5).max(half * 0.4).clamp(4.0, 16.0);
    let bank = if c.bank > s0 {
        if run <= ramp {
            level + s0 * run + 0.5 * (c.bank - s0) * (run * run / ramp)
        } else {
            level + 0.5 * (s0 + c.bank) * ramp + c.bank * (run - ramp)
        }
    } else {
        level + c.bank * run
    };
    let side = v.min(bank);
    let t = ((reach - d) / (0.5 * (reach - half)).max(0.01)).clamp(0.0, 1.0);
    let fade = t * t * (3.0 - 2.0 * t);
    v + (side - v) * fade
}

/// The sides of a road bed, set by slopes instead of a blend distance.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct LineBank {
    /// Level strip beside the road, in metres.
    pub shoulder: f32,
    /// Tangent of the slope of an embankment.
    pub fill: f32,
    /// Tangent of the slope of a cutting.
    pub cut: f32,
    pub ditch_depth: f32,
    pub ditch_width: f32,
}

impl LineBank {
    pub fn of(g: &RoadGrading) -> LineBank {
        LineBank { shoulder: g.shoulder, fill: g.fill_slope.to_radians().tan(), cut: g.cut_slope.to_radians().tan(), ditch_depth: g.ditch_depth, ditch_width: g.ditch_width }
    }
}

/// How the terrain is shaped under a road.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RoadGrading {
    /// Level strip on each side of the road, in metres.
    pub shoulder: f32,
    /// Shape the sides as embankments and cuttings instead of a plain blend.
    pub embankment: bool,
    /// Steepest embankment, in degrees.
    pub fill_slope: f32,
    /// Steepest cutting, in degrees.
    pub cut_slope: f32,
    /// How far banks may reach from the road bed, in metres.
    pub max_bank: f32,
    pub ditch_depth: f32,
    pub ditch_width: f32,
    /// How far heights along the road are evened out, in metres.
    pub smooth: f32,
    /// Steepest climb along the road in percent; 0 for no limit.
    pub max_grade: f32,
    /// Raises or lowers the whole road bed, in metres.
    pub raise: f32,
}

impl Default for RoadGrading {
    fn default() -> Self {
        Self { shoulder: 1.0, embankment: true, fill_slope: 33.0, cut_slope: 40.0, max_bank: 40.0, ditch_depth: 0.0, ditch_width: 2.0, smooth: 28.0, max_grade: 0.0, raise: 0.0 }
    }
}

/// A road or other line drawn on the map.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct MapLine {
    pub name: String,
    /// `road family` such as `asf2`, or free text for shapes without models.
    pub family: String,
    pub points: Vec<[f32; 2]>,
    pub width: f32,
}

/// A model added to a road type: `category` 3 straight, 4 curve, 6 end.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct RoadPart {
    pub family: String,
    pub category: u32,
    pub path: String,
}

/// A custom road type defined in the Road catalog, usable in both classic routes (with its
/// parts) and generated roads (with its own width, texture, material and surface).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CustomRoad {
    /// Family name as road lists show it (e.g. `my_highway`).
    pub family: String,
    /// Whole width in metres, shoulders included.
    pub width: f32,
    /// Colour texture path on the work drive (`mymod\roads\data\road_ca.paa`) or `project:<name>`.
    pub texture: String,
    /// Material path on the work drive (`.rvmat`); empty uses the default for paved or unpaved.
    pub material: String,
    /// Roadway surface (`dz\surfaces\data\roadway\*_ext.tga`), setting footsteps and grip.
    pub roadway: String,
    /// In-game map kind (`main road`, `road`, `track`).
    pub map: String,
    /// Length of road one repeat of the texture covers, m.
    pub period: f32,
    /// Whether the road is paved (asphalt/concrete) rather than gravel or dirt.
    pub paved: bool,
}

impl Default for CustomRoad {
    fn default() -> Self {
        Self::from_preset("", "asf2")
    }
}

impl CustomRoad {
    /// Starts a custom road with the look of a built-in road type (`asf1`, `asf2`, `asf3`,
    /// `city`, `grav`, `mud`).
    pub fn from_preset(family: &str, preset: &str) -> Self {
        let s = crate::road_net::RoadStyle::builtin(preset);
        Self {
            family: family.to_string(),
            width: s.width,
            texture: s.texture,
            material: s.material,
            roadway: s.roadway,
            map: s.map,
            period: s.period,
            paved: s.paved,
        }
    }

    pub fn from_style(family: &str, s: &crate::road_net::RoadStyle) -> Self {
        Self {
            family: family.to_string(),
            width: s.width,
            texture: s.texture.clone(),
            material: s.material.clone(),
            roadway: s.roadway.clone(),
            map: s.map.clone(),
            period: s.period,
            paved: s.paved,
        }
    }

    pub fn to_style(&self) -> crate::road_net::RoadStyle {
        let fallback = crate::road_net::RoadStyle::builtin(if self.paved { "asf2" } else { "grav" });
        crate::road_net::RoadStyle {
            width: if self.width > 0.5 { self.width } else { fallback.width },
            texture: if self.texture.trim().is_empty() { fallback.texture } else { self.texture.trim().to_string() },
            material: if self.material.trim().is_empty() { fallback.material } else { self.material.trim().to_string() },
            roadway: if self.roadway.trim().is_empty() { fallback.roadway } else { self.roadway.trim().to_string() },
            map: if self.map.trim().is_empty() { fallback.map } else { self.map.trim().to_string() },
            period: if self.period > 0.2 { self.period } else { fallback.period },
            paved: self.paved,
        }
    }
}

/// The driving surface of a bridge: level, from one bank to the other.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct BridgeDeck {
    pub from: [f32; 2],
    pub to: [f32; 2],
    pub height: f32,
    /// Only the gap in the terrain matters: the heights around it are designed already.
    #[serde(default)]
    pub free: bool,
}

/// A road or track that stays editable: its waypoints and the objects fitted to them.
#[derive(Clone, Serialize, Deserialize)]
pub struct RoadRoute {
    pub name: String,
    pub family: String,
    /// Waypoints the user controls.
    pub points: Vec<[f32; 2]>,
    /// The centre line of the fitted models.
    pub centerline: Vec<[f32; 2]>,
    /// Ids of the models that make up the route.
    pub objects: Vec<u32>,
    /// Stable identity, for the generators that follow this route.
    #[serde(default)]
    pub id: u64,
    /// Bridges of the route, kept so the terrain can be ramped up to them.
    #[serde(default)]
    pub decks: Vec<BridgeDeck>,
    /// Searched across the terrain, or fitted straight along the waypoints.
    pub terrain_route: bool,
    pub settings: dayz_road_tool::document::RoutingSettings,
    /// Level the terrain under the route with a modifier.
    #[serde(default)]
    pub grade: bool,
    #[serde(default = "default_grade_width")]
    pub grade_width: f32,
    #[serde(default = "default_grade_falloff")]
    pub grade_falloff: f32,
    #[serde(default)]
    pub grading: RoadGrading,
    /// (x, z, height) of the designed line, when cut and fill limits or rigid track decide it.
    #[serde(default)]
    pub profile: Vec<[f32; 3]>,
    /// The modifier that levels the terrain under this route.
    #[serde(default)]
    pub modifier: Option<u64>,
    /// The road pieces of the last fit, in order, so the route can go on from either end
    /// without fitting the rest again.
    #[serde(default)]
    pub parts: Vec<dayz_road_tool::roads::PlacedPart>,
    /// The waypoints of the last fit.
    #[serde(default)]
    pub fitted: Vec<[f32; 2]>,
    /// How the route was laid, and so how it is edited.
    #[serde(default)]
    pub method: RouteMethod,
    /// The route is a motorway: its line is the middle between two carriageways, and its models
    /// are those of both with their crash barriers. Older versions show it, and lay one road when
    /// its line is changed there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motorway: Option<crate::road_net::motorway::Motorway>,
}

/// The centre line of a road, classic or generated.
#[derive(Clone, Debug)]
pub struct RoadLine {
    pub id: u64,
    pub name: String,
    pub family: String,
    pub line: Vec<[f32; 2]>,
    /// The parts of it on the ground, where things can stand beside it.
    pub on_ground: Vec<Vec<[f32; 2]>>,
}

impl From<&RoadRoute> for RoadLine {
    fn from(r: &RoadRoute) -> RoadLine {
        RoadLine { id: r.id, name: r.name.clone(), family: r.family.clone(), line: r.centerline.clone(), on_ground: r.on_ground() }
    }
}

impl From<crate::road_net::WholeRoad> for RoadLine {
    fn from(r: crate::road_net::WholeRoad) -> RoadLine {
        RoadLine { id: r.id, name: crate::team::road_name(&r.family, r.id), family: r.family, line: r.line, on_ground: r.on_ground }
    }
}

/// How a road is laid: models fitted to clicked points when they are all there, fitted while
/// the mouse moves, or chosen piece by piece.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum RouteMethod {
    #[default]
    Points,
    Live,
    Parts,
}

/// A move over the map as the gizmo makes it: a turn by `yaw` degrees about `pivot`, the way
/// objects turn, then a shift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub pivot: [f32; 2],
    pub yaw: f32,
    pub shift: [f32; 2],
}

impl Motion {
    /// The motion that took an object from `before` to `after` about `pivot`.
    pub fn between(before: &crate::objects::Obj, after: &crate::objects::Obj, pivot: [f32; 2]) -> Self {
        let yaw = after.yaw - before.yaw;
        let m = Motion { pivot, yaw, shift: [0.0, 0.0] };
        let turned = m.apply([before.x, before.z]);
        Motion { shift: [after.x - turned[0], after.z - turned[1]], ..m }
    }
    pub fn is_still(&self) -> bool {
        self.yaw.abs() < 1e-4 && self.shift[0].abs() < 1e-4 && self.shift[1].abs() < 1e-4
    }
    /// The motion that takes everything back.
    pub fn back(&self) -> Self {
        let turned = Motion { pivot: [0.0; 2], yaw: -self.yaw, shift: [0.0; 2] }.apply(self.shift);
        Motion { pivot: self.pivot, yaw: -self.yaw, shift: [-turned[0], -turned[1]] }
    }
    pub fn apply(&self, p: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.yaw.to_radians().sin_cos();
        let (rx, rz) = (p[0] - self.pivot[0], p[1] - self.pivot[1]);
        [self.pivot[0] + rx * cos + rz * sin + self.shift[0], self.pivot[1] - rx * sin + rz * cos + self.shift[1]]
    }
    fn apply64(&self, p: [f64; 2]) -> [f64; 2] {
        let q = self.apply([p[0] as f32, p[1] as f32]);
        [q[0] as f64, q[1] as f64]
    }
}

impl RoadRoute {
    /// The roads of the route: itself, or the two carriageways of a motorway, each running the way
    /// its traffic goes.
    pub fn lines(&self) -> Vec<RoadLine> {
        let Some(m) = &self.motorway else { return vec![self.into()] };
        [m.gap * 0.5, -m.gap * 0.5].map(|by| {
            let side = |l: &Vec<[f32; 2]>| {
                let mut l = crate::road_net::motorway::beside(l, by);
                if by < 0.0 { l.reverse(); }
                l
            };
            RoadLine { line: side(&self.centerline), on_ground: self.on_ground().iter().map(side).collect(), ..self.into() }
        }).into()
    }

    /// The stretches of its line between its bridges.
    pub fn on_ground(&self) -> Vec<Vec<[f32; 2]>> {
        let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.5;
        let mut out: Vec<Vec<[f32; 2]>> = vec![Vec::new()];
        for (k, p) in self.centerline.iter().enumerate() {
            let before = k.checked_sub(1).map(|j| self.centerline[j]);
            if before.is_some_and(|q| self.decks.iter().any(|d| near(d.from, q) && near(d.to, *p))) {
                out.push(Vec::new());
            }
            out.last_mut().unwrap().push(*p);
        }
        out.retain(|l| l.len() > 1);
        out
    }

    /// Moves the line of the route with its parts, which are objects moved on their own.
    pub fn moved(&mut self, m: &Motion) {
        for p in self.points.iter_mut().chain(self.centerline.iter_mut()).chain(self.fitted.iter_mut()) {
            *p = m.apply(*p);
        }
        for p in &mut self.profile {
            let q = m.apply([p[0], p[1]]);
            p[0] = q[0];
            p[1] = q[1];
        }
        for d in &mut self.decks {
            d.from = m.apply(d.from);
            d.to = m.apply(d.to);
        }
        for part in &mut self.parts {
            let q = m.apply64([part.position[0], part.position[1]]);
            part.position[0] = q[0];
            part.position[1] = q[1];
            part.rotation += m.yaw as f64;
        }
    }
}

impl TerrainModifier {
    /// Moves the modifier and the points of its shape.
    pub fn moved(&mut self, m: &Motion) {
        let c = m.apply([self.x, self.z]);
        (self.x, self.z) = (c[0], c[1]);
        self.yaw += m.yaw;
        match &mut self.shape {
            ModShape::Line { points, .. } => points.iter_mut().for_each(|p| *p = m.apply(*p)),
            ModShape::Pond { areas, .. } => areas.iter_mut().flat_map(|a| a.points.iter_mut()).for_each(|p| *p = m.apply(*p)),
            ModShape::Circle { .. } | ModShape::Rect { .. } | ModShape::Stamp { .. } => {}
        }
    }
}

fn default_grade_width() -> f32 {
    9.0
}
fn default_grade_falloff() -> f32 {
    12.0
}

/// A named group of placed objects. Objects refer to layers by index, so a deleted layer
/// stays in the list as a tombstone and undo keeps working.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ObjectLayer {
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default = "yes")]
    pub editable: bool,
    #[serde(default = "yes")]
    pub export: bool,
    /// Its objects are drawn into the satellite image when objects are baked into it.
    #[serde(default = "yes")]
    pub satellite: bool,
    /// The generator "Snow on buildings" puts snow on its objects.
    #[serde(default = "yes")]
    pub snow: bool,
    #[serde(default)]
    pub deleted: bool,
    /// Who works on this layer in team work; empty when anyone does.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub owner: String,
    /// Objects of the game's own world under a project on it: shown, never changed or exported.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub game: bool,
    /// Objects of the game that the server hides (with the DayZ Editor Loader).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
}

fn yes() -> bool {
    true
}

/// True when the model `path` is on `list`: it holds one of its entries, which are whole model
/// paths or parts of them such as `\wrecks\`. Case and the kind of slash do not matter. Used for
/// the models left out of a satellite bake and of the snow.
pub fn model_listed(list: &[String], path: &str) -> bool {
    if list.is_empty() {
        return false;
    }
    let p = path.to_ascii_lowercase().replace('/', "\\");
    list.iter().any(|s| {
        let s = s.trim().to_ascii_lowercase().replace('/', "\\");
        !s.is_empty() && p.contains(&s)
    })
}

impl ObjectLayer {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), visible: true, editable: true, export: true, satellite: true, snow: true, deleted: false, owner: String::new(), game: false, hidden: false }
    }
    /// Its objects go into the exports: into the map, or on a world of the game to the server.
    pub fn exported(&self) -> bool {
        self.export && !self.game
    }
    /// Tools may pick and change the objects of this layer.
    pub fn interactive(&self) -> bool {
        self.visible && self.editable && !self.deleted && !self.game
    }
}

/// Keys of the authors of mask and of satellite modifiers, whose ids are numbered apart from
/// the other ids.
pub const MASK_MOD_AUTHOR: u64 = 1 << 62;
pub const SAT_MOD_AUTHOR: u64 = 1 << 61;
/// The same for the parts of generated roads.
pub const NET_ROAD_AUTHOR: u64 = 1 << 60;

/// Layers the objects of a built world are put into, by what they are.
pub const OBJECT_GROUPS: [&str; 7] = ["Trees and bushes", "Buildings", "Walls and fences", "Roads and tracks", "Rocks", "Wrecks", "Water"];

/// Which of [`OBJECT_GROUPS`] the model at `path` belongs to.
pub fn object_group(path: &str) -> Option<usize> {
    let p = path.to_ascii_lowercase().replace('/', "\\");
    let has = |s: &str| p.contains(s);
    Some(if has(r"\tree\") || has(r"\t_") || has("plants") || has(r"\bush") || has(r"\b_") {
        0
    } else if has(r"\wrecks\") {
        5
    } else if has(r"\water") {
        6
    } else if has(r"\roads\") || has(r"\rail\") {
        3
    } else if has(r"\walls\") || has("fence") {
        2
    } else if has(r"\rocks\") || has(r"\rock") || has(r"\stone") {
        4
    } else if has(r"\structures") && !has(r"\furniture\") && !has(r"\signs\") {
        1
    } else {
        return None;
    })
}

pub fn default_object_layers() -> Vec<ObjectLayer> {
    vec![ObjectLayer::new("Default")]
}

#[derive(Clone)]
pub struct World {
    pub meta: WorldMeta,
    /// Heights as sculpted, before modifiers.
    pub base: Heightmap,
    /// Heights after modifiers; this is what is shown and exported.
    pub height: Heightmap,
    pub mask: MaskMap,
    pub layers: Vec<SurfaceLayer>,
    /// The image with the satellite modifiers laid over it; see `satmod`.
    pub satellite: Option<RgbImage>,
    pub sat: crate::satmod::SatLayers,
    /// The modifiers of the surface mask; `mask` is the painted mask with them over it.
    pub mask_mods: crate::maskmod::MaskLayers,
    pub objects: ObjectStore,
    pub modifiers: Vec<TerrainModifier>,
    /// Never empty; layer 0 cannot be deleted.
    pub object_layers: Vec<ObjectLayer>,
    /// Layer that receives new objects.
    pub active_layer: u16,
    pub shape_layers: Vec<crate::shapes::ShapeLayer>,
    pub active_shape_layer: usize,
    pub generators: Vec<crate::library::GeneratorInstance>,
    /// File names of road parts left out of the catalog.
    pub road_removed: std::collections::BTreeSet<String>,
    /// Road parts added to the catalog.
    pub road_added: Vec<RoadPart>,
    /// Custom road types defined in the Road catalog.
    pub custom_roads: Vec<CustomRoad>,
    /// Terrain Builder project whose road types are used for new roads.
    pub road_project: Option<std::path::PathBuf>,
    /// Terrain Builder template libraries (`.tml`) read into the project.
    pub template_libraries: Vec<std::path::PathBuf>,
    pub routes: Vec<RoadRoute>,
    /// Roads of generated models, apart from the routes of game parts.
    pub road_net: crate::road_net::RoadNet,
    /// Saved generated road models (`road_cache.dzrc`), loaded on project open so roads appear
    /// without rebuilding and an editor update does not change them on its own.
    pub road_cache: Option<std::sync::Arc<crate::road_net::cache::RoadCache>>,
    /// The ground levelled under its roads: worked out from them, not saved.
    pub road_beds: Vec<crate::road_net::bed::Bed>,
    /// Pictures kept in the project, which road markings of one's own show.
    pub pictures: crate::pictures::Pictures,
    /// Named places of the map.
    pub keypoints: Vec<crate::keypoints::KeyPoint>,
    /// The server mission of the map, when the project has one.
    pub mission: Option<Box<crate::mission::Mission>>,
    /// Terrain cells the game does not draw.
    pub holes: crate::holes::Holes,
    /// Goes up whenever `holes` or `tunnel_holes` change, so the view can follow.
    pub holes_rev: u32,
    /// Cells taken out for the tunnels of the road network, as last worked out for the views.
    /// Not saved: they follow from the network and the ground.
    pub tunnel_holes: crate::holes::Holes,
    /// Ground written out round holes for models of one's own, and those models.
    pub ground_parts: Vec<crate::ground_parts::GroundPart>,
    /// Who made each terrain modifier, road and generator, by id, in team work. `None` until
    /// team work starts; what was there then has an empty author.
    pub authors: Option<std::collections::BTreeMap<u64, String>>,
    /// The name of the person working on this copy in team work; empty without team work.
    /// Not saved.
    pub team_me: String,
    /// Layers of others this person chose to edit anyway, by name. Not saved.
    pub team_unlocked: std::collections::BTreeSet<String>,
    next_modifier: u64,
}

pub fn default_layers() -> Vec<SurfaceLayer> {
    VanillaMap::Livonia.layers()
}

impl World {
    /// Whether any generator, road route, or modifier references placed objects by slot id.
    pub fn has_object_refs(&self) -> bool {
        !self.routes.is_empty() || self.generators.iter().any(|g| !g.objects.is_empty()) || self.modifiers.iter().any(|m| m.attached.is_some())
    }

    /// Maps each live object's slot id to its dense position in the saved `objects.dzob` file.
    pub fn object_ordinal(&self) -> std::collections::HashMap<u32, u32> {
        let mut map = std::collections::HashMap::with_capacity(self.objects.len());
        for (n, (id, _)) in self.objects.iter().enumerate() {
            map.insert(id, n as u32);
        }
        map
    }

    /// Compacts removed object slots and updates all object id references stored in the world.
    pub fn compact_objects(&mut self) -> Vec<Option<u32>> {
        let remap = self.objects.compact();
        let map_id = |id: u32| remap.get(id as usize).copied().flatten();
        for m in &mut self.modifiers {
            m.attached = m.attached.and_then(map_id);
        }
        for g in &mut self.generators {
            g.objects = g.objects.iter().filter_map(|&id| map_id(id)).collect();
        }
        for r in &mut self.routes {
            r.objects = r.objects.iter().filter_map(|&id| map_id(id)).collect();
        }
        remap
    }

    /// Clones only the parts of the world needed for saving or backing up `parts`.
    /// Skips derived runtime buffers (`height`, `road_beds`, `tunnel_holes`) and any large
    /// arrays (`base`, `mask`, `satellite`, `sat`, `mask_mods`, `objects`, `road_cache`)
    /// whose corresponding flag in `parts` is false, while preserving dimensions needed by
    /// `project.dzwe` metadata.
    ///
    /// When `parts.objects` is false, callers saving `project.dzwe` must pass
    /// [`World::object_ordinal`] to [`crate::project::save_with`] so generator, route, and
    /// attached modifier references stay intact.
    pub fn clone_for_save(&self, parts: crate::project::SaveParts) -> Self {
        Self {
            meta: self.meta.clone(),
            base: if parts.height {
                self.base.clone()
            } else {
                Heightmap { cols: self.base.cols, rows: self.base.rows, cell: self.base.cell, data: Vec::new() }
            },
            height: Heightmap { cols: self.height.cols, rows: self.height.rows, cell: self.height.cell, data: Vec::new() },
            mask: if parts.mask {
                self.mask.clone()
            } else {
                MaskMap { width: self.mask.width, height: self.mask.height, data: Vec::new() }
            },
            layers: self.layers.clone(),
            satellite: self.satellite.as_ref().map(|s| {
                if parts.satellite {
                    s.clone()
                } else {
                    RgbImage { width: s.width, height: s.height, data: Vec::new() }
                }
            }),
            sat: if parts.sat_mods { self.sat.clone() } else { Default::default() },
            mask_mods: if parts.mask_mods { self.mask_mods.clone() } else { Default::default() },
            objects: if parts.objects { self.objects.clone() } else { ObjectStore::default() },
            modifiers: self.modifiers.clone(),
            object_layers: self.object_layers.clone(),
            active_layer: self.active_layer,
            shape_layers: self.shape_layers.clone(),
            active_shape_layer: self.active_shape_layer,
            generators: self.generators.clone(),
            road_removed: self.road_removed.clone(),
            road_added: self.road_added.clone(),
            custom_roads: self.custom_roads.clone(),
            road_project: self.road_project.clone(),
            template_libraries: self.template_libraries.clone(),
            routes: self.routes.clone(),
            road_net: self.road_net.clone(),
            road_cache: if parts.road_cache { self.road_cache.clone() } else { None },
            road_beds: Vec::new(),
            pictures: self.pictures.clone(),
            keypoints: self.keypoints.clone(),
            mission: self.mission.clone(),
            holes: self.holes.clone(),
            holes_rev: self.holes_rev,
            tunnel_holes: Default::default(),
            ground_parts: self.ground_parts.clone(),
            authors: self.authors.clone(),
            team_me: self.team_me.clone(),
            team_unlocked: self.team_unlocked.clone(),
            next_modifier: self.next_modifier,
        }
    }

    pub fn new(meta: WorldMeta, base_height: f32) -> Self {
        let n = meta.terrain_size as usize;
        let base = Heightmap::new(n, n, meta.terrain_cell, base_height);
        let mask_px = (meta.size_m().round() as usize).clamp(1024, 20480);
        Self {
            sat: Default::default(), mask_mods: Default::default(),
            holes: Default::default(),
            holes_rev: 0, tunnel_holes: Default::default(), ground_parts: Vec::new(), road_beds: Vec::new(), keypoints: Vec::new(), mission: None,
            height: base.clone(),
            base,
            mask: MaskMap::new(mask_px, mask_px, 0),
            layers: default_layers(),
            satellite: None,
            objects: ObjectStore::default(),
            modifiers: Vec::new(),
            object_layers: default_object_layers(),
            active_layer: 0,
            shape_layers: Vec::new(),
            active_shape_layer: 0,
            generators: Vec::new(),
            road_removed: Default::default(),
            road_added: Vec::new(),
            custom_roads: Vec::new(),
            road_project: None, template_libraries: Vec::new(),
            routes: Vec::new(),
            road_net: Default::default(), road_cache: None, pictures: Default::default(),
            meta,
            authors: None, team_me: String::new(), team_unlocked: Default::default(),
            next_modifier: 1,
        }
    }
    /// Creates a new flat world using the chosen vanilla presets for surface layers and map config.
    pub fn new_with_presets(mut meta: WorldMeta, base_height: f32, layers_preset: VanillaMap, config_preset: VanillaMap) -> Self {
        meta.config.base = config_preset.base_world();
        let mut w = Self::new(meta, base_height);
        w.layers = layers_preset.layers();
        w
    }
    pub fn from_parts(meta: WorldMeta, base: Heightmap, mask: MaskMap, layers: Vec<SurfaceLayer>, satellite: Option<RgbImage>, objects: ObjectStore, modifiers: Vec<TerrainModifier>) -> Self {
        let next_modifier = modifiers.iter().map(|m| m.id).max().unwrap_or(0) + 1;
        let mut w = Self { tunnel_holes: Default::default(), ground_parts: Vec::new(), road_beds: Vec::new(), height: base.clone(), base, meta, mask, layers, satellite, sat: Default::default(), mask_mods: Default::default(), objects, modifiers, holes: Default::default(), holes_rev: 0, keypoints: Vec::new(), mission: None, object_layers: default_object_layers(), active_layer: 0, shape_layers: Vec::new(), active_shape_layer: 0, generators: Vec::new(), road_removed: Default::default(), road_added: Vec::new(), custom_roads: Vec::new(), road_project: None, template_libraries: Vec::new(), routes: Vec::new(), road_net: Default::default(), road_cache: None, pictures: Default::default(), authors: None, team_me: String::new(), team_unlocked: Default::default(), next_modifier };
        w.recompose(None);
        w
    }
    /// Every road and track of the map, whichever way it was made.
    pub fn road_lines(&self) -> Vec<RoadLine> {
        let classic = self.routes.iter().flat_map(RoadRoute::lines);
        let made = self.road_net.whole_roads().into_iter().map(RoadLine::from);
        classic.chain(made).filter(|r| r.line.len() > 1).collect()
    }

    /// The road a generator follows: a route by its id, or the generated road that part is in.
    pub fn road_line(&self, id: u64) -> Option<RoadLine> {
        if let Some(r) = self.routes.iter().find(|r| r.id == id) {
            return Some(r.into());
        }
        self.road_net.edge(id)?;
        self.road_net.whole_roads().into_iter().find(|r| r.edges.contains(&id)).map(RoadLine::from)
    }

    /// Copy for generators on another thread: no satellite and no placed objects. Its base is
    /// the ground with the terrain stamps, which is what generators lay things on.
    pub fn lite(&self) -> World {
        World { mask: self.mask.clone(), ..self.lite_land() }
    }

    /// The terrain as it is without these modifiers: what a generator that digs lays its work out
    /// on when it runs again, so that its own earlier ponds and river beds do not lead it.
    pub fn height_without(&self, ids: &[u64]) -> Heightmap {
        if !self.modifiers.iter().any(|m| m.enabled && ids.contains(&m.id)) {
            return self.height.clone();
        }
        let mut h = self.land_without(ids);
        let area = h.full_rect();
        crate::road_net::bed::apply(&mut h, &self.road_beds, area);
        h
    }

    /// [`Self::height_without`], without the beds of the generated roads too.
    pub fn land_without(&self, ids: &[u64]) -> Heightmap {
        let mut h = self.base.clone();
        let area = h.full_rect();
        let left: Vec<TerrainModifier> = self.modifiers.iter().filter(|m| !ids.contains(&m.id)).cloned().collect();
        apply_all_modifiers(&mut h, &self.base, &left, area);
        h
    }

    /// Like [`World::lite`], without the mask too: for what only looks at the land.
    pub fn lite_land(&self) -> World {
        let mut objects = ObjectStore::default();
        for m in &self.objects.models {
            objects.intern(&m.path);
        }
        World {
            tunnel_holes: Default::default(), ground_parts: Vec::new(), road_beds: Vec::new(),
            meta: self.meta.clone(), base: self.ground().into_owned(), height: self.height.clone(), mask: MaskMap::new(1, 1, 0),
            layers: self.layers.clone(), satellite: None, sat: Default::default(), mask_mods: Default::default(), objects, modifiers: Vec::new(), holes: Default::default(), holes_rev: 0, keypoints: Vec::new(), mission: None, object_layers: self.object_layers.clone(), active_layer: self.active_layer, shape_layers: Vec::new(), active_shape_layer: 0, generators: Vec::new(), road_removed: Default::default(), road_added: Vec::new(), custom_roads: Vec::new(), road_project: None, template_libraries: Vec::new(), routes: Vec::new(), road_net: Default::default(), road_cache: None, pictures: Default::default(), authors: None, team_me: self.team_me.clone(), team_unlocked: self.team_unlocked.clone(), next_modifier: self.next_modifier,
        }
    }
    #[inline]
    pub fn object_layer(&self, o: &Obj) -> Option<&ObjectLayer> {
        self.object_layers.get(o.layer() as usize)
    }
    #[inline]
    pub fn object_visible(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(|l| l.visible)
    }
    /// The layer of this object lets it be baked into the satellite image.
    pub fn object_in_satellite(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(|l| l.satellite)
    }
    /// The generator "Snow on buildings" may put snow on this object: its layer takes snow and
    /// its model is not on the map's list of those left out (`snow_skip`).
    #[inline]
    pub fn object_takes_snow(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(|l| l.snow) && !model_listed(&self.meta.snow_skip, self.objects.model_path(o))
    }
    /// The generator "Ivy on buildings" may put ivy on this object: its model is not on the map's
    /// list of those left out (`ivy_skip`).
    #[inline]
    pub fn object_takes_ivy(&self, o: &Obj) -> bool {
        !model_listed(&self.meta.ivy_skip, self.objects.model_path(o))
    }
    /// Tools may pick and change this object.
    #[inline]
    pub fn object_interactive(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(|l| l.interactive() && self.may_edit(l))
    }
    /// The objects that tools may pick whose origin lies inside the closed outline (x, z).
    pub fn objects_inside(&self, ring: &[[f32; 2]]) -> Vec<u32> {
        if ring.len() < 3 {
            return Vec::new();
        }
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in ring {
            (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
        }
        let mut found = Vec::new();
        self.objects.for_each_in(x0, z0, x1, z1, |id, o| {
            if self.object_interactive(o) && crate::shapes::point_in_polygon(ring, o.x, o.z) {
                found.push(id);
            }
        });
        found
    }
    /// In team work, a layer of someone else is left alone unless this person unlocked it.
    pub fn may_edit(&self, l: &ObjectLayer) -> bool {
        l.owner.is_empty() || self.team_me.is_empty() || l.owner == self.team_me || self.team_unlocked.contains(&l.name)
    }
    /// Objects of the layer may be picked, changed and added.
    pub fn layer_interactive(&self, layer: u16) -> bool {
        self.object_layers.get(layer as usize).is_some_and(|l| l.interactive() && self.may_edit(l))
    }
    /// The layer belongs to someone else in team work and is not unlocked.
    pub fn layer_foreign(&self, layer: u16) -> bool {
        self.object_layers.get(layer as usize).is_some_and(|l| !self.may_edit(l))
    }
    /// Who made a terrain modifier, road or generator; empty when no one is known.
    pub fn author(&self, id: u64) -> &str {
        self.authors.as_ref().and_then(|a| a.get(&id)).map(String::as_str).unwrap_or("")
    }
    /// Makes `name` the author of the thing under `key` (an id, or a mask or satellite modifier
    /// with its kind); empty for no one. Gives the authors as they were, for undo.
    pub fn set_author(&mut self, key: u64, name: &str) -> Option<std::collections::BTreeMap<u64, String>> {
        let before = self.authors.clone();
        self.authors.get_or_insert_with(Default::default).insert(key, name.to_string());
        before
    }
    /// Who made a mask modifier; empty when no one is known.
    pub fn mask_mod_author(&self, id: u32) -> &str {
        self.author(MASK_MOD_AUTHOR | id as u64)
    }
    /// Who made a satellite modifier; empty when no one is known.
    pub fn sat_mod_author(&self, id: u32) -> &str {
        self.author(SAT_MOD_AUTHOR | id as u64)
    }
    /// Who made a generated road, by the id of any part of it; empty when no one is known.
    pub fn net_road_author(&self, id: u64) -> &str {
        self.author(NET_ROAD_AUTHOR | id)
    }
    /// Sets who works on this copy in team work; empty for no team work. The ids of generated
    /// roads made from now on are apart from those others make at the same time.
    pub fn set_team_me(&mut self, me: String) {
        if !me.is_empty() {
            self.road_net.next_id = (rand::random::<u64>() >> 12).max(1);
        }
        self.team_me = me;
    }
    /// In team work: the modifiers, roads and generators made since get `team_me` as their
    /// author. The first time, what is there is marked as made by no one.
    pub fn note_authors(&mut self) {
        if self.team_me.is_empty() {
            return;
        }
        let groups = [
            (0, self.modifiers.iter().map(|m| m.id).chain(self.routes.iter().map(|r| r.id)).chain(self.generators.iter().map(|g| g.id)).collect::<Vec<u64>>()),
            (MASK_MOD_AUTHOR, self.mask_mods.modifiers.iter().map(|m| MASK_MOD_AUTHOR | m.id as u64).collect()),
            (SAT_MOD_AUTHOR, self.sat.modifiers.iter().map(|m| SAT_MOD_AUTHOR | m.id as u64).collect()),
            (NET_ROAD_AUTHOR, self.road_net.edges.iter().map(|e| NET_ROAD_AUTHOR | e.id).collect()),
        ];
        let me = self.team_me.clone();
        let fresh = self.authors.is_none();
        let a = self.authors.get_or_insert_with(Default::default);
        // A generated road cut by a new junction stays whose it was.
        let noted = a.contains_key(&NET_ROAD_AUTHOR);
        for e in self.road_net.edges.iter().filter(|_| noted) {
            if let Some(whose) = e.part_of.filter(|_| !a.contains_key(&(NET_ROAD_AUTHOR | e.id))).and_then(|p| a.get(&(NET_ROAD_AUTHOR | p)).cloned()) {
                a.insert(NET_ROAD_AUTHOR | e.id, whose);
            }
        }
        for (kind, ids) in groups {
            // The first time a kind is noted, what is there was made by no one. A mark under
            // the bare key of the kind says it was.
            let first = if kind == 0 { fresh } else { !a.contains_key(&kind) };
            if kind != 0 {
                a.entry(kind).or_default();
            }
            for id in ids {
                if first {
                    a.entry(id).or_default();
                } else {
                    a.entry(id).or_insert_with(|| me.clone());
                }
            }
        }
    }
    #[inline]
    pub fn object_exported(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(ObjectLayer::exported)
    }
    /// The object is part of the world the game shows: the map's own exported objects, or on a
    /// world of the game its objects too. Map groups of the mission and the generators that
    /// work round buildings (snow, dressing) take these.
    pub fn object_in_world(&self, o: &Obj) -> bool {
        self.object_layer(o).is_none_or(|l| (l.export || l.game) && !l.hidden)
    }
    /// The object belongs to the game's own world under the project.
    pub fn object_from_game(&self, o: &Obj) -> bool {
        self.object_layer(o).is_some_and(|l| l.game)
    }
    /// Layer that new objects go to; falls back to the first one if the active layer is gone.
    pub fn target_layer(&self) -> u16 {
        match self.object_layers.get(self.active_layer as usize) {
            Some(l) if !l.deleted => self.active_layer,
            _ => 0,
        }
    }
    /// Puts the objects of the first layer into layers by what they are: trees and bushes,
    /// buildings, walls, roads, rocks, wrecks, water. What fits none stays where it was; groups with
    /// no objects get no layer.
    pub fn group_objects(&mut self) {
        let kinds: Vec<Option<usize>> = self.objects.models.iter().map(|m| object_group(&m.path)).collect();
        let mut layers: [Option<u16>; OBJECT_GROUPS.len()] = [None; OBJECT_GROUPS.len()];
        let moves: Vec<(u32, usize)> = self.objects.iter().filter(|(_, o)| o.layer() == 0).filter_map(|(id, o)| Some((id, kinds.get(o.model as usize).copied().flatten()?))).collect();
        for (id, group) in moves {
            let layer = *layers[group].get_or_insert_with(|| self.add_object_layer(OBJECT_GROUPS[group]));
            if let Some(mut o) = self.objects.get(id).copied() {
                o.set_layer(layer);
                self.objects.update(id, o);
            }
        }
    }
    /// Appends a layer with a name not used yet and returns its index.
    pub fn add_object_layer(&mut self, name: &str) -> u16 {
        let taken = |n: &str, ls: &[ObjectLayer]| ls.iter().any(|l| !l.deleted && l.name.eq_ignore_ascii_case(n));
        let mut unique = name.to_string();
        let mut k = 2;
        while taken(&unique, &self.object_layers) {
            unique = format!("{name} {k}");
            k += 1;
        }
        let mut layer = ObjectLayer::new(unique);
        // In team work a new layer belongs to the one who made it.
        layer.owner = self.team_me.clone();
        self.object_layers.push(layer);
        (self.object_layers.len() - 1) as u16
    }
    /// A bed of streams named `name` that no generator owns: one a generator made before an
    /// older version, which does not know `river_modifier`, saved the project and lost the link.
    /// The generator takes it back instead of making a second bed beside it.
    pub fn lost_bed(&self, name: &str) -> Option<u64> {
        let owned = |id: u64| self.generators.iter().any(|g| g.modifier == Some(id) || g.river_modifier == Some(id));
        self.modifiers.iter().find(|m| m.name == name && matches!(m.shape, ModShape::Line { channel: Some(_), .. }) && !owned(m.id)).map(|m| m.id)
    }
    /// An id no other modifier has, also in copies of the project other people work on.
    pub fn new_modifier_id(&mut self) -> u64 {
        loop {
            let id = crate::library::new_id().max(self.next_modifier);
            if !self.modifiers.iter().any(|m| m.id == id) {
                self.next_modifier = id + 1;
                return id;
            }
        }
    }
    /// The vertex rectangle a modifier can touch.
    pub fn modifier_rect(&self, m: &TerrainModifier) -> Option<Rect> {
        self.base.rect_around(m.x, m.z, m.reach())
    }
    /// The ground roads, rivers, ponds and pads are laid on: the sculpted terrain with the
    /// terrain stamps, which shape the land itself. Borrowed when the map has no stamps.
    pub fn ground(&self) -> std::borrow::Cow<'_, Heightmap> {
        if !self.modifiers.iter().any(|m| m.enabled && m.is_form()) {
            return std::borrow::Cow::Borrowed(&self.base);
        }
        let mut h = self.base.clone();
        let area = self.base.full_rect();
        for m in self.modifiers.iter().filter(|m| m.enabled && m.is_form()) {
            apply_modifier(&mut h, &self.base, m, area);
        }
        std::borrow::Cow::Owned(h)
    }

    /// Rebuild composed heights in a region (or everywhere) from base plus modifiers. Terrain
    /// stamps come first, whatever their place in the list: they shape the ground the others
    /// (roads, ponds, pads) are laid on.
    pub fn recompose(&mut self, area: Option<Rect>) {
        let area = area.unwrap_or_else(|| self.base.full_rect());
        let cols = self.base.cols;
        if area.y1 - area.y0 >= 64 {
            use rayon::prelude::*;
            let base = &self.base.data;
            let (x0, x1) = (area.x0, area.x1);
            self.height.data[area.y0 * cols..(area.y1 + 1) * cols]
                .par_chunks_mut(cols)
                .enumerate()
                .for_each(|(off, row)| {
                    let s = (area.y0 + off) * cols + x0;
                    row[x0..=x1].copy_from_slice(&base[s..=s + (x1 - x0)]);
                });
        } else {
            for y in area.y0..=area.y1 {
                let (s, e) = (y * cols + area.x0, y * cols + area.x1 + 1);
                self.height.data[s..e].copy_from_slice(&self.base.data[s..e]);
            }
        }
        apply_all_modifiers(&mut self.height, &self.base, &self.modifiers, area);
        crate::road_net::bed::apply(&mut self.height, &self.road_beds, area);
    }

    /// Resamples the terrain grid to `new_size × new_size` while keeping the exact same world size
    /// in metres, remapping terrain holes and re-applying all non-destructive terrain modifiers.
    pub fn resize_terrain(&mut self, new_size: u32, smooth: bool) {
        resize_terrain_data(
            &mut self.meta,
            &mut self.base,
            &mut self.height,
            &mut self.holes,
            &self.modifiers,
            new_size,
            smooth,
        );
        self.holes_rev += 1;
        self.road_beds.clear();
        self.lay_road_beds();
    }

    /// Moves attached modifiers after an object moved; returns the changed area.
    pub fn sync_attached(&mut self, object: u32) -> Option<Rect> {
        let o = *self.objects.get(object)?;
        let mut area: Option<Rect> = None;
        for k in 0..self.modifiers.len() {
            if self.modifiers[k].attached != Some(object) {
                continue;
            }
            let before = self.base.rect_around(self.modifiers[k].x, self.modifiers[k].z, self.modifiers[k].reach());
            {
                let m = &mut self.modifiers[k];
                m.x = o.x;
                m.z = o.z;
                m.yaw = o.yaw;
                // The object stands at a height of its own, so the ground comes up or down to it.
                if m.follow {
                    m.target = Some(crate::objects::ObjectStore::origin_y(&o, &self.base));
                }
            }
            let after = self.base.rect_around(o.x, o.z, self.modifiers[k].reach());
            for r in [before, after].into_iter().flatten() {
                area = Some(area.map_or(r, |a| a.union(r)));
            }
        }
        if let Some(a) = area {
            self.recompose(Some(a));
        }
        area
    }
    /// The terrain is not drawn here.
    pub fn is_hole(&self, x: f32, z: f32) -> bool {
        if x < 0.0 || z < 0.0 || self.holes.is_empty() && self.tunnel_holes.is_empty() {
            return false;
        }
        let cell = [(x / self.height.cell) as u32, (z / self.height.cell) as u32];
        self.holes.contains(&cell) || self.tunnel_holes.contains(&cell)
    }
    /// The surface layer `what` stands for: a name, texture or material ([`find_surface`]).
    pub fn layer_index(&self, what: &str) -> Option<usize> {
        find_surface(&self.layers, what)
    }

    /// Adds a surface layer with a colour of its own on the mask; `None` when the project
    /// already holds the most the mask can (255).
    pub fn add_surface_layer(&mut self, name: String, texture: String, material: String) -> Option<usize> {
        if self.layers.len() >= 255 {
            return None;
        }
        let used: Vec<[u8; 3]> = self.layers.iter().map(|l| l.color).collect();
        self.layers.push(SurfaceLayer { name, texture, material, color: free_layer_colour(&used) });
        Some(self.layers.len() - 1)
    }

    /// Moves terrain modifier `id` to `to_index` in the stacking order (0 = bottom, len-1 = top)
    /// and recomposes the affected terrain area.
    pub fn move_modifier(&mut self, id: u64, to_index: usize) -> Option<Rect> {
        let from = self.modifiers.iter().position(|m| m.id == id)?;
        let len = self.modifiers.len();
        if len < 2 {
            return None;
        }
        let to = to_index.min(len - 1);
        if from == to {
            return None;
        }
        let (lo, hi) = (from.min(to), from.max(to));
        let mut area: Option<Rect> = None;
        for m in &self.modifiers[lo..=hi] {
            if let Some(r) = self.modifier_rect(m) {
                area = Some(area.map_or(r, |a| a.union(r)));
            }
        }
        let item = self.modifiers.remove(from);
        self.modifiers.insert(to, item);
        if let Some(a) = area {
            self.recompose(Some(a));
        }
        area
    }

    /// Moves shape layer `from` to `to` while keeping `active_shape_layer` pointing at the same layer.
    pub fn move_shape_layer(&mut self, from: usize, to: usize) -> bool {
        let len = self.shape_layers.len();
        if len < 2 || from >= len {
            return false;
        }
        let to = to.min(len - 1);
        if from == to {
            return false;
        }
        let item = self.shape_layers.remove(from);
        self.shape_layers.insert(to, item);
        self.active_shape_layer = remap_moved_index(self.active_shape_layer, from, to);
        true
    }

    /// Moves generator `id` to `to_index`.
    pub fn move_generator(&mut self, id: u64, to_index: usize) -> bool {
        let Some(from) = self.generators.iter().position(|g| g.id == id) else { return false };
        let len = self.generators.len();
        if len < 2 {
            return false;
        }
        let to = to_index.min(len - 1);
        if from == to {
            return false;
        }
        let item = self.generators.remove(from);
        self.generators.insert(to, item);
        true
    }
}

/// Remaps an index after an element was removed from `from` and inserted at `to`.
pub fn remap_moved_index(idx: usize, from: usize, to: usize) -> usize {
    if idx == from {
        to
    } else if from < to && idx > from && idx <= to {
        idx - 1
    } else if to < from && idx >= to && idx < from {
        idx + 1
    } else {
        idx
    }
}

#[cfg(test)]
mod tests {
    fn surface(name: &str, texture: &str, material: &str) -> SurfaceLayer {
        SurfaceLayer { name: name.into(), texture: texture.into(), material: material.into(), color: [0; 3] }
    }

    #[test]
    fn surfaces_are_found_by_texture_then_material_then_name() {
        let layers = vec![
            surface("grass1", r"dz\surfaces\data\terrain\cp_grass_ca.paa", r"dz\surfaces\data\terrain\cp_grass.rvmat"),
            surface("forest_con", r"dz\surfaces\data\terrain\cp_conifer_common1_ca.paa", ""),
            surface("my soil", "", r"dz\surfaces\data\terrain\cp_dirt.rvmat"),
            surface("Grass2", r"dz\surfaces\data\terrain\cp_grass_ca.paa", ""),
        ];
        // A path, written any way, finds the texture; a duplicate gives the first.
        assert_eq!(find_surface(&layers, r"P:\DZ\Surfaces\Data\Terrain\cp_grass_ca.paa"), Some(0));
        assert_eq!(find_surface(&layers, "dz/surfaces/data/terrain/cp_grass_ca.paa"), Some(0));
        // A material stands for the texture beside it, and for a layer that has only it.
        assert_eq!(find_surface(&layers, r"dz\surfaces\data\terrain\cp_conifer_common1.rvmat"), Some(1));
        assert_eq!(find_surface(&layers, r"\dz\surfaces\data\terrain\cp_dirt.rvmat"), Some(2));
        // Names: any case, else the file name of the texture or material.
        assert_eq!(find_surface(&layers, "grass2"), Some(3));
        assert_eq!(find_surface(&layers, "cp_conifer_common1"), Some(1));
        assert_eq!(find_surface(&layers, "cp_dirt"), Some(2));
        assert_eq!(find_surface(&layers, r"dz\surfaces\data\terrain\cp_rock_ca.paa"), None);
        assert_eq!(find_surface(&layers, ""), None);
        assert_eq!(shared_textures(&layers), vec![vec![0, 3]]);
        assert_eq!(layers[1].key(), r"dz\surfaces\data\terrain\cp_conifer_common1_ca.paa");
        assert_eq!(layers[2].key(), r"dz\surfaces\data\terrain\cp_dirt.rvmat");
    }

    #[test]
    fn new_layers_get_colours_of_their_own() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        for k in 0..30 {
            w.add_surface_layer(format!("s{k}"), String::new(), String::new()).unwrap();
        }
        // Layers of one colour, as editors before this fix added them, get colours apart.
        let first = w.layers[0].color;
        let n = w.layers.len();
        for l in &mut w.layers[n - 10..] {
            l.color = first;
        }
        assert_eq!(separate_layer_colours(&mut w.layers), 10);
        assert_eq!(w.layers[0].color, first, "the first of them keeps its colour");
        assert_eq!(separate_layer_colours(&mut w.layers), 0);
        let colours: Vec<[u8; 3]> = w.layers.iter().map(|l| l.color).collect();
        for (i, a) in colours.iter().enumerate() {
            for b in &colours[i + 1..] {
                let gap: i32 = (0..3).map(|k| (a[k] as i32 - b[k] as i32).abs()).sum();
                assert!(gap >= 24, "{a:?} and {b:?} are too close");
            }
        }
    }

    #[test]
    fn projects_from_before_the_satellite_bake_list_still_open() {
        // A layer of an old project is baked, and its map leaves nothing out.
        let layer: ObjectLayer = serde_json::from_str(r#"{"name":"Walls"}"#).unwrap();
        assert!(layer.satellite);
        let mut meta = serde_json::to_value(WorldMeta::new("t", 512, 10.0)).unwrap();
        meta.as_object_mut().unwrap().remove("bake_skip");
        let meta: WorldMeta = serde_json::from_value(meta).unwrap();
        assert!(meta.bake_skip.is_empty());
        // What is left out is written, and read back.
        let mut meta = meta;
        meta.bake_skip.push("\\wrecks\\".into());
        let back: WorldMeta = serde_json::from_str(&serde_json::to_string(&meta).unwrap()).unwrap();
        assert_eq!(back.bake_skip, meta.bake_skip);
    }

    #[test]
    fn projects_from_before_the_snow_list_still_open() {
        // A layer of an old project takes snow, and its map leaves nothing out.
        let layer: ObjectLayer = serde_json::from_str(r#"{"name":"Walls"}"#).unwrap();
        assert!(layer.snow);
        let meta: WorldMeta = serde_json::from_value(serde_json::to_value(WorldMeta::new("t", 512, 10.0)).unwrap()).unwrap();
        assert!(meta.snow_skip.is_empty());
        // An empty list is not written; a list is written and read back.
        assert!(!serde_json::to_string(&meta).unwrap().contains("snow_skip"));
        let mut meta = meta;
        meta.snow_skip.push("\\wrecks\\".into());
        let back: WorldMeta = serde_json::from_str(&serde_json::to_string(&meta).unwrap()).unwrap();
        assert_eq!(back.snow_skip, meta.snow_skip);
        assert!(model_listed(&back.snow_skip, "DZ/Structures/Wrecks/Vehicles/a.p3d"));
        assert!(!model_listed(&back.snow_skip, "dz\\structures\\walls\\a.p3d"));
    }

    #[test]
    fn a_fine_land_grid_gets_tiles_that_a_wrp_can_name() {
        // As imported: 4096 x 5 m with a land grid of 1024 (4 terrain cells to a land cell). With
        // the same 4 land cells to a tile it had 256 x 256 tiles, more than a WRP can name.
        let mut meta = WorldMeta::new("t", 4096, 5.0);
        meta.cells_per_tile = 4;
        assert_eq!(meta.land_size(), 1024);
        assert_eq!(meta.tile_cells(), 16);
        assert_eq!(meta.tiles(), 64);
        assert_eq!(meta.tile_step(), 320.0);
        // A choice of its own is kept, the land grid stays.
        meta.tile_cells = 32;
        assert_eq!((meta.tiles(), meta.land_size()), (32, 1024));
        // Vanilla-like maps keep 8, as before.
        let ch = WorldMeta::new("t", 2048, 7.5);
        assert_eq!((ch.tile_cells(), ch.tiles(), ch.tile_step()), (8, 32, 480.0));
        for (n, c) in [(1024, 5.0), (1024, 10.0), (2048, 2.5), (4096, 5.0), (8192, 2.5)] {
            let m = WorldMeta::new("t", n, c);
            assert_eq!(m.tile_cells(), 8, "{n} x {c}");
        }
    }

    #[test]
    fn tile_cells_are_kept_apart_so_older_versions_open_the_project() {
        // Projects from before have no `tile_cells`: they open with the tiles they had.
        let mut old = serde_json::to_value(WorldMeta::new("t", 2048, 7.5)).unwrap();
        assert!(old.get("tile_cells").is_none(), "unset, it is not written");
        old.as_object_mut().unwrap().remove("tile_cells");
        let meta: WorldMeta = serde_json::from_value(old).unwrap();
        assert_eq!((meta.tile_cells, meta.tile_cells()), (0, 8));
        // A chosen value is written apart, and `cells_per_tile`, which older versions read for
        // both grids, keeps the land grid.
        let mut meta = WorldMeta::new("t", 4096, 5.0);
        meta.cells_per_tile = 4;
        meta.tile_cells = 16;
        let v = serde_json::to_value(&meta).unwrap();
        assert_eq!((v["cells_per_tile"].as_u64(), v["tile_cells"].as_u64()), (Some(4), Some(16)));
        let back: WorldMeta = serde_json::from_value(v).unwrap();
        assert_eq!(back, meta);
    }

    use super::*;
    #[test]
    fn objects_of_a_built_world_go_to_layers_by_kind() {
        assert_eq!(object_group(r"dz\plants\tree\t_piceaabies_3f.p3d"), Some(0));
        assert_eq!(object_group(r"DZ\plants_bliss\bush\b_corylus_1s.p3d"), Some(0));
        assert_eq!(object_group(r"dz\structures\residential\police\city_policestation.p3d"), Some(1));
        assert_eq!(object_group(r"dz\structures\walls\wall_tin_4.p3d"), Some(2));
        assert_eq!(object_group(r"dz\structures\roads\parts\asf2_25.p3d"), Some(3));
        assert_eq!(object_group(r"dz\rocks\stone1.p3d"), Some(4));
        assert_eq!(object_group(r"dz\structures\wrecks\cars\wreck_volha.p3d"), Some(5));
        assert_eq!(object_group(r"dz\structures\furniture\chairs\chair.p3d"), None);
        let mut w = world();
        let (tree, house, chair) = (w.objects.intern(r"dz\plants\tree\t_betula.p3d"), w.objects.intern(r"dz\structures\residential\house.p3d"), w.objects.intern(r"dz\structures\furniture\chair.p3d"));
        for m in [tree, house, chair, tree] {
            w.objects.insert(crate::objects::Obj { x: 10.0, z: 10.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        }
        w.group_objects();
        let names: Vec<&str> = w.object_layers.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(&names[1..], &["Trees and bushes", "Buildings"]);
        let layer_of = |m: u32| w.objects.iter().filter(|(_, o)| o.model == m).map(|(_, o)| o.layer()).collect::<Vec<_>>();
        assert_eq!((layer_of(tree), layer_of(house), layer_of(chair)), (vec![1, 1], vec![2], vec![0]));
    }
    #[test]
    fn objects_inside_an_outline_are_found() {
        let mut w = World::new(WorldMeta::new("t", 128, 8.0), 10.0);
        let obj = |x: f32, z: f32| crate::objects::Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        // An L shape: the corner it leaves out has an object too.
        let ring = [[100.0, 100.0], [300.0, 100.0], [300.0, 200.0], [200.0, 200.0], [200.0, 300.0], [100.0, 300.0]];
        let a = w.objects.insert(obj(150.0, 150.0));
        let b = w.objects.insert(obj(150.0, 250.0));
        let _corner = w.objects.insert(obj(250.0, 250.0));
        let _outside = w.objects.insert(obj(400.0, 150.0));
        let mut found = w.objects_inside(&ring);
        found.sort();
        assert_eq!(found, vec![a, b]);
        assert!(w.objects_inside(&ring[..2]).is_empty());
    }
    fn world() -> World {
        let mut w = World::new(WorldMeta::new("Test", 128, 8.0), 100.0);
        for i in 0..128 {
            for j in 0..128 {
                w.base.set(i, j, i as f32);
            }
        }
        w.recompose(None);
        w
    }
    #[test]
    fn a_pad_that_follows_its_object_levels_the_ground_to_the_object() {
        let mut w = World::new(WorldMeta::new("t", 128, 8.0), 10.0);
        let o = crate::objects::Obj { x: 500.0, z: 500.0, elevation: 14.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: crate::objects::FLAG_ABSOLUTE };
        let id = w.objects.insert(o);
        let mut m = crate::gen::pad_modifier(&mut w, id, 5.0, 5.0, 1.0, 8.0).unwrap();
        m.follow = true;
        w.modifiers.push(m);
        w.sync_attached(id);
        assert!((w.height.sample(500.0, 500.0) - 14.0).abs() < 0.01, "{}", w.height.sample(500.0, 500.0));
        // Lifting the object lifts the ground under it.
        let mut up = o;
        up.elevation = 18.0;
        w.objects.update(id, up);
        w.sync_attached(id);
        assert!((w.height.sample(500.0, 500.0) - 18.0).abs() < 0.01);
        // Far away the terrain is as it was.
        assert!((w.height.sample(100.0, 100.0) - 10.0).abs() < 0.01);
    }

    fn modifier(mode: ModMode, target: Option<f32>, amount: f32) -> TerrainModifier {
        TerrainModifier { id: 1, name: "m".into(), enabled: true, x: 400.0, z: 400.0, yaw: 0.0, shape: ModShape::Circle { radius: 40.0 }, mode, target, amount, falloff: 40.0, attached: None, follow: false }
    }
    #[test]
    fn a_pond_is_dug_within_its_shape_and_holds_its_water() {
        let mut w = World::new(WorldMeta::new("t", 64, 8.0), 10.0);
        // Ground falling away to the east, past the shore.
        for j in 0..64 { for i in 0..64 { w.base.set(i, j, 20.0 - i as f32 * 0.2); } }
        let area = PondArea { points: vec![[100.0, 100.0], [300.0, 100.0], [300.0, 300.0], [100.0, 300.0]], level: 10.0, depth: None, blend: None, bank: None };
        w.modifiers.push(TerrainModifier { id: 1, name: "p".into(), enabled: true, x: 200.0, z: 200.0, yaw: 0.0, shape: ModShape::Pond { areas: vec![area], depth: 3.0, blend: 16.0, bank: 24.0 }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff: 16.0, attached: None, follow: false });
        w.recompose(None);
        // The middle is the floor; the low side just outside is raised over the water.
        assert!((w.height.sample(200.0, 200.0) - 7.0).abs() < 0.01, "{}", w.height.sample(200.0, 200.0));
        assert!(w.height.sample(320.0, 200.0) >= 10.2, "{}", w.height.sample(320.0, 200.0));
        // Far from it nothing changed.
        assert!((w.height.sample(440.0, 200.0) - (20.0 - 55.0 * 0.2)).abs() < 0.01);
    }

    #[test]
    fn adjacent_ponds_do_not_bury_each_other() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let upper = PondArea { points: vec![[40.0, 40.0], [100.0, 40.0], [100.0, 100.0], [40.0, 100.0]], level: 14.0, depth: None, blend: None, bank: None };
        let lower = PondArea { points: vec![[112.0, 40.0], [172.0, 40.0], [172.0, 100.0], [112.0, 100.0]], level: 10.0, depth: None, blend: None, bank: None };
        w.modifiers.push(TerrainModifier { id: 1, name: "upper".into(), enabled: true, x: 70.0, z: 70.0, yaw: 0.0, shape: ModShape::Pond { areas: vec![upper], depth: 2.5, blend: 6.0, bank: 24.0 }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff: 12.0, attached: None, follow: false });
        w.modifiers.push(TerrainModifier { id: 2, name: "lower".into(), enabled: true, x: 142.0, z: 70.0, yaw: 0.0, shape: ModShape::Pond { areas: vec![lower], depth: 2.5, blend: 6.0, bank: 24.0 }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff: 12.0, attached: None, follow: false });
        w.recompose(None);
        // Upper pond bank reaches well past x=112, yet the lower pond's floor stays dug at 7.5 m.
        assert!((w.height.sample(142.0, 70.0) - 7.5).abs() < 0.05, "lower center {}", w.height.sample(142.0, 70.0));
        assert!(w.height.sample(118.0, 70.0) < 10.0, "lower shore not buried: {}", w.height.sample(118.0, 70.0));
        assert!((w.height.sample(70.0, 70.0) - 11.5).abs() < 0.05, "upper center {}", w.height.sample(70.0, 70.0));
    }

    #[test]
    fn small_pond_reaches_full_depth() {
        let mut w = World::new(WorldMeta::new("t", 64, 1.0), 10.0);
        let small = PondArea { points: vec![[20.0, 20.0], [28.0, 20.0], [28.0, 28.0], [20.0, 28.0]], level: 10.0, depth: None, blend: None, bank: None };
        w.modifiers.push(TerrainModifier { id: 1, name: "small".into(), enabled: true, x: 24.0, z: 24.0, yaw: 0.0, shape: ModShape::Pond { areas: vec![small], depth: 2.0, blend: 12.0, bank: 12.0 }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff: 8.0, attached: None, follow: false });
        w.recompose(None);
        assert!((w.height.sample(24.0, 24.0) - 8.0).abs() < 0.05, "small pond center {}", w.height.sample(24.0, 24.0));
    }

    #[test]
    fn a_hole_covers_exactly_one_terrain_cell() {
        let mut w = world();
        assert!(!w.is_hole(84.0, 92.0));
        w.holes.insert([10, 11]);
        assert!(w.is_hole(80.0, 88.0) && w.is_hole(87.9, 95.9));
        assert!(!w.is_hole(79.9, 88.0) && !w.is_hole(88.0, 88.0) && !w.is_hole(80.0, 96.0));
    }
    #[test]
    fn flatten_levels_inside_and_blends_out() {
        let mut w = world();
        w.modifiers.push(modifier(ModMode::Flatten, Some(10.0), 0.0));
        w.recompose(None);
        assert_eq!(w.height.sample(400.0, 400.0), 10.0);
        assert_eq!(w.height.at(0, 50), 0.0);
        // Far outside the falloff nothing changes.
        assert_eq!(w.height.at(100, 50), 100.0);
        // In the falloff the height lies between both.
        let h = w.height.sample(462.0, 400.0);
        assert!(h > 10.0 && h < 462.0 / 8.0);
    }
    #[test]
    fn disabling_a_modifier_restores_base() {
        let mut w = world();
        w.modifiers.push(modifier(ModMode::Offset, None, 5.0));
        w.recompose(None);
        assert_eq!(w.height.at(50, 50), 55.0);
        w.modifiers[0].enabled = false;
        let r = w.modifier_rect(&w.modifiers[0].clone());
        w.recompose(r);
        assert_eq!(w.height.at(50, 50), 50.0);
    }
    #[test]
    fn fill_only_raises() {
        let mut w = world();
        w.modifiers.push(modifier(ModMode::Fill, Some(50.0), 0.0));
        w.recompose(None);
        assert_eq!(w.height.sample(376.0, 400.0), 50.0); // 47 raised
        assert_eq!(w.height.sample(424.0, 400.0), 53.0); // above stays
    }
    #[test]
    fn rotated_rect_covers_its_long_axis() {
        let m = TerrainModifier { yaw: 90.0, shape: ModShape::Rect { half_x: 30.0, half_z: 5.0 }, ..modifier(ModMode::Flatten, None, 0.0) };
        let (s, c) = 90f32.to_radians().sin_cos();
        assert_eq!(m.weight(400.0, 425.0, s, c), 1.0);
        assert_eq!(m.weight(425.0, 400.0, s, c), 0.0 + m.weight(425.0, 400.0, s, c));
        assert!(m.weight(490.0, 400.0, s, c) == 0.0);
    }
    #[test]
    fn reordering_terrain_modifiers_changes_stacking() {
        let mut w = world();
        let mut a = modifier(ModMode::Flatten, Some(60.0), 0.0);
        a.id = 1;
        let mut b = modifier(ModMode::Flatten, Some(80.0), 0.0);
        b.id = 2;
        w.modifiers.push(a);
        w.modifiers.push(b);
        w.recompose(None);
        // `b` is on top -> height is 80.
        assert_eq!(w.height.at(50, 50), 80.0);
        // Move `a` above `b` -> height becomes 60.
        assert!(w.move_modifier(1, 1).is_some());
        assert_eq!(w.height.at(50, 50), 60.0);
    }
    #[test]
    fn resize_terrain_keeps_size_modifiers_and_holes() {
        let mut w = world(); // 128 × 128 @ 8.0 m = 1024 m
        let size_before = w.meta.size_m();
        w.modifiers.push(modifier(ModMode::Flatten, Some(75.0), 0.0));
        w.holes.insert([10, 11]); // covers 80..88, 88..96 m
        w.recompose(None);
        w.resize_terrain(256, true);
        assert_eq!(w.meta.terrain_size, 256);
        assert!((w.meta.terrain_cell - 4.0).abs() < 1e-5);
        assert!((w.meta.size_m() - size_before).abs() < 1e-3);
        assert_eq!(w.height.cols, 256);
        assert!((w.height.sample(400.0, 400.0) - 75.0).abs() < 1e-3);
        assert!(w.is_hole(81.0, 89.0) && w.is_hole(87.0, 95.0) && !w.is_hole(79.0, 89.0));
    }
    #[test]
    fn vanilla_map_presets_have_valid_layers_and_configs() {
        for m in VanillaMap::ALL {
            let layers = m.layers();
            assert!(!layers.is_empty(), "{m:?}");
            let mut colors = std::collections::HashSet::new();
            for l in &layers {
                assert!(l.texture.ends_with("_ca.paa"), "{m:?}: {}", l.texture);
                assert!(l.material.ends_with(".rvmat"), "{m:?}: {}", l.material);
                assert!(colors.insert(l.color), "duplicate colour in {m:?}");
            }
            let w = World::new_with_presets(WorldMeta::new("Test", 128, 8.0), 10.0, m, m);
            assert_eq!(w.layers.len(), layers.len());
            assert_eq!(w.meta.config.base, m.base_world());
        }
        assert_eq!(VanillaMap::Livonia.layers(), default_layers());
    }
}

