//! Siatka 3D modelu ODOL (.p3d) gotowa do podglądu oraz programowy render miniatur.
//!
//! Niezależne od GUI: miniatury powstają w wątkach roboczych i dają się testować
//! bez kontekstu OpenGL.

use std::collections::HashMap;
use std::path::Path;

use crate::{odol, paa};

/// Wierzchołek siatki podglądu (układ modelu: Y w górę).
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    pub uv2: [f32; 2],
}

/// Trójkąty korzystające z jednej tekstury.
#[derive(Clone, Copy, Debug)]
pub struct Batch {
    pub first_index: u32,
    pub index_count: u32,
    /// Indeks w `ModelMesh::textures`; `None` = brak tekstury (kolor zastępczy).
    pub texture: Option<usize>,
    /// Indeks w `ModelMesh::shadings`; materiał Super lub Multi.
    pub shading: Option<usize>,
}

/// Number of texture slots of a shading.
pub const SHADING_SLOTS: usize = 15;

/// How the renderer lights a material.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShadingKind {
    /// Super and the older single-layer shaders (NormalMap…, Detail…, Skin, Normal).
    #[default]
    Super,
    Multi,
    /// Tree, TreeAdv, TreeAdvTrunk, Grass and their variants.
    Tree,
    Glass,
    /// CalmWater and Water.
    Water,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Blend {
    #[default]
    Opaque,
    Alpha,
    Add,
}

/// A material as the game combines it.
/// Super: 0 colour (from the face when empty), 1 normal, 2 detail, 3 macro, 4 ambient, 5 specular.
/// Multi: 0-3 colour layers (the first from the face when it has a texture: the game shows that
/// one, not the material's), 4 mask, 5 macro, 6 ambient, 7-10 layer normals, 11-14 layer `dtsmdi`.
/// A macro map covers the colour of Super, but only tints that of Multi, see [`macro_over`].
/// Tree: 0 colour, 1 normal, 3 macro with the crown's shade in its alpha.
#[derive(Clone, Debug)]
pub struct Shading {
    pub kind: ShadingKind,
    pub maps: [Option<usize>; SHADING_SLOTS],
    /// aside.x, aside.y, up.x, up.y of each slot's UV transform.
    pub xf: [[f32; 4]; SHADING_SLOTS],
    /// pos.x, pos.y, and a sum of: 1 when the slot uses the second UV set; 2 when its map is of
    /// another sort than the slot expects (a colour as the detail of Super, a plain specular map
    /// as a `dtsmdi` of Multi).
    pub xo: [[f32; 3]; SHADING_SLOTS],
    /// Reflectance of the surface seen head on.
    pub reflectance: f32,
    pub emissive: [f32; 3],
    pub ambient: [f32; 3],
    pub diffuse: [f32; 3],
    pub forced_diffuse: [f32; 3],
    pub specular: [f32; 3],
    pub specular_power: f32,
    /// Alpha below this is cut away; 0 leaves it to the renderer.
    pub alpha_test: f32,
    pub blend: Blend,
    pub no_z_write: bool,
    /// Passes that only write depth or shadows in the game.
    pub hidden: bool,
    /// Multi layer laid over upward faces: layer, cosine where it starts, cosine where it is full.
    pub top: Option<[f32; 3]>,
    /// Bark of a tree: lit as a solid surface, unlike the leaves of the same kind.
    pub trunk: bool,
    /// Seen only from the front. The game never shows the back of a solid face, and its makers
    /// count on it: a thin roof is two layers in one place, back to back, each with its own maps,
    /// and the dark room behind a window is a box that is seen only from inside.
    pub one_sided: bool,
}
impl Default for Shading {
    fn default() -> Self {
        Self {
            kind: ShadingKind::Super,
            maps: [None; SHADING_SLOTS],
            xf: [[1.0, 0.0, 0.0, 1.0]; SHADING_SLOTS],
            xo: [[0.0; 3]; SHADING_SLOTS],
            reflectance: 0.04,
            emissive: [0.0; 3],
            ambient: [1.0; 3],
            diffuse: [1.0; 3],
            forced_diffuse: [0.0; 3],
            specular: [0.0; 3],
            specular_power: 1.0,
            alpha_test: 0.0,
            blend: Blend::Opaque,
            no_z_write: false,
            hidden: false,
            top: None,
            trunk: false,
            one_sided: false,
        }
    }
}
impl Shading {
    pub fn multi(&self) -> bool {
        self.kind == ShadingKind::Multi
    }
}

/// Head-on reflectance of a stage like `#(ai,32,128,1)fresnel(2.79,4.84)` (index, absorption).
fn fresnel_reflectance(name: &str) -> Option<f32> {
    let args = name.to_ascii_lowercase();
    let mut values = args.split("fresnel(").nth(1)?.trim_end_matches(')').split(',').map(|v| v.trim().parse::<f32>().ok());
    let (n, k) = (values.next()??, values.next()??);
    Some(((n - 1.0).powi(2) + k * k) / ((n + 1.0).powi(2) + k * k))
}

#[derive(Clone)]
pub struct TextureImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    /// The file's own compressed mipmaps, when asked for; `rgba` is then only a small copy.
    pub raw: Option<std::sync::Arc<paa::Raw>>,
}
impl TextureImage {
    /// The mean colour (0 to 1), as the smallest mipmap of the texture has it.
    pub fn mean(&self) -> [f32; 3] {
        let n = (self.rgba.len() / 4).max(1) as f32;
        std::array::from_fn(|k| (self.rgba.chunks_exact(4).map(|p| (p[k] as f32 / 255.0).powf(2.2)).sum::<f32>() / n).powf(1.0 / 2.2))
    }
}

#[derive(Clone, Default)]
pub struct ModelMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub batches: Vec<Batch>,
    pub textures: Vec<TextureImage>,
    /// Name of each texture, so identical ones can be shared on the GPU.
    pub texture_names: Vec<String>,
    pub shadings: Vec<Shading>,
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// Which of the model's visual LODs this stands for, and how many it has.
    pub lod: usize,
    pub lod_count: usize,
}

impl ModelMesh {
    pub fn triangles(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn center(&self) -> [f32; 3] {
        std::array::from_fn(|i| (self.min[i] + self.max[i]) * 0.5)
    }

    /// Promień kuli opisanej na prostopadłościanie otaczającym.
    pub fn radius(&self) -> f32 {
        let d: [f32; 3] = std::array::from_fn(|i| self.max[i] - self.min[i]);
        0.5 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    }

    /// Wysokość modelu w metrach.
    pub fn height(&self) -> f32 {
        self.max[1] - self.min[1]
    }
}

/// Plik MLOD (źródłowy) ma inny format i nie da się go wczytać jako ODOL.
fn describe_format_error(bytes: &[u8]) -> Option<String> {
    if bytes.starts_with(b"MLOD") {
        Some("The model is in MLOD format. The preview supports only binarized ODOL".into())
    } else {
        None
    }
}

/// Ścieżka tekstury z modelu → plik `.paa` pod `root` (P:\). `None` dla tekstur
/// proceduralnych (`#(argb,...)`) i pustych wpisów.
/// Solid colour of a procedural texture such as `#(argb,8,8,3)color(0.5,0.5,1,1,nohq)`.
fn procedural_color(name: &str) -> Option<TextureImage> {
    let args = name.trim().strip_prefix('#')?.split("color(").nth(1)?.split(')').next()?;
    let values: Vec<f32> = args.split(',').take(4).filter_map(|v| v.trim().parse().ok()).collect();
    (values.len() == 4).then(|| TextureImage {
        width: 1,
        height: 1,
        rgba: values.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect(),
        raw: None,
    })
}

/// Loads a material map once per model.
struct MapLoader<'a> {
    root: &'a Path,
    seen: HashMap<String, Option<usize>>,
    /// Largest side of the compressed mipmaps to keep; 0 decodes everything to RGBA instead.
    gpu: u32,
}
impl MapLoader<'_> {
    fn load(&mut self, name: &str, limit: u32, mesh: &mut ModelMesh) -> Option<usize> {
        let key = name.to_ascii_lowercase();
        if key.trim().is_empty() {
            return None;
        }
        if let Some(v) = self.seen.get(&key) {
            return *v;
        }
        let image = procedural_color(name).or_else(|| {
            let bytes = std::fs::read(texture_path(self.root, name)?).ok()?;
            let raw = (self.gpu > 0).then(|| paa::read_raw(&bytes, self.gpu).ok()).flatten().map(std::sync::Arc::new);
            // Nothing reads the pixels of a map the card takes compressed.
            let t = paa::decode(&bytes, if raw.is_some() { 4 } else { limit }).ok()?;
            Some(TextureImage { width: t.width, height: t.height, rgba: t.rgba, raw })
        });
        let slot = image.map(|i| {
            mesh.textures.push(i);
            mesh.texture_names.push(key.clone());
            mesh.textures.len() - 1
        });
        self.seen.insert(key, slot);
        slot
    }
}

/// What a stage of a single-layer material holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Role {
    Normal,
    Detail,
    Macro,
    Ambient,
    Specular,
    Skip,
}
impl Role {
    fn slot(self) -> Option<usize> {
        match self {
            Role::Normal => Some(1),
            Role::Detail => Some(2),
            Role::Macro => Some(3),
            Role::Ambient => Some(4),
            Role::Specular => Some(5),
            Role::Skip => None,
        }
    }
}

/// Lighting model and the roles of stages 1, 2, … of a pixel shader. The names of the older
/// shaders spell out their stages: NormalMap, Detail, Macro, AS, Specular(DI)Map.
fn shader_layout(pixel_shader: u32) -> Option<(ShadingKind, &'static [Role])> {
    use crate::rvmat::shader as ps;
    use Role::*;
    use ShadingKind as K;
    Some(match pixel_shader {
        ps::NORMAL | ps::NORMAL_DXTA | ps::ALPHA_NO_SHADOW | ps::ALPHA_SHADOW => (K::Super, &[]),
        ps::NORMAL_MAP | ps::NORMAL_MAP_THROUGH | ps::NORMAL_MAP_GRASS | ps::NORMAL_MAP_THROUGH_SIMPLE => (K::Super, &[Normal]),
        ps::NORMAL_MAP_DIFFUSE => (K::Super, &[Normal, Detail]),
        ps::DETAIL => (K::Super, &[Detail]),
        ps::DETAIL_MACRO_AS => (K::Super, &[Detail, Macro, Ambient]),
        ps::NORMAL_MAP_MACRO_AS => (K::Super, &[Normal, Macro, Ambient]),
        ps::NORMAL_MAP_DIFFUSE_MACRO_AS => (K::Super, &[Normal, Detail, Macro, Ambient]),
        ps::NORMAL_MAP_SPECULAR_MAP | ps::NORMAL_MAP_SPECULAR_DI_MAP | ps::NORMAL_MAP_SPECULAR_THROUGH => (K::Super, &[Normal, Specular]),
        ps::NORMAL_MAP_DETAIL_SPECULAR_MAP | ps::NORMAL_MAP_DETAIL_SPECULAR_DI_MAP => (K::Super, &[Normal, Detail, Specular]),
        ps::NORMAL_MAP_MACRO_AS_SPECULAR_MAP | ps::NORMAL_MAP_MACRO_AS_SPECULAR_DI_MAP => (K::Super, &[Normal, Macro, Ambient, Specular]),
        ps::NORMAL_MAP_DETAIL_MACRO_AS_SPECULAR_MAP | ps::NORMAL_MAP_DETAIL_MACRO_AS_SPECULAR_DI_MAP | ps::SUPER | ps::SUPER_HAIR => (K::Super, &[Normal, Detail, Macro, Ambient, Specular]),
        ps::SKIN => (K::Super, &[Normal, Macro, Skip, Ambient, Specular]),
        ps::GLASS => (K::Glass, &[]),
        ps::GRASS | ps::GRASS_ATOC => (K::Tree, &[Skip, Normal]),
        ps::TREE..=ps::TREE_SIMPLE | ps::TREE_ATOC | ps::TREE_SN => (K::Tree, &[Normal]),
        ps::TREE_ADV..=ps::TREE_ADV_SIMPLE_ATOC => (K::Tree, &[Normal, Macro]),
        ps::CALM_WATER | ps::WATER | ps::WATER_SIMPLE => (K::Water, &[]),
        ps::MULTI => (K::Multi, &[]),
        _ => return None,
    })
}

/// Role of a stage of a shader this reader has no layout for, from the texture's suffix.
fn role_by_name(texture: &str) -> Role {
    let l = texture.to_ascii_lowercase();
    let has = |suffixes: &[&str]| suffixes.iter().any(|s| l.contains(&format!("{s}.")) || l.ends_with(&format!(",{})", s.trim_start_matches('_'))));
    if has(&["_nohq", "_no", "_non", "_nopx", "_ns", "_nof", "_nofhq", "_novhq"]) {
        Role::Normal
    } else if has(&["_dt", "_cdt"]) {
        Role::Detail
    } else if has(&["_mc"]) {
        Role::Macro
    } else if has(&["_as", "_ads"]) {
        Role::Ambient
    } else if has(&["_smdi", "_sm"]) {
        Role::Specular
    } else {
        Role::Skip
    }
}

/// How much the `forcedDiffuse` of a bark material lightens it: the grey all three colour
/// channels share, never a tint.
fn bark_lift(forced: [f32; 4]) -> f32 {
    forced[0].min(forced[1]).min(forced[2]).max(0.0)
}

fn rgb(c: [f32; 4]) -> [f32; 3] {
    [c[0], c[1], c[2]]
}

/// True for the shaders whose colour textures are stored dark and lifted by the material.
pub fn is_foliage_shader(pixel_shader: u32) -> bool {
    matches!(shader_layout(pixel_shader), Some((ShadingKind::Tree, _)))
}

/// The colour `c` (as in a picture, 0 to 1) under a macro map `mc`, as measured in the game.
/// On Super the map is paint as thick as its alpha. On Multi it says what colour the layer has on
/// the whole: the layer is multiplied by the map over its own `mean` colour ([`TextureImage::mean`])
/// and by 2 at most, so its pattern stays. The purple map of House_1W06 leaves its roof red.
pub fn macro_over(kind: ShadingKind, c: [f32; 3], mean: [f32; 3], mc: [f32; 4]) -> [f32; 3] {
    std::array::from_fn(|k| {
        let (c, m) = (c[k].max(0.0).powf(2.2), mc[k].max(0.0).powf(2.2));
        let over = if kind == ShadingKind::Multi { c * (m / mean[k].max(0.015).powf(2.2)).min(2.0) } else { m };
        (c + (over - c) * mc[3]).powf(1.0 / 2.2)
    })
}

/// Whether the game reads a texture as a colour. It goes by the end of the name, whatever the
/// stage: a `_mc` laid where a detail map goes is darker than a `_dt` with the same numbers.
fn is_colour_map(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let stem = name.trim_end_matches(".paa").trim_end_matches(')');
    let end = stem.rsplit(['_', ',']).next().unwrap_or("").trim();
    matches!(end, "co" | "ca" | "mc" | "lco" | "lca")
}

fn build_shading(m: &odol::Material, loader: &mut MapLoader, mesh: &mut ModelMesh, max: u32) -> Option<Shading> {
    use odol::render_flag as rf;
    let s = &m.stages;
    let layout = shader_layout(m.pixel_shader);
    // Terrain shaders and the like never sit on a model; leave such faces to their texture.
    if layout.is_none() && m.pixel_shader != crate::rvmat::shader::UNKNOWN {
        return None;
    }
    let (kind, roles) = layout.unwrap_or((ShadingKind::Super, &[]));
    let trunk = matches!(m.pixel_shader, crate::rvmat::shader::TREE_ADV_TRUNK | crate::rvmat::shader::TREE_ADV_TRUNK_SIMPLE);
    let mut out = Shading { kind, trunk, ..Default::default() };
    let mut place = |out: &mut Shading, slot: usize, stage: usize, limit: u32, mesh: &mut ModelMesh| {
        let Some(st) = s.get(stage) else { return };
        out.maps[slot] = loader.load(&st.texture, limit, mesh);
        if let Some(t) = m.transforms.get(st.transform as usize) {
            out.xf[slot] = [t.matrix[0], t.matrix[1], t.matrix[3], t.matrix[4]];
            out.xo[slot] = [t.matrix[9], t.matrix[10], (t.source == 5) as u32 as f32];
        }
    };
    match kind {
        ShadingKind::Multi => {
            if s.len() < 5 {
                return None;
            }
            const TABLE: [(usize, usize, u32); 15] = [(0, 0, 0), (1, 1, 0), (2, 2, 0), (3, 3, 0), (4, 4, 512), (5, 9, 256), (6, 10, 256), (7, 11, 256), (8, 12, 256), (9, 13, 256), (10, 14, 256), (11, 5, 256), (12, 6, 256), (13, 7, 256), (14, 8, 256)];
            for (slot, stage, limit) in TABLE {
                place(&mut out, slot, stage, if limit == 0 { max } else { limit }, mesh);
                // Some materials put a plain specular map where the detail one goes; its red is
                // not a detail pattern.
                if slot >= 11 && s.get(stage).is_some_and(|st| !st.texture.to_ascii_lowercase().contains("dtsmdi")) {
                    out.xo[slot][2] += 2.0;
                }
            }
            out.top = m.top_projection.filter(|t| t.0 < 4).map(|(layer, start, end)| [layer as f32, start.to_radians().cos(), end.to_radians().cos()]);
        }
        ShadingKind::Water => {}
        _ => {
            for (i, st) in s.iter().enumerate().skip(1) {
                let role = if layout.is_some() { roles.get(i - 1).copied().unwrap_or(Role::Skip) } else { role_by_name(&st.texture) };
                if let Some(slot) = role.slot() {
                    if out.maps[slot].is_none() {
                        place(&mut out, slot, i, 256, mesh);
                        if role == Role::Detail && is_colour_map(&st.texture) {
                            out.xo[slot][2] += 2.0;
                        }
                    }
                }
            }
            if let Some(f) = s.iter().find_map(|st| fresnel_reflectance(&st.texture)) {
                out.reflectance = f;
            }
        }
    }
    // The tree shaders give the colour fields their own meanings. One of them still counts here:
    // the leaf textures are evened out to one brightness, and `diffuse` is what tells a dark
    // spruce from a bright birch.
    if kind == ShadingKind::Tree && !trunk && m.pixel_shader != crate::rvmat::shader::GRASS && m.pixel_shader != crate::rvmat::shader::GRASS_ATOC {
        let level = ((m.diffuse[0] + m.diffuse[1] + m.diffuse[2]) / 3.0).clamp(0.45, 1.25);
        out.ambient = [level; 3];
        out.diffuse = [level; 3];
    }
    // Bark takes its colour from what the material lets through: the brown of a spruce is in
    // `diffuse`, the white of a birch in `forcedDiffuse`. The tree shaders keep other values in
    // `forcedDiffuse` too (a pine's is 0, 0, 0.3), so only the part all three channels share
    // lightens the bark; taken as a colour it would turn the pine purple.
    if kind == ShadingKind::Tree && trunk {
        let lift = bark_lift(m.forced_diffuse);
        let tint: [f32; 3] = std::array::from_fn(|k| (m.diffuse[k] + lift).clamp(0.15, 1.2));
        out.ambient = tint;
        out.diffuse = tint;
    }
    // Tree and skin shaders give the colour fields other meanings, so those keep the defaults.
    if matches!(kind, ShadingKind::Super | ShadingKind::Multi | ShadingKind::Glass) && m.pixel_shader != crate::rvmat::shader::SKIN {
        out.emissive = rgb(m.emissive);
        out.ambient = rgb(m.ambient);
        out.diffuse = rgb(m.diffuse);
        out.forced_diffuse = rgb(m.forced_diffuse);
        out.specular = rgb(m.specular);
        out.specular_power = m.specular_power.max(1.0);
    }
    let f = m.render_flags;
    out.alpha_test = if f & rf::ALPHA_TEST_128 != 0 {
        128.0 / 255.0
    } else if f & rf::ALPHA_TEST_64 != 0 {
        64.0 / 255.0
    } else if f & rf::ALPHA_TEST_32 != 0 {
        32.0 / 255.0
    } else {
        0.0
    };
    out.no_z_write = f & rf::NO_Z_WRITE != 0;
    out.blend = if f & rf::ADD_BLEND != 0 {
        Blend::Add
    } else if kind == ShadingKind::Glass || (out.no_z_write && out.alpha_test == 0.0) {
        Blend::Alpha
    } else {
        Blend::Opaque
    };
    out.hidden = f & rf::NO_COLOR_WRITE != 0 || m.pixel_shader == crate::rvmat::shader::ALPHA_SHADOW;
    Some(out)
}

/// Adds the shading of a material read from an RVMAT file to `mesh`, with the textures it needs.
pub fn material_shading(m: &odol::Material, root: &Path, mesh: &mut ModelMesh, max_texture: u32, gpu_texture: u32) -> Option<usize> {
    let mut loader = MapLoader { root, seen: mesh.texture_names.iter().enumerate().map(|(i, n)| (n.clone(), Some(i))).collect(), gpu: gpu_texture };
    let built = build_shading(m, &mut loader, mesh, max_texture)?;
    mesh.shadings.push(built);
    Some(mesh.shadings.len() - 1)
}

fn texture_path(root: &Path, name: &str) -> Option<std::path::PathBuf> {
    let name = name.trim().trim_start_matches(['\\', '/']);
    if name.is_empty() || name.starts_with('#') {
        return None;
    }
    let mut path = root.join(name.replace('\\', "/"));
    path.set_extension("paa");
    Some(path)
}

/// Models placed in the most detailed visual LOD of an ODOL model (furniture, fittings), with
/// their matrices in the coordinates of that LOD. The other LODs (geometry, fire, memory,
/// roadway…) keep proxies of their own that are not drawn.
/// The second value says whether the positions are less the model's centre, as binarised (ODOL)
/// models keep them; models as Object Builder saves them (MLOD) keep their own coordinates.
pub fn visual_proxies(path: &Path) -> Result<(Vec<(String, [f32; 12])>, bool), String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.starts_with(b"MLOD") {
        return crate::mlod::visual_proxies(&bytes).map(|p| (p, false)).map_err(|e| format!("{}: {e}", path.display()));
    }
    let resolutions = odol::resolutions(&bytes).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let Some(first) = resolutions.iter().position(|r| *r < 1000.0) else { return Ok((Vec::new(), true)) };
    let mut lods = odol::read(&bytes, |i, _| i == first).map_err(|e| format!("{}: {e:#}", path.display()))?;
    Ok((lods.pop().map(|l| l.proxies).unwrap_or_default(), true))
}

/// Wczytuje najdokładniejszy LOD graficzny modelu ODOL. Tekstury są dekodowane
/// z mipmapy nie większej niż `max_texture` i szukane względem `root` (dysk P:\).
pub fn load_model(path: &Path, root: &Path, max_texture: u32) -> Result<ModelMesh, String> {
    load_model_lod(path, root, max_texture, 0)
}

/// Jak `load_model`, ale z LOD-em graficznym o numerze `lod` (0 = najdokładniejszy).
/// Gdy modelu nie ma tylu LOD-ów, używa ostatniego (najprostszego).
pub fn load_model_lod(
    path: &Path,
    root: &Path,
    max_texture: u32,
    lod: usize,
) -> Result<ModelMesh, String> {
    load_model_detail(path, root, max_texture, 0, lod)
}

/// Like `load_model_lod`, and with `gpu_texture` above 0 the textures also keep the file's
/// compressed mipmaps up to that size, for the graphics card to take as they are.
pub fn load_model_detail(path: &Path, root: &Path, max_texture: u32, gpu_texture: u32, lod: usize) -> Result<ModelMesh, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(msg) = describe_format_error(&bytes) {
        return Err(msg);
    }
    let visual: Vec<usize> = odol::resolutions(&bytes)
        .map_err(|e| format!("{}: {e:#}", path.display()))?
        .iter()
        .enumerate()
        .filter(|(_, r)| **r < 1000.0)
        .map(|(i, _)| i)
        .collect();
    if visual.is_empty() {
        return Err("The model has no visual LOD".into());
    }
    let chosen = lod.min(visual.len() - 1);
    // Some models end with an empty LOD, so that the game draws nothing from afar. The nearest
    // LOD with faces stands in for it, the more detailed ones first.
    let mut first_error = None;
    for candidate in (0..=chosen).rev().chain(chosen + 1..visual.len()) {
        let read = odol::read(&bytes, |i, _| i == visual[candidate])
            .map_err(|e| format!("{}: {e:#}", path.display()))
            .and_then(|mut lods| lods.pop().ok_or_else(|| "The model has no LODs".to_string()))
            .and_then(|data| build_mesh(&data, root, max_texture, gpu_texture));
        match read {
            Ok(mut mesh) => {
                mesh.lod = chosen;
                mesh.lod_count = visual.len();
                return Ok(mesh);
            }
            Err(e) => first_error = first_error.or(Some(e)),
        }
    }
    Err(first_error.unwrap_or_else(|| "The model has no LODs".into()))
}

fn build_mesh(lod: &odol::Lod, root: &Path, max_texture: u32, gpu_texture: u32) -> Result<ModelMesh, String> {
    build_mesh_filtered(lod, root, max_texture, gpu_texture, None, None)
}

/// Skinned character or clothing part loaded from a DayZ ODOL `.p3d` in skeleton world space.
pub struct SkinnedPart {
    pub mesh: ModelMesh,
    pub weights: Vec<crate::anm::SkinWeights>,
}

/// Loads visual LOD 0 of a character or clothing ODOL model, shifts its vertices by its ODOL
/// `bounding_center` into skeleton bind-pose space, applies an optional texture override for
/// `personality` / untextured faces, and binds per-vertex bone weights against `skeleton`.
pub fn load_skinned_part(
    path: &Path,
    root: &Path,
    max_texture: u32,
    gpu_texture: u32,
    skeleton: &crate::anm::Skeleton,
    skin_texture: Option<&str>,
) -> Result<SkinnedPart, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(msg) = describe_format_error(&bytes) {
        return Err(msg);
    }
    let center = odol::bounding_center(&bytes).unwrap_or([0.0; 3]);
    let anims = odol::read_animations(&bytes).unwrap_or_default();
    let resolutions = odol::resolutions(&bytes).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let first = resolutions
        .iter()
        .position(|r| *r < 1000.0)
        .ok_or_else(|| "The model has no visual LOD".to_string())?;
    let mut lods = odol::read(&bytes, |i, _| i == first).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let lod = lods.pop().ok_or_else(|| "The model has no LODs".to_string())?;
    let weights = crate::anm::build_lod_skin_weights(&lod, &anims.bones, skeleton);
    let mut mesh = build_mesh_filtered(&lod, root, max_texture, gpu_texture, None, skin_texture)?;
    for v in &mut mesh.vertices {
        v.pos[0] += center[0];
        v.pos[1] += center[1];
        v.pos[2] += center[2];
    }
    for k in 0..3 {
        mesh.min[k] += center[k];
        mesh.max[k] += center[k];
    }
    Ok(SkinnedPart { mesh, weights })
}

/// A building visual LOD 0 split into its static hull (without door leaves) and one mesh per
/// door selection, so open/animating doors can be drawn with independent hinge transforms.
pub struct SplitDoorMeshes {
    pub body: Option<ModelMesh>,
    pub leaves: Vec<(String, ModelMesh)>,
    pub center: [f32; 3],
}

/// Loads visual LOD 0 of an ODOL or MLOD building split into a doorless hull and individual door leaves.
pub fn load_split_door_meshes(
    path: &Path,
    root: &Path,
    max_texture: u32,
    gpu_texture: u32,
    door_bones: &[String],
) -> Result<SplitDoorMeshes, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if bytes.starts_with(b"MLOD") {
        let model = crate::mlod::Model::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        let lod = model.visual().ok_or_else(|| "The MLOD model has no visual LOD".to_string())?;
        let nv = lod.points.len();
        let mut all_door_faces = std::collections::HashSet::new();
        let mut per_door: Vec<(String, std::collections::HashSet<usize>)> = Vec::new();
        for bone in door_bones {
            let mut set = std::collections::HashSet::new();
            for (name, data) in lod.selections() {
                if name.eq_ignore_ascii_case(bone) {
                    for (fi, &w) in data[nv..].iter().enumerate() {
                        if w != 0 {
                            set.insert(fi);
                        }
                    }
                }
            }
            if !set.is_empty() {
                all_door_faces.extend(set.iter().copied());
                per_door.push((bone.clone(), set));
            }
        }
        let body = build_mlod_mesh_filtered(
            lod,
            root,
            max_texture,
            gpu_texture,
            Some(&|fi| !all_door_faces.contains(&fi)),
        )
        .ok();
        let mut leaves = Vec::new();
        for (bone, set) in per_door {
            if let Ok(leaf_mesh) = build_mlod_mesh_filtered(
                lod,
                root,
                max_texture,
                gpu_texture,
                Some(&|fi| set.contains(&fi)),
            ) {
                leaves.push((bone, leaf_mesh));
            }
        }
        return Ok(SplitDoorMeshes { body, leaves, center: [0.0; 3] });
    }
    if let Some(msg) = describe_format_error(&bytes) {
        return Err(msg);
    }
    let center = odol::bounding_center(&bytes).unwrap_or([0.0; 3]);
    let resolutions = odol::resolutions(&bytes).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let first = resolutions
        .iter()
        .position(|r| *r < 1000.0)
        .ok_or_else(|| "The model has no visual LOD".to_string())?;
    let mut lods = odol::read(&bytes, |i, _| i == first).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let lod = lods.pop().ok_or_else(|| "The model has no LODs".to_string())?;
    let mut all_door_faces = std::collections::HashSet::new();
    let mut per_door: Vec<(String, std::collections::HashSet<usize>)> = Vec::new();
    for bone in door_bones {
        let set: std::collections::HashSet<usize> = lod.faces_of(bone).iter().map(|&f| f as usize).collect();
        if !set.is_empty() {
            all_door_faces.extend(set.iter().copied());
            per_door.push((bone.clone(), set));
        }
    }
    let body = build_mesh_filtered(
        &lod,
        root,
        max_texture,
        gpu_texture,
        Some(&|fi| !all_door_faces.contains(&fi)),
        None,
    )
    .ok();
    let mut leaves = Vec::new();
    for (bone, set) in per_door {
        if let Ok(leaf_mesh) = build_mesh_filtered(
            &lod,
            root,
            max_texture,
            gpu_texture,
            Some(&|fi| set.contains(&fi)),
            None,
        ) {
            leaves.push((bone, leaf_mesh));
        }
    }
    Ok(SplitDoorMeshes { body, leaves, center })
}

fn build_mesh_filtered(
    lod: &odol::Lod,
    root: &Path,
    max_texture: u32,
    gpu_texture: u32,
    face_keep: Option<&dyn Fn(usize) -> bool>,
    fallback_texture: Option<&str>,
) -> Result<ModelMesh, String> {
    if lod.vertices.is_empty() || lod.faces.is_empty() {
        return Err("The model LOD is empty".into());
    }

    let mut mesh = ModelMesh::default();
    // kolejność tekstur z modelu → miejsce w `mesh.textures`; błąd odczytu = kolor zastępczy
    let mut texture_slots: HashMap<u16, Option<usize>> = HashMap::new();
    let fallback_slot = fallback_texture.and_then(|name| {
        let bytes = texture_path(root, name).and_then(|p| std::fs::read(p).ok())?;
        let raw = (gpu_texture > 0).then(|| paa::read_raw(&bytes, gpu_texture).ok()).flatten().map(std::sync::Arc::new);
        let t = paa::decode(&bytes, max_texture).ok()?;
        mesh.textures.push(TextureImage { width: t.width, height: t.height, rgba: t.rgba, raw });
        mesh.texture_names.push(name.to_ascii_lowercase());
        Some(mesh.textures.len() - 1)
    });
    // When building a filtered sub-mesh (e.g. an individual door leaf), only load textures
    // referenced by the kept faces instead of re-decoding every texture in the entire building.
    let used_textures: Option<std::collections::HashSet<u16>> = face_keep.map(|keep| {
        lod.faces
            .iter()
            .enumerate()
            .filter(|&(fi, _)| keep(fi))
            .filter_map(|(fi, _)| lod.face_textures.get(fi).copied())
            .collect()
    });
    // Only the tree shaders lift their dark colour textures; fences and windows keep theirs.
    let foliage: std::collections::HashSet<u16> = lod
        .face_textures
        .iter()
        .zip(&lod.face_materials)
        .filter(|(_, m)| usize::try_from(**m).ok().and_then(|i| lod.materials.get(i)).is_some_and(|m| is_foliage_shader(m.pixel_shader)))
        .map(|(t, _)| *t)
        .collect();
    for (i, name) in lod.textures.iter().enumerate() {
        if used_textures.as_ref().is_some_and(|u| !u.contains(&(i as u16))) {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if fallback_slot.is_some()
            && (lower.trim().is_empty() || lower.starts_with("#(") || lower.contains("dummy"))
        {
            texture_slots.insert(i as u16, fallback_slot);
            continue;
        }
        let leaves = foliage.contains(&(i as u16));
        let bytes = texture_path(root, name).and_then(|p| std::fs::read(p).ok());
        // Leaves are brightened pixel by pixel, so they are decoded; the rest stays compressed.
        let raw = bytes.as_ref().filter(|_| gpu_texture > 0 && !leaves).and_then(|b| paa::read_raw(b, gpu_texture).ok()).map(std::sync::Arc::new);
        let image = bytes.and_then(|b| paa::decode(&b, if leaves && gpu_texture > 0 { max_texture.max(gpu_texture.min(1024)) } else { max_texture }).ok());
        let slot = image
            .map(|t| {
                let mut image = TextureImage { width: t.width, height: t.height, rgba: t.rgba, raw };
                prepare_cutout(&mut image, leaves);
                image
            })
            .or_else(|| procedural_color(name))
            .map(|image| {
                mesh.textures.push(image);
                mesh.texture_names.push(name.to_ascii_lowercase());
                mesh.textures.len() - 1
            });
        texture_slots.insert(i as u16, slot);
    }

    // Normalne wygładzone liczone z pól ścian (trójkąty liści są dwustronne,
    // więc w shaderze i tak używamy |n·l|).
    let mut normals = vec![[0.0f32; 3]; lod.vertices.len()];
    let valid = |f: &[u16]| {
        f.len() >= 3 && f.iter().all(|&v| (v as usize) < lod.vertices.len())
    };
    for face in lod.faces.iter().filter(|f| valid(f)) {
        let p = |i: usize| lod.vertices[face[i] as usize];
        let n = cross(sub(p(1), p(0)), sub(p(2), p(0)));
        for &v in face {
            let s = &mut normals[v as usize];
            *s = [s[0] + n[0], s[1] + n[1], s[2] + n[2]];
        }
    }

    // The model's own normals carry what its makers meant, such as the rounded shading of a
    // crown. Their sign depends on the file, so it is taken from the faces.
    if lod.normals.len() == normals.len() {
        let agreement: f32 = normals.iter().zip(&lod.normals).map(|(a, b)| dot(normalize(*a), *b)).sum();
        let sign = if agreement < 0.0 { -1.0 } else { 1.0 };
        for (n, stored) in normals.iter_mut().zip(&lod.normals) {
            // A vertex stored without a normal keeps the one of its faces.
            if dot(*stored, *stored) > 0.25 {
                *n = [stored[0] * sign, stored[1] * sign, stored[2] * sign];
            }
        }
    }
    mesh.vertices = lod
        .vertices
        .iter()
        .enumerate()
        .map(|(i, &pos)| Vertex {
            pos,
            normal: normalize(normals[i]),
            uv: lod.uvs.get(i).copied().unwrap_or([0.0, 0.0]),
            uv2: lod.uvs2.get(i).or(lod.uvs.get(i)).copied().unwrap_or([0.0, 0.0]),
        })
        .collect();

    // Grupowanie trójkątów po teksturze, z zachowaniem kolejności pierwszego użycia.
    let mut loader = MapLoader { root, seen: HashMap::new(), gpu: gpu_texture };
    let mut shading_of: HashMap<i32, Option<usize>> = HashMap::new();
    let mut order: Vec<(u16, i32)> = Vec::new();
    let mut groups: HashMap<(u16, i32), Vec<u32>> = HashMap::new();
    // Each proxy also stands in the LOD as a placeholder triangle that the game never draws.
    // Most are identified directly via `lod.proxy_faces` (even when a texture or material was
    // accidentally assigned in Object Builder); the bare-triangle check stays as a fallback.
    let proxy_points: Vec<[f32; 3]> = lod.proxies.iter().map(|(_, m)| [m[9], m[10], m[11]]).collect();
    let proxy_triangle = |face_index: usize, face: &[u16]| {
        lod.proxy_faces.get(face_index).copied().unwrap_or(false)
            || (!proxy_points.is_empty()
                && lod.face_textures.get(face_index).is_none_or(|t| *t == u16::MAX)
                && lod.face_materials.get(face_index).is_none_or(|m| *m < 0)
                && face.iter().any(|v| lod.vertices.get(*v as usize).is_some_and(|p| proxy_points.iter().any(|q| (0..3).all(|k| (p[k] - q[k]).abs() < 0.01)))))
    };
    for (face_index, face) in lod.faces.iter().enumerate() {
        if !valid(face) || proxy_triangle(face_index, face) || face_keep.is_some_and(|f| !f(face_index)) {
            continue;
        }
        let key = (lod.face_textures.get(face_index).copied().unwrap_or(u16::MAX), lod.face_materials.get(face_index).copied().unwrap_or(-1));
        let group = groups.entry(key).or_insert_with(|| {
            order.push(key);
            Vec::new()
        });
        for k in 1..face.len() - 1 {
            group.extend([face[0] as u32, face[k] as u32, face[k + 1] as u32]);
        }
    }
    for key in order {
        let group = &groups[&key];
        let shading = match shading_of.get(&key.1) {
            Some(s) => *s,
            None => {
                let built = lod.materials.get(key.1.max(0) as usize).filter(|_| key.1 >= 0).and_then(|m| build_shading(m, &mut loader, &mut mesh, max_texture));
                let index = built.map(|mut b| {
                    b.one_sided = matches!(b.kind, ShadingKind::Super | ShadingKind::Multi);
                    mesh.shadings.push(b);
                    mesh.shadings.len() - 1
                });
                shading_of.insert(key.1, index);
                index
            }
        };
        mesh.batches.push(Batch {
            first_index: mesh.indices.len() as u32,
            index_count: group.len() as u32,
            texture: texture_slots.get(&key.0).copied().flatten().or(fallback_slot),
            shading,
        });
        mesh.indices.extend_from_slice(group);
    }
    if mesh.indices.is_empty() {
        return Err("The model LOD has no triangles".into());
    }

    mesh.min = [f32::MAX; 3];
    mesh.max = [f32::MIN; 3];
    for &i in &mesh.indices {
        let p = mesh.vertices[i as usize].pos;
        for a in 0..3 {
            mesh.min[a] = mesh.min[a].min(p[a]);
            mesh.max[a] = mesh.max[a].max(p[a]);
        }
    }
    Ok(mesh)
}

/// Builds a renderable [`ModelMesh`] from an unbinarized MLOD visual LOD (optionally filtering faces).
fn build_mlod_mesh_filtered(
    lod: &crate::mlod::Lod,
    root: &Path,
    max_texture: u32,
    gpu_texture: u32,
    face_keep: Option<&dyn Fn(usize) -> bool>,
) -> Result<ModelMesh, String> {
    if lod.points.is_empty() || lod.faces.is_empty() {
        return Err("The MLOD LOD is empty".into());
    }
    let nv = lod.points.len();
    let mut proxy_faces = vec![false; lod.faces.len()];
    for (name, data) in lod.selections() {
        if name.len() >= 6 && name[..6].eq_ignore_ascii_case("proxy:") {
            for (fi, &w) in data[nv..].iter().enumerate() {
                if w != 0 {
                    proxy_faces[fi] = true;
                }
            }
        }
    }

    let mut mesh = ModelMesh::default();
    let mut tex_cache: HashMap<String, Option<usize>> = HashMap::new();
    let mut shading_cache: HashMap<String, Option<usize>> = HashMap::new();
    let mut order: Vec<(String, String)> = Vec::new();
    let mut groups: HashMap<(String, String), Vec<u32>> = HashMap::new();

    // Read secondary UV channel (stage 1) from `#UVSet#` tags if present (needed by Multi/Super materials).
    let uv2_per_corner: Option<Vec<[f32; 2]>> = lod.tags.iter().find_map(|(name, data)| {
        if name != "#UVSet#" || data.len() < 4 {
            return None;
        }
        let stage = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
        if stage != 1 {
            return None;
        }
        let mut out = Vec::with_capacity((data.len() - 4) / 8);
        for c in data[4..].chunks_exact(8) {
            out.push([
                f32::from_le_bytes([c[0], c[1], c[2], c[3]]),
                f32::from_le_bytes([c[4], c[5], c[6], c[7]]),
            ]);
        }
        Some(out)
    });

    let mut corner_cursor = 0usize;
    for (fi, face) in lod.faces.iter().enumerate() {
        let corners = face.corners();
        let face_uv2_start = corner_cursor;
        corner_cursor += corners.len();
        if proxy_faces[fi] || face_keep.is_some_and(|f| !f(fi)) {
            continue;
        }
        if corners.len() < 3 {
            continue;
        }
        let p0 = lod.points[corners[0].point as usize].0;
        let p1 = lod.points[corners[1].point as usize].0;
        let p2 = lod.points[corners[2].point as usize].0;
        let face_n = normalize(cross(sub(p1, p0), sub(p2, p0)));
        let base = mesh.vertices.len() as u32;
        for (ci, c) in corners.iter().enumerate() {
            let pos = lod.points[c.point as usize].0;
            let raw_n = lod.normals.get(c.normal as usize).copied().unwrap_or(face_n);
            // MLOD stores inward-pointing normals on some models; align with face winding.
            let n = if dot(raw_n, raw_n) > 0.25 {
                if dot(raw_n, face_n) < 0.0 {
                    normalize([-raw_n[0], -raw_n[1], -raw_n[2]])
                } else {
                    normalize(raw_n)
                }
            } else {
                face_n
            };
            let uv2 = uv2_per_corner
                .as_ref()
                .and_then(|v| v.get(face_uv2_start + ci).copied())
                .unwrap_or(c.uv);
            mesh.vertices.push(Vertex { pos, normal: n, uv: c.uv, uv2 });
        }
        let key = (face.texture.to_ascii_lowercase(), face.material.to_ascii_lowercase());
        let group = groups.entry(key.clone()).or_insert_with(|| {
            order.push(key);
            Vec::new()
        });
        for k in 1..corners.len() - 1 {
            group.extend([base, base + k as u32, base + k as u32 + 1]);
        }
    }

    if order.is_empty() {
        return Err("The MLOD LOD has no triangles".into());
    }

    for (tex_name, mat_name) in order {
        let group = &groups[&(tex_name.clone(), mat_name.clone())];
        let texture = if let Some(&slot) = tex_cache.get(&tex_name) {
            slot
        } else {
            let bytes = texture_path(root, &tex_name).and_then(|p| std::fs::read(p).ok());
            let raw = bytes
                .as_ref()
                .filter(|_| gpu_texture > 0)
                .and_then(|b| paa::read_raw(b, gpu_texture).ok())
                .map(std::sync::Arc::new);
            let image = bytes
                .and_then(|b| paa::decode(&b, max_texture).ok())
                .map(|t| TextureImage { width: t.width, height: t.height, rgba: t.rgba, raw })
                .or_else(|| procedural_color(&tex_name));
            let slot = image.map(|img| {
                mesh.textures.push(img);
                mesh.texture_names.push(tex_name.clone());
                mesh.textures.len() - 1
            });
            tex_cache.insert(tex_name, slot);
            slot
        };
        let shading = if let Some(&slot) = shading_cache.get(&mat_name) {
            slot
        } else {
            let slot = (!mat_name.is_empty())
                .then(|| crate::rvmat::load(root, &mat_name))
                .flatten()
                .and_then(|mat| material_shading(&mat, root, &mut mesh, max_texture, gpu_texture));
            shading_cache.insert(mat_name, slot);
            slot
        };
        mesh.batches.push(Batch {
            first_index: mesh.indices.len() as u32,
            index_count: group.len() as u32,
            texture,
            shading,
        });
        mesh.indices.extend_from_slice(group);
    }

    mesh.min = [f32::MAX; 3];
    mesh.max = [f32::MIN; 3];
    for &i in &mesh.indices {
        let p = mesh.vertices[i as usize].pos;
        for a in 0..3 {
            mesh.min[a] = mesh.min[a].min(p[a]);
            mesh.max[a] = mesh.max[a].max(p[a]);
        }
    }
    Ok(mesh)
}

/// Doprowadza teksturę liści do wyglądu zbliżonego do gry.
///
/// Tekstury liści są ciemne, bo shader `TreeAdv` mnoży je w grze przez `diffuse[]`
/// z rvmat (zwykle około 4). Zamiast czytać materiały wyrównujemy średnią jasność.
/// Dodatkowo przezroczyste piksele przejmują kolor sąsiadów, inaczej filtrowanie
/// tekstury dawałoby czarne obwódki liści.
fn prepare_cutout(t: &mut TextureImage, brighten: bool) {
    let opaque: Vec<usize> = (0..t.rgba.len() / 4)
        .filter(|i| t.rgba[i * 4 + 3] >= ALPHA_CUTOFF)
        .collect();
    let total = t.rgba.len() / 4;
    let is_cutout = total > 0 && (total - opaque.len()) * 10 > total;
    if !is_cutout || opaque.is_empty() {
        return;
    }

    let sum: u64 = opaque
        .iter()
        .map(|i| t.rgba[i * 4..i * 4 + 3].iter().map(|&c| u64::from(c)).sum::<u64>())
        .sum();
    let mean = sum as f32 / (opaque.len() * 3) as f32;
    let gain = if brighten { (FOLIAGE_TARGET_BRIGHTNESS / mean.max(1.0)).clamp(1.0, FOLIAGE_MAX_GAIN) } else { 1.0 };
    for i in &opaque {
        for c in &mut t.rgba[i * 4..i * 4 + 3] {
            *c = (f32::from(*c) * gain).min(255.0) as u8;
        }
    }

    let (w, h) = (t.width as usize, t.height as usize);
    let mut filled: Vec<bool> = t.rgba.chunks_exact(4).map(|p| p[3] >= ALPHA_CUTOFF).collect();
    for _ in 0..BLEED_PASSES {
        let mut updates: Vec<(usize, [u8; 3])> = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if filled[i] {
                    continue;
                }
                let (mut sum, mut n) = ([0u32; 3], 0u32);
                let neighbours = [
                    (x > 0).then(|| i - 1),
                    (x + 1 < w).then_some(i + 1),
                    (y > 0).then(|| i - w),
                    (y + 1 < h).then_some(i + w),
                ];
                for j in neighbours.into_iter().flatten().filter(|&j| filled[j]) {
                    for (s, c) in sum.iter_mut().zip(&t.rgba[j * 4..j * 4 + 3]) {
                        *s += u32::from(*c);
                    }
                    n += 1;
                }
                if n > 0 {
                    updates.push((i, sum.map(|s| (s / n) as u8)));
                }
            }
        }
        for (i, rgb) in updates {
            t.rgba[i * 4..i * 4 + 3].copy_from_slice(&rgb);
            filled[i] = true;
        }
    }
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let len = dot(a, a).sqrt();
    if len > 1e-9 {
        [a[0] / len, a[1] / len, a[2] / len]
    } else {
        [0.0, 1.0, 0.0]
    }
}

/// Kolor rysowany, gdy tekstury nie udało się wczytać.
const FALLBACK_COLOR: [f32; 3] = [0.42, 0.50, 0.34];
/// Piksele o mniejszej alfie są odrzucane (liście).
const ALPHA_CUTOFF: u8 = 110;
/// Renderujemy większy obraz i zmniejszamy go, żeby wygładzić krawędzie liści.
const SUPERSAMPLE: usize = 2;
/// Docelowa średnia jasność kanału (0–255) nieprzezroczystej części tekstury liści.
const FOLIAGE_TARGET_BRIGHTNESS: f32 = 100.0;
const FOLIAGE_MAX_GAIN: f32 = 5.0;
const BLEED_PASSES: usize = 4;

/// Dopasowanie modelu do kadru renderu (w jednostkach modelu).
#[derive(Clone, Copy, Debug)]
pub struct ViewFit {
    /// Długość boku całego obrazu.
    pub world_size: f32,
    /// Punkt modelu (x, y w układzie widoku) leżący w środku obrazu.
    pub center: [f32; 2],
}

/// Renderuje miniaturę RGBA `size`×`size` z przezroczystym tłem: ujęcie 3/4 lekko z góry.
pub fn render_thumbnail(mesh: &ModelMesh, size: u32) -> Vec<u8> {
    // Flat models, such as road parts, would be a thin line from the side.
    let flat = mesh.max[1] - mesh.min[1] < 0.15 * (mesh.max[0] - mesh.min[0]).max(mesh.max[2] - mesh.min[2]);
    render_view(mesh, size, 35f32.to_radians(), if flat { 55f32 } else { 8f32 }.to_radians(), None).0
}

/// Renderuje widok z boku do billboardu oraz jego dopasowanie do wymiarów modelu.
pub fn render_impostor(mesh: &ModelMesh, size: u32) -> (Vec<u8>, ViewFit) {
    render_view(mesh, size, 0.0, 0.0, None)
}

/// A view of the model from the given angles, in radians, for a turning preview.
pub fn render_preview(mesh: &ModelMesh, size: u32, yaw: f32, pitch: f32) -> Vec<u8> {
    render_view(mesh, size, yaw, pitch, None).0
}

/// A view of the model with an optional horizontal slice plane (`clip_y`: pixels above this
/// model-space Y are discarded so building interiors and floors become visible), returning
/// both the RGBA image and the orthographic `ViewFit` for projecting 3D overlays onto it.
pub fn render_preview_clipped(mesh: &ModelMesh, size: u32, yaw: f32, pitch: f32, clip_y: Option<f32>) -> (Vec<u8>, ViewFit) {
    render_view(mesh, size, yaw, pitch, clip_y)
}

#[inline]
fn view_transform(p: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let x = p[0] * cy + p[2] * sy;
    let z = -p[0] * sy + p[2] * cy;
    [x, p[1] * cp + z * sp, -p[1] * sp + z * cp]
}

#[inline]
fn inv_view_transform(v: [f32; 3], yaw: f32, pitch: f32) -> [f32; 3] {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let y = v[1] * cp - v[2] * sp;
    let z = v[1] * sp + v[2] * cp;
    [v[0] * cy - z * sy, y, v[0] * sy + z * cy]
}

/// Projects a model-space point onto image pixel coordinates `[0..size, 0..size]` matching
/// `render_preview_clipped`.
pub fn project_point(p: [f32; 3], size: f32, yaw: f32, pitch: f32, fit: ViewFit) -> [f32; 2] {
    let v = view_transform(p, yaw, pitch);
    let scale = size / fit.world_size.max(1e-4);
    let half = size * 0.5;
    [half + (v[0] - fit.center[0]) * scale, half - (v[1] - fit.center[1]) * scale]
}

/// Casts an orthographic ray from pixel `(px, py)` in `[0..size, 0..size]` against `mesh`,
/// ignoring hits above `clip_y`, and returns the nearest hit point in model space.
pub fn pick_surface(mesh: &ModelMesh, px: f32, py: f32, size: f32, yaw: f32, pitch: f32, fit: ViewFit, clip_y: Option<f32>) -> Option<[f32; 3]> {
    let scale = fit.world_size.max(1e-4) / size.max(1.0);
    let half = size * 0.5;
    let vx = fit.center[0] + (px - half) * scale;
    let vy = fit.center[1] - (py - half) * scale;
    let ro = inv_view_transform([vx, vy, -500.0], yaw, pitch);
    let rd = inv_view_transform([0.0, 0.0, 1.0], yaw, pitch);
    let sub = |a: [f32; 3], b: [f32; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let mut best: Option<(f32, [f32; 3])> = None;
    for tri in mesh.indices.chunks_exact(3) {
        let a = mesh.vertices[tri[0] as usize].pos;
        let b = mesh.vertices[tri[1] as usize].pos;
        let c = mesh.vertices[tri[2] as usize].pos;
        if let Some(cy) = clip_y {
            if a[1] > cy && b[1] > cy && c[1] > cy {
                continue;
            }
        }
        let e1 = sub(b, a);
        let e2 = sub(c, a);
        let h = cross(rd, e2);
        let det = dot(e1, h);
        if det.abs() < 1e-7 {
            continue;
        }
        let inv = 1.0 / det;
        let s = sub(ro, a);
        let u = inv * dot(s, h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = cross(s, e1);
        let v = inv * dot(rd, q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = inv * dot(e2, q);
        if t <= 0.0 {
            continue;
        }
        let hit = [ro[0] + rd[0] * t, ro[1] + rd[1] * t, ro[2] + rd[2] * t];
        if clip_y.is_some_and(|cy| hit[1] > cy) {
            continue;
        }
        if best.is_none_or(|b| t < b.0) {
            best = Some((t, hit));
        }
    }
    best.map(|(_, h)| h)
}

fn srgb_to_lin_lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| (i as f32 / 255.0).powf(2.2)))
}

#[inline]
fn lin_to_srgb_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0).round() as u8
}

#[inline]
fn map_uv(s: &Shading, slot: usize, uv1: [f32; 2], uv2: [f32; 2]) -> [f32; 2] {
    let xo = s.xo[slot];
    let xf = s.xf[slot];
    let b = if (xo[2] % 2.0) > 0.5 { uv2 } else { uv1 };
    [xf[0] * b[0] + xf[2] * b[1] + xo[0], xf[1] * b[0] + xf[3] * b[1] + xo[1]]
}

#[inline]
fn sample_raw(t: &TextureImage, uv: [f32; 2]) -> [f32; 4] {
    if t.width == 0 || t.height == 0 || t.rgba.len() < 4 {
        return [1.0; 4];
    }
    let tx = (uv[0].rem_euclid(1.0) * t.width as f32) as usize;
    let ty = (uv[1].rem_euclid(1.0) * t.height as f32) as usize;
    let i = (ty.min(t.height as usize - 1) * t.width as usize + tx.min(t.width as usize - 1)) * 4;
    let p = &t.rgba[i..i + 4];
    [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0]
}

#[inline]
fn sample_lin(t: &TextureImage, uv: [f32; 2], lut: &[f32; 256]) -> [f32; 4] {
    if t.width == 0 || t.height == 0 || t.rgba.len() < 4 {
        return [1.0; 4];
    }
    let tx = (uv[0].rem_euclid(1.0) * t.width as f32) as usize;
    let ty = (uv[1].rem_euclid(1.0) * t.height as f32) as usize;
    let i = (ty.min(t.height as usize - 1) * t.width as usize + tx.min(t.width as usize - 1)) * 4;
    let p = &t.rgba[i..i + 4];
    [lut[p[0] as usize], lut[p[1] as usize], lut[p[2] as usize], p[3] as f32 / 255.0]
}

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let d = edge1 - edge0;
    if d.abs() < 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / d).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn render_view(mesh: &ModelMesh, size: u32, yaw: f32, pitch: f32, clip_y: Option<f32>) -> (Vec<u8>, ViewFit) {
    let out_size = size as usize;
    let s = out_size * SUPERSAMPLE;
    let mut color = vec![[0u8; 4]; s * s];
    let mut depth = vec![f32::INFINITY; s * s];

    // Projekcja ortogonalna dopasowana do obrysu modelu.
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let view = |p: [f32; 3]| -> [f32; 3] {
        let x = p[0] * cy + p[2] * sy;
        let z = -p[0] * sy + p[2] * cy;
        [x, p[1] * cp + z * sp, -p[1] * sp + z * cp]
    };
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    let projected: Vec<[f32; 3]> = mesh.vertices.iter().map(|v| view(v.pos)).collect();
    for batch in &mesh.batches {
        if batch.shading.and_then(|i| mesh.shadings.get(i)).is_some_and(|sh| sh.hidden) {
            continue;
        }
        let range = batch.first_index as usize..(batch.first_index + batch.index_count) as usize;
        for &i in &mesh.indices[range] {
            let p = projected[i as usize];
            for a in 0..2 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
    }
    if lo[0] > hi[0] {
        for &i in &mesh.indices {
            let p = projected[i as usize];
            for a in 0..2 {
                lo[a] = lo[a].min(p[a]);
                hi[a] = hi[a].max(p[a]);
            }
        }
    }
    let extent = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-3);
    let scale = s as f32 * 0.94 / extent;
    let (cx, cy_screen) = ((lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5);
    let half = s as f32 * 0.5;
    let screen = |p: [f32; 3]| [half + (p[0] - cx) * scale, half - (p[1] - cy_screen) * scale, p[2]];

    let lut = srgb_to_lin_lut();
    let fallback_lin = FALLBACK_COLOR.map(|c| c.powf(2.2));
    let mut means: Vec<Option<[f32; 3]>> = vec![None; mesh.textures.len()];
    for batch in &mesh.batches {
        if let Some(sh) = batch.shading.and_then(|i| mesh.shadings.get(i)) {
            if sh.kind == ShadingKind::Multi && sh.maps[5].is_some() {
                for k in 0..4 {
                    let ti = if k == 0 { batch.texture.or(sh.maps[0]) } else { sh.maps[k] };
                    if let Some(ti) = ti {
                        if means[ti].is_none() {
                            let m = mesh.textures[ti].mean();
                            means[ti] = Some([m[0].max(0.015).powf(2.2), m[1].max(0.015).powf(2.2), m[2].max(0.015).powf(2.2)]);
                        }
                    }
                }
            }
        }
    }

    let light = normalize([0.45, 0.8, -0.4]);
    let default_cut = ALPHA_CUTOFF as f32 / 255.0;
    for pass in 0..2 {
        for batch in &mesh.batches {
            let shading = batch.shading.and_then(|i| mesh.shadings.get(i));
            if shading.is_some_and(|sh| sh.hidden) {
                continue;
            }
            let transparent = shading.is_some_and(|sh| sh.blend != Blend::Opaque || sh.kind == ShadingKind::Glass);
            if (pass == 0) == transparent {
                continue;
            }
            let one_sided = shading.is_some_and(|sh| sh.one_sided);
            let cut = shading.filter(|sh| sh.alpha_test > 0.0).map_or(default_cut, |sh| sh.alpha_test);
            let range = batch.first_index as usize..(batch.first_index + batch.index_count) as usize;
            for tri in mesh.indices[range].chunks_exact(3) {
                let v = [
                    &mesh.vertices[tri[0] as usize],
                    &mesh.vertices[tri[1] as usize],
                    &mesh.vertices[tri[2] as usize],
                ];
                let a = screen(projected[tri[0] as usize]);
                let b = screen(projected[tri[1] as usize]);
                let c = screen(projected[tri[2] as usize]);
                let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
                // The front of a face is the side from which its corners go clockwise.
                if area.abs() < 1e-6 || (one_sided && area < 0.0) {
                    continue;
                }
                let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
                let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
                let x1 = (a[0].max(b[0]).max(c[0]).ceil() as usize).min(s - 1);
                let y1 = (a[1].max(b[1]).max(c[1]).ceil() as usize).min(s - 1);
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                        let w0 = ((b[0] - px) * (c[1] - py) - (b[1] - py) * (c[0] - px)) / area;
                        let w1 = ((c[0] - px) * (a[1] - py) - (c[1] - py) * (a[0] - px)) / area;
                        let w2 = 1.0 - w0 - w1;
                        if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                            continue;
                        }
                        let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                        if let Some(cy) = clip_y {
                            let wy = w0 * v[0].pos[1] + w1 * v[1].pos[1] + w2 * v[2].pos[1];
                            if wy > cy {
                                continue;
                            }
                        }
                        let o = y * s + x;
                        if z >= depth[o] {
                            continue;
                        }
                        let uv1 = [
                            w0 * v[0].uv[0] + w1 * v[1].uv[0] + w2 * v[2].uv[0],
                            w0 * v[0].uv[1] + w1 * v[1].uv[1] + w2 * v[2].uv[1],
                        ];
                        let uv2 = [
                            w0 * v[0].uv2[0] + w1 * v[1].uv2[0] + w2 * v[2].uv2[0],
                            w0 * v[0].uv2[1] + w1 * v[1].uv2[1] + w2 * v[2].uv2[1],
                        ];
                        let n = normalize([
                            w0 * v[0].normal[0] + w1 * v[1].normal[0] + w2 * v[2].normal[0],
                            w0 * v[0].normal[1] + w1 * v[1].normal[1] + w2 * v[2].normal[1],
                            w0 * v[0].normal[2] + w1 * v[1].normal[2] + w2 * v[2].normal[2],
                        ]);

                        let mut ao = 1.0f32;
                        let (rgb_lin, alpha) = match shading {
                            Some(sh) => match sh.kind {
                                ShadingKind::Multi => {
                                    let mm = sh.maps[4].map_or([0.0, 0.0, 0.0, 1.0], |ti| sample_raw(&mesh.textures[ti], map_uv(sh, 4, uv1, uv2)));
                                    let mut w = [
                                        (1.0 - mm[0]) * (1.0 - mm[1]) * (1.0 - mm[2]),
                                        mm[0] * (1.0 - mm[1]) * (1.0 - mm[2]),
                                        mm[1] * (1.0 - mm[2]),
                                        mm[2],
                                    ];
                                    if let Some([layer, cos_start, cos_end]) = sh.top {
                                        let t = smoothstep(cos_end, cos_start, n[1]);
                                        let li = layer as usize;
                                        for k in 0..4 {
                                            let target = if k == li { 1.0 } else { 0.0 };
                                            w[k] += (target - w[k]) * t;
                                        }
                                    }
                                    let mc = sh.maps[5].map_or([1.0, 1.0, 1.0, 0.0], |ti| sample_lin(&mesh.textures[ti], map_uv(sh, 5, uv1, uv2), lut));
                                    let mut acc = [0.0f32; 3];
                                    for k in 0..4 {
                                        if w[k] <= 0.001 {
                                            continue;
                                        }
                                        let ti = if k == 0 { batch.texture.or(sh.maps[0]) } else { sh.maps[k] };
                                        let col = match ti {
                                            Some(i) => sample_lin(&mesh.textures[i], map_uv(sh, k, uv1, uv2), lut),
                                            None => [fallback_lin[0], fallback_lin[1], fallback_lin[2], 1.0],
                                        };
                                        let dt = if sh.xo[11 + k][2] <= 1.5 {
                                            sh.maps[11 + k].map_or(1.0, |i| sample_raw(&mesh.textures[i], map_uv(sh, 11 + k, uv1, uv2))[0] * 2.0)
                                        } else {
                                            1.0
                                        };
                                        let mean = ti.and_then(|i| means[i]);
                                        for ch in 0..3 {
                                            let tint = match mean {
                                                Some(m) if mc[3] > 0.001 => 1.0 + ((mc[ch] / m[ch]).min(2.0) - 1.0) * mc[3],
                                                _ => 1.0,
                                            };
                                            acc[ch] += col[ch] * tint * dt * w[k];
                                        }
                                    }
                                    if let Some(i) = sh.maps[6] {
                                        ao = sample_raw(&mesh.textures[i], map_uv(sh, 6, uv1, uv2))[1];
                                    }
                                    (acc, 1.0)
                                }
                                ShadingKind::Super => {
                                    let ti = batch.texture.or(sh.maps[0]);
                                    let col = match ti {
                                        Some(i) => sample_lin(&mesh.textures[i], map_uv(sh, 0, uv1, uv2), lut),
                                        None => [fallback_lin[0], fallback_lin[1], fallback_lin[2], 1.0],
                                    };
                                    let mut acc = [col[0], col[1], col[2]];
                                    if let Some(i) = sh.maps[3] {
                                        let mc = sample_lin(&mesh.textures[i], map_uv(sh, 3, uv1, uv2), lut);
                                        for ch in 0..3 {
                                            acc[ch] += (mc[ch] - acc[ch]) * mc[3];
                                        }
                                    }
                                    if let Some(i) = sh.maps[2] {
                                        let uv_d = map_uv(sh, 2, uv1, uv2);
                                        let dt = if sh.xo[2][2] > 1.5 { sample_lin(&mesh.textures[i], uv_d, lut) } else { sample_raw(&mesh.textures[i], uv_d) };
                                        for ch in 0..3 {
                                            acc[ch] *= dt[ch] * 2.0;
                                        }
                                    }
                                    if let Some(i) = sh.maps[4] {
                                        ao = sample_raw(&mesh.textures[i], map_uv(sh, 4, uv1, uv2))[1];
                                    }
                                    (acc, col[3])
                                }
                                ShadingKind::Tree => {
                                    let ti = batch.texture.or(sh.maps[0]);
                                    let col = match ti {
                                        Some(i) => sample_lin(&mesh.textures[i], map_uv(sh, 0, uv1, uv2), lut),
                                        None => [fallback_lin[0], fallback_lin[1], fallback_lin[2], 1.0],
                                    };
                                    let mut acc = [col[0] * sh.diffuse[0], col[1] * sh.diffuse[1], col[2] * sh.diffuse[2]];
                                    if let Some(i) = sh.maps[3] {
                                        let mc = sample_raw(&mesh.textures[i], map_uv(sh, 3, uv1, uv2));
                                        for ch in 0..3 {
                                            acc[ch] *= (mc[ch] * 2.0).min(1.0);
                                        }
                                        if !sh.trunk {
                                            ao = 0.55 + 0.45 * mc[3];
                                        }
                                    }
                                    (acc, col[3])
                                }
                                ShadingKind::Glass => {
                                    let ti = batch.texture.or(sh.maps[0]);
                                    let col = match ti {
                                        Some(i) => sample_lin(&mesh.textures[i], map_uv(sh, 0, uv1, uv2), lut),
                                        None => [0.18, 0.25, 0.32, 0.4],
                                    };
                                    ([col[0] * 0.7 + 0.08, col[1] * 0.7 + 0.11, col[2] * 0.7 + 0.15], (col[3] * 0.65).clamp(0.18, 0.72))
                                }
                                ShadingKind::Water => ([0.05, 0.13, 0.17], 0.85),
                            },
                            None => match batch.texture {
                                Some(ti) => {
                                    let col = sample_lin(&mesh.textures[ti], uv1, lut);
                                    ([col[0], col[1], col[2]], col[3])
                                }
                                None => (fallback_lin, 1.0),
                            },
                        };

                        if pass == 0 {
                            if alpha < cut {
                                continue;
                            }
                            depth[o] = z;
                            let shade = (0.55 + 0.6 * dot(n, light).abs()) * (0.55 + 0.45 * ao);
                            let shade_lin = shade * shade;
                            color[o] = [
                                lin_to_srgb_u8(rgb_lin[0] * shade_lin),
                                lin_to_srgb_u8(rgb_lin[1] * shade_lin),
                                lin_to_srgb_u8(rgb_lin[2] * shade_lin),
                                255,
                            ];
                        } else {
                            if alpha < 0.01 {
                                continue;
                            }
                            let shade = (0.55 + 0.6 * dot(n, light).abs()) * (0.55 + 0.45 * ao);
                            let shade_lin = shade * shade;
                            let src = [
                                lin_to_srgb_u8(rgb_lin[0] * shade_lin),
                                lin_to_srgb_u8(rgb_lin[1] * shade_lin),
                                lin_to_srgb_u8(rgb_lin[2] * shade_lin),
                            ];
                            let dst = color[o];
                            if shading.is_some_and(|sh| sh.blend == Blend::Add) {
                                color[o] = [
                                    dst[0].saturating_add((src[0] as f32 * alpha) as u8),
                                    dst[1].saturating_add((src[1] as f32 * alpha) as u8),
                                    dst[2].saturating_add((src[2] as f32 * alpha) as u8),
                                    dst[3].max((alpha * 255.0) as u8),
                                ];
                            } else if dst[3] == 0 {
                                color[o] = [src[0], src[1], src[2], (alpha * 255.0).round() as u8];
                            } else {
                                let inv = 1.0 - alpha;
                                color[o] = [
                                    (dst[0] as f32 * inv + src[0] as f32 * alpha).round() as u8,
                                    (dst[1] as f32 * inv + src[1] as f32 * alpha).round() as u8,
                                    (dst[2] as f32 * inv + src[2] as f32 * alpha).round() as u8,
                                    255,
                                ];
                            }
                        }
                    }
                }
            }
        }
    }

    // Zmniejszanie z wagą alfy, żeby przezroczyste tło nie przyciemniało krawędzi.
    let mut rgba = vec![0u8; out_size * out_size * 4];
    for y in 0..out_size {
        for x in 0..out_size {
            let mut sum = [0u32; 3];
            let mut a_sum = 0u32;
            let mut covered = 0u32;
            for dy in 0..SUPERSAMPLE {
                for dx in 0..SUPERSAMPLE {
                    let c = color[(y * SUPERSAMPLE + dy) * s + x * SUPERSAMPLE + dx];
                    if c[3] > 0 {
                        covered += 1;
                        a_sum += u32::from(c[3]);
                        for i in 0..3 {
                            sum[i] += u32::from(c[i]);
                        }
                    }
                }
            }
            if covered > 0 {
                let o = (y * out_size + x) * 4;
                for i in 0..3 {
                    rgba[o + i] = (sum[i] / covered) as u8;
                }
                rgba[o + 3] = (a_sum / (SUPERSAMPLE * SUPERSAMPLE) as u32) as u8;
            }
        }
    }
    (rgba, ViewFit { world_size: s as f32 / scale, center: [cx, cy_screen] })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Values of the game's bark materials: a birch is lightened to white, a beech a little,
    /// and a pine, whose `forcedDiffuse` holds other values, not tinted at all.
    #[test]
    fn bark_is_lightened_but_never_tinted() {
        assert_eq!(bark_lift([1.0, 1.0, 1.0, 0.0]), 1.0);
        assert!((bark_lift([0.129, 0.129, 0.129, 1.0]) - 0.129).abs() < 1e-6);
        assert!(bark_lift([1.74e-7, 6.79e-8, 0.3, 0.4]) < 1e-6);
        assert_eq!(bark_lift([0.0, 0.0, 0.0, 0.0]), 0.0);
    }

    fn quad_mesh() -> ModelMesh {
        let vertex = |x: f32, y: f32| Vertex {
            pos: [x, y, 0.0],
            normal: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
            uv2: [0.0, 0.0],
        };
        ModelMesh {
            vertices: vec![vertex(-1.0, 0.0), vertex(1.0, 0.0), vertex(1.0, 4.0), vertex(-1.0, 4.0)],
            indices: vec![0, 1, 2, 0, 2, 3],
            batches: vec![Batch { first_index: 0, index_count: 6, texture: None, shading: None }],
            texture_names: Vec::new(),
            shadings: Vec::new(),
            textures: Vec::new(),
            min: [-1.0, 0.0, 0.0],
            max: [1.0, 4.0, 0.0],
            lod: 0,
            lod_count: 1,
        }
    }

    #[test]
    fn thumbnail_fits_model_on_transparent_background() {
        let rgba = render_thumbnail(&quad_mesh(), 64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        let alpha = |x: usize, y: usize| rgba[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha(32, 32), 255, "środek modelu");
        assert_eq!(alpha(1, 32), 0, "tło obok wąskiego modelu");
        assert!(alpha(32, 4) > 0, "model wypełnia wysokość kadru");
    }

    #[test]
    fn a_macro_map_covers_super_and_holds_back_multi() {
        let near = |a: [f32; 3], b: [f32; 3]| assert!(a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01), "{a:?} {b:?}");
        let (tile, purple) = ([0.55, 0.3, 0.2], [0.4, 0.235, 0.667, 1.0]);
        near(macro_over(ShadingKind::Super, tile, tile, purple), [0.4, 0.235, 0.667]);
        // Blue would have to grow more than twice as bright, and stops there.
        near(macro_over(ShadingKind::Multi, tile, tile, purple), [0.4, 0.235, 0.274]);
        // A tile darker than the rest stays darker: the map is not laid flat over the pattern.
        near(macro_over(ShadingKind::Multi, [0.275, 0.15, 0.1], tile, purple), [0.2, 0.1175, 0.137]);
        for kind in [ShadingKind::Super, ShadingKind::Multi] {
            near(macro_over(kind, tile, [0.5; 3], [0.4, 0.2, 0.7, 0.0]), tile);
        }
    }

    #[test]
    fn the_mean_colour_is_that_of_the_light() {
        let t = TextureImage { width: 2, height: 1, rgba: vec![255, 0, 128, 255, 0, 0, 128, 255], raw: None };
        let m = t.mean();
        assert!((m[0] - 0.73).abs() < 0.01 && m[1] == 0.0 && (m[2] - 0.502).abs() < 0.01, "{m:?}");
    }

    #[test]
    fn colour_maps_are_told_by_their_names() {
        for name in ["dz\\weapons\\data\\weapons_damage_wood_mc.paa", "a\\B_CO.paa", "#(argb,8,8,3)color(1,0.7,0.4,1.0,co)", "x_ca.paa"] {
            assert!(is_colour_map(name), "{name}");
        }
        for name in ["walls_dt.paa", "plech_detail.paa", "#(argb,8,8,3)color(0.5,0.5,0.5,1,dt)", "a_nohq.paa", ""] {
            assert!(!is_colour_map(name), "{name}");
        }
    }

    /// Two layers in one place, back to back: only the one that faces the viewer is drawn.
    #[test]
    fn one_sided_faces_are_hidden_from_behind() {
        let mut mesh = quad_mesh();
        mesh.indices.extend([2, 1, 0, 3, 2, 0]);
        mesh.textures = [[255, 0, 0, 255], [0, 0, 255, 255]].map(|c| TextureImage { width: 1, height: 1, rgba: c.to_vec(), raw: None }).to_vec();
        mesh.shadings = vec![Shading { one_sided: true, ..Default::default() }];
        mesh.batches = vec![
            Batch { first_index: 0, index_count: 6, texture: Some(0), shading: Some(0) },
            Batch { first_index: 6, index_count: 6, texture: Some(1), shading: Some(0) },
        ];
        let middle = |yaw: f32| {
            let rgba = render_preview(&mesh, 64, yaw, 0.0);
            let o = (32 * 64 + 32) * 4;
            [rgba[o], rgba[o + 2]]
        };
        // The first quad's corners go clockwise (its normal, +z) as seen from +z.
        let (front, back) = (middle(std::f32::consts::PI), middle(0.0));
        assert!(front[0] > 100 && front[1] == 0, "{front:?}");
        assert!(back[1] > 100 && back[0] == 0, "{back:?}");
    }

    /// A shed whose last LOD is empty: the one before it stands in.
    #[test]
    fn an_empty_lod_is_replaced_by_the_nearest_one() {
        let path = Path::new("P:/DZ/structures/residential/Sheds/Shed_W3.p3d");
        if !path.exists() {
            return;
        }
        let root = Path::new("P:/");
        let count = load_model_lod(path, root, 16, 0).unwrap().lod_count;
        let last = load_model_lod(path, root, 16, count - 1).unwrap();
        let before = load_model_lod(path, root, 16, count - 2).unwrap();
        assert_eq!((last.lod, last.lod_count), (count - 1, count));
        assert_eq!(last.indices, before.indices);
    }

    #[test]
    fn impostor_reports_how_the_model_fits_the_image() {
        let mesh = quad_mesh(); // x -1..1, y 0..4
        let (rgba, fit) = render_impostor(&mesh, 64);
        assert_eq!(rgba.len(), 64 * 64 * 4);
        assert!((fit.world_size - 4.0 / 0.94).abs() < 1e-3, "{fit:?}");
        assert!((fit.center[1] - 2.0).abs() < 1e-3, "{fit:?}");
    }

    #[test]
    fn clipped_preview_and_picking_work_together() {
        let mesh = quad_mesh(); // x -1..1, y 0..4, z = 0
        let (rgba, fit) = render_preview_clipped(&mesh, 64, 0.0, 0.0, Some(1.5));
        let alpha = |p: [f32; 2]| rgba[(p[1].round() as usize * 64 + p[0].round() as usize) * 4 + 3];
        let low = project_point([0.0, 0.8, 0.0], 64.0, 0.0, 0.0, fit);
        let high = project_point([0.0, 3.0, 0.0], 64.0, 0.0, 0.0, fit);
        assert_eq!(alpha(low), 255, "below clip plane stays visible");
        assert_eq!(alpha(high), 0, "above clip plane is cut away");
        let hit = pick_surface(&mesh, low[0], low[1], 64.0, 0.0, 0.0, fit, Some(1.5)).unwrap();
        assert!((hit[0]).abs() < 0.05 && (hit[1] - 0.8).abs() < 0.05 && hit[2].abs() < 0.05, "{hit:?}");
        assert!(pick_surface(&mesh, high[0], high[1], 64.0, 0.0, 0.0, fit, Some(1.5)).is_none());
        let hit_hi = pick_surface(&mesh, high[0], high[1], 64.0, 0.0, 0.0, fit, None).unwrap();
        assert!((hit_hi[1] - 3.0).abs() < 0.05, "{hit_hi:?}");
    }

    #[test]
    fn foliage_is_brightened_and_bleeds_into_transparent_pixels() {
        // 2x1: ciemny liść + przezroczysty czarny piksel
        let mut t = TextureImage { width: 2, height: 1, rgba: vec![25, 25, 25, 255, 0, 0, 0, 0], raw: None };
        prepare_cutout(&mut t, true);
        assert_eq!(&t.rgba[..4], &[100, 100, 100, 255]);
        assert_eq!(&t.rgba[4..], &[100, 100, 100, 0], "alfa bez zmian, kolor od sąsiada");
    }

    #[test]
    fn opaque_textures_are_left_alone() {
        let mut t = TextureImage { width: 1, height: 1, rgba: vec![25, 25, 25, 255], raw: None };
        prepare_cutout(&mut t, true);
        assert_eq!(t.rgba, vec![25, 25, 25, 255]);
    }

    #[test]
    fn fresnel_stage_gives_reflectance() {
        let f = fresnel_reflectance("#(ai,32,128,1)fresnel(2.79,4.84)").unwrap();
        assert!((f - 0.705).abs() < 0.01, "{f}");
        assert!(fresnel_reflectance("a_co.paa").is_none());
    }

    #[test]
    fn procedural_colors_become_single_pixels() {
        let t = procedural_color("#(argb,8,8,3)color(0.5,0,1,1,nohq)").unwrap();
        assert_eq!((t.width, t.height), (1, 1));
        assert_eq!(t.rgba, vec![128, 0, 255, 255]);
        // Older materials leave the kind of texture out.
        assert_eq!(procedural_color("#(argb,8,8,3)color(1,0,0,1)").unwrap().rgba, vec![255, 0, 0, 255]);
        assert!(procedural_color("#(ai,32,128,1)fresnel(2.79,4.84)").is_none());
        assert!(procedural_color("dz\\a_co.paa").is_none());
    }

    /// A building whose walls are a Multi material when P: is mounted.
    #[test]
    fn multi_material_keeps_layers_mask_and_tiling() {
        let path = Path::new("P:/dz/structures/walls/wall_cyel_end2.p3d");
        if !path.exists() {
            return;
        }
        let mesh = load_model(path, Path::new("P:/"), 256).unwrap();
        let multi = mesh.shadings.iter().find(|s| s.multi()).expect("Multi shading");
        for slot in (0..5).chain(11..15) {
            assert!(multi.maps[slot].is_some(), "slot {slot}");
        }
        assert_eq!(multi.xf[2][0], 1.5, "third layer repeats");
        assert_eq!(multi.xo[4][2], 1.0, "mask uses the second UV set");
        assert!(mesh.batches.iter().any(|b| b.shading.is_some()));
    }

    #[test]
    fn texture_paths_map_to_paa_under_root() {
        let root = Path::new("P:/");
        let p = texture_path(root, "dz\\plants\\tree\\data\\leaf_ca.tga").unwrap();
        assert!(p.ends_with("dz/plants/tree/data/leaf_ca.paa"));
        assert!(texture_path(root, "#(argb,8,8,3)color(1,1,1,1)").is_none());
        assert!(texture_path(root, "  ").is_none());
    }

    #[test]
    fn mlod_is_reported_clearly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("m.p3d");
        std::fs::write(&path, b"MLOD\0\0\0\0").unwrap();
        let err = load_model(&path, dir.path(), 64).err().unwrap();
        assert!(err.contains("MLOD"), "{err}");
    }

    /// Prawdziwe drzewo, gdy dysk P: jest zamontowany.
    #[test]
    fn loads_real_dayz_tree() {
        let path = Path::new("P:/DZ/plants/tree/t_PiceaAbies_2f.p3d");
        if !path.exists() {
            return;
        }
        let mesh = load_model(path, Path::new("P:/"), 128).unwrap();
        assert!(mesh.triangles() > 100, "tris={}", mesh.triangles());
        assert!(mesh.height() > 3.0, "h={}", mesh.height());
        assert!(!mesh.textures.is_empty());
    }

    #[test]
    fn textured_proxy_faces_are_excluded_from_mesh() {
        let lod = odol::Lod {
            resolution: 1.0,
            vertices: vec![
                [0.0, 0.0, 0.0],
                [1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [2.0, 0.0, 0.0],
                [3.0, 0.0, 0.0],
                [2.0, 1.0, 0.0],
            ],
            faces: vec![vec![0, 1, 2], vec![3, 4, 5]],
            textures: vec!["#(argb,8,8,3)color(0.5,0.5,0.5,1,co)".into()],
            face_textures: vec![0, 0],
            face_materials: vec![0, 0],
            materials: vec![odol::Material::default()],
            uvs: vec![[0.0, 0.0]; 6],
            proxy_faces: vec![false, true],
            ..Default::default()
        };
        let mesh = build_mesh(&lod, Path::new("."), 16, 0).unwrap();
        assert_eq!(mesh.triangles(), 1);
        assert_eq!(mesh.indices, vec![0, 1, 2]);
    }

    /// Real DayZ buildings when P: is mounted: proxy triangles are dropped even when a texture
    /// and material were assigned to them (as in `City_PoliceStation.p3d`).
    #[test]
    fn dayz_building_proxy_triangles_are_excluded() {
        let root = Path::new("P:/");
        for rel in [
            "DZ/structures/residential/Police/City_PoliceStation.p3d",
            "DZ/structures/residential/Stores/City_Store.p3d",
        ] {
            let path = root.join(rel);
            let Ok(bytes) = std::fs::read(&path) else { continue };
            let lod = odol::read(&bytes, |i, _| i == 0).unwrap().pop().unwrap();
            let flagged = lod.proxy_faces.iter().filter(|&&f| f).count();
            assert_eq!(flagged, lod.proxies.len(), "{rel}: expected one flagged face per proxy");
            let expected_tris: usize = lod
                .faces
                .iter()
                .enumerate()
                .filter(|(i, f)| f.len() >= 3 && !lod.proxy_faces[*i])
                .map(|(_, f)| f.len() - 2)
                .sum();
            let mesh = load_model_lod(&path, root, 16, 0).unwrap();
            assert_eq!(mesh.triangles(), expected_tris, "{rel}");
        }
    }

    #[test]
    fn preview_blends_multi_layers_and_skips_hidden_batches() {
        let mut mesh = quad_mesh();
        // Give the quad uv2 matching uv so the mask splits left (layer 0) and right (layer 1).
        for v in &mut mesh.vertices {
            v.uv2 = v.uv;
        }
        let solid = |r: u8, g: u8, b: u8| TextureImage { width: 2, height: 2, rgba: vec![r, g, b, 255].repeat(4), raw: None };
        // Texture 0: red (layer 0), Texture 1: green (layer 1), Texture 2: mask (left=0, right=red=layer 1).
        let mask = TextureImage {
            width: 2,
            height: 2,
            rgba: vec![0, 0, 0, 255, 255, 0, 0, 255, 0, 0, 0, 255, 255, 0, 0, 255],
            raw: None,
        };
        mesh.textures = vec![solid(220, 20, 20), solid(20, 220, 20), mask];
        let mut sh = Shading { kind: ShadingKind::Multi, ..Default::default() };
        sh.maps[0] = Some(0);
        sh.maps[1] = Some(1);
        sh.maps[4] = Some(2);
        sh.xo[4][2] = 1.0; // mask uses uv2
        mesh.shadings = vec![sh, Shading { hidden: true, ..Default::default() }];
        mesh.batches[0].texture = Some(0);
        mesh.batches[0].shading = Some(0);
        // Add a hidden batch covering the same quad that must be ignored.
        mesh.batches.push(Batch { first_index: 0, index_count: 6, texture: None, shading: Some(1) });

        let px = render_preview(&mesh, 32, 0.0, 0.0);
        let at = |x: usize, y: usize| {
            let o = (y * 32 + x) * 4;
            [px[o], px[o + 1], px[o + 2], px[o + 3]]
        };
        let left = at(12, 16);
        let right = at(20, 16);
        assert!(left[3] == 255 && left[0] > left[1] + 80, "left should be layer 0 red: {left:?}");
        assert!(right[3] == 255 && right[1] > right[0] + 80, "right should be layer 1 green: {right:?}");
    }
}


