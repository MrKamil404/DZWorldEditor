//! API-agnostic renderer types, CPU terrain LOD pyramid, upload queue messages, and math helpers.
use crate::camera::{box_outside, View};
use dz_core::terrain::{Heightmap, Rect};
use std::collections::HashMap;
use std::sync::Arc;

pub const PATCH: usize = 32;
pub const IMPOSTOR_SIZE: i32 = 192;
pub const IMPOSTOR_LAYERS: i32 = 1024;

/// When a batch is drawn within a frame.
pub(super) const PASS_OPAQUE: u8 = 1;
pub(super) const PASS_DECAL: u8 = 2;
pub(super) const PASS_BLEND: u8 = 4;
pub(super) const PASS_WATER: u8 = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
pub enum Shading {
    Lit,
    Satellite,
    Mask,
    Hillshade,
    Height,
    Slope,
    /// Where water runs and gathers; see `dz_core::analysis::wetness`.
    Flow,
    Density,
    /// The lit ground as the lines of its triangles; only in the 3D view.
    Wireframe,
}

impl Shading {
    /// In the order of the list in the view. The shader knows a mode by its place in the enum.
    pub const ALL: [Shading; 9] = [
        Shading::Lit,
        Shading::Satellite,
        Shading::Mask,
        Shading::Wireframe,
        Shading::Hillshade,
        Shading::Height,
        Shading::Slope,
        Shading::Flow,
        Shading::Density,
    ];

    /// What the renderer draws it with: the wireframe is lit, with the lines of the triangles
    /// in place of their faces.
    pub fn drawn(self) -> Shading {
        if self == Shading::Wireframe { Shading::Lit } else { self }
    }

    pub fn name(self) -> &'static str {
        match self {
            Shading::Lit => "Lit",
            Shading::Satellite => "Satellite",
            Shading::Mask => "Mask",
            Shading::Hillshade => "Hillshade",
            Shading::Height => "Height",
            Shading::Slope => "Slope",
            Shading::Flow => "Water flow",
            Shading::Density => "Object density",
            Shading::Wireframe => "Wireframe",
        }
    }
}

#[derive(Clone, Copy)]
pub struct BrushView {
    pub x: f32,
    pub z: f32,
    pub radius: f32,
    pub falloff: f32,
    pub color: [f32; 3],
    pub shape: i32,
}

/// Height range and pyramid used to choose terrain patches.
pub struct TerrainLod {
    levels: Vec<Vec<[f32; 2]>>,
    dims: Vec<(usize, usize)>,
    pub cell: f32,
}

impl TerrainLod {
    pub fn build(h: &Heightmap) -> Self {
        use rayon::prelude::*;
        let (w0, h0) = (h.cols.div_ceil(PATCH), h.rows.div_ceil(PATCH));
        let mut level0 = vec![[f32::MAX, f32::MIN]; w0 * h0];
        level0.par_chunks_mut(w0).enumerate().for_each(|(gy, row)| {
            let j0 = gy * PATCH;
            let j1 = (j0 + PATCH).min(h.rows);
            for (gx, cell) in row.iter_mut().enumerate() {
                let i0 = gx * PATCH;
                let i1 = (i0 + PATCH).min(h.cols);
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for j in j0..j1 {
                    let base = j * h.cols;
                    for i in i0..i1 {
                        let v = h.data[base + i];
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                *cell = [lo, hi];
            }
        });
        let mut levels = vec![level0];
        let mut dims = vec![(w0, h0)];
        while dims.last().unwrap().0 > 1 || dims.last().unwrap().1 > 1 {
            let (pw, ph) = *dims.last().unwrap();
            let (w, h2) = (pw.div_ceil(2), ph.div_ceil(2));
            let prev = levels.last().unwrap();
            let mut next = vec![[f32::MAX, f32::MIN]; w * h2];
            for j in 0..ph {
                for i in 0..pw {
                    let e = &mut next[(j / 2) * w + i / 2];
                    e[0] = e[0].min(prev[j * pw + i][0]);
                    e[1] = e[1].max(prev[j * pw + i][1]);
                }
            }
            levels.push(next);
            dims.push((w, h2));
        }
        Self { levels, dims, cell: h.cell }
    }

    /// Global min/max height from the top of the LOD pyramid in O(1).
    pub fn min_max(&self) -> (f32, f32) {
        self.levels
            .last()
            .and_then(|l| l.first())
            .copied()
            .map(|e| (e[0], e[1]))
            .unwrap_or((0.0, 0.0))
    }

    /// Refreshes the pyramid over a changed rectangle.
    pub fn update(&mut self, h: &Heightmap, r: Rect) {
        let (w0, _) = self.dims[0];
        let (gx0, gy0, gx1, gy1) = (r.x0 / PATCH, r.y0 / PATCH, r.x1 / PATCH, r.y1 / PATCH);
        for gy in gy0..=gy1 {
            for gx in gx0..=gx1 {
                let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                for j in gy * PATCH..((gy + 1) * PATCH).min(h.rows) {
                    for i in gx * PATCH..((gx + 1) * PATCH).min(h.cols) {
                        let v = h.at(i, j);
                        lo = lo.min(v);
                        hi = hi.max(v);
                    }
                }
                self.levels[0][gy * w0 + gx] = [lo, hi];
            }
        }
        let (mut ax, mut ay, mut bx, mut by) = (gx0, gy0, gx1, gy1);
        for l in 1..self.levels.len() {
            let (pw, ph) = self.dims[l - 1];
            let (w, _) = self.dims[l];
            ax /= 2;
            ay /= 2;
            bx /= 2;
            by /= 2;
            for y in ay..=by {
                for x in ax..=bx {
                    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
                    for cy in y * 2..(y * 2 + 2).min(ph) {
                        for cx in x * 2..(x * 2 + 2).min(pw) {
                            let e = self.levels[l - 1][cy * pw + cx];
                            lo = lo.min(e[0]);
                            hi = hi.max(e[1]);
                        }
                    }
                    self.levels[l][y * w + x] = [lo, hi];
                }
            }
        }
    }

    pub fn ranges(&self, quality: f32) -> [f32; 20] {
        let base = PATCH as f32 * self.cell * 3.0 * quality;
        std::array::from_fn(|l| base * (1u32 << l.min(18)) as f32)
    }

    /// Patches to draw: (texel x, texel z, step, level).
    pub fn select(&self, view: &View, quality: f32) -> Vec<[f32; 4]> {
        let planes = view.planes();
        let ranges = self.ranges(quality);
        let mut out = Vec::with_capacity(1024);
        let top = self.levels.len() - 1;
        let (w, h) = self.dims[top];
        for z in 0..h {
            for x in 0..w {
                self.visit(top, x, z, view, &planes, &ranges, &mut out);
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &self,
        level: usize,
        x: usize,
        z: usize,
        view: &View,
        planes: &[[f32; 4]; 6],
        ranges: &[f32],
        out: &mut Vec<[f32; 4]>,
    ) {
        let (w, _) = self.dims[level];
        let e = self.levels[level][z * w + x];
        let texels = (PATCH << level) as f32;
        let size = texels * self.cell;
        let (x0, z0) = (x as f32 * size, z as f32 * size);
        let (mn, mx) = ([x0, e[0], z0], [x0 + size, e[1], z0 + size]);
        if box_outside(planes, mn, mx) {
            return;
        }
        let d = {
            let c = view.eye;
            let dx = (mn[0] - c[0]).max(0.0).max(c[0] - mx[0]);
            let dy = (mn[1] - c[1]).max(0.0).max(c[1] - mx[1]);
            let dz = (mn[2] - c[2]).max(0.0).max(c[2] - mx[2]);
            (dx * dx + dy * dy + dz * dz).sqrt()
        };
        if level == 0 || d > ranges[level - 1] {
            out.push([x as f32 * texels, z as f32 * texels, (1u32 << level) as f32, level as f32]);
            return;
        }
        let (cw, ch) = self.dims[level - 1];
        for (cx, cz) in [(x * 2, z * 2), (x * 2 + 1, z * 2), (x * 2, z * 2 + 1), (x * 2 + 1, z * 2 + 1)] {
            if cx < cw && cz < ch {
                self.visit(level - 1, cx, cz, view, planes, ranges, out);
            }
        }
    }
}

/// A model ready for upload.
pub struct MeshData {
    pub key: (u32, u8),
    /// x, y, z, nx, ny, nz, u, v, u2, v2
    pub vertices: Vec<f32>,
    pub indices: Vec<u32>,
    /// (first index, index count, colour texture, shading)
    pub batches: Vec<(u32, u32, Option<usize>, Option<usize>)>,
    /// (name, width, height, RGBA)
    pub textures: Vec<(String, u32, u32, Vec<u8>)>,
    /// The compressed mipmaps of each texture, where the file has them; taken over the RGBA.
    pub raw: Vec<Option<Arc<forest_core::paa::Raw>>>,
    /// Number of visual LODs the model has.
    pub lod_count: u8,
    pub shadings: Vec<forest_core::model3d::Shading>,
    pub impostor: Option<Vec<(usize, Vec<u8>)>>,
    /// Side length and image centre of the impostor in model metres.
    pub impostor_fit: [f32; 3],
    /// Vertices follow the terrain, as road parts do in the game.
    pub conform: bool,
    pub water: bool,
    pub water_look: dz_core::ponds::WaterLook,
    /// Lies flat on the ground (or, when it does not `conform`, on another model) and is blended over it.
    pub decal: bool,
    /// The surface of a road lying on the ground: drawn under the decals laid on it.
    pub road: bool,
}

/// Draw list of one view.
#[derive(Default, Clone)]
pub struct ObjectDraw {
    /// 16 floats per instance: three matrix rows, tint.
    pub instances: Arc<Vec<f32>>,
    /// (model key, first instance, count)
    pub groups: Arc<Vec<((u32, u8), u32, u32)>>,
    /// Same layout as instances, drawn with the unit box.
    pub boxes: Arc<Vec<f32>>,
    /// 8 floats per instance: x, y, z, size, fit x, fit y, layer, unused.
    pub impostors: Arc<Vec<f32>>,
    /// Instances casting shadows per CSM cascade (0 near, 1 mid, 2 far).
    pub shadow_cascades: [Arc<Vec<f32>>; 3],
    pub shadow_cascade_groups: [Arc<Vec<((u32, u8), u32, u32)>>; 3],
    /// Dynamic preview instances (e.g. Place mode ghost), kept separate so the main
    /// scene VBO cache stays valid across hover frames.
    pub preview_instances: Vec<f32>,
    pub preview_groups: Vec<((u32, u8), u32, u32)>,
    pub preview_boxes: Vec<f32>,
}

/// Lighting values the shaders use (linear HDR radiance).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightGpu {
    pub sun: [f32; 3],
    /// Direct sun/moon linear HDR radiance.
    pub sun_color: [f32; 3],
    /// Sky hemisphere ambient linear HDR radiance.
    pub ambient: [f32; 3],
    /// Back-side bounce coefficient (`bidirect`, opposite sun direction).
    pub bidirect: [f32; 3],
    /// Ground bounce linear HDR radiance (illuminates downward normals).
    pub ground_reflection: [f32; 3],
    /// Sun-halo sky radiance (drives directional haze in-scattering and god rays).
    pub sky_around_sun: [f32; 3],
    pub fog: f32,
    pub exposure: f32,
    /// Target middle-grey luminance (`TargetBrightness * desiredLuminanceCoef`).
    pub desired_luminance: f32,
    /// Auto-exposure EV clamp bounds.
    pub ev_min: f32,
    pub ev_max: f32,
    /// True to apply DayZ's Hable filmic tonemapping curve in the HDR post pass.
    pub filmic: bool,
}

/// Three cascaded orthographic sun-view shadow matrices (near, mid, far) with split distances and biases.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowCascades {
    pub matrices: [[f32; 16]; 3],
    pub splits: [f32; 3],
    pub biases: [f32; 3],
}

/// Map config visual parameters forwarded to the GPU renderer.
#[derive(Clone, Debug)]
pub struct MapConfigGpu {
    /// Distance where surface detail starts fading (`fullDetailDist` or `surface_range * 0.21`).
    pub full_detail_dist: f32,
    /// Blend neighbouring surfaces along their relief alpha (`heightBlendingMode`).
    pub height_blending: bool,
    /// Cubic B-spline mask filtering (`bicubicMode`, or `!game_surfaces` in Editor mode).
    pub bicubic: bool,
    /// Apply `midDetailTexture` in the medium distance.
    pub use_mid_detail: bool,
    /// Apply `terrainNormalTexture` blended over `[sat_norm_start, sat_norm_end]`.
    pub use_terrain_normal: bool,
    pub sat_norm_start: f32,
    pub sat_norm_end: f32,
    pub terrain_norm_power: f32,
    /// Render `OutsideTerrain` beyond the map boundary.
    pub outside_enabled: bool,
    pub outside_synth: bool,
    /// Sea waves (`waveAmplitude`, `waveFrequency`, `waveOctaves`, `wavePersistence`).
    pub wave_amplitude: f32,
    pub wave_frequency: f32,
    pub wave_octaves: i32,
    pub wave_persistence: f32,
    /// Parsed `MatOceanOld` material parameters.
    pub ocean: dz_core::world_preview::OceanMaterial,
    /// Atmosphere & sky (`hazeDistCoef`, `hazeFogCoef`, `volFogOffset`, `starsIntensity`, textures).
    pub haze_dist_coef: f32,
    pub haze_fog_coef: f32,
    pub vol_fog_offset: f32,
    pub stars_intensity: f32,
    pub overcast: f32,
    pub use_env_texture: bool,
    pub use_atmosphere_texture: bool,
    /// The sky of the game, once its pictures are loaded.
    pub sky: Option<SkyFrame>,
}

/// A picture of the sky for the card: as the file keeps it, or decoded.
pub struct SkyPicture {
    pub path: String,
    pub raw: Option<forest_core::paa::Raw>,
    pub rgba: Option<(u32, u32, Vec<u8>)>,
}

/// The domes of the game's sky at a moment, see `dz_core::sky`.
#[derive(Clone, Debug)]
pub struct SkyFrame {
    /// Atmosphere, then high clouds, clouds and hills, each of the two stages blended.
    pub pictures: std::sync::Arc<[String; 7]>,
    pub mix: f32,
    /// Degrees a second.
    pub far_cloud_turn: f32,
    pub cloud_turn: f32,
    pub light: dz_core::sky::SkyLight,
    pub haze: [f32; 3],
    pub through: f32,
    pub godray_strength: f32,
}

impl Default for MapConfigGpu {
    fn default() -> Self {
        Self {
            full_detail_dist: 40.0,
            height_blending: true,
            bicubic: false,
            use_mid_detail: false,
            use_terrain_normal: false,
            sat_norm_start: 100.0,
            sat_norm_end: 500.0,
            terrain_norm_power: 3.21,
            outside_enabled: false,
            outside_synth: true,
            wave_amplitude: 0.081,
            wave_frequency: 9.0,
            wave_octaves: 6,
            wave_persistence: 0.745,
            ocean: dz_core::world_preview::OceanMaterial::default(),
            haze_dist_coef: 0.0,
            haze_fog_coef: 1.0,
            vol_fog_offset: 0.0,
            stars_intensity: 0.0,
            overcast: 0.2,
            use_env_texture: false,
            use_atmosphere_texture: false,
            sky: None,
        }
    }
}

#[derive(Clone)]
pub struct Frame {
    pub view: View,
    pub viewport_key: u8,
    pub patches: Arc<Vec<[f32; 4]>>,
    pub ranges: [f32; 20],
    pub shading: Shading,
    pub wireframe: bool,
    pub brush: Option<BrushView>,
    /// `[land_grid, tile_grid, contours, hole_cell_grid]` in metres (0 disables).
    pub grid: [f32; 4],
    pub sea: f32,
    pub height_range: [f32; 2],
    pub objects: ObjectDraw,
    pub show_water: bool,
    pub surface_range: f32,
    /// Depth of the surfaces' relief in metres, for parallax; 0 is off.
    pub parallax: f32,
    /// How sharply surfaces meet along their relief, 0 to 1.
    pub blend_sharp: f32,
    /// The surfaces are drawn as the game will show them.
    pub game: bool,
    /// Each mask pixel is drawn as its own surface, without blending.
    pub pixels: bool,
    pub sea_waves: f32,
    /// How far the tide has lifted or lowered the sea, in metres.
    pub tide: f32,
    pub world: f32,
    pub tile: f32,
    pub lighting: LightGpu,
    /// Seconds, drives the water ripples.
    pub time: f32,
    /// Frame delta time in seconds (drives smooth auto-exposure eye adaptation).
    pub dt: f32,
    /// Cascaded sun shadow maps (near, mid, far).
    pub shadows: Option<ShadowCascades>,
    /// Samples of ambient occlusion per pixel; 0 turns it off.
    pub ao: u32,
    /// Edge smoothing: 0 off, 1 FXAA, 2 with the view drawn at 1.5 times its size, 3 at twice.
    pub smoothing: u32,
    /// HDR Bloom (`glow.emat`).
    pub bloom: bool,
    /// Screen-space sun shafts (`godrayssun.emat`).
    pub godrays: bool,
    /// Dynamic eye-adaptation auto-exposure (`EVMin`/`EVMax`).
    pub auto_exposure: bool,
    /// C1 terrain-depth projection for roads and ground decals.
    pub project_roads: bool,
    /// Map config preview overrides (detail distances, blending, waves, ocean, atmosphere, outside terrain).
    pub map_config: MapConfigGpu,
    /// Overlay the mission loot distribution heatmap over the terrain.
    pub loot_heat: bool,
    /// Where a small picture of this frame goes, for the start window.
    pub picture: Option<std::sync::mpsc::Sender<image::RgbImage>>,
}

/// Translucent 3D cylinder (filled volume or hollow ring band) drawn with depth testing in the
/// isolated model preview, e.g. for DayZ loot spawn volumes and range rings.
#[derive(Clone, Copy)]
pub struct PreviewCylinder {
    /// Bottom centre in model/world space (`y` = base of the cylinder).
    pub pos: [f32; 3],
    /// Radius in metres.
    pub radius: f32,
    /// Height in metres.
    pub height: f32,
    /// sRGB colour `[r, g, b]` and opacity `a` in `0..=1`.
    pub color: [f32; 4],
    /// When true, renders only the open side wall (no top/bottom caps), e.g. for range rings.
    pub hollow: bool,
}

/// Parameters for rendering an isolated 3D building (and its visual proxies) inside a preview window.
pub struct ModelPreviewFrame {
    pub view: View,
    /// `(model_key, 16-float instance transform)` — building plus any furniture/fitting proxies.
    pub instances: Vec<((u32, u8), [f32; 16])>,
    pub clip_y: Option<f32>,
    /// Ground/floor plane under the building: `(center_x, floor_y, center_z, half_extent)`.
    pub floor: [f32; 4],
    /// Translucent cylinders/rings drawn depth-tested against the building and its proxies.
    pub cylinders: Vec<PreviewCylinder>,
}

pub(super) struct MapConfigTexturesUpload {
    pub mid_detail: Option<(i32, i32, Vec<u8>)>,
    pub terrain_normal: Option<(i32, i32, Vec<u8>)>,
    pub env_texture: Option<(i32, i32, Vec<u8>)>,
    pub ripples: Option<(i32, i32, Vec<u8>)>,
    pub atmosphere_texture: Option<(i32, i32, Vec<u8>)>,
    pub outside_satellite: Option<(i32, i32, Vec<u8>)>,
    pub outside_texture: Option<(i32, i32, Vec<u8>)>,
    pub outside_nopx: Option<(i32, i32, Vec<u8>)>,
}

pub(super) enum Upload {
    Holes { width: i32, height: i32, data: Vec<u8> },
    Reset { cols: i32, rows: i32, cell: f32, data: Vec<f32> },
    Height { x: i32, y: i32, w: i32, h: i32, data: Vec<f32> },
    Mask { width: i32, height: i32, data: Vec<u8> },
    MaskRect { x: i32, y: i32, w: i32, h: i32, data: Vec<u8> },
    Satellite { width: i32, height: i32, rgba: Vec<u8> },
    SatelliteRect { x: i32, y: i32, w: i32, h: i32, rgb: Vec<u8> },
    NoSatellite,
    Detail { width: i32, height: i32, rgb: Vec<u8>, rect: [f32; 4] },
    Palette { colors: Vec<[u8; 3]>, averages: Vec<[u8; 3]> },
    Flow { width: i32, height: i32, data: Vec<u8> },
    Density { width: i32, height: i32, data: Vec<u8> },
    LootHeat { width: i32, height: i32, data: Vec<u8> },
    Overlay { width: i32, height: i32, rgba: Vec<u8> },
    Layer { index: i32, size: i32, rgba: Vec<u8>, normal: Vec<u8> },
    MapConfigTextures(Box<MapConfigTexturesUpload>),
    /// New pictures of the sky, and the names of all that stay.
    SkyPictures(Vec<SkyPicture>, std::collections::HashSet<String>),
    Mesh(Box<MeshData>),
    UpdateMeshVertices { key: (u32, u8), vertices: Vec<f32> },
    ClearModels,
    DropModels(Vec<(u32, u8)>),
}

#[derive(Default, Clone, Copy, Debug)]
pub struct Stats {
    pub triangles: u64,
    pub draw_calls: u32,
    pub patches: u32,
    pub mesh_instances: u32,
    pub impostors: u32,
    pub models: u32,
    pub shadow_draw_calls: u32,
    pub shadow_triangles: u64,
    pub road_draw_calls: u32,
    pub terrain_draw_calls: u32,
    pub gpu_submit_ms: f32,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct MemoryStats {
    pub textures_bytes: usize,
    pub geometry_bytes: usize,
    pub total_model_bytes: usize,
    pub budget_bytes: usize,
    pub card_memory_bytes: u64,
    pub texture_count: usize,
    pub model_count: usize,
    pub upload_queue: usize,
    pub evictions_total: u64,
}

/// Read-only snapshot of renderer metadata taken under a brief mutex lock so CPU-side scene
/// preparation (frustum/occlusion culling, clutter generation) runs without blocking the render thread.
pub struct RenderSnapshot {
    pub height_rev: u64,
    pub impostor_layers: ModelMap<u32, i32>,
    lod_counts: ModelMap<u32, u8>,
    model_tris: ModelMap<(u32, u8), u32>,
    occluders: HashMap<u32, Arc<Vec<[f32; 3]>>>,
}

impl RenderSnapshot {
    pub fn new(
        height_rev: u64,
        impostor_layers: ModelMap<u32, i32>,
        lod_counts: ModelMap<u32, u8>,
        model_tris: ModelMap<(u32, u8), u32>,
        occluders: HashMap<u32, Arc<Vec<[f32; 3]>>>,
    ) -> Self {
        Self { height_rev, impostor_layers, lod_counts, model_tris, occluders }
    }
    pub fn lod_count(&self, model: u32) -> Option<u8> {
        self.lod_counts.get(&model).copied()
    }
    pub fn best_lod(&self, model: u32, want: u8) -> Option<(u8, u32)> {
        let last = self.lod_counts.get(&model).map_or(want, |c| c.saturating_sub(1)).max(want);
        (want..=last).chain((0..want).rev()).find_map(|l| self.model_tris.get(&(model, l)).map(|&t| (l, t)))
    }
    pub fn occluder(&self, model: u32) -> Option<&Arc<Vec<[f32; 3]>>> {
        self.occluders.get(&model)
    }
}

/// A map by model number, or by model and LOD. The draw lists look up several of them for every
/// object seen, where the hash of the standard library would take most of the time.
pub type ModelMap<K, V> = HashMap<K, V, std::hash::BuildHasherDefault<ModelHasher>>;

#[derive(Default, Clone, Copy)]
pub struct ModelHasher(u64);

impl std::hash::Hasher for ModelHasher {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u32(*b as u32));
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u32(v as u32);
    }
    fn write_u32(&mut self, v: u32) {
        self.0 = (self.0.rotate_left(5) ^ v as u64).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn finish(&self) -> u64 {
        self.0.rotate_left(26)
    }
}

/// Inverse of a 4 x 4 matrix, worked out in double precision.
pub(super) fn invert(m: &[f64; 16]) -> Option<[f64; 16]> {
    let mut inv = [0.0f64; 16];
    inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14] + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
    inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14] - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
    inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13] + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
    inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13] - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
    inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14] - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
    inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14] + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
    inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13] - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
    inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13] + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
    inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14] + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
    inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14] - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
    inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13] + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
    inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13] - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
    inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10] - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
    inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10] + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
    inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9] - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
    inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9] + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
    let det = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
    (det.abs() > 1e-300).then(|| inv.map(|v| v / det))
}

/// Converts a column-major OpenGL clip-space matrix (`z in [-w, w]`) to WGPU clip-space (`z in [0, w]`).
#[inline]
pub(super) fn gl_to_wgpu_z(mut m: [f32; 16]) -> [f32; 16] {
    for c in 0..4 {
        m[c * 4 + 2] = 0.5 * m[c * 4 + 2] + 0.5 * m[c * 4 + 3];
    }
    m
}

/// The WGPU view-projection matrix for positions measured from the eye, and its inverse.
pub(super) fn eye_relative_wgpu(vp: &[f32; 16], eye: [f32; 3]) -> Option<([f32; 16], [f32; 16])> {
    let mut m: [f64; 16] = std::array::from_fn(|i| vp[i] as f64);
    for row in 0..4 {
        m[12 + row] += m[row] * eye[0] as f64 + m[4 + row] * eye[1] as f64 + m[8 + row] * eye[2] as f64;
    }
    for c in 0..4 {
        m[c * 4 + 2] = 0.5 * m[c * 4 + 2] + 0.5 * m[c * 4 + 3];
    }
    let inv = invert(&m)?;
    Some((m.map(|v| v as f32), inv.map(|v| v as f32)))
}

/// How ambient occlusion looks at a level of the settings, told by its samples: how far it reaches
/// (times the plain 0.25-1.5 m), the most it darkens, and how fast it gets there. More samples alone
/// only make the same shade less grainy, and the blur hides the grain anyway.
pub(super) fn ao_look(samples: u32) -> [f32; 4] {
    match samples {
        0..=9 => [1.0, 0.6, 1.0, 0.0],
        10..=15 => [2.0, 0.7, 1.6, 0.0],
        _ => [3.5, 0.8, 2.4, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::Camera;
    use eframe::egui::{pos2, vec2};

    #[test]
    fn each_level_of_ambient_occlusion_shades_more() {
        let [low, medium, high] = [8, 12, 20].map(ao_look);
        for k in 0..3 {
            assert!(low[k] < medium[k] && medium[k] < high[k], "{k}");
        }
        assert!(high[1] < 1.0, "never fully black");
    }

    fn hm() -> Heightmap {
        let mut h = Heightmap::new(2048, 2048, 6.0, 50.0);
        h.set(100, 100, 300.0);
        h
    }

    fn view(y: f32) -> View {
        let cam = Camera { pos: [6000.0, y, 6000.0], yaw: 0.3, pitch: -0.3, fov: 1.2, speed: 1.0 };
        View::perspective(&cam, eframe::egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1600.0, 900.0)), 30.0)
    }

    #[test]
    fn pyramid_tracks_extremes_and_updates() {
        let mut h = hm();
        let mut l = TerrainLod::build(&h);
        assert_eq!(l.levels.last().unwrap()[0], [50.0, 300.0]);
        h.set(100, 100, 900.0);
        l.update(&h, Rect { x0: 100, y0: 100, x1: 100, y1: 100 });
        assert_eq!(l.levels.last().unwrap()[0], [50.0, 900.0]);
    }

    #[test]
    fn selection_is_bounded_and_finest_near_the_camera() {
        let l = TerrainLod::build(&hm());
        let v = view(100.0);
        let p = l.select(&v, 1.0);
        assert!(p.len() > 8 && p.len() < 1200, "{} patches", p.len());
        assert!(p.iter().any(|q| q[3] == 0.0));
        assert!(p.iter().any(|q| q[3] >= 3.0));
        // Quality only trades detail, patches never overlap on a level.
        let mut seen = std::collections::HashSet::new();
        for q in &p {
            assert!(seen.insert((q[0] as i32, q[1] as i32, q[3] as i32)));
        }
    }

    #[test]
    fn high_camera_uses_coarse_patches() {
        let l = TerrainLod::build(&hm());
        let far = l.select(&view(9000.0), 1.0);
        assert!(far.iter().all(|q| q[3] >= 1.0));
    }
}

impl MapConfigGpu {
    /// What far things fade into (linear HDR): the haze of the game's sky, or the plain one.
    /// The last component is `1.0` when it already carries the game's time-of-day sky light.
    pub(super) fn fog_color(&self) -> [f32; 4] {
        match &self.sky {
            Some(s) => {
                // Linear HDR radiance matching the sky dome horizon haze (`s.light.sky * s.haze * 0.48`).
                let c = |i: usize| (s.light.sky[i] * s.haze[i] * 0.48).max(0.0);
                [c(0), c(1), c(2), 1.0]
            }
            None => PLAIN_FOG,
        }
    }

    /// Sun-direction atmospheric fog tint (linear HDR) for Mie in-scattering toward the sun.
    pub(super) fn fog_sun_color(&self) -> [f32; 4] {
        match &self.sky {
            Some(s) => {
                let c = |i: usize| (s.light.around_sun[i] * s.haze[i] * 0.48).max(0.0);
                [c(0), c(1), c(2), s.godray_strength]
            }
            None => [0.65, 0.52, 0.38, 0.05],
        }
    }
}

pub(super) const PLAIN_FOG: [f32; 4] = [0.46, 0.56, 0.68, 0.0];
