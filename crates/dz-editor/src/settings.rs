//! Per-user settings stored in `%LOCALAPPDATA%\DZWorldEditor`.
use dz_core::build::ToolPaths;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Light of the 3D view; has no effect on the exported map.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Lighting {
    /// Degrees clockwise from north.
    pub azimuth: f32,
    pub elevation: f32,
    pub strength: f32,
    pub color: [f32; 3],
    pub ambient: f32,
    pub exposure: f32,
    pub fog: f32,
    /// Metres from the camera that receive and cast shadows.
    pub shadow_range: f32,
}

impl Default for Lighting {
    fn default() -> Self {
        Self { azimuth: 312.0, elevation: 53.0, strength: 0.82, color: [1.0, 0.96, 0.88], ambient: 1.0, exposure: 1.0, fog: 1.0, shadow_range: 300.0 }
    }
}

impl Lighting {
    pub const MORNING: Lighting = Lighting { azimuth: 95.0, elevation: 16.0, strength: 0.75, color: [1.0, 0.82, 0.62], ambient: 0.8, exposure: 1.0, fog: 1.5, shadow_range: 300.0 };
    pub const NOON: Lighting = Lighting { azimuth: 180.0, elevation: 62.0, strength: 0.9, color: [1.0, 0.97, 0.92], ambient: 1.0, exposure: 1.0, fog: 1.0, shadow_range: 300.0 };
    pub const EVENING: Lighting = Lighting { azimuth: 268.0, elevation: 8.0, strength: 0.7, color: [1.0, 0.66, 0.42], ambient: 0.65, exposure: 1.0, fog: 1.6, shadow_range: 300.0 };
    pub const OVERCAST: Lighting = Lighting { azimuth: 200.0, elevation: 55.0, strength: 0.18, color: [0.95, 0.97, 1.0], ambient: 1.35, exposure: 1.0, fog: 2.2, shadow_range: 300.0 };

    /// The light of an hour of a day of the year, at a latitude, under a share of cloud 0 to 1.
    pub fn at(hour: f32, overcast: f32, latitude: f32, day: u32) -> Lighting {
        let lat = latitude.to_radians();
        // How far the sun stands north of the equator that day, and its angle from noon.
        let decl = (23.44f32).to_radians() * (std::f32::consts::TAU * (284.0 + day as f32) / 365.0).sin();
        let h = (15.0 * (hour - 12.0)).to_radians();
        let elevation = (lat.sin() * decl.sin() + lat.cos() * decl.cos() * h.cos()).clamp(-1.0, 1.0).asin();
        let azimuth = (h.sin()).atan2(h.cos() * lat.sin() - decl.tan() * lat.cos()).to_degrees() + 180.0;
        let e = elevation.to_degrees();
        // Low sun is warm and weak; cloud dims it, lifts the sky light and thickens the fog.
        let low = (1.0 - e / 25.0).clamp(0.0, 1.0);
        let up = ((e + 4.0) / 10.0).clamp(0.0, 1.0);
        let o = overcast.clamp(0.0, 1.0);
        Lighting {
            azimuth: azimuth.rem_euclid(360.0),
            elevation: e.max(-10.0),
            strength: (0.92 - 0.25 * low) * up * (1.0 - 0.8 * o),
            color: [1.0, 0.97 - 0.32 * low, 0.92 - 0.5 * low],
            ambient: (0.35 + 0.65 * up) * (1.0 + 0.4 * o),
            exposure: 1.0,
            fog: 1.0 + 0.6 * low + 2.0 * o,
            shadow_range: 300.0,
        }
    }

    pub fn sun_direction(&self) -> [f32; 3] {
        let (sa, ca) = self.azimuth.to_radians().sin_cos();
        let (se, ce) = self.elevation.to_radians().sin_cos();
        [sa * ce, se, ca * ce]
    }

    pub fn gpu(&self) -> crate::render::LightGpu {
        let k = self.strength;
        let a = self.ambient;
        // Darkens with the sun below the horizon, so night settings read correctly.
        let day = ((self.elevation + 6.0) / 12.0).clamp(0.0, 1.0);
        let amb = [0.56 * a * (0.25 + 0.75 * day), 0.60 * a * (0.25 + 0.75 * day), 0.68 * a * (0.3 + 0.7 * day)];
        let lin = |c: f32| c.max(0.0).powf(2.2);
        let amb_lin = [lin(amb[0]), lin(amb[1]), lin(amb[2])];
        let sun_lin = [
            lin(amb[0] + self.color[0] * k * day) - amb_lin[0],
            lin(amb[1] + self.color[1] * k * day) - amb_lin[1],
            lin(amb[2] + self.color[2] * k * day) - amb_lin[2],
        ];
        crate::render::LightGpu {
            sun: self.sun_direction(),
            sun_color: sun_lin,
            ambient: amb_lin,
            bidirect: [0.06, 0.06, 0.06],
            ground_reflection: [amb_lin[0] * 0.14, amb_lin[1] * 0.14, amb_lin[2] * 0.12],
            sky_around_sun: [1.0, 0.85, 0.65],
            fog: 0.00016 * self.fog,
            exposure: self.exposure,
            desired_luminance: 0.175,
            ev_min: -2.0,
            ev_max: 0.2,
            filmic: false,
        }
    }

    /// DayZ HDR lighting evaluated 1:1 from `lighting_*.txt` for the active sun elevation and
    /// overcast; `exposure` and `fog` sliders still let the user fine-tune the viewport.
    pub fn gpu_game(&self, gl: dz_core::sky::GameLight, _overcast: f32) -> crate::render::LightGpu {
        crate::render::LightGpu {
            sun: self.sun_direction(),
            sun_color: gl.diffuse,
            ambient: gl.ambient,
            bidirect: gl.bidirect,
            ground_reflection: gl.ground_reflection,
            sky_around_sun: gl.sky_around_sun,
            fog: 0.00016 * self.fog,
            exposure: self.exposure,
            desired_luminance: dz_core::sky::FilmicParams::default().target_brightness * gl.desired_luminance_coef,
            ev_min: gl.ev_min,
            ev_max: gl.ev_max,
            filmic: true,
        }
    }
}

/// The largest shape draw distance; at it every shape is drawn, however far.
pub const SHAPE_DISTANCE_MAX: f32 = 20000.0;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Where the panels of the window are.
    pub layout: crate::layout::Layout,
    pub language: String,
    pub ui_scale: f32,
    /// The colours of the interface.
    pub theme: crate::palette::ThemeSettings,
    /// The editor draws its own title bar, with the menus in it, as Workbench and Unreal do.
    /// Off, Windows draws its usual one.
    pub own_title_bar: bool,
    pub tools: ToolPaths,
    pub recent: Vec<PathBuf>,
    /// Where new projects are made and the start window looks for projects; empty is
    /// `DZ World Editor` in the documents.
    pub projects_folder: String,
    /// More folders the start window looks for projects in.
    pub project_folders: Vec<PathBuf>,
    /// Projects kept at the top of the start window.
    pub pinned_projects: Vec<PathBuf>,
    /// What the projects of the start window are put in order by.
    pub project_order: ProjectOrder,
    /// The editor opens the project used last at once, without the start window.
    pub open_last_project: bool,
    pub terrain_quality: f32,
    pub draw_distance: f32,
    /// How far from the camera mission markers and event-group previews are drawn in the 3D view, in metres.
    pub mission_draw_distance: f32,
    /// How far from the camera shapes, road lines and modifier markers are drawn in the 3D view, in
    /// metres; selected ones always show.
    pub shape_draw_distance: f32,
    /// Objects hidden behind the terrain or other objects are left out of the view. Off unless
    /// turned on; saved under a name of its own, so it starts off where 0.2.3 had saved it on.
    #[serde(rename = "occlusion_culling")]
    pub occlusion: bool,
    /// Frames per second in the corner of the 3D view.
    pub show_fps: bool,
    pub near_detail: f32,
    pub autosave_minutes: u32,
    pub backup_enabled: bool,
    pub backup_minutes: u32,
    pub backup_keep: u32,
    /// Where backups go; empty keeps them in the project folder.
    pub backup_folder: String,
    pub check_updates: bool,
    /// Clears the on-disk thumbnail cache each time the editor starts.
    pub regenerate_thumbnails_on_start: bool,
    /// Features still being worked on (for now the mission editor) are shown.
    pub experimental: bool,
    /// Use the animated radial context menu in the viewport instead of a classic list.
    pub radial_context_menu: bool,
    /// Size scale of the viewport radial context menu (0.7 to 1.5).
    pub radial_menu_scale: f32,
    /// The name others see on the changes this person sends (team work).
    pub team_name: String,
    pub extra_mods: String,
    pub with_client: bool,
    /// When enabled, test sessions teleport the player to the editor's Player start point on every
    /// join; when disabled, vanilla / mission spawn points are used.
    pub use_player_start: bool,
    /// The map is checked before it is built, and errors stop the build.
    pub check_before_build: bool,
    /// Rebuild generated road models fresh during Build instead of reusing the full-resolution
    /// cache saved in the project.
    pub rebuild_roads_on_build: bool,
    pub asset_roots: Vec<String>,
    pub camera_speed: f32,
    pub fov: f32,
    /// Size of the entries in the libraries, in pixels.
    pub library_tile: f32,
    /// The Content Browser leaves out models in folders named `proxy`, and those folders.
    pub library_hide_proxy: bool,
    /// Content Browser shows assets as a compact list instead of tiles.
    pub library_list_view: bool,
    /// How far the textures of the surfaces reach, in metres.
    pub surface_range: f32,
    /// Depth of the relief of the surfaces for parallax, in centimetres; 0 is off.
    pub surface_parallax: f32,
    /// How sharply neighbouring surfaces meet along their relief, 0 soft to 1 hard.
    pub surface_blend: f32,
    /// The ground is drawn with the surfaces the game will show (as the exported tiles hold
    /// them), not straight from the painted mask.
    pub game_surfaces: bool,
    /// Each pixel of the mask is drawn as its own surface, with hard edges and no blending.
    pub surface_pixels: bool,
    /// Metres left between copies laid in a row and between joined neighbours; negative overlaps.
    pub row_gap: f32,
    /// Degrees the way rows go is turned from the long side of the first object.
    pub row_angle: f32,
    /// Copies laid in a row are turned by 180° at random.
    pub row_flip: bool,
    /// Copies laid in a row are turned at random by up to this many degrees either way.
    pub row_turn: f32,
    /// Copies laid in a row take their models from this object preset, by its weights, in place
    /// of the models of the selection.
    pub row_preset: Option<u64>,
    /// The signs with the names of places: whose, and at which places and roads.
    pub town_signs: dz_core::town_signs::SignSettings,
    /// Height of the sea swell in metres.
    pub sea_waves: f32,
    /// How far the tide lifts (or with less than 0, lowers) the sea, up to the game's MaxTide.
    pub sea_tide: f32,
    /// The tide rises and falls on its own, to see the whole range.
    pub tide_cycle: bool,
    /// Objects move over the ground when dragged by their own shape, not only by the gizmo.
    pub drag_by_body: bool,
    /// Where the gizmo stands and what the selection turns about.
    pub pivot_mode: PivotMode,
    /// Shift and drag turns the selection about the spot where the button went down.
    pub turn_about_press: bool,
    /// A drag over empty ground draws a free outline to select in, not a box.
    pub lasso: bool,
    /// A drag over empty ground selects what a round brush passes over (before `lasso`).
    pub select_brush: bool,
    /// The radius of the selection brush, in metres.
    pub select_brush_radius: f32,
    /// The step lines and turns snap to while the snap key is held, in degrees.
    pub angle_step: f32,
    /// Moving along an arrow of the gizmo or over the ground goes by whole steps of the grid.
    pub grid_snap: bool,
    /// The step of the grid, in metres.
    pub grid_step: f32,
    /// Moved and turned objects take the tilt of the ground under them.
    pub align_to_ground: bool,
    /// Moved and placed objects are pulled against the outlines of the objects next to them.
    pub object_snap: bool,
    /// Legacy flag kept for backwards compatibility; mirrors `snap.align_rotation`.
    pub snap_faces: bool,
    /// Full 3D snapping configuration (presets, targets, rotation align, base point, reach).
    pub snap: dz_core::snap::SnapConfig,
    /// Key help in the panels: the key tables and the lines telling what clicks and keys do.
    pub show_hints: bool,
    /// Share of the split view the 3D view takes, 0.15 to 0.85.
    pub split_ratio: f32,
    /// The split view stacks the views instead of putting them side by side.
    pub split_stacked: bool,
    /// The top view comes first in the split view.
    pub split_swapped: bool,
    /// The top view keeps the 3D camera in its middle.
    pub top_follow: bool,
    /// The top view draws the models from above when close enough, as a drone sees them.
    pub top_models: bool,
    /// A small map of the whole terrain in a corner of the 3D view.
    pub minimap: bool,
    /// Side of the minimap in points.
    pub minimap_size: f32,
    pub lighting: Lighting,
    /// Largest side of object textures, in pixels.
    pub texture_size: u32,
    /// Megabytes of models and textures kept on the graphics card before those not seen for a
    /// while are let go; 0 picks it from the card. The driver keeps a copy of much of it in
    /// the program's own memory too.
    pub model_memory: u32,
    /// Most frames drawn a second; 0 is no limit but the refresh rate of the screen.
    pub fps_limit: u32,
    /// Anisotropic filtering of textures, 1 is off.
    pub anisotropy: u32,
    /// Side of the shadow map, in pixels.
    pub shadow_map: u32,
    /// Edge smoothing: 0 off, 1 FXAA, 2 with the view drawn at 1.5 times its size, 3 at twice.
    pub edge_smoothing: u32,
    /// Samples of ambient occlusion per pixel; 0 turns it off.
    pub ambient_occlusion: u32,
    /// How far ground clutter takes the colour of the satellite image under it, 0 to 1.
    pub grass_ground_color: f32,
    /// Where the 3D view gets the ground clutter draw distance from.
    pub grass_range_source: GrassRangeSource,
    /// Ground clutter draw distance in metres when `grass_range_source == Editor`.
    pub grass_range: f32,
    /// Where the 3D view gets terrain detail distances, blending, mid-detail, global normal and outside terrain from.
    pub terrain_look_source: PreviewSource,
    /// Where the 3D view gets sea presence, wave parameters and ocean material from.
    pub sea_source: PreviewSource,
    /// Where the 3D view gets haze, volumetric fog, stars, environment map and sky texture from.
    pub sky_source: PreviewSource,
    /// Draw the terrain beyond the map edge (`OutsideTerrain`) when terrain look uses Map config.
    pub show_outside_terrain: bool,
    /// Draw the Map config's zoom-adaptive grid (`grid_steps`) in the top view.
    pub top_config_grid: bool,
    /// The keyboard shortcuts the user chose.
    pub keys: crate::keys::KeyMap,
    /// Commands run last from the list of all commands, the latest first.
    pub recent_commands: Vec<String>,
    /// The choices of the export window.
    pub export: crate::exporting::ExportSettings,
    /// Built-in MCP server for connecting AI assistants to the live editor.
    pub mcp: McpSettings,
    /// Show surface layers in the Paint panel as a tile grid instead of the default compact list.
    pub paint_layers_grid: bool,
    /// Show forest presets in the Forest panel as a tile grid instead of the default compact list.
    pub forest_presets_grid: bool,
    /// Use DayZ's `lighting_*.txt` HDR lighting tables and Hable filmic tonemapping (`glow.emat`).
    pub game_lighting: bool,
    /// HDR bloom post-process (`glow.emat`).
    pub bloom: bool,
    /// Screen-space sun shafts (`godrayssun.emat`).
    pub godrays: bool,
    /// Dynamic eye-adaptation auto-exposure (`EVMin`/`EVMax`, `desiredLuminanceCoef`).
    pub auto_exposure: bool,
    /// Project roads and ground decals directly onto the terrain depth buffer (C1) so terrain never pokes through.
    pub project_roads: bool,
    /// Whether the one-time notice about the background-save object link bug and auto-repair has been shown.
    pub link_repair_notice_seen: bool,
}

/// Settings for the built-in AI / MCP server.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpSettings {
    pub enabled: bool,
    pub port: u16,
    pub permission: dz_mcp::McpPermission,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: dz_mcp::DEFAULT_PORT,
            permission: dz_mcp::McpPermission::Edit,
        }
    }
}

/// What the projects of the start window are put in order by.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum ProjectOrder {
    /// The one saved last first.
    #[default]
    Saved,
    Name,
    /// The largest map first.
    Size,
}

/// Source of preview values in the 3D view: the editor's own sliders or the map's `CfgWorlds` config.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PreviewSource {
    /// Uses the editor's own sliders and procedural defaults.
    #[default]
    Editor,
    /// Uses the values and assets from `File > Map config` (falling back to the base world's defaults).
    MapConfig,
}

/// Source of the clutter (grass) draw distance and grid in the 3D view.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum GrassRangeSource {
    /// Uses the editor's camera setting (`Settings::grass_range`).
    #[default]
    Editor,
    /// Uses `clutterDist` and `clutterGrid` from the map's `CfgWorlds` config.
    MapConfig,
}

/// Where the gizmo of a selection stands, which is also what the selection turns about. Only
/// the positions of the objects count; the models themselves are not looked into.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum PivotMode {
    /// The average of the positions of the objects.
    #[default]
    Middle,
    /// The middle of the box that holds the positions of the objects.
    Bounds,
    /// The position of the first selected object.
    First,
}

/// A ready set of the graphics settings of the 3D view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GraphicsPreset {
    Low,
    Medium,
    High,
    VeryHigh,
}
impl GraphicsPreset {
    pub const ALL: [GraphicsPreset; 4] = [GraphicsPreset::Low, GraphicsPreset::Medium, GraphicsPreset::High, GraphicsPreset::VeryHigh];
    pub fn name(self) -> &'static str {
        match self {
            GraphicsPreset::Low => "Low",
            GraphicsPreset::Medium => "Medium",
            GraphicsPreset::High => "High",
            GraphicsPreset::VeryHigh => "Very high",
        }
    }
    /// Terrain detail, draw distance, full detail distance, surface range, texture size,
    /// anisotropy, shadow map and shadow range.
    fn values(self) -> (f32, f32, f32, f32, u32, u32, u32, f32) {
        match self {
            GraphicsPreset::Low => (0.8, 1200.0, 40.0, 120.0, 512, 2, 2048, 150.0),
            GraphicsPreset::Medium => (1.0, 2000.0, 80.0, 190.0, 1024, 4, 4096, 250.0),
            GraphicsPreset::High => (1.5, 3000.0, 150.0, 300.0, 2048, 8, 4096, 350.0),
            GraphicsPreset::VeryHigh => (2.0, 5000.0, 300.0, 500.0, 4096, 16, 8192, 500.0),
        }
    }
}

impl Settings {
    pub fn apply_graphics(&mut self, preset: GraphicsPreset) {
        let v = preset.values();
        (self.terrain_quality, self.draw_distance, self.near_detail, self.surface_range) = (v.0, v.1, v.2, v.3);
        (self.texture_size, self.anisotropy, self.shadow_map, self.lighting.shadow_range) = (v.4, v.5, v.6, v.7);
    }
    /// The preset the current values match, if any.
    pub fn graphics_preset(&self) -> Option<GraphicsPreset> {
        GraphicsPreset::ALL.into_iter().find(|p| {
            let v = p.values();
            (self.terrain_quality, self.draw_distance, self.near_detail, self.surface_range) == (v.0, v.1, v.2, v.3) && (self.texture_size, self.anisotropy, self.shadow_map, self.lighting.shadow_range) == (v.4, v.5, v.6, v.7)
        })
    }
    /// Switches every preview group (terrain look, grass, sea, sky/atmosphere) to read from Map config.
    pub fn all_from_map_config(&mut self) {
        self.grass_range_source = GrassRangeSource::MapConfig;
        self.terrain_look_source = PreviewSource::MapConfig;
        self.sea_source = PreviewSource::MapConfig;
        self.sky_source = PreviewSource::MapConfig;
    }
    /// Switches every preview group back to the editor's own sliders and defaults.
    pub fn all_from_editor(&mut self) {
        self.grass_range_source = GrassRangeSource::Editor;
        self.terrain_look_source = PreviewSource::Editor;
        self.sea_source = PreviewSource::Editor;
        self.sky_source = PreviewSource::Editor;
    }
    /// Whether every preview group currently reads from Map config.
    pub fn is_all_map_config(&self) -> bool {
        self.grass_range_source == GrassRangeSource::MapConfig
            && self.terrain_look_source == PreviewSource::MapConfig
            && self.sea_source == PreviewSource::MapConfig
            && self.sky_source == PreviewSource::MapConfig
    }
    /// Whether any preview group currently reads from Map config.
    pub fn any_map_config(&self) -> bool {
        self.grass_range_source == GrassRangeSource::MapConfig
            || self.terrain_look_source == PreviewSource::MapConfig
            || self.sea_source == PreviewSource::MapConfig
            || self.sky_source == PreviewSource::MapConfig
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: String::new(), ui_scale: 1.0, theme: Default::default(), own_title_bar: true, tools: ToolPaths::default(), recent: Vec::new(), projects_folder: String::new(), project_folders: Vec::new(), pinned_projects: Vec::new(), project_order: ProjectOrder::default(), open_last_project: false,
            terrain_quality: 1.0, draw_distance: 2500.0, mission_draw_distance: 800.0, shape_draw_distance: SHAPE_DISTANCE_MAX, near_detail: 180.0, autosave_minutes: 10, backup_enabled: true, backup_minutes: 30, backup_keep: 10, backup_folder: String::new(),
            check_updates: true, regenerate_thumbnails_on_start: false, experimental: false, radial_context_menu: true, radial_menu_scale: 1.0, team_name: String::new(), extra_mods: String::new(), with_client: true, use_player_start: true, check_before_build: true, rebuild_roads_on_build: false, asset_roots: Vec::new(), fov: 75.0, library_tile: 96.0, library_hide_proxy: false, surface_range: 190.0, surface_parallax: 4.0, surface_blend: 0.45, game_surfaces: true, surface_pixels: false, row_gap: 0.0, row_angle: 0.0, row_flip: false, row_turn: 0.0, row_preset: None, town_signs: Default::default(), sea_waves: 0.25, sea_tide: 0.0, tide_cycle: false, drag_by_body: false, pivot_mode: PivotMode::default(), turn_about_press: false, lasso: false, select_brush: false, select_brush_radius: 10.0, layout: Default::default(), occlusion: false, show_fps: true, angle_step: 15.0, grid_snap: false, grid_step: 1.0, align_to_ground: false, object_snap: false, snap_faces: false, snap: Default::default(), show_hints: true, split_ratio: 0.5, split_stacked: false, split_swapped: false, top_follow: false, top_models: true, minimap: true, minimap_size: 200.0, camera_speed: 60.0, lighting: Lighting::default(),
            texture_size: 2048, model_memory: 0, fps_limit: 0, anisotropy: 8, shadow_map: 4096, edge_smoothing: 2, ambient_occlusion: 12, grass_ground_color: 0.6, grass_range_source: GrassRangeSource::Editor, grass_range: 110.0, terrain_look_source: PreviewSource::Editor, sea_source: PreviewSource::Editor, sky_source: PreviewSource::Editor, show_outside_terrain: true, top_config_grid: false, keys: Default::default(), recent_commands: Vec::new(), export: Default::default(), mcp: Default::default(), paint_layers_grid: false, forest_presets_grid: false, library_list_view: false, game_lighting: true, bloom: true, godrays: true, auto_exposure: true, project_roads: true, link_repair_notice_seen: false,
        }
    }
}

/// A moment by the clock of this computer, laid out as SYSTEMTIME of Windows.
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Time { year: u16, month: u16, weekday: u16, day: u16, hour: u16, minute: u16, second: u16, ms: u16 }

impl Time {
    /// `2026-11-09`.
    pub fn date(&self) -> String { format!("{:04}-{:02}-{:02}", self.year, self.month, self.day) }
    /// `18:30`.
    pub fn clock(&self) -> String { format!("{:02}:{:02}", self.hour, self.minute) }
}

/// The time of a file by the clock of this computer, summer time counted as it was then.
pub fn local_time(at: std::time::SystemTime) -> Time {
    #[link(name = "kernel32")]
    extern "system" {
        fn FileTimeToSystemTime(file: *const u64, time: *mut Time) -> i32;
        fn SystemTimeToTzSpecificLocalTime(zone: *const std::ffi::c_void, utc: *const Time, local: *mut Time) -> i32;
    }
    // Windows counts in steps of 100 ns from 1601.
    let ticks = at.duration_since(std::time::SystemTime::UNIX_EPOCH).map_or(0, |d| (d.as_nanos() / 100) as u64) + 116_444_736_000_000_000;
    let (mut utc, mut local) = (Time::default(), Time::default());
    // SAFETY: a FILETIME is the two halves of `ticks`, low half first, and the calls only fill in
    // the structures; without a zone the one set in Windows is used.
    unsafe {
        FileTimeToSystemTime(&ticks, &mut utc);
        SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local);
    }
    local
}

/// The local time as a folder name, `2026-11-09_18-30-05`.
pub fn timestamp() -> String {
    extern "system" {
        fn GetLocalTime(time: *mut Time);
    }
    let mut t = Time::default();
    // SAFETY: the structure has the layout of SYSTEMTIME and the call only fills it in.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}-{:02}-{:02}_{:02}-{:02}-{:02}", t.year, t.month, t.day, t.hour, t.minute, t.second)
}

/// The folder of the user's documents, wherever Windows keeps it.
fn documents() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);
    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(id: *const Guid, flags: u32, token: *mut std::ffi::c_void, path: *mut *mut u16) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(memory: *mut std::ffi::c_void);
    }
    const DOCUMENTS: Guid = Guid(0xFDD39AD0, 0x238F, 0x46AF, [0xAD, 0xB4, 0x6C, 0x85, 0x48, 0x03, 0x69, 0xC7]);
    let mut path: *mut u16 = std::ptr::null_mut();
    // SAFETY: the call sets `path` to a string that ends with 0, or leaves it null. The string is
    // read before it is freed, which has to be done also when the call fails.
    unsafe {
        let ok = SHGetKnownFolderPath(&DOCUMENTS, 0, std::ptr::null_mut(), &mut path) >= 0 && !path.is_null();
        let found = ok.then(|| {
            let len = (0..).take_while(|i| *path.add(*i) != 0).count();
            PathBuf::from(std::ffi::OsString::from_wide(std::slice::from_raw_parts(path, len)))
        });
        CoTaskMemFree(path.cast());
        found
    }
}

/// Where projects go unless the user chose a folder. A project takes gigabytes, so when the
/// documents are kept in OneDrive it goes beside them, where nothing is sent to the internet.
fn default_projects_dir(documents: Option<PathBuf>, home: PathBuf) -> PathBuf {
    let synced = |p: &PathBuf| p.components().any(|c| c.as_os_str().to_string_lossy().to_ascii_lowercase().starts_with("onedrive"));
    documents.filter(|d| !synced(d)).unwrap_or(home).join("DZ World Editor")
}

/// A folder written in one way, to tell whether two paths are the same one.
pub fn folder_key(dir: &std::path::Path) -> String {
    dir.components().collect::<PathBuf>().to_string_lossy().to_lowercase()
}

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("DZWorldEditor")
}

impl Settings {
    pub fn load() -> Self {
        let mut s: Settings = std::fs::read(data_dir().join("settings.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        if s.snap_faces && !s.snap.align_rotation && s.snap.preset == dz_core::snap::SnapPreset::Auto {
            s.snap.align_rotation = true;
        }
        s.tools.find_missing();
        s
    }
    pub fn save(&self) {
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = dz_core::fsutil::atomic_write(&data_dir().join("settings.json"), &b);
        }
    }
    pub fn remember(&mut self, dir: PathBuf) {
        self.recent.retain(|p| *p != dir);
        self.recent.insert(0, dir);
        self.recent.truncate(12);
    }
    /// Where new projects are made.
    pub fn projects_dir(&self) -> PathBuf {
        let chosen = self.projects_folder.trim();
        if chosen.is_empty() {
            let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
            default_projects_dir(documents(), home)
        } else {
            PathBuf::from(chosen)
        }
    }
    /// All folders projects are looked for in, the one for new projects first.
    pub fn all_project_dirs(&self) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        for dir in std::iter::once(self.projects_dir()).chain(self.project_folders.iter().cloned()) {
            if !out.iter().any(|o| folder_key(o) == folder_key(&dir)) {
                out.push(dir);
            }
        }
        out
    }
    pub fn is_pinned(&self, dir: &std::path::Path) -> bool {
        self.pinned_projects.iter().any(|p| folder_key(p) == folder_key(dir))
    }
    /// Keeps a project at the top of the start window, or no longer.
    pub fn pin(&mut self, dir: &std::path::Path, on: bool) {
        self.pinned_projects.retain(|p| folder_key(p) != folder_key(dir));
        if on {
            self.pinned_projects.push(dir.to_path_buf());
        }
        self.save();
    }
    pub fn forget_recent(&mut self, dir: &std::path::Path) {
        let before = self.recent.len();
        let key = folder_key(dir);
        self.recent.retain(|p| folder_key(p) != key);
        if self.recent.len() != before {
            self.save();
        }
    }
    pub fn clear_recent(&mut self) {
        if !self.recent.is_empty() {
            self.recent.clear();
            self.save();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sun_stands_where_it_should() {
        // Late August at 54° north: about 45° high at noon, in the south.
        let noon = Lighting::at(12.0, 0.0, 54.0, 237);
        assert!((noon.elevation - 45.5).abs() < 2.0, "{}", noon.elevation);
        assert!((noon.azimuth - 180.0).abs() < 1.0, "{}", noon.azimuth);
        // Low in the west in the evening, and weaker under cloud.
        let evening = Lighting::at(18.5, 0.0, 54.0, 237);
        assert!(evening.elevation < 15.0 && evening.azimuth > 250.0 && evening.azimuth < 300.0, "{} {}", evening.elevation, evening.azimuth);
        assert!(Lighting::at(12.0, 1.0, 54.0, 237).strength < noon.strength * 0.5);
    }

    #[test]
    fn times_of_files_are_told_by_the_clock_of_this_computer() {
        let now = timestamp();
        let t = local_time(std::time::SystemTime::now());
        assert_eq!(&now[..10], t.date());
        // The minute may turn between the two readings.
        let minutes = |h: &str, m: &str| h.parse::<i32>().unwrap() * 60 + m.parse::<i32>().unwrap();
        let (a, b) = (minutes(&now[11..13], &now[14..16]), minutes(&t.clock()[..2], &t.clock()[3..]));
        assert!((a - b).abs() <= 1, "{now} and {}", t.clock());
    }

    #[test]
    fn projects_go_to_the_documents_but_not_into_onedrive() {
        let home = PathBuf::from("C:/Users/me");
        let at = |d: Option<&str>| default_projects_dir(d.map(PathBuf::from), home.clone());
        assert_eq!(at(Some("D:/My documents")), PathBuf::from("D:/My documents/DZ World Editor"));
        assert_eq!(at(Some("C:/Users/me/OneDrive - Work/Documents")), PathBuf::from("C:/Users/me/DZ World Editor"));
        assert_eq!(at(None), PathBuf::from("C:/Users/me/DZ World Editor"));
        assert!(documents().is_some_and(|d| d.is_absolute()));
    }

    #[test]
    fn settings_of_older_versions_open_and_folders_are_told_apart() {
        let mut s: Settings = serde_json::from_str(r#"{"recent":["P:/Isle"],"backup_folder":"D:/copies"}"#).unwrap();
        assert_eq!((s.recent.len(), s.open_last_project, s.project_order), (1, false, ProjectOrder::Saved));
        s.projects_folder = r"D:\Maps".into();
        s.project_folders = vec!["d:/maps/".into(), "E:/Old".into()];
        assert_eq!(s.all_project_dirs(), vec![PathBuf::from("D:/Maps"), PathBuf::from("E:/Old")]);
    }

    #[test]
    fn start_dates_become_days_of_the_year() {
        assert_eq!(crate::viewport::start_day("25/8/2015"), 237);
        assert_eq!(crate::viewport::start_day("1/1/2020"), 1);
        assert_eq!(crate::viewport::start_day(""), 237);
    }
}
