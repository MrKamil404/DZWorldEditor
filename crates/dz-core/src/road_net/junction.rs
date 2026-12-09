//! Unified junction model and texture baker for generated roads.
//!
//! Instead of stacking 5+ overlapping translucent geometry layers (`p_`, `s_`, `e_`, `c_`, `b_`)
//! with dozens of textures and sorted materials (`o00..o28`), each junction is built as a single
//! flat, watertight triangle mesh matching every incoming road cut vertex-for-vertex, paired with
//! one baked composite texture set (`j_<hash>_ca.paa`, `_nohq.paa`, `_sm.paa` and `.rvmat`).
//!
//! Pixel composition runs in world space `(wx, wz)`:
//! 1. Isotropic base paving synthesised via triangle-lattice (hex) stochastic patch blending from
//!    the clean carriageway bands of the road texture (zero striping, zero concentric corner arcs,
//!    with variance-preserving blending and subtle large-scale weathering).
//! 2. Incoming road arms projected onto their true curved centrelines:
//!    - A through-road pair runs continuously across the junction with its centre markings, while
//!      its worn outer edge fades cleanly where side roads open into it.
//!    - Same-type side arms (and all arms in Y junctions) blend smoothly into the base paving
//!      before the main carriageway.
//!    - Different-paving side arms (`asf3` into `asf1`, `city` into `asf2`) carry their own
//!      paving up to the main carriageway edge and join along a crisp, slightly worn asphalt seam.
//!    - Unpaved side arms (`grav`, `mud`, `path`) spill organically onto the asphalt edge via
//!      height-modulated gravel/dust noise with wheel-track persistence.
//! 3. A single continuous outer-edge SDF band along the junction outline (straight stretches and
//!    rounded corner arcs) carries the road shoulder and ragged asphalt alpha seamlessly from
//!    one arm's `v` phase to the next, guaranteeing 100% opacity everywhere inside the paving.
//! 4. Normal maps are physically rotated from each source's local `(u, v)` frame into the
//!    junction texture's tangent frame before blending, so lighting matches the connecting roads
//!    at every angle.
//!
//! The roadway LOD is the outline of the junction with the main road's surface, extended slightly
//! past each cut so grass never grows along the seam.

use super::{add, cross, dot, left, len, mul, sub, triangulate, unit, JunctionArm, JunctionShape, Layout, Marking, Piece, RoadStyle, MODEL_FOLDER, P, STEP};
use crate::noise::Perlin;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_ROADWAY, POINT_ON_SURFACE};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A texture made for a junction, RGBA, rows from v 0 to v 1.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A road texture read from the work drive.
pub(super) struct Tex {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Tex {
    /// Mean colour of the columns from u `from` to `to`.
    pub(super) fn mean(&self, from: f64, to: f64) -> [f64; 3] {
        let (x0, x1) = (((from * self.w as f64) as usize).min(self.w - 1), ((to * self.w as f64) as usize).clamp(1, self.w));
        let mut sum = [0.0; 3];
        let mut n = 0.0f64;
        for y in (0..self.h).step_by(2) {
            for x in x0..x1.max(x0 + 1) {
                let i = (y * self.w + x) * 4;
                for k in 0..3 {
                    sum[k] += self.rgba[i + k] as f64;
                }
                n += 1.0;
            }
        }
        sum.map(|v| v / n.max(1.0))
    }

    /// The colour at (u, v), repeating both ways, from 0 to 1.
    pub(super) fn texel(&self, u: f64, v: f64) -> [f64; 3] {
        let px = self.sample_rgba(u, v, true);
        [px[0] as f64 / 255.0, px[1] as f64 / 255.0, px[2] as f64 / 255.0]
    }

    /// Bilinear RGBA sample at `(u, v)` (`0..255`). `wrap_u` wraps `u` periodically; otherwise
    /// `u` is clamped to `[0, 1]`. `v` always repeats.
    fn sample_rgba(&self, u: f64, v: f64, wrap_u: bool) -> [f32; 4] {
        let w = self.w;
        let h = self.h;
        let (x0, x1, a) = if wrap_u {
            let x = u.rem_euclid(1.0) * w as f64 - 0.5;
            let i = x.floor();
            ((i as isize).rem_euclid(w as isize) as usize, (i as isize + 1).rem_euclid(w as isize) as usize, (x - i) as f32)
        } else {
            let x = (u.clamp(0.0, 1.0) * w as f64 - 0.5).clamp(0.0, (w - 1) as f64);
            let i = x.floor() as usize;
            (i, (i + 1).min(w - 1), (x - i as f64) as f32)
        };
        let y = v.rem_euclid(1.0) * h as f64 - 0.5;
        let yi = y.floor();
        let b = (y - yi) as f32;
        let y0 = (yi as isize).rem_euclid(h as isize) as usize;
        let y1 = (yi as isize + 1).rem_euclid(h as isize) as usize;
        let i00 = (y0 * w + x0) * 4;
        let i10 = (y0 * w + x1) * 4;
        let i01 = (y1 * w + x0) * 4;
        let i11 = (y1 * w + x1) * 4;
        let r = &self.rgba;
        let w00 = (1.0 - a) * (1.0 - b);
        let w10 = a * (1.0 - b);
        let w01 = (1.0 - a) * b;
        let w11 = a * b;
        std::array::from_fn(|k| r[i00 + k] as f32 * w00 + r[i10 + k] as f32 * w10 + r[i01 + k] as f32 * w01 + r[i11 + k] as f32 * w11)
    }
}

/// Which of a road's maps an image is made from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Map {
    Colour,
    Normal,
    Specular,
}

/// A road style's own maps as the game has them: its colour, the normal and specular maps its
/// material names (each with that name), and the material's text.
#[derive(Clone)]
pub(super) struct Source {
    /// The style's texture and material, which name these maps.
    name: String,
    /// The layers painted from these maps so far.
    layers: Arc<Mutex<Layers>>,
    colour: Arc<Tex>,
    normal: Option<(String, Arc<Tex>)>,
    specular: Option<(String, Arc<Tex>)>,
    material: Option<String>,
    /// Material lighting parameters from the road's `.rvmat` (used to match diffuse, specular and
    /// gloss across mixed road types seamlessly inside a single junction material).
    diffuse: [f32; 3],
    specular_rgb: [f32; 3],
    specular_power: f32,
}

/// `text` with every `old` in it (any case) put as `new`.
fn replace_any_case(text: &str, old: &str, new: &str) -> String {
    let (lower, old) = (text.to_ascii_lowercase(), old.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(p) = lower[at..].find(&old) {
        out.push_str(&text[at..at + p]);
        out.push_str(new);
        at += p + old.len();
    }
    out.push_str(&text[at..]);
    out
}

/// The road textures read so far, kept for the next junctions.
pub struct Textures {
    root: PathBuf,
    /// Whether junctions are baked in full detail for map builds; the editor uses half resolution
    /// so interactive edits stay fast.
    full: bool,
    cache: Mutex<HashMap<String, Option<Arc<Tex>>>>,
    /// Pictures of one's own markings, read so far, by their path.
    images: Mutex<HashMap<String, Option<Arc<Image>>>>,
    /// The pictures kept in the project.
    pictures: Mutex<crate::pictures::Pictures>,
    /// The maps of each road style read so far, by its texture and material.
    sources: Mutex<HashMap<String, Option<Source>>>,
    /// The game's textures and materials the layers were made from.
    used: Mutex<std::collections::BTreeSet<String>>,
    /// The layers painted so far, so a change to one junction or line paints again only what
    /// it changed.
    layers: Arc<Mutex<Layers>>,
    /// Whole generated pieces cached by deterministic input hash, so editing one road/node
    /// does not rebuild untouched junctions, end caps, bridges or tunnels.
    pieces: Mutex<PieceCache>,
    /// Kits of one's own models read so far, by their name in the project.
    kits: Mutex<HashMap<String, Option<Arc<super::kit::Kit>>>>,
}

#[derive(Default)]
struct PieceCache {
    kept: HashMap<u64, (Vec<super::Piece>, u64)>,
    tick: u64,
}

/// One layer's textures and material as `layer` or the junction baker made them.
struct Layered {
    texture: String,
    material: String,
    made: Vec<(String, Arc<Image>)>,
    materials: Vec<(String, String)>,
}

/// Layers painted so far by what they were painted from, each with when it was last used.
#[derive(Default)]
pub(super) struct Layers {
    kept: HashMap<String, (Arc<Layered>, u64)>,
    tick: u64,
}

/// Bytes of painted layers no model uses any more, kept in case a change is taken back.
const UNUSED_KEPT: usize = 256 << 20;

fn bytes(l: &Layered) -> usize {
    l.made.iter().map(|m| m.1.rgba.len()).sum()
}

impl Layers {
    fn get(&mut self, key: &str) -> Option<Arc<Layered>> {
        let tick = self.tick;
        self.kept.get_mut(key).map(|e| {
            e.1 = tick;
            e.0.clone()
        })
    }
    fn put(&mut self, key: String, layer: Arc<Layered>) -> Arc<Layered> {
        let tick = self.tick;
        let entry = self.kept.entry(key).or_insert((layer, tick));
        entry.1 = tick;
        entry.0.clone()
    }
    /// Starts making models anew: what they use from now on is in use.
    fn start(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }
    /// Lets go of what the models made since `since` did not use, beyond `UNUSED_KEPT` bytes.
    fn settle(&mut self, since: u64) {
        let mut unused: Vec<(u64, usize, String)> = self.kept.iter().filter(|(_, v)| v.1 < since).map(|(k, v)| (v.1, bytes(&v.0), k.clone())).collect();
        let mut total: usize = unused.iter().map(|u| u.1).sum();
        unused.sort_unstable();
        for (_, b, k) in unused {
            if total <= UNUSED_KEPT {
                break;
            }
            self.kept.remove(&k);
            total -= b;
        }
    }
}

impl Textures {
    /// Reads the textures from the work drive `root`.
    pub fn new(root: &Path) -> Textures {
        Textures { root: root.to_path_buf(), full: false, cache: Default::default(), images: Default::default(), pictures: Default::default(), sources: Default::default(), used: Default::default(), layers: Default::default(), pieces: Default::default(), kits: Default::default() }
    }

    /// Reads them from the work drive `root` to make what goes into the map.
    pub(crate) fn in_full(root: &Path) -> Textures {
        Textures { full: true, ..Textures::new(root) }
    }

    pub(super) fn is_full(&self) -> bool {
        self.full
    }

    /// Starts making a network's models: returns what `settled` takes when they are made.
    pub(super) fn start(&self) -> u64 {
        let tick = self.layers.lock().unwrap().start();
        self.pieces.lock().unwrap().tick = tick;
        tick
    }

    /// The models begun with `start` are made: painted layers they did not use are let go,
    /// all but the latest few.
    pub(super) fn settled(&self, since: u64) {
        self.layers.lock().unwrap().settle(since);
        let keep_from = since.saturating_sub(2);
        self.pieces.lock().unwrap().kept.retain(|_, (_, t)| *t >= keep_from);
    }

    /// Returns cached pieces for `key`, or computes and caches them without holding the lock.
    pub(super) fn cached_pieces(&self, key: u64, build: impl FnOnce() -> Vec<super::Piece>) -> Vec<super::Piece> {
        {
            let mut g = self.pieces.lock().unwrap();
            let tick = g.tick;
            if let Some((pieces, t)) = g.kept.get_mut(&key) {
                *t = tick;
                return pieces.clone();
            }
        }
        let built = build();
        let mut g = self.pieces.lock().unwrap();
        let tick = g.tick;
        g.kept.insert(key, (built.clone(), tick));
        built
    }

    /// The pictures kept in the project, which markings name as `project:<name>`.
    pub fn set_pictures(&self, pictures: &crate::pictures::Pictures) {
        let mut mine = self.pictures.lock().unwrap();
        if *mine != *pictures {
            *mine = pictures.clone();
            self.kits.lock().unwrap().clear();
            self.pieces.lock().unwrap().kept.clear();
        }
    }

    /// The kit kept in the project as `name`, if it is there and can be read.
    pub fn kit(&self, name: &str) -> Option<Arc<super::kit::Kit>> {
        if let Some(k) = self.kits.lock().unwrap().get(name) {
            return k.clone();
        }
        let bytes = self.pictures.lock().unwrap().get(name).cloned();
        // The views show smaller pictures; a build caps kit textures at 2048 to keep PBO sizes reasonable.
        let most = if self.full { 2048 } else { 1024 };
        let kit = bytes.and_then(|b| super::kit::Kit::from_bytes(&b, most).ok()).map(Arc::new);
        self.kits.lock().unwrap().insert(name.to_string(), kit.clone());
        kit
    }

    /// Takes `kit` as the kit kept in the project as `name`, as it is being made.
    pub fn put_kit(&self, name: &str, kit: Arc<super::kit::Kit>) {
        self.kits.lock().unwrap().insert(name.to_string(), Some(kit));
    }

    /// The maps of road style `st`: its texture, and the normal and specular maps of its
    /// material (stages 1 and 2) when that is a text file that names them.
    pub(super) fn source(&self, st: &RoadStyle) -> Option<Source> {
        let most = if self.full { 2048 } else { 1024 };
        let name = format!("{most}|{}|{}", st.texture.trim().to_ascii_lowercase(), st.material.trim().to_ascii_lowercase());
        let known = self.sources.lock().unwrap().get(&name).cloned();
        let s = known.unwrap_or_else(|| {
            let s = self.read_source(st, name.clone(), most);
            self.sources.lock().unwrap().insert(name, s.clone());
            s
        });
        if let Some(src) = &s {
            let file = |n: &str| Path::new(n.trim().trim_start_matches(['\\', '/'])).with_extension("paa").to_string_lossy().to_ascii_lowercase();
            let mut used = self.used.lock().unwrap();
            used.insert(file(&st.texture));
            if src.material.is_some() {
                used.insert(st.material.trim().trim_start_matches(['\\', '/']).to_ascii_lowercase());
            }
            for (n, _) in src.normal.iter().chain(&src.specular) {
                used.insert(file(n));
            }
        }
        s
    }

    /// The game's textures and materials (paths on the work drive) that the textures and
    /// materials made so far come from.
    pub fn used(&self) -> Vec<String> {
        self.used.lock().unwrap().iter().cloned().collect()
    }

    fn read_source(&self, st: &RoadStyle, name: String, most: u32) -> Option<Source> {
        let colour = self.read(&st.texture, most)?;
        let text = std::fs::read(self.root.join(st.material.trim().trim_start_matches(['\\', '/']))).ok().and_then(|b| String::from_utf8(b).ok()).filter(|t| t.to_ascii_lowercase().contains("stage1"));
        let parsed = text.as_ref().map(|t| forest_core::rvmat::material(&st.material, &forest_core::rvmat::parse_text(t.as_bytes())));
        let stages = parsed.as_ref().map(|m| m.stages.clone()).unwrap_or_default();
        let (diffuse, specular_rgb, specular_power) = match parsed.as_ref() {
            Some(m) => ([m.diffuse[0], m.diffuse[1], m.diffuse[2]], [m.specular[0], m.specular[1], m.specular[2]], m.specular_power.max(1.0)),
            None => ([1.0; 3], [0.1; 3], 60.0),
        };
        let stage = |k: usize| {
            let name = stages.get(k)?.texture.trim().to_string();
            if name.is_empty() || name.starts_with('#') {
                return None;
            }
            let t = self.read(&name, most)?;
            Some((name, t))
        };
        let (normal, specular) = (stage(1), stage(2));
        Some(Source { name, layers: self.layers.clone(), colour, normal, specular, material: text, diffuse, specular_rgb, specular_power })
    }

    /// A picture for a marking of one's own: a texture on the work drive (`path` relative to it)
    /// or any image file, at sides of a power of two up to 1024, as the game takes them.
    pub(super) fn image(&self, path: &str) -> Option<Arc<Image>> {
        let key = path.trim().to_ascii_lowercase();
        if let Some(i) = self.images.lock().unwrap().get(&key) {
            return i.clone();
        }
        let rgba = match crate::pictures::name_in(path.trim()) {
            Some(name) => {
                let bytes = self.pictures.lock().unwrap().get(name).cloned()?;
                crate::pictures::decode(name, &bytes)
            }
            None => {
                let given = Path::new(path.trim());
                let file = if given.is_absolute() { given.to_path_buf() } else { self.root.join(path.trim().trim_start_matches(['\\', '/'])) };
                std::fs::read(&file).ok().and_then(|b| crate::pictures::decode(&file.to_string_lossy(), &b))
            }
        };
        let image = rgba.filter(|i| i.width() > 0 && i.height() > 0).map(|i| {
            let side = |v: u32| v.next_power_of_two().min(1024).max(4);
            let (w, h) = (side(i.width()), side(i.height()));
            let i = if (w, h) == i.dimensions() { i } else { image::imageops::resize(&i, w, h, image::imageops::FilterType::Lanczos3) };
            Arc::new(Image { width: w, height: h, rgba: i.into_raw() })
        });
        self.images.lock().unwrap().insert(key, image.clone());
        image
    }

    /// The ground of a tunnel's end as `tunnel::paint` paints it, from `lo` on; kept while it is
    /// in use, as the other layers.
    pub(crate) fn ground(&self, look: &super::structure::Look, folder: &str, lo: P, size: P) -> (String, Arc<Image>) {
        let key = format!("ground|{folder}|{lo:?}|{size:?}|{:016x}", fnv(format!("{look:?}").as_bytes()));
        let found = self.layers.lock().unwrap().get(&key);
        let l = found.unwrap_or_else(|| {
            let image = Arc::new(super::tunnel::paint(self, look, lo, size));
            let texture = format!("{folder}\\g_{:016x}_co.paa", fnv(&image.rgba));
            let l = Arc::new(Layered { texture: texture.clone(), material: String::new(), made: vec![(texture, image)], materials: Vec::new() });
            self.layers.lock().unwrap().put(key, l.clone());
            l
        });
        l.made[0].clone()
    }

    /// An opaque `_co.paa` copy of a road texture (alpha = 255) for tunnel interiors, paired with
    /// its normal map path. Using `_co.paa` + `Super` keeps the road inside dark tunnels in the
    /// opaque G-buffer pass instead of the alpha-blended road pass (which glares during night rain
    /// inside an underground trigger).
    pub(super) fn opaque_road(&self, style: &RoadStyle, folder: &str) -> Option<(String, Arc<Image>, String)> {
        let normal = self.road_normal_path(&style.material);
        let key = format!("troad|{folder}|{}|{normal}", style.texture.to_ascii_lowercase());
        let found = self.layers.lock().unwrap().get(&key);
        let l = match found {
            Some(l) => l,
            None => {
                let src = self.get(&style.texture)?;
                self.used
                    .lock()
                    .unwrap()
                    .insert(Path::new(style.texture.trim().trim_start_matches(['\\', '/'])).with_extension("paa").to_string_lossy().to_ascii_lowercase());
                let mut rgba = src.rgba.clone();
                for px in rgba.chunks_exact_mut(4) {
                    px[3] = 255;
                }
                let texture = format!("{folder}\\tr_{:016x}_co.paa", fnv(&rgba));
                let image = Arc::new(Image { width: src.w as u32, height: src.h as u32, rgba });
                let l = Arc::new(Layered { texture: texture.clone(), material: normal.clone(), made: vec![(texture, image)], materials: Vec::new() });
                self.layers.lock().unwrap().put(key, l.clone());
                l
            }
        };
        Some((l.made[0].0.clone(), l.made[0].1.clone(), l.material.clone()))
    }

    fn road_normal_path(&self, material_path: &str) -> String {
        let p = self.root.join(material_path.trim().trim_start_matches(['\\', '/']).replace('\\', "/"));
        if let Ok(bytes) = std::fs::read(&p) {
            let mat = forest_core::rvmat::material(material_path, &forest_core::rvmat::parse_text(&bytes));
            for st in &mat.stages {
                let t = st.texture.trim();
                if t.to_ascii_lowercase().contains("_nohq") {
                    return t.trim_start_matches(['\\', '/']).to_string();
                }
            }
        }
        "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)".to_string()
    }

    /// The texture of a surface of the ground, as small as still shows it `pixels` across, and
    /// its mean colour (0 to 1).
    pub(super) fn surface(&self, name: &str, pixels: f64) -> Option<(Arc<Tex>, [f64; 3])> {
        let mut t = self.get(name)?;
        self.used.lock().unwrap().insert(Path::new(name.trim().trim_start_matches(['\\', '/'])).with_extension("paa").to_string_lossy().to_ascii_lowercase());
        while t.w as f64 * 0.5 >= pixels && t.w >= 16 && t.h >= 16 && t.w % 2 == 0 && t.h % 2 == 0 {
            let (w, h) = (t.w / 2, t.h / 2);
            let px = |x: usize, y: usize, k: usize| t.rgba[(y * t.w + x) * 4 + k] as u16;
            let rgba = (0..w * h * 4)
                .map(|i| {
                    let (x, y, k) = (i / 4 % w * 2, i / 4 / w * 2, i % 4);
                    ((px(x, y, k) + px(x + 1, y, k) + px(x, y + 1, k) + px(x + 1, y + 1, k) + 2) / 4) as u8
                })
                .collect();
            t = Arc::new(Tex { w, h, rgba });
        }
        let mean = t.mean(0.0, 1.0).map(|v| v / 255.0);
        Some((t, mean))
    }

    fn get(&self, name: &str) -> Option<Arc<Tex>> {
        self.read(name, 1024)
    }

    /// The texture `name`, at sides of at most `most`. Reads PAA files from the work drive,
    /// project pictures (`project:<name>`), and common image files on disk or on the work drive.
    fn read(&self, name: &str, most: u32) -> Option<Arc<Tex>> {
        let trimmed = name.trim();
        let key = format!("{most}|{}", trimmed.to_ascii_lowercase());
        if let Some(t) = self.cache.lock().unwrap().get(&key) {
            return t.clone();
        }
        let mut t = if let Some(pname) = crate::pictures::name_in(trimmed) {
            let bytes = self.pictures.lock().unwrap().get(pname).cloned();
            bytes
                .and_then(|b| crate::pictures::decode(pname, &b))
                .filter(|i| i.width() > 1 && i.height() > 1)
                .map(|i| {
                    let (w, h) = (i.width(), i.height());
                    let scale = (most as f32 / w.max(h) as f32).min(1.0);
                    let i = if scale < 1.0 {
                        image::imageops::resize(&i, ((w as f32 * scale).round() as u32).max(2), ((h as f32 * scale).round() as u32).max(2), image::imageops::FilterType::Lanczos3)
                    } else {
                        i
                    };
                    Arc::new(Tex { w: i.width() as usize, h: i.height() as usize, rgba: i.into_raw() })
                })
        } else {
            let given = Path::new(trimmed);
            let rel = trimmed.trim_start_matches(['\\', '/']);
            let paa = if given.is_absolute() { given.with_extension("paa") } else { self.root.join(rel).with_extension("paa") };
            std::fs::read(&paa)
                .ok()
                .and_then(|b| forest_core::paa::decode(&b, most).ok())
                .filter(|t| t.width > 1 && t.height > 1)
                .map(|t| Arc::new(Tex { w: t.width as usize, h: t.height as usize, rgba: t.rgba }))
                .or_else(|| {
                    let file = if given.is_absolute() { given.to_path_buf() } else { self.root.join(rel) };
                    std::fs::read(&file)
                        .ok()
                        .and_then(|b| crate::pictures::decode(&file.to_string_lossy(), &b))
                        .filter(|i| i.width() > 1 && i.height() > 1)
                        .map(|i| {
                            let (w, h) = (i.width(), i.height());
                            let scale = (most as f32 / w.max(h) as f32).min(1.0);
                            let i = if scale < 1.0 {
                                image::imageops::resize(&i, ((w as f32 * scale).round() as u32).max(2), ((h as f32 * scale).round() as u32).max(2), image::imageops::FilterType::Lanczos3)
                            } else {
                                i
                            };
                            Arc::new(Tex { w: i.width() as usize, h: i.height() as usize, rgba: i.into_raw() })
                        })
                })
        };
        if t.is_none() && trimmed.starts_with("project:") {
            t = None;
        }
        self.cache.lock().unwrap().insert(key, t.clone());
        t
    }
}

/// The band of a road texture beside its centre line with no markings, as u.
const PLAIN: (f64, f64) = (0.16, 0.42);
/// Where the asphalt of a road ends at its sides, as u: its edge line is about here.
pub(super) const PAVED: f64 = 0.12;
/// How far into the road's texture its edge reaches, as u.
const EDGE: f64 = 0.20;
/// Minimum spacing between vertices of a road model so the game's binariser never welds them.
const APART: f64 = 0.36;

/// A `w` by `h` image with each pixel from `f(x, y)`, its rows painted on all cores.
pub(super) fn paint(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4] + Sync) -> Image {
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    rgba.par_chunks_mut((w * 4).max(1) as usize).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            row[x as usize * 4..x as usize * 4 + 4].copy_from_slice(&f(x, y as u32));
        }
    });
    Image { width: w, height: h, rgba }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    if (b - a).abs() < 1e-12 {
        return if x >= b { 1.0 } else { 0.0 };
    }
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A row across a road: its left and right point, their u, and their v.
pub(super) type Row = (P, P, f32, f32, f32, f32);

/// The u a road `width` wide is cut at across: where its texture's shoulder, edge line and
/// plain band begin, and every two metres or so between. Roads and junctions use the same, so
/// where they meet their points are the same.
pub(super) fn columns(width: f64) -> Vec<f64> {
    let mut u = vec![0.0, PAVED, PLAIN.0];
    let inner = 1.0 - 2.0 * PLAIN.0;
    let n = ((inner * width / STEP).ceil() as usize).max(1);
    u.extend((1..n).map(|k| PLAIN.0 + inner * k as f64 / n as f64));
    u.extend([1.0 - PLAIN.0, 1.0 - PAVED, 1.0]);
    u
}

/// Filters `cols` between `lo` and `hi` so consecutive points stay at least `APART` metres apart
/// across a cross-section of `span_m` metres. Used by both road strips and junction cuts.
fn cut_columns(span_m: f64, cols: &[f64]) -> Vec<f64> {
    let least = APART / span_m.max(0.01);
    let mut inner: Vec<f64> = Vec::new();
    for u in cols.iter().copied().filter(|u| *u > 0.0 && *u < 1.0 - least) {
        if u > inner.last().copied().unwrap_or(0.0) + least {
            inner.push(u);
        }
    }
    std::iter::once(0.0).chain(inner).chain(std::iter::once(1.0)).collect()
}

/// The points, texture coordinates and triangles of a strip of rows cut at `cols`.
pub(super) fn strip_mesh(rows: &[Row], cols: &[f64]) -> (Vec<P>, Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let mut pts: Vec<P> = Vec::new();
    let mut uv: Vec<[f32; 2]> = Vec::new();
    let mut tris: Vec<[u32; 3]> = Vec::new();
    let mut last: Option<Vec<u32>> = None;
    let least = rows.first().map_or(0.0, |(l, r, ul, ur, ..)| APART * (ur - ul).abs() as f64 / len(sub(*r, *l)).max(0.01));
    for &(l, r, ul, ur, vl, vr) in rows {
        let (lo, hi) = (ul.min(ur) as f64, ul.max(ur) as f64);
        let mut inner: Vec<f64> = Vec::new();
        for u in cols.iter().copied().filter(|u| *u < hi - least) {
            if u > inner.last().copied().unwrap_or(lo) + least {
                inner.push(u);
            }
        }
        if ul > ur {
            inner.reverse();
        }
        let us: Vec<f64> = std::iter::once(ul as f64).chain(inner).chain(std::iter::once(ur as f64)).collect();
        let ids: Vec<u32> = us
            .iter()
            .map(|u| {
                let t = if (ur - ul).abs() < 1e-9 { 0.0 } else { (u - ul as f64) / (ur - ul) as f64 };
                pts.push(add(l, mul(sub(r, l), t)));
                uv.push([*u as f32, vl + (vr - vl) * t as f32]);
                (pts.len() - 1) as u32
            })
            .collect();
        if let Some(prev) = last.as_ref().filter(|p| p.len() == ids.len()) {
            for c in 1..ids.len() {
                for [a, b, cc] in [[prev[c - 1], prev[c], ids[c]], [prev[c - 1], ids[c], ids[c - 1]]] {
                    let area = cross(sub(pts[b as usize], pts[a as usize]), sub(pts[cc as usize], pts[a as usize]));
                    if area > 1e-6 {
                        tris.push([a, b, cc]);
                    } else if area < -1e-6 {
                        tris.push([a, cc, b]);
                    }
                }
            }
        }
        last = Some(ids);
    }
    (pts, uv, tris)
}

/// Whether roads of `family` are asphalt (or city streets), not gravel or dirt.
pub(super) fn paved(family: &str) -> bool {
    let b = dayz_road_tool::roads::base_family(family);
    b.starts_with("asf") || b.starts_with("city")
}

/// FNV-1a, as the model names are made.
pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Paints one layer's maps with `draw` from the road style's own (used by road markings).
pub(super) fn layer(src: &Source, material: &str, folder: &str, prefix: &str, key: &str, draw: &(dyn Fn(&Tex, Map) -> Image + Sync), shared: Option<&Shared>, made: &mut Vec<(String, Arc<Image>)>, materials: &mut Vec<(String, String)>) -> (String, String) {
    let id = format!("{}|{material}|{folder}|{prefix}|{key}", src.name);
    let found = src.layers.lock().unwrap().get(&id);
    let l = found.unwrap_or_else(|| {
        let l = Arc::new(paint_layer(src, material, folder, prefix, draw, shared));
        src.layers.lock().unwrap().put(id, l)
    });
    made.extend(l.made.iter().cloned());
    materials.extend(l.materials.iter().cloned());
    (l.texture.clone(), l.material.clone())
}

/// UV transform override for shared normal/specular stages.
pub(super) struct Shared {
    of: Option<String>,
    at: P,
    across: P,
    down: P,
}

impl Shared {
    fn lay(&self, text: &str) -> String {
        [("aside", self.across), ("up", self.down), ("pos", self.at.map(|v| v.rem_euclid(1.0)))].iter().fold(text.to_string(), |text, (key, v)| {
            let key = format!("{key}[]");
            let mut parts = text.split(key.as_str());
            let mut out = parts.next().unwrap_or_default().to_string();
            for rest in parts {
                let end = rest.find(';').unwrap_or(0);
                out += &format!("{key} = {{{:.6}, {:.6}, 0}}{}", v[0], v[1], &rest[end..]);
            }
            out
        })
    }
}

fn paint_layer(src: &Source, material: &str, folder: &str, prefix: &str, draw: &(dyn Fn(&Tex, Map) -> Image + Sync), shared: Option<&Shared>) -> Layered {
    if let (Some(shared), Some(text)) = (shared, &src.material) {
        let colour = draw(&src.colour, Map::Colour);
        let stem = format!("{folder}\\{prefix}_{:016x}", fnv(&colour.rgba));
        let mut text = shared.lay(text);
        if let Some(stem) = shared.of.as_ref().and_then(|t| t.strip_suffix("_ca.paa")) {
            for (stage, suffix) in [(&src.normal, "_nohq"), (&src.specular, "_sm")] {
                if let Some((old, _)) = stage {
                    text = replace_any_case(&text, old, &format!("{stem}{suffix}.paa"));
                }
            }
        }
        let (texture, name) = (format!("{stem}_ca.paa"), format!("{stem}.rvmat"));
        return Layered { texture: texture.clone(), material: name.clone(), made: vec![(texture, Arc::new(colour))], materials: vec![(name, text)] };
    }
    let ((colour, normal), specular) = rayon::join(|| rayon::join(|| draw(&src.colour, Map::Colour), || src.normal.as_ref().map(|(_, t)| draw(t, Map::Normal))), || src.specular.as_ref().map(|(_, t)| draw(t, Map::Specular)));
    let stem = format!("{folder}\\{prefix}_{:016x}", fnv(&colour.rgba));
    let texture = format!("{stem}_ca.paa");
    let mut made = vec![(texture.clone(), Arc::new(colour))];
    let Some(mut text) = src.material.clone() else { return Layered { texture, material: material.to_string(), made, materials: Vec::new() } };
    for (stage, image, suffix) in [(&src.normal, normal, "_nohq"), (&src.specular, specular, "_sm")] {
        if let (Some((old, _)), Some(image)) = (stage, image) {
            let name = format!("{stem}{suffix}.paa");
            text = replace_any_case(&text, old, &name);
            made.push((name, Arc::new(image)));
        }
    }
    let name = format!("{stem}.rvmat");
    Layered { texture, material: name.clone(), made, materials: vec![(name, text)] }
}

/// An image of one colour, `rgba`.
pub(super) fn flat(rgba: [u8; 4]) -> Image {
    Image { width: 8, height: 8, rgba: rgba.repeat(64) }
}

/// Metres of road the plain paint is spread over before it repeats, across and along.
pub(super) const PAINT: P = [1.0, 4.0];

/// Paint worn as the game's own crossings are: its colour at a place and how much of it is left
/// there.
pub(super) fn worn(noise: impl Fn(f32, u32) -> f32) -> ([f32; 3], f32) {
    let patches = noise(1.4, 3);
    let ragged = noise(7.0, 3);
    let grain = noise(60.0, 2);
    let left = 0.24 + 1.5 * patches + 0.8 * ragged + 0.9 * grain;
    let shade = 1.0 + 0.1 * ragged + 0.08 * grain;
    ([116.0 * shade, 114.0 * shade, 107.0 * shade], smoothstep(0.0, 0.35, left as f64) as f32 * 0.92)
}

/// The plain paint of lines and crossings, `PAINT` metres of it, the same at its opposite edges.
pub(super) fn paint_image() -> Arc<Image> {
    static MADE: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let (w, h) = (256u32, 1024u32);
        let noise = Perlin::new(7);
        let image = paint(w, h, |px, py| {
            let (x, y) = ((px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32);
            let (lx, ly) = (PAINT[0] as f32, PAINT[1] as f32);
            let (rgb, left) = worn(|scale, octaves| {
                let mut sum = 0.0;
                let mut whole = 0.0;
                for (wu, u) in [(1.0 - x, x), (x, x - 1.0)] {
                    for (wv, v) in [(1.0 - y, y), (y, y - 1.0)] {
                        sum += wu * wv * noise.fbm(u * lx * scale, v * ly * scale, octaves, 0.5, 2.0);
                        whole += wu * wu * wv * wv;
                    }
                }
                sum / f32::sqrt(whole)
            });
            [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, (left * 255.0) as u8]
        });
        Arc::new(image)
    })
    .clone()
}

struct EntryStrip {
    pivot: P,
    along: P,
    normal: P,
    slide: f64,
    near: (f64, f64),
    far: (f64, f64),
    thick: f64,
}

impl EntryStrip {
    fn on(&self, x: f64, back: f64) -> P {
        add(add(self.pivot, mul(self.along, x)), mul(self.normal, back))
    }
}

fn entry_strip(a: &JunctionArm, outline: &[P], cuts: &[usize], corners: &[(P, Vec<P>)], base_thick: f64) -> Option<EntryStrip> {
    let thick = base_thick.clamp(0.05, 10.0) * (a.mark_place.thick as f64).clamp(0.1, 10.0);
    let half = a.width * 0.5;
    let side = left(a.out);
    let margin = a.width * EDGE * 0.75;
    let reach = half - margin;
    let lane_start = 0.15;
    let along0 = a.mark_along;
    let normal0 = if dot(left(along0), a.out) >= 0.0 { left(along0) } else { mul(left(along0), -1.0) };
    let mid = (lane_start + reach) * 0.5;
    let on_mid = add(a.center, mul(side, mid));
    let facing = dot(a.out, normal0).max(0.3);
    let t = (a.mark_place.offset as f64 - dot(sub(on_mid, a.mark_at), normal0)) / facing;
    let (sin, cos) = (a.mark_place.angle as f64).to_radians().sin_cos();
    let along = [along0[0] * cos - along0[1] * sin, along0[0] * sin + along0[1] * cos];
    let normal = if dot(left(along), a.out) >= 0.0 { left(along) } else { mul(left(along), -1.0) };
    let slant = (reach - lane_start) * 0.5 * dot(along, a.out).abs() / dot(normal, a.out).abs().max(0.3);
    let t = t.min(-0.2 - thick - slant);
    let pivot = add(on_mid, mul(a.out, t));
    let across_of = |p: P| dot(sub(p, a.center), side);
    let slide = dot(along, side);
    if slide.abs() < 0.2 {
        return None;
    }
    let on = |x: f64, back: f64| add(add(pivot, mul(along, x)), mul(normal, back));
    let x_at = |across: f64, back: f64| (across - across_of(on(0.0, back))) / slide;
    let inside = |poly: &[P], p: P| {
        let n = poly.len();
        let mut inside = false;
        for k in 0..n {
            let (u, v) = (poly[k], poly[(k + 1) % n]);
            if (u[1] > p[1]) != (v[1] > p[1]) && p[0] < u[0] + (v[0] - u[0]) * (p[1] - u[1]) / (v[1] - u[1]) {
                inside = !inside;
            }
        }
        inside
    };
    let in_junction = |p: P| {
        inside(outline, p)
            && (across_of(p).abs() <= half || corners.iter().any(|(point, arc)| inside(&std::iter::once(*point).chain(arc.iter().copied()).collect::<Vec<_>>(), p)))
            && (0..outline.len()).filter(|k| !cuts.contains(k)).map(|k| [outline[k], outline[(k + 1) % outline.len()]]).chain(corners.iter().flat_map(|(_, arc)| arc.windows(2).map(|w| [w[0], w[1]]))).all(|w| {
                let uv = sub(w[1], w[0]);
                let f = (dot(sub(p, w[0]), uv) / dot(uv, uv).max(1e-12)).clamp(0.0, 1.0);
                len(sub(p, add(w[0], mul(uv, f)))) >= margin
            })
    };
    let paved_to = |back: f64, dir: f64| -> f64 {
        let road = x_at(reach * dir * slide.signum(), back);
        let mut x = x_at(0.0, back);
        if !in_junction(on(x, back)) {
            return road;
        }
        let step = 0.05;
        while (x - x_at(0.0, back)).abs() < 60.0 && in_junction(on(x + dir * step, back)) {
            x += dir * step;
        }
        let mut gap = step;
        for _ in 0..6 {
            gap *= 0.5;
            if in_junction(on(x + dir * gap, back)) {
                x += dir * gap;
            }
        }
        if dir > 0.0 { x.max(road) } else { x.min(road) }
    };
    let row = |back: f64| -> Option<(f64, f64)> {
        let (lo, hi) = (paved_to(back, -1.0), paved_to(back, 1.0));
        let start = x_at(lane_start, back);
        let end = if slide > 0.0 { hi } else { lo };
        let (a0, b0) = (start.min(end), start.max(end));
        let shift = a.mark_place.shift as f64 * slide.signum();
        let (a1, b1) = if a.mark_place.length > 0.0 {
            let c = (a0 + b0) * 0.5 + shift;
            let h = a.mark_place.length as f64 * 0.5;
            (c - h, c + h)
        } else {
            (a0 + shift, b0 + shift)
        };
        let (a1, b1) = (a1.max(lo), b1.min(hi));
        (b1 - a1 >= 0.1).then_some((a1, b1))
    };
    let (near, far) = (row(0.0)?, row(thick)?);
    Some(EntryStrip { pivot, along, normal, slide, near, far, thick })
}

/// The lines where road `a` enters: polygons (anticlockwise) with their texture coordinates.
pub fn marking_polygons(a: &JunctionArm, outline: &[P], cuts: &[usize], corners: &[(P, Vec<P>)]) -> Vec<(Vec<P>, Vec<[f32; 2]>)> {
    let base = match a.marking {
        Marking::None => return Vec::new(),
        Marking::GiveWayTriangles => 0.6,
        _ => 0.5,
    };
    let Some(s) = entry_strip(a, outline, cuts, corners, base) else { return Vec::new() };
    let with = |poly: Vec<P>| {
        let uv = poly.iter().map(|p| [(dot(sub(*p, s.pivot), s.normal) / PAINT[0] + s.pivot[0].fract()) as f32, (dot(sub(*p, s.pivot), s.along) / PAINT[1] + s.pivot[1].fract()) as f32]).collect();
        (poly, uv)
    };
    match a.marking {
        Marking::None => Vec::new(),
        Marking::Stop => {
            let (mut near, mut far) = (s.near, s.far);
            let long = (near.1 - near.0).max(far.1 - far.0);
            if s.slide > 0.0 {
                (near.1, far.1) = (near.1.min(far.1), near.1.min(far.1));
            } else {
                (near.0, far.0) = (near.0.max(far.0), near.0.max(far.0));
            }
            if a.mark_place.length > 0.0 {
                if s.slide > 0.0 {
                    (near.0, far.0) = (near.1 - long, far.1 - long);
                } else {
                    (near.1, far.1) = (near.0 + long, far.0 + long);
                }
            }
            if near.1 <= near.0 || far.1 <= far.0 {
                return Vec::new();
            }
            vec![with(vec![s.on(near.0, 0.0), s.on(near.1, 0.0), s.on(far.1, s.thick), s.on(far.0, s.thick)])]
        }
        Marking::GiveWayBlocks | Marking::GiveWayTriangles => {
            let (size, period) = if a.marking == Marking::GiveWayBlocks { (0.5, 1.0) } else { (0.5, 0.75) };
            let (x0, x1) = (s.near.0.max(s.far.0), s.near.1.min(s.far.1));
            let count = ((x1 - x0 - size) / period).floor() + 1.0;
            if count < 1.0 {
                return Vec::new();
            }
            let first = (x0 + x1) * 0.5 - (count - 1.0) * period * 0.5;
            (0..count as usize)
                .map(|k| {
                    let m = first + k as f64 * period;
                    if a.marking == Marking::GiveWayBlocks {
                        with(vec![s.on(m - size * 0.5, 0.0), s.on(m + size * 0.5, 0.0), s.on(m + size * 0.5, s.thick), s.on(m - size * 0.5, s.thick)])
                    } else {
                        with(vec![s.on(m - size * 0.5, 0.0), s.on(m + size * 0.5, 0.0), s.on(m, s.thick)])
                    }
                })
                .collect()
        }
    }
}

/// Custom textured entry line polygon across the entering lane of arm `a`.
pub fn custom_marking_polygon(a: &JunctionArm, outline: &[P], cuts: &[usize], corners: &[(P, Vec<P>)], base_thick: f64, tile: bool, aspect: f64) -> Option<(Vec<P>, Vec<[f32; 2]>)> {
    let s = entry_strip(a, outline, cuts, corners, base_thick)?;
    let (mut near, mut far) = (s.near, s.far);
    let long = (near.1 - near.0).max(far.1 - far.0);
    if s.slide > 0.0 {
        (near.1, far.1) = (near.1.min(far.1), near.1.min(far.1));
    } else {
        (near.0, far.0) = (near.0.max(far.0), near.0.max(far.0));
    }
    if a.mark_place.length > 0.0 {
        if s.slide > 0.0 {
            (near.0, far.0) = (near.1 - long, far.1 - long);
        } else {
            (near.1, far.1) = (near.0 + long, far.0 + long);
        }
    }
    if near.1 <= near.0 || far.1 <= far.0 {
        return None;
    }
    let span = ((near.1 - near.0) + (far.1 - far.0)) * 0.5;
    let u_max = if tile { (span / (s.thick * aspect.max(0.1))).max(1.0) as f32 } else { 1.0 };
    // `near` is closer to the junction (top of texture, v = 0), `far` faces the coming driver (v = 1).
    let (u0, u1) = if s.slide > 0.0 { (0.0, u_max) } else { (u_max, 0.0) };
    let poly = vec![s.on(near.0, 0.0), s.on(near.1, 0.0), s.on(far.1, s.thick), s.on(far.0, s.thick)];
    let uv = vec![[u0, 0.0], [u1, 0.0], [u1, 1.0], [u0, 1.0]];
    Some((poly, uv))
}

// ---------------------------------------------------------------------------
// Unified world-space junction baker
// ---------------------------------------------------------------------------

/// A full surface sample at a point: RGB (0..255), alpha (0..1), world-XZ tangent normal
/// `(wx, wz, nz)` and specular RGB (0..255).
#[derive(Clone, Copy)]
struct Sample {
    rgb: [f32; 3],
    alpha: f32,
    /// Normal vector expressed in world XZ `(nx_world, nz_world, nz_up)`.
    norm: [f32; 3],
    spec: [f32; 3],
}

impl Sample {
    fn lerp(a: Sample, b: Sample, t: f32) -> Sample {
        let t = t.clamp(0.0, 1.0);
        let s = 1.0 - t;
        Sample {
            rgb: [a.rgb[0] * s + b.rgb[0] * t, a.rgb[1] * s + b.rgb[1] * t, a.rgb[2] * s + b.rgb[2] * t],
            alpha: a.alpha * s + b.alpha * t,
            norm: [a.norm[0] * s + b.norm[0] * t, a.norm[1] * s + b.norm[1] * t, a.norm[2] * s + b.norm[2] * t],
            spec: [a.spec[0] * s + b.spec[0] * t, a.spec[1] * s + b.spec[1] * t, a.spec[2] * s + b.spec[2] * t],
        }
    }

    /// Luminance in `0..1`.
    fn luma(&self) -> f32 {
        (0.299 * self.rgb[0] + 0.587 * self.rgb[1] + 0.114 * self.rgb[2]) / 255.0
    }
}

/// Samples a `Source` at `(u, v)`, rotating its tangent-space normal into world XZ using the
/// unit world directions `src_u` (direction of increasing `u`) and `src_v` (direction of
/// increasing `v`).
fn sample_source(src: &Source, u: f64, v: f64, wrap_u: bool, src_u: P, src_v: P, spec_fallback: [f32; 3]) -> Sample {
    let c = src.colour.sample_rgba(u, v, wrap_u);
    let norm = match &src.normal {
        Some((_, nt)) => {
            let n = nt.sample_rgba(u, v, wrap_u);
            let nx = (n[0] / 127.5 - 1.0) as f64;
            let ny = (n[1] / 127.5 - 1.0) as f64;
            let nz = (n[2] / 127.5 - 1.0).max(0.05);
            let wx = (nx * src_u[0] + ny * src_v[0]) as f32;
            let wz = (nx * src_u[1] + ny * src_v[1]) as f32;
            [wx, wz, nz]
        }
        None => [0.0, 0.0, 1.0],
    };
    let spec = match &src.specular {
        Some((_, st)) => {
            let s = st.sample_rgba(u, v, wrap_u);
            [s[0], s[1], s[2]]
        }
        None => spec_fallback,
    };
    Sample { rgb: [c[0], c[1], c[2]], alpha: c[3] / 255.0, norm, spec }
}

/// Deterministic 2D integer hash returning `[0, 1)` floats.
fn hash2(ix: i32, iz: i32, seed: u64) -> [f64; 3] {
    let mut h = (ix as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (iz as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9) ^ seed.wrapping_mul(0x94d0_49bb_1331_11eb);
    let mut next = || {
        h ^= h >> 30;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 27;
        h = h.wrapping_mul(0x94d0_49bb_1331_11eb);
        h ^= h >> 31;
        ((h >> 11) as f64) * (1.0 / ((1u64 << 53) as f64))
    };
    [next(), next(), next()]
}

/// Isotropic, seamless base paving synthesised from the clean carriageway bands of a road
/// texture using triangle-lattice (hex) stochastic patch blending.
///
/// Unlike copying a narrow 10% strip side-by-side, this draws from the full unlined asphalt
/// area (both lanes `0.18..0.43` and `0.57..0.82`, or `0.18..0.82` on unlined roads), rotates
/// patches by 90-degree increments (with matching normal rotation), and blends with contrast-
/// preserving weights so grain and micro-cracks stay crisp with zero stripes or spots.
struct StochasticPaving {
    src: Source,
    width: f64,
    period: f64,
    /// Clean `(u_min, u_max)` bands free of centre markings and shoulders.
    bands: [(f64, f64); 2],
    /// Mean colour of the whole asphalt carriageway, `0..255`.
    road_mean: [f32; 3],
    /// Gentle column gain per texel across `u` to even out wheel ruts without washing out detail.
    col_gain: Vec<[f32; 3]>,
    /// Mean specular fallback.
    spec_mean: [f32; 3],
    /// Material lighting compensation so paving matches the arm's `.rvmat` inside the junction.
    shade: ShadeMatch,
    /// Triangle-lattice cell size in metres.
    cell: f64,
    seed: u64,
}

impl StochasticPaving {
    fn new(src: Source, width: f64, period: f64, seed: u64, shade: ShadeMatch) -> Self {
        let t = &src.colour;
        // Always draw base paving from the two clean lane bands on either side of the centre line,
        // avoiding both outer edge lines/shoulders and any dashed/solid centre markings (even short
        // dashes whose column average barely shifts overall luminance, as on `asf1_dashedline`).
        let bands = [(0.19, 0.43), (0.57, 0.81)];
        let m0 = t.mean(bands[0].0, bands[0].1);
        let m1 = t.mean(bands[1].0, bands[1].1);
        let road_mean = [((m0[0] + m1[0]) * 0.5) as f32, ((m0[1] + m1[1]) * 0.5) as f32, ((m0[2] + m1[2]) * 0.5) as f32];
        // Smooth column mean across the texture to gently remove persistent dark wheel ruts
        // while keeping fine cracks and aggregate intact.
        let mut raw_col = vec![[0.0f64; 3]; t.w];
        let mut n_rows = 0.0f64;
        for y in (0..t.h).step_by(4) {
            for x in 0..t.w {
                let i = (y * t.w + x) * 4;
                for k in 0..3 {
                    raw_col[x][k] += t.rgba[i + k] as f64;
                }
            }
            n_rows += 1.0;
        }
        for c in &mut raw_col {
            for k in 0..3 {
                c[k] /= n_rows.max(1.0);
            }
        }
        let rad = (t.w / 64).max(2);
        let col_gain = (0..t.w)
            .map(|x| {
                let mut sm = [0.0; 3];
                let lo = x.saturating_sub(rad);
                let hi = (x + rad).min(t.w - 1);
                let cnt = (hi - lo + 1) as f64;
                for i in lo..=hi {
                    for k in 0..3 {
                        sm[k] += raw_col[i][k];
                    }
                }
                std::array::from_fn(|k| {
                    let ratio = (road_mean[k] as f64 / (sm[k] / cnt).max(1.0)).clamp(0.70, 1.40);
                    // Remove persistent directional wheel ruts while keeping fine aggregate intact.
                    (1.0 + (ratio - 1.0) * 0.85) as f32
                })
            })
            .collect();
        let spec_mean = src.specular.as_ref().map_or([128.0, 20.0, 40.0], |(_, s)| s.mean(0.2, 0.8).map(|v| v as f32));
        let band_m = (bands[0].1 - bands[0].0) * width;
        let cell = band_m.clamp(1.8, 3.2);
        StochasticPaving { src, width, period, bands, road_mean, col_gain, spec_mean, shade, cell, seed }
    }

    /// Samples one stochastic tile centred at lattice vertex `(vx, vz)` at world point `p`.
    fn sample_vertex(&self, vx: i32, vz: i32, p: P) -> Sample {
        let h = hash2(vx, vz, self.seed);
        let band_idx = if h[0] < 0.5 { 0 } else { 1 };
        let (u0, u1) = self.bands[band_idx];
        let bw = u1 - u0;
        // Continuous random rotation in `[0, 2*pi)` (with matching 2D normal-map rotation) so
        // directional road textures never form vertical/horizontal stripes at any junction angle.
        let angle = h[1] * std::f64::consts::TAU;
        let (sn, cs) = angle.sin_cos();
        let (su, sv): (P, P) = ([cs, sn], [-sn, cs]);
        let dx = dot(p, su);
        let dz = dot(p, sv);
        // Mirror-fold smoothly inside `[u0, u1]` so we never hit the centre line or shoulder.
        let u_raw = (dx / self.width + h[0] * 3.7).rem_euclid(2.0 * bw);
        let u_in_band = if u_raw > bw { 2.0 * bw - u_raw } else { u_raw };
        let flip_u = u_raw > bw;
        let u = u0 + u_in_band;
        let v = (dz / self.period + h[2]).rem_euclid(1.0);
        let eff_u = if flip_u { mul(su, -1.0) } else { su };
        let mut s = sample_source(&self.src, u, v, false, eff_u, sv, self.spec_mean);
        let col = ((u * self.src.colour.w as f64) as usize).min(self.col_gain.len() - 1);
        let g = self.col_gain[col];
        for k in 0..3 {
            s.rgb[k] = (s.rgb[k] * g[k]).clamp(0.0, 255.0);
        }
        s.alpha = 1.0;
        s
    }

    /// Evaluates seamless isotropic paving at world point `p`, modulated by subtle large-scale
    /// weathering `macro_shade` (typically around `0.95..1.05`).
    fn sample(&self, p: P, macro_shade: f32) -> Sample {
        // Skew world coordinates onto an equilateral triangle grid (Deliot & Heitz hex-tiling).
        let x = p[0] / self.cell;
        let z = p[1] / self.cell;
        let sx = x - z * (1.0 / 3.0f64.sqrt());
        let sz = z * (2.0 / 3.0f64.sqrt());
        let ix = sx.floor() as i32;
        let iz = sz.floor() as i32;
        let fx = sx - ix as f64;
        let fz = sz - iz as f64;
        let (v0, v1, v2, w0, w1, w2) = if fx + fz <= 1.0 {
            ((ix, iz), (ix + 1, iz), (ix, iz + 1), 1.0 - fx - fz, fx, fz)
        } else {
            ((ix + 1, iz + 1), (ix + 1, iz), (ix, iz + 1), fx + fz - 1.0, 1.0 - fz, 1.0 - fx)
        };
        let s0 = self.sample_vertex(v0.0, v0.1, p);
        let s1 = self.sample_vertex(v1.0, v1.1, p);
        let s2 = self.sample_vertex(v2.0, v2.1, p);

        // Contrast-preserving weights: slightly favour higher-weight & micro-contrast peaks so
        // overlapping patches don't blur out the asphalt aggregate.
        let mut wt = [
            (w0.max(0.0) as f32).powf(1.6) * (0.55 + 0.45 * s0.luma()),
            (w1.max(0.0) as f32).powf(1.6) * (0.55 + 0.45 * s1.luma()),
            (w2.max(0.0) as f32).powf(1.6) * (0.55 + 0.45 * s2.luma()),
        ];
        let wsum = (wt[0] + wt[1] + wt[2]).max(1e-6);
        for w in &mut wt {
            *w /= wsum;
        }
        let samples = [s0, s1, s2];
        // Preserve local texture roughness (variance preservation).
        let rough = (wt[0] * wt[0] + wt[1] * wt[1] + wt[2] * wt[2]).sqrt().max(0.62);
        let gain = (1.0 / rough).min(1.45);
        let mut rgb = [0.0f32; 3];
        let mut norm = [0.0f32; 3];
        let mut spec = [0.0f32; 3];
        for (i, s) in samples.iter().enumerate() {
            let w = wt[i];
            for k in 0..3 {
                rgb[k] += w * (s.rgb[k] - self.road_mean[k]);
                norm[k] += w * s.norm[k];
                spec[k] += w * s.spec[k];
            }
        }
        for k in 0..3 {
            rgb[k] = ((self.road_mean[k] + rgb[k] * gain) * macro_shade).clamp(0.0, 255.0);
        }
        // Keep normal length realistic after blending, and match arm's `.rvmat` lighting.
        norm[0] *= gain;
        norm[1] *= gain;
        self.shade.apply(Sample { rgb, alpha: 1.0, norm, spec })
    }
}

/// One sampled curve point of an incoming road arm.
struct CurveSample {
    pos: P,
    dir: P,
    /// Distance from the junction centre along the arm (`0` at centre, `cut_dist` at cut).
    s: f64,
    v: f64,
}

/// Replaces a scalar or array assignment in a `.rvmat` text (case-insensitive key).
fn replace_rvmat_prop(text: &str, key: &str, replacement: &str) -> String {
    let lower = text.to_ascii_lowercase();
    let needle = key.to_ascii_lowercase();
    let Some(pos) = lower.find(&needle) else { return text.to_string() };
    let rest = &text[pos..];
    let Some(semi) = rest.find(';') else { return text.to_string() };
    format!("{}{}{}", &text[..pos], replacement, &rest[semi + 1..])
}

/// Per-arm shading adjustment so every arm matches its own `.rvmat` diffuse, specular and gloss
/// inside the junction's shared `.rvmat`.
#[derive(Clone, Copy)]
struct ShadeMatch {
    /// sRGB colour multiplier compensating for differing `diffuse[]` between arms.
    rgb: [f32; 3],
    /// Multiplier for SMDI green (specular strength) relative to the junction's max specular.
    spec_g: f32,
    /// Multiplier for SMDI blue (smoothness/gloss) relative to the junction's max specularPower.
    spec_b: f32,
}

impl ShadeMatch {
    fn for_source(src: &Source, out_diffuse: [f32; 3], out_spec: f32, out_power: f32) -> Self {
        let rgb = std::array::from_fn(|k| {
            let ratio = (src.diffuse[k] / out_diffuse[k].max(0.05)).clamp(0.4, 2.0);
            ratio.powf(1.0 / 2.2)
        });
        let arm_spec = (src.specular_rgb[0] + src.specular_rgb[1] + src.specular_rgb[2]) / 3.0;
        let spec_g = (arm_spec / out_spec.max(1e-3)).clamp(0.0, 1.0);
        let spec_b = (src.specular_power / out_power.max(1.0)).clamp(0.0, 1.0);
        ShadeMatch { rgb, spec_g, spec_b }
    }

    fn apply(&self, mut s: Sample) -> Sample {
        for k in 0..3 {
            s.rgb[k] = (s.rgb[k] * self.rgb[k]).clamp(0.0, 255.0);
        }
        s.spec[1] = (s.spec[1] * self.spec_g).clamp(0.0, 255.0);
        s.spec[2] = (s.spec[2] * self.spec_b).clamp(0.0, 255.0);
        s
    }
}

/// Precomputed data for one arm of a junction.
struct ArmEval {
    width: f64,
    half: f64,
    is_paved: bool,
    /// True for tracks like `mud` or `path` whose centre strip is semi-transparent (grass grows
    /// between the ruts), so alpha should fade seamlessly from the road cut rather than snapping
    /// to opaque at the cut line.
    has_grass_center: bool,
    in_pair: bool,
    same_tex_as_main: bool,
    u_flip: bool,
    cut_dist: f64,
    join_dist: f64,
    corners_from: f64,
    cut_a: P,
    cut_b: P,
    cut_out: P,
    /// Samples along the arm from `-main_width` up to `cut_dist + 1.0`, evenly spaced.
    samples: Vec<CurveSample>,
    /// Index into `BakedContext::pavings`.
    paving_idx: usize,
    src: Source,
    shade: ShadeMatch,
    spec_mean: [f32; 3],
    /// Texture `v` and rate for outer edge evaluation.
    v_cut: f64,
    v_per_out: f64,
    u_axis: P,
    out: P,
    center: P,
}

type ArmProj = (f64, f64, P, f64, P, P);

impl ArmEval {
    /// Projects world point `p` onto this arm's extended centreline using a two-level coarse/fine
    /// search. Returns `(s_from_center, signed_across_left, tangent_out_dir, v_tex, u_axis, v_axis)`.
    fn project(&self, p: P) -> ArmProj {
        let n = self.samples.len();
        let last = n.saturating_sub(1);
        // Coarse pass: step by 4 to find the neighbourhood quickly.
        let mut coarse_i = 0usize;
        let mut coarse_d2 = f64::MAX;
        let mut i = 0usize;
        while i < n {
            let d = sub(p, self.samples[i].pos);
            let d2 = dot(d, d);
            if d2 < coarse_d2 {
                coarse_d2 = d2;
                coarse_i = i;
            }
            i += 4;
        }
        if last % 4 != 0 {
            let d = sub(p, self.samples[last].pos);
            let d2 = dot(d, d);
            if d2 < coarse_d2 {
                coarse_i = last;
            }
        }
        let lo = coarse_i.saturating_sub(4);
        let hi = (coarse_i + 4).min(last);
        let mut best_d2 = f64::MAX;
        let mut best_i = lo;
        let mut best_t = 0.0f64;
        for idx in lo..hi {
            let a = self.samples[idx].pos;
            let b = self.samples[idx + 1].pos;
            let ab = sub(b, a);
            let ab2 = dot(ab, ab).max(1e-12);
            let t = (dot(sub(p, a), ab) / ab2).clamp(0.0, 1.0);
            let q = add(a, mul(ab, t));
            let d = sub(p, q);
            let d2 = dot(d, d);
            if d2 < best_d2 {
                best_d2 = d2;
                best_i = idx;
                best_t = t;
            }
        }
        let sa = &self.samples[best_i];
        let sb = &self.samples[(best_i + 1).min(last)];
        let q = add(sa.pos, mul(sub(sb.pos, sa.pos), best_t));
        let dir = unit(add(mul(sa.dir, 1.0 - best_t), mul(sb.dir, best_t)));
        let s = sa.s + (sb.s - sa.s) * best_t;
        let v = sa.v + (sb.v - sa.v) * best_t;
        let l = left(dir);
        let across_left = dot(sub(p, q), l);
        let v_sign = if self.v_per_out >= 0.0 { 1.0 } else { -1.0 };
        let v_axis = mul(dir, v_sign);
        let u_axis = if dot(l, self.u_axis) >= 0.0 { l } else { mul(l, -1.0) };
        (s, across_left, dir, v, u_axis, v_axis)
    }

    /// Texture `u` (0..1) corresponding to `across_left` (distance to the left of `out`).
    fn u_of(&self, across_left: f64) -> f64 {
        let sign = if dot(left(self.out), self.u_axis) >= 0.0 { 1.0 } else { -1.0 };
        0.5 + sign * across_left / self.width
    }

    /// Samples this arm's original road texture at `(u_road, v_road)` with rotated normal map
    /// and material-matched diffuse/specular/gloss.
    fn sample_road(&self, u_road: f64, v_road: f64, u_axis: P, v_axis: P) -> Sample {
        self.shade.apply(sample_source(&self.src, u_road, v_road, false, u_axis, v_axis, self.spec_mean))
    }
}

/// One segment of an outer boundary chain.
struct EdgeSeg {
    a: P,
    b: P,
    in_a: P,
    in_b: P,
    len: f64,
    s0: f64,
    bbox: [f64; 4],
}

/// One continuous outer boundary stretch running anticlockwise from the left edge of `arm_a`'s
/// cut to the right edge of `arm_b`'s cut.
struct EdgeChain {
    arm_a: usize,
    arm_b: usize,
    /// `(outer_u, v_start, v_rate_per_m)` along the chain from `arm_a`.
    edge_a: (f64, f64, f64),
    /// `(outer_u, v_end, v_rate_per_m)` along the chain at `arm_b`.
    edge_b: (f64, f64, f64),
    total_len: f64,
    has_corner: bool,
    corner_s: (f64, f64),
    segs: Vec<EdgeSeg>,
    bbox: [f64; 4],
}

impl EdgeChain {
    /// Nearest point on this chain to `p`: `(dist, s_along, inward_normal)`.
    ///
    /// Uses each segment's smooth vertex-normal strip (`in_a`..`in_b`) to parameterise `s_along`
    /// continuously around convex inner arcs instead of clamping to a constant `s` inside every
    /// vertex Voronoi wedge (which otherwise smears radial stripes along curved shoulders).
    fn nearest(&self, p: P) -> (f64, f64, P) {
        let mut best_d2 = f64::MAX;
        let mut best_in_strip = false;
        let mut best_s = 0.0;
        let mut best_in = [0.0, 1.0];
        for seg in &self.segs {
            let dx = if p[0] < seg.bbox[0] { seg.bbox[0] - p[0] } else if p[0] > seg.bbox[1] { p[0] - seg.bbox[1] } else { 0.0 };
            let dz = if p[1] < seg.bbox[2] { seg.bbox[2] - p[1] } else if p[1] > seg.bbox[3] { p[1] - seg.bbox[3] } else { 0.0 };
            if dx * dx + dz * dz > best_d2 + 1e-12 {
                continue;
            }
            let ab = sub(seg.b, seg.a);
            let t_euc = (dot(sub(p, seg.a), ab) / (seg.len * seg.len).max(1e-12)).clamp(0.0, 1.0);
            let q = add(seg.a, mul(ab, t_euc));
            let d = sub(p, q);
            let d2 = dot(d, d);
            // Tangents perpendicular to the smooth averaged vertex normals: `edge_in = left(dir)`,
            // so `dir = [edge_in.y, -edge_in.x]`.
            let tan_a = [seg.in_a[1], -seg.in_a[0]];
            let tan_b = [seg.in_b[1], -seg.in_b[0]];
            let da = dot(sub(p, seg.a), tan_a);
            let db = -dot(sub(p, seg.b), tan_b);
            let in_strip = da >= 0.0 && db >= 0.0 && (da + db) > 1e-12;
            let better = d2 < best_d2 - 1e-12 || ((d2 - best_d2).abs() <= 1e-12 && in_strip && !best_in_strip);
            if better {
                best_d2 = d2;
                best_in_strip = in_strip;
                let t = if in_strip { (da / (da + db)).clamp(0.0, 1.0) } else { t_euc };
                best_s = seg.s0 + seg.len * t;
                best_in = unit(add(mul(seg.in_a, 1.0 - t), mul(seg.in_b, t)));
            }
        }
        (best_d2.sqrt(), best_s, best_in)
    }
}

/// Complete world-space baking context for one junction.
struct BakedContext {
    outline: Vec<P>,
    axis_u: P,
    axis_v: P,
    box_origin: P,
    span_u: f64,
    span_v: f64,
    main_idx: usize,
    through_idx: Option<usize>,
    out_specular: f32,
    out_specular_power: f32,
    arms: Vec<ArmEval>,
    pavings: Vec<StochasticPaving>,
    chains: Vec<EdgeChain>,
    noise: Perlin,
    detail_noise: Perlin,
}

impl BakedContext {
    fn inside_outline(&self, p: P) -> bool {
        let poly = &self.outline;
        let n = poly.len();
        let mut inside = false;
        for k in 0..n {
            let (u, v) = (poly[k], poly[(k + 1) % n]);
            if (u[1] > p[1]) != (v[1] > p[1]) && p[0] < u[0] + (v[0] - u[0]) * (p[1] - u[1]) / (v[1] - u[1]) {
                inside = !inside;
            }
        }
        inside
    }

    /// Nearest outer-edge chain to `p`: `(chain_idx, dist, s_along, inward_normal)`.
    fn nearest_edge(&self, p: P) -> (usize, f64, f64, P) {
        let mut best = (0usize, f64::MAX, 0.0, [0.0, 1.0]);
        for (ci, ch) in self.chains.iter().enumerate() {
            let dx = if p[0] < ch.bbox[0] { ch.bbox[0] - p[0] } else if p[0] > ch.bbox[1] { p[0] - ch.bbox[1] } else { 0.0 };
            let dz = if p[1] < ch.bbox[2] { ch.bbox[2] - p[1] } else if p[1] > ch.bbox[3] { p[1] - ch.bbox[3] } else { 0.0 };
            if dx * dx + dz * dz >= best.1 * best.1 {
                continue;
            }
            let (d, s, inw) = ch.nearest(p);
            if d < best.1 {
                best = (ci, d, s, inw);
            }
        }
        best
    }

    /// If `p` sits in the small mipmap bleed margin just beyond a road cut, returns that arm index.
    fn beyond_cut(&self, p: P) -> Option<usize> {
        for (k, a) in self.arms.iter().enumerate() {
            let ab = sub(a.cut_b, a.cut_a);
            let ab2 = dot(ab, ab).max(1e-12);
            let t = dot(sub(p, a.cut_a), ab) / ab2;
            if !(-0.08..=1.08).contains(&t) {
                continue;
            }
            let q = add(a.cut_a, mul(ab, t.clamp(0.0, 1.0)));
            let out_d = dot(sub(p, q), a.cut_out);
            if (0.0..=0.8).contains(&out_d) {
                return Some(k);
            }
        }
        None
    }

    /// Evaluates the full composite surface `(rgb, alpha, world_normal, specular)` at world point `p`.
    fn eval_surface(&self, p: P) -> Sample {
        // 0. If `p` is just beyond a road cut (mipmap bleed margin), sample that road verbatim so
        // bilinear filtering and mipmaps along the cut seam never pull dark or transparent pixels.
        let inside = self.inside_outline(p);
        if !inside {
            if let Some(k) = self.beyond_cut(p) {
                let a = &self.arms[k];
                let (_, across_left, _, v, u_axis, v_axis) = a.project(p);
                let u = a.u_of(across_left);
                return a.sample_road(u, v, u_axis, v_axis);
            }
        }

        // Nearest outer boundary chain (gives `d_edge` for both edge band and main-edge fade).
        let (chain_idx, d_edge_raw, s_along, edge_in) = self.nearest_edge(p);
        let ch = &self.chains[chain_idx];

        // Fast early-out for pixels far outside the junction polygon (beyond a 0.6 m bleed margin
        // for bilinear filtering and mipmaps): skips all Perlin fBM octaves and edge sampling, and
        // produces uniform zero-entropy corners that compress tightly with LZO1X in PAA.
        if !inside {
            if d_edge_raw > 0.6 {
                return Sample { rgb: [0.0, 0.0, 0.0], alpha: 0.0, norm: [0.0, 0.0, 1.0], spec: [1.0, 0.0, 0.0] };
            }
            let (wx, wz) = (p[0] as f32, p[1] as f32);
            let n_med = self.noise.fbm(wx * 0.55 + 17.3, wz * 0.55 - 9.1, 3, 0.5, 2.0) as f64;
            let n_fine = self.detail_noise.fbm(wx * 2.8 - 5.2, wz * 2.8 + 11.7, 3, 0.55, 2.0) as f64;
            let mut edge_s = self.eval_edge(ch, 0.0, s_along, edge_in, n_med, n_fine);
            edge_s.alpha = 0.0;
            return edge_s;
        }

        // Noise helpers (world-space, consistent across colour/normal/specular).
        let (wx, wz) = (p[0] as f32, p[1] as f32);
        let n_macro = self.noise.fbm(wx * 0.12, wz * 0.12, 3, 0.5, 2.0);
        let n_med = self.noise.fbm(wx * 0.55 + 17.3, wz * 0.55 - 9.1, 3, 0.5, 2.0) as f64;
        let n_fine = self.detail_noise.fbm(wx * 2.8 - 5.2, wz * 2.8 + 11.7, 3, 0.55, 2.0) as f64;
        let n_grit = self.detail_noise.fbm(wx * 12.0 + 3.1, wz * 12.0 - 7.4, 2, 0.5, 2.0) as f64;
        let macro_shade = 1.0 + n_macro * 0.045;

        // Project `p` onto each arm once (stack-allocated for typical junctions <= 8 arms).
        let mut projs_stack: [ArmProj; 8] = [(0.0, 0.0, [1.0, 0.0], 0.0, [1.0, 0.0], [0.0, 1.0]); 8];
        let projs_heap: Vec<ArmProj>;
        let projs: &[ArmProj] = if self.arms.len() <= 8 {
            for (i, a) in self.arms.iter().enumerate() {
                projs_stack[i] = a.project(p);
            }
            &projs_stack[..self.arms.len()]
        } else {
            projs_heap = self.arms.iter().map(|a| a.project(p)).collect();
            &projs_heap
        };

        let main_arm = &self.arms[self.main_idx];

        // 1. Base seamless isotropic paving of the main road.
        let mut cur = self.pavings[main_arm.paving_idx].sample(p, macro_shade);

        // 2. If there is a through-road pair, lay its continuous carriageway through the junction.
        let mut through_dist = f64::MAX;
        let mut through_signed_across = 0.0f64;
        let mut through_half = main_arm.half;
        if let Some(t_idx) = self.through_idx {
            let p0 = projs[self.main_idx];
            let p1 = projs[t_idx];
            let pick0 = match (p0.0 >= -0.05, p1.0 >= -0.05) {
                (true, false) => true,
                (false, true) => false,
                _ => p0.1.abs() <= p1.1.abs(),
            };
            let (k, (_s, across_left, _dir, v, u_axis, v_axis)) = if pick0 { (self.main_idx, p0) } else { (t_idx, p1) };
            let a = &self.arms[k];
            through_dist = across_left.abs();
            through_signed_across = if pick0 { across_left } else { -across_left };
            through_half = a.half;
            if through_dist <= a.half + 0.25 {
                let u_road = a.u_of(across_left);
                let dist_in = a.half - through_dist;
                // Keep full carriageway inside `EDGE * width`, and keep the edge band only where
                // it still follows the outer boundary (no side road opening there).
                let inner_w = smoothstep(a.width * PLAIN.0, a.width * (EDGE + 0.04), dist_in + n_med * 0.25);
                let near_own_edge = 1.0 - smoothstep(a.width * (EDGE * 0.85), a.width * (EDGE * 1.45), d_edge_raw + n_med * 0.35);
                let edge_keep = smoothstep(a.width * (PAVED - 0.02), a.width * (PLAIN.0 + 0.02), dist_in) * near_own_edge;
                let w = inner_w.max(edge_keep).clamp(0.0, 1.0) as f32;
                if w > 1e-4 {
                    let road_s = a.sample_road(u_road, v, u_axis, v_axis);
                    cur = Sample::lerp(cur, road_s, w);
                }
            }
        }

        // Tracks semi-transparent grass-centre tracks (e.g. `mud`) near their cut so grass fades
        // organically before the asphalt instead of snapping at the cut line.
        let mut grass_center_alpha: f32 = 1.0;

        // 3. Incoming side arms (or all arms when there is no through road, e.g. Y junctions).
        // Process same-material arms first, then different-paving arms, then unpaved arms on top.
        for pass in 0..3 {
            for (k, a) in self.arms.iter().enumerate() {
                if a.in_pair {
                    continue;
                }
                let arm_pass = if a.same_tex_as_main {
                    0
                } else if a.is_paved {
                    1
                } else {
                    2
                };
                if arm_pass != pass {
                    continue;
                }

                let (s, across_left, _dir, v, u_axis, v_axis) = projs[k];
                let abs_across = across_left.abs();
                let u_road = a.u_of(across_left);

                if arm_pass == 0 {
                    // Same road family as main (e.g. asf2 into asf2, or Y of asf2).
                    if abs_across > a.half + 0.1 || s < -1.0 {
                        continue;
                    }
                    let (fade_end, fade_start) = if self.through_idx.is_some() {
                        let main_inner = through_half * (1.0 - 2.0 * PLAIN.0);
                        let end = a.join_dist.max(main_inner + 0.2);
                        (end, (end + 2.4).min(a.cut_dist - 0.15))
                    } else {
                        let start = a.corners_from.min(a.cut_dist - 0.3).max(2.5);
                        let end = (start - 3.6).max(0.8);
                        (end, start)
                    };
                    let along_w = smoothstep(fade_end, fade_start.max(fade_end + 0.4), s + n_med * 0.65 + n_fine * 0.22);
                    let near_cut = smoothstep(a.cut_dist - 2.2, a.cut_dist - 0.2, s);
                    let dist_in = a.half - abs_across;
                    let side_w = smoothstep(a.width * (PLAIN.0 - 0.02), a.width * (EDGE + 0.05), dist_in + n_med * 0.25).max(near_cut);
                    let w = (along_w * side_w).clamp(0.0, 1.0) as f32;
                    if w > 1e-4 {
                        let road_s = a.sample_road(u_road, v, u_axis, v_axis);
                        cur = Sample::lerp(cur, road_s, w);
                    }
                } else if arm_pass == 1 {
                    // Different paved road type (e.g. asf3 into asf1, city into asf2):
                    // Carry the side road's own texture and seamless isotropic paving across its
                    // entire entrance flare (even wide acute corners) right up to the main
                    // carriageway edge, with a clean worn asphalt seam along the main road's edge.
                    let arm_side = if dot(left(main_arm.out), a.out) >= 0.0 { 1.0 } else { -1.0 };
                    let main_edge_dist = if self.through_idx.is_some() {
                        through_signed_across * arm_side - through_half * (1.0 - 2.0 * PLAIN.0)
                    } else {
                        s - 1.5
                    };
                    if main_edge_dist < -0.6 || (self.through_idx.is_none() && s < -1.0) {
                        continue;
                    }
                    // When multiple side arms enter on the same side of the main road, softly
                    // partition territory to the nearest side arm.
                    let mut own_w = 1.0f64;
                    for (ok, oa) in self.arms.iter().enumerate() {
                        if ok == k || oa.in_pair {
                            continue;
                        }
                        if self.through_idx.is_some() {
                            let oa_side = if dot(left(main_arm.out), oa.out) >= 0.0 { 1.0 } else { -1.0 };
                            if oa_side != arm_side {
                                continue;
                            }
                        }
                        let (os, oac, ..) = projs[ok];
                        // Signed margin by which `p` is closer to `a` than to `oa`.
                        let da = abs_across + (-s).max(0.0);
                        let do_ = oac.abs() + (-os).max(0.0);
                        own_w *= smoothstep(-0.8, 0.8, do_ - da + n_med * 0.35);
                    }
                    if own_w <= 1e-4 {
                        continue;
                    }
                    let seam_noise = n_med * 0.22 + n_fine * 0.14 + n_grit * 0.05;
                    let seam_w = smoothstep(-0.20, 0.38, main_edge_dist + seam_noise);
                    let area_w = (seam_w * own_w).clamp(0.0, 1.0) as f32;
                    if area_w > 1e-4 {
                        // Isotropic paving of this side road fills the entire rounded entrance
                        // apron smoothly (360-deg stochastic patches, zero directional stripes),
                        // while the arm's actual road texture runs continuously along its lane.
                        let mut arm_surf = self.pavings[a.paving_idx].sample(p, macro_shade);
                        if abs_across <= a.half + 0.1 {
                            let near_cut = smoothstep(a.cut_dist - 2.4, a.cut_dist - 0.15, s);
                            let dist_in = a.half - abs_across;
                            let strip_w = smoothstep(a.width * (PLAIN.0 - 0.02), a.width * (EDGE + 0.05), dist_in + n_med * 0.25).max(near_cut) as f32;
                            if strip_w > 1e-4 {
                                let road_s = a.sample_road(u_road, v, u_axis, v_axis);
                                arm_surf = Sample::lerp(arm_surf, road_s, strip_w);
                            }
                        }
                        let seam_line = (1.0 - ((main_edge_dist + seam_noise - 0.08).abs() / 0.15).clamp(0.0, 1.0)) as f32;
                        let seam_darken = 1.0 - 0.08 * seam_line * own_w as f32;
                        cur = Sample::lerp(cur, arm_surf, area_w);
                        for c in 0..3 {
                            cur.rgb[c] = (cur.rgb[c] * seam_darken).clamp(0.0, 255.0);
                        }
                    }
                } else {
                    // Unpaved road (gravel, dirt, mud) meeting asphalt:
                    // Organic height-modulated gravel/dust spill onto the asphalt edge with
                    // stronger persistence along the two wheel-track lanes and soft shoulder fade.
                    if s < a.join_dist - 3.0 || abs_across > a.half + 2.4 {
                        continue;
                    }
                    let main_edge_dist = if self.through_idx.is_some() {
                        through_dist - through_half * (1.0 - 2.0 * PLAIN.0)
                    } else {
                        s - 1.5
                    };
                    let track_l = (-((u_road - 0.28) / 0.14).powi(2)).exp();
                    let track_r = (-((u_road - 0.72) / 0.14).powi(2)).exp();
                    let wheel_boost = (track_l + track_r).min(1.0) * 0.75;

                    let road_s = a.sample_road(u_road.clamp(0.0, 1.0), v, u_axis, v_axis);
                    let pebble_h = road_s.luma() as f64 * 0.45 + n_fine * 0.35 + n_grit * 0.30;
                    let spill_d = main_edge_dist + wheel_boost + n_med * 0.65;
                    let along_base = smoothstep(-0.85, 2.2, spill_d);
                    let height_mask = smoothstep(0.18, 0.82, along_base + (pebble_h - 0.22) * (1.0 - (2.0 * along_base - 1.0).abs()));

                    // Near the cut keep full width; as the track enters the wider asphalt apron,
                    // soften its side edges cleanly so no straight dark side stripe cuts into the corner.
                    let near_cut = smoothstep(a.cut_dist - 1.8, a.cut_dist - 0.15, s);
                    let in_apron = 1.0 - smoothstep(a.corners_from - 2.5, a.corners_from + 0.5, s);
                    let dist_in = a.half - abs_across;
                    let side_margin = a.width * (0.14 + 0.14 * in_apron);
                    let shoulder_fade = smoothstep(-0.2, side_margin, dist_in + n_fine * 0.30 + n_med * 0.35).max(near_cut);
                    let w = (height_mask * shoulder_fade).clamp(0.0, 1.0) as f32;
                    if w > 1e-4 {
                        // Replace dark outer shoulder strip with clean gravel grain inside the apron.
                        let src_s = if abs_across <= a.half * (1.0 - 2.0 * EDGE) {
                            road_s
                        } else {
                            let paved_s = self.pavings[a.paving_idx].sample(p, macro_shade);
                            let t_sh = smoothstep(a.half * (1.0 - 2.0 * EDGE), a.half * (1.0 - 2.0 * PAVED), abs_across) as f32;
                            Sample::lerp(road_s, paved_s, t_sh * (1.0 - near_cut as f32))
                        };
                        cur = Sample::lerp(cur, src_s, w);
                    }
                    // For grass-centre tracks (`mud`, `path`), preserve natural centre-strip
                    // transparency near the cut and close it smoothly into the asphalt apron.
                    if a.has_grass_center && abs_across <= a.half {
                        let grass_zone = smoothstep(a.join_dist + 1.5, a.cut_dist - 0.2, s + n_med * 0.6);
                        if grass_zone > 1e-3 {
                            let ga = 1.0 - (1.0 - road_s.alpha) * (grass_zone as f32);
                            grass_center_alpha = grass_center_alpha.min(ga);
                        }
                    }
                }
            }
        }

        // 4. Unified outer-edge SDF band along the entire junction perimeter.
        let w_a = self.arms[ch.arm_a].width;
        let w_b = self.arms[ch.arm_b].width;
        let t_chain = (s_along / ch.total_len.max(0.01)).clamp(0.0, 1.0);
        let edge_blend = self.chain_blend(ch, s_along, t_chain, n_med);
        let local_w = w_a + (w_b - w_a) * edge_blend;
        let max_reach = local_w * (EDGE + 0.02);

        if d_edge_raw < max_reach {
            let edge_s = self.eval_edge(ch, d_edge_raw, s_along, edge_in, n_med, n_fine);
            let inner_t = smoothstep(local_w * (PLAIN.0 - 0.01), local_w * (EDGE + 0.01), d_edge_raw + n_fine * 0.14) as f32;
            let mut out = Sample::lerp(edge_s, cur, inner_t);
            let solid_t = smoothstep(local_w * (PAVED - 0.01), local_w * (PLAIN.0 - 0.01), d_edge_raw) as f32;
            out.alpha = (edge_s.alpha.max(solid_t) * grass_center_alpha).clamp(0.0, 1.0);
            out
        } else {
            cur.alpha = grass_center_alpha.clamp(0.0, 1.0);
            cur
        }
    }

    /// Computes the blend parameter `0..1` along an outer edge chain from `arm_a` to `arm_b`.
    fn chain_blend(&self, ch: &EdgeChain, s_along: f64, t_chain: f64, n_med: f64) -> f64 {
        let a = &self.arms[ch.arm_a];
        let b = &self.arms[ch.arm_b];
        // Stay locked to exact arm phase near either cut for a 100% invisible join.
        if s_along < 0.35 {
            return 0.0;
        }
        if ch.total_len - s_along < 0.35 {
            return 1.0;
        }
        if ch.has_corner && ch.corner_s.1 > ch.corner_s.0 + 0.2 {
            let tc = ((s_along - ch.corner_s.0) / (ch.corner_s.1 - ch.corner_s.0)).clamp(0.0, 1.0);
            if a.is_paved && !b.is_paved {
                // Paved main road turning into gravel/mud: keep paved curb through the first half
                // of the corner, then transition organically into the gravel edge.
                smoothstep(0.35, 0.88, tc + n_med * 0.10)
            } else if !a.is_paved && b.is_paved {
                smoothstep(0.12, 0.65, tc + n_med * 0.10)
            } else if a.in_pair && !b.in_pair && a.src.name != b.src.name {
                // Main road turning into a different paved side road: transition the outer edge
                // early round the corner so the flare carries the side road's own edge cleanly.
                smoothstep(0.08, 0.45, tc + n_med * 0.08)
            } else if !a.in_pair && b.in_pair && a.src.name != b.src.name {
                smoothstep(0.55, 0.92, tc + n_med * 0.08)
            } else {
                smoothstep(0.20, 0.80, tc + n_med * 0.10)
            }
        } else {
            smoothstep(0.25, 0.75, t_chain + n_med * 0.08)
        }
    }

    /// Evaluates the outer road shoulder/edge sample along chain `ch` at inward distance `d_edge`.
    fn eval_edge(&self, ch: &EdgeChain, d_edge: f64, s_along: f64, edge_in: P, n_med: f64, n_fine: f64) -> Sample {
        let a = &self.arms[ch.arm_a];
        let b = &self.arms[ch.arm_b];
        let t_chain = (s_along / ch.total_len.max(0.01)).clamp(0.0, 1.0);
        let blend = self.chain_blend(ch, s_along, t_chain, n_med);
        // Tangent along the chain (anticlockwise: `edge_in = left(dir)`, so `dir = [edge_in.y, -edge_in.x]`).
        let edge_dir: P = [edge_in[1], -edge_in[0]];

        let sample_side = |arm: &ArmEval, (outer, v_ref, rate): (f64, f64, f64), s_from_ref: f64| -> Sample {
            let f = (d_edge / arm.width).clamp(0.0, 0.45);
            let u = if outer > 0.5 { 1.0 - f } else { f };
            let v = v_ref + rate * s_from_ref;
            let u_axis = if outer > 0.5 { mul(edge_in, -1.0) } else { edge_in };
            let v_axis = if rate >= 0.0 { edge_dir } else { mul(edge_dir, -1.0) };
            arm.sample_road(u, v, u_axis, v_axis)
        };

        if blend <= 1e-4 {
            return sample_side(a, ch.edge_a, s_along);
        }
        if blend >= 1.0 - 1e-4 {
            return sample_side(b, ch.edge_b, -(ch.total_len - s_along));
        }
        let sa = sample_side(a, ch.edge_a, s_along);
        let sb = sample_side(b, ch.edge_b, -(ch.total_len - s_along));
        // Add subtle organic modulation when transitioning between two different edge textures.
        let t = if a.same_tex_as_main == b.same_tex_as_main && a.src.name == b.src.name {
            blend
        } else {
            smoothstep(0.0, 1.0, blend + n_fine * 0.14)
        } as f32;
        Sample::lerp(sa, sb, t)
    }
}

/// Builds the baking context for junction `j`, returning `None` if the main road texture cannot
/// be read from `textures`.
fn build_context(j: &JunctionShape, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: &Textures) -> Option<BakedContext> {
    let fallback = RoadStyle::builtin("asf2");
    let style = |a: &JunctionArm| styles.get(&a.family).unwrap_or(&fallback);
    let main = &j.arms[j.main];
    let main_src = textures.source(style(main))?;
    let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    if outline.len() < 3 {
        return None;
    }

    // Oriented bounding box aligned with the main road so lanes & markings align with texel axes.
    let axis_u = unit(main.out);
    let axis_v = left(axis_u);
    let (mut u_lo, mut u_hi) = (f64::MAX, f64::MIN);
    let (mut v_lo, mut v_hi) = (f64::MAX, f64::MIN);
    for p in &outline {
        let u = dot(*p, axis_u);
        let v = dot(*p, axis_v);
        u_lo = u_lo.min(u);
        u_hi = u_hi.max(u);
        v_lo = v_lo.min(v);
        v_hi = v_hi.max(v);
    }
    let pad = 0.65;
    u_lo -= pad;
    u_hi += pad;
    v_lo -= pad;
    v_hi += pad;
    let box_origin = add(mul(axis_u, u_lo), mul(axis_v, v_lo));
    let span_u = (u_hi - u_lo).max(1.0);
    let span_v = (v_hi - v_lo).max(1.0);

    let center = [j.center[0] as f64, j.center[1] as f64];
    let in_pair = |k: usize| k == j.main && j.through.is_some() || Some(k) == j.through;

    // Resolve all arm sources first so we can compute shared lighting bounds (`out_specular` and
    // `out_specular_power`) that let every mixed road type match its own `.rvmat` seamlessly.
    let arm_srcs: Vec<Source> = j.arms.iter().map(|a| textures.source(style(a)).unwrap_or_else(|| main_src.clone())).collect();
    let out_diffuse = main_src.diffuse;
    let out_specular = arm_srcs
        .iter()
        .map(|s| (s.specular_rgb[0] + s.specular_rgb[1] + s.specular_rgb[2]) / 3.0)
        .fold(0.05f32, f32::max);
    let out_specular_power = arm_srcs.iter().map(|s| s.specular_power).fold(10.0f32, f32::max);

    // Deduplicated `StochasticPaving` per distinct road texture/width.
    let mut pavings: Vec<StochasticPaving> = Vec::new();
    let mut paving_map: HashMap<String, usize> = HashMap::new();
    let mut get_paving = |src: &Source, st: &RoadStyle, seed: u64, shade: ShadeMatch| -> usize {
        let key = format!("{}|{:.2}|{:.2}", src.name, st.width, st.period);
        if let Some(&idx) = paving_map.get(&key) {
            return idx;
        }
        let idx = pavings.len();
        pavings.push(StochasticPaving::new(src.clone(), st.width as f64, st.period as f64, seed, shade));
        paving_map.insert(key, idx);
        idx
    };

    let main_tex_key = style(main).texture.trim().to_ascii_lowercase();
    let main_width = style(main).width as f64;
    let m = outline.len();

    let mut arms = Vec::with_capacity(j.arms.len());
    for (k, a) in j.arms.iter().enumerate() {
        let st = style(a);
        let src = arm_srcs[k].clone();
        let shade = ShadeMatch::for_source(&src, out_diffuse, out_specular, out_specular_power);
        let paving_idx = get_paving(&src, st, j.node.wrapping_add(k as u64 * 31 + 7), shade);
        let spec_mean = src.specular.as_ref().map_or([128.0, 20.0, 40.0], |(_, s)| s.mean(0.2, 0.8).map(|v| v as f32));
        let is_paved = st.paved;
        // Detect tracks with a grassy semi-transparent centre strip (e.g. `mud`, `path`).
        let has_grass_center = !is_paved && {
            let t = &src.colour;
            let (x0, x1) = ((0.42 * t.w as f64) as usize, ((0.58 * t.w as f64) as usize).max(1));
            let (mut sum_a, mut cnt) = (0.0f64, 0.0f64);
            for y in (0..t.h).step_by(4) {
                for x in x0..x1.min(t.w) {
                    sum_a += t.rgba[(y * t.w + x) * 4 + 3] as f64 / 255.0;
                    cnt += 1.0;
                }
            }
            (sum_a / cnt.max(1.0)) < 0.85
        };
        let e = &lay.edges[a.index];
        let length = e.length();
        let cut_dist = if a.starts { e.from } else { length - e.to };
        let at_dist = |d: f64| if a.starts { d } else { length - d };

        // Sample the arm curve densely from `-main_width` up to `cut_dist + 1.2` for fast projection.
        let s_min = -(main_width.max(a.width));
        let s_max = cut_dist + 1.2;
        let steps = (((s_max - s_min) / 0.5).ceil() as usize).max(4);
        let mut samples = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let s = s_min + (s_max - s_min) * i as f64 / steps as f64;
            let (l, r) = e.section_ext(at_dist(s));
            let pos = mul(add(l, r), 0.5);
            let h = e.heading(at_dist(s.clamp(0.0, length)));
            let dir = if a.starts { h } else { mul(h, -1.0) };
            let v = e.v_at(at_dist(s));
            samples.push(CurveSample { pos, dir, s, v });
        }

        let corners_from = j
            .corners
            .iter()
            .filter_map(|c| match c.arms {
                (x, _) if x == k => Some(c.arc[0]),
                (_, y) if y == k => c.arc.last().copied(),
                _ => None,
            })
            .map(|p| dot(sub(p, center), a.out))
            .fold(0.0, f64::max);

        let cut_a = outline[j.cuts[k]];
        let cut_b = outline[(j.cuts[k] + 1) % m];
        let cut_out = unit(mul(left(unit(sub(cut_b, cut_a))), -1.0));

        arms.push(ArmEval {
            width: a.width,
            half: a.width * 0.5,
            is_paved,
            has_grass_center,
            in_pair: in_pair(k),
            same_tex_as_main: st.texture.trim().to_ascii_lowercase() == main_tex_key,
            u_flip: e.u_flip,
            cut_dist,
            join_dist: a.join,
            corners_from,
            cut_a,
            cut_b,
            cut_out,
            samples,
            paving_idx,
            src,
            shade,
            spec_mean,
            v_cut: a.v_cut,
            v_per_out: a.v_per_out,
            u_axis: a.u_axis,
            out: a.out,
            center: a.center,
        });
    }

    // Build outer boundary chains between consecutive road cuts.
    let edge_of = |arm: &ArmEval, left_side: bool, p: P| -> (f64, f64, f64) {
        let side_vec = if left_side { left(arm.out) } else { mul(left(arm.out), -1.0) };
        let outer = if dot(side_vec, arm.u_axis) > 0.0 { 1.0 } else { 0.0 };
        let v = arm.v_cut + arm.v_per_out * dot(sub(p, arm.center), arm.out);
        (outer, v, if left_side { -arm.v_per_out } else { arm.v_per_out })
    };

    let n_arms = j.arms.len();
    let mut chains = Vec::with_capacity(n_arms);
    for i in 0..n_arms {
        let next = (i + 1) % n_arms;
        let (from, to) = ((j.cuts[i] + 1) % m, j.cuts[next]);
        let mut pts = vec![outline[from]];
        let mut cur_idx = from;
        while cur_idx != to && pts.len() <= m {
            cur_idx = (cur_idx + 1) % m;
            let p = outline[cur_idx];
            if len(sub(p, *pts.last().unwrap())) > 1e-4 {
                pts.push(p);
            }
        }
        if pts.len() < 2 {
            continue;
        }
        let n_seg = pts.len() - 1;
        let seg_ins: Vec<P> = (0..n_seg).map(|k| left(unit(sub(pts[k + 1], pts[k])))).collect();
        // Smooth vertex inward normals by averaging adjacent segments.
        let mut v_ins = Vec::with_capacity(pts.len());
        for k in 0..pts.len() {
            let n_v = if k == 0 {
                seg_ins[0]
            } else if k == n_seg {
                seg_ins[n_seg - 1]
            } else {
                let s = add(seg_ins[k - 1], seg_ins[k]);
                if len(s) < 1e-6 { seg_ins[k] } else { unit(s) }
            };
            v_ins.push(n_v);
        }
        let mut s_acc = 0.0;
        let mut segs = Vec::with_capacity(n_seg);
        let mut cbox = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
        let mut pt_s = vec![0.0];
        for k in 0..n_seg {
            let (a, b) = (pts[k], pts[k + 1]);
            let l = len(sub(b, a)).max(1e-6);
            let sbox = [a[0].min(b[0]), a[0].max(b[0]), a[1].min(b[1]), a[1].max(b[1])];
            cbox[0] = cbox[0].min(sbox[0]);
            cbox[1] = cbox[1].max(sbox[1]);
            cbox[2] = cbox[2].min(sbox[2]);
            cbox[3] = cbox[3].max(sbox[3]);
            segs.push(EdgeSeg { a, b, in_a: v_ins[k], in_b: v_ins[k + 1], len: l, s0: s_acc, bbox: sbox });
            s_acc += l;
            pt_s.push(s_acc);
        }
        let (has_corner, corner_s) = match j.corners.iter().find(|c| c.arms == (i, next)) {
            Some(c) if !c.arc.is_empty() => {
                let near_s = |q: P| (0..pts.len()).min_by(|x, y| len(sub(pts[*x], q)).total_cmp(&len(sub(pts[*y], q)))).map_or(0.0, |idx| pt_s[idx]);
                (true, (near_s(c.arc[0]), near_s(*c.arc.last().unwrap())))
            }
            _ => (false, (0.0, s_acc)),
        };
        let edge_a = edge_of(&arms[i], true, pts[0]);
        let edge_b = edge_of(&arms[next], false, *pts.last().unwrap());
        chains.push(EdgeChain { arm_a: i, arm_b: next, edge_a, edge_b, total_len: s_acc, has_corner, corner_s, segs, bbox: cbox });
    }

    let seed = j.node.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x517c_c1b7_2722_0a95;
    Some(BakedContext {
        outline,
        axis_u,
        axis_v,
        box_origin,
        span_u,
        span_v,
        main_idx: j.main,
        through_idx: j.through,
        out_specular,
        out_specular_power,
        arms,
        pavings,
        chains,
        noise: Perlin::new(seed),
        detail_noise: Perlin::new(seed.wrapping_add(1337)),
    })
}

/// Encodes a world-XZ normal `(wx, wz, nz)` into junction texture tangent space `(axis_u, axis_v)`
/// as RGBA bytes (`_nohq`).
fn encode_normal(norm: [f32; 3], axis_u: P, axis_v: P) -> [u8; 4] {
    let w = [norm[0] as f64, norm[1] as f64];
    let nx = dot(w, axis_u) as f32;
    let ny = dot(w, axis_v) as f32;
    let nz = norm[2].max(0.05);
    let inv = 1.0 / (nx * nx + ny * ny + nz * nz).sqrt().max(1e-6);
    [
        ((nx * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        ((ny * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        ((nz * inv * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0) as u8,
        255,
    ]
}

/// Chooses power-of-two texture dimensions `(w, h)` matching the junction's physical aspect ratio.
fn bake_dimensions(span_u: f64, span_v: f64, full: bool) -> (u32, u32) {
    let ppm = if full { 80.0 } else { 42.0 };
    let cap = |span: f64| -> u32 {
        let max_side = if full {
            if span > 30.0 { 4096 } else { 2048 }
        } else {
            if span > 34.0 { 2048 } else { 1024 }
        };
        let min_side = if full { 512 } else { 256 };
        ((span * ppm).ceil() as u32).next_power_of_two().clamp(min_side, max_side)
    };
    (cap(span_u), cap(span_v))
}

/// Bakes the unified `(colour, normal, specular)` images for `ctx` in a single parallel pass.
fn bake_junction(ctx: &BakedContext, full: bool) -> (Image, Image, Image) {
    let (w, h) = bake_dimensions(ctx.span_u, ctx.span_v, full);
    // Normal and specular maps carry smooth lighting info: capping them at 1024 (full) / 512
    // (editor) keeps crisp asphalt grain while avoiding oversized 4K normal maps.
    let n_max = if full { 1024 } else { 512 };
    let (nw, nh) = (w.min(n_max), h.min(n_max));
    let (sx, sy) = ((w / nw).max(1), (h / nh).max(1));

    let mut col_rgba = vec![0u8; (w * h * 4) as usize];
    let mut norm_rgba = vec![0u8; (nw * nh * 4) as usize];
    let mut spec_rgba = vec![0u8; (nw * nh * 4) as usize];

    // If normal/spec share exact dimensions with colour, write all three in one pass; otherwise
    // downsample normal/spec cleanly from the exact same pixel evaluations via row bands.
    let band_rows = sy as usize;
    col_rgba
        .par_chunks_mut((w as usize) * 4 * band_rows)
        .zip(norm_rgba.par_chunks_mut((nw as usize) * 4))
        .zip(spec_rgba.par_chunks_mut((nw as usize) * 4))
        .enumerate()
        .for_each(|(ny, ((col_band, norm_row), spec_row))| {
            let mut acc_n = vec![[0.0f32; 3]; nw as usize];
            let mut acc_s = vec![[0.0f32; 3]; nw as usize];
            let inv_block = 1.0 / (sx * sy) as f32;
            for by in 0..band_rows {
                let py = ny * band_rows + by;
                let v = (py as f64 + 0.5) / h as f64;
                let row_origin = add(ctx.box_origin, mul(ctx.axis_v, v * ctx.span_v));
                let row_off = by * (w as usize) * 4;
                for px in 0..w as usize {
                    let u = (px as f64 + 0.5) / w as f64;
                    let p = add(row_origin, mul(ctx.axis_u, u * ctx.span_u));
                    let s = ctx.eval_surface(p);
                    let o = row_off + px * 4;
                    col_band[o] = s.rgb[0].clamp(0.0, 255.0) as u8;
                    col_band[o + 1] = s.rgb[1].clamp(0.0, 255.0) as u8;
                    col_band[o + 2] = s.rgb[2].clamp(0.0, 255.0) as u8;
                    col_band[o + 3] = (s.alpha.clamp(0.0, 1.0) * 255.0) as u8;
                    let nx = px / sx as usize;
                    for k in 0..3 {
                        acc_n[nx][k] += s.norm[k];
                        acc_s[nx][k] += s.spec[k];
                    }
                }
            }
            for nx in 0..nw as usize {
                let n = encode_normal([acc_n[nx][0] * inv_block, acc_n[nx][1] * inv_block, acc_n[nx][2] * inv_block], ctx.axis_u, ctx.axis_v);
                let s = [
                    (acc_s[nx][0] * inv_block).clamp(0.0, 255.0) as u8,
                    (acc_s[nx][1] * inv_block).clamp(0.0, 255.0) as u8,
                    (acc_s[nx][2] * inv_block).clamp(0.0, 255.0) as u8,
                    255,
                ];
                let o = nx * 4;
                norm_row[o..o + 4].copy_from_slice(&n);
                spec_row[o..o + 4].copy_from_slice(&s);
            }
        });

    (
        Image { width: w, height: h, rgba: col_rgba },
        Image { width: nw, height: nh, rgba: norm_rgba },
        Image { width: nw, height: nh, rgba: spec_rgba },
    )
}

/// Builds a single watertight, well-conditioned triangle mesh for the junction outline:
/// - Every road cut carries the exact cross-section vertices from `columns(arm.width)` (filtered
///   by `APART`) so it meets the connecting road piece with zero cracks.
/// - Outer boundary segments are merged if closer than `APART` and subdivided if longer than
///   `STEP`.
/// - Long interior diagonals are split (maintaining `>= APART` spacing from all vertices) and
///   edge-flipped for clean terrain conformity.
fn build_unified_mesh(j: &JunctionShape, outline: &[P]) -> (Vec<P>, Vec<[u32; 3]>) {
    let m = outline.len();
    let n_arms = j.arms.len();
    let mut ring: Vec<P> = Vec::with_capacity(m * 2);
    let mut on_cut: Vec<bool> = Vec::new();

    for i in 0..n_arms {
        let c0 = j.cuts[i];
        let c1 = (c0 + 1) % m;
        let a = &j.arms[i];
        let pa = outline[c0];
        let pb = outline[c1];
        let span = len(sub(pb, pa));
        let cols = cut_columns(span, &columns(a.width));
        // Add cut vertices (always preserved so road strips join vertex-to-vertex).
        for (ci, &t) in cols.iter().enumerate() {
            let p = add(pa, mul(sub(pb, pa), t));
            if ci == 0 && ring.last().is_some_and(|q| len(sub(*q, p)) < 1e-3) {
                if let Some(flag) = on_cut.last_mut() {
                    *flag = true;
                }
                continue;
            }
            ring.push(p);
            on_cut.push(true);
        }

        // Walk outer boundary between cut `i` and cut `(i + 1) % n_arms`.
        let next = (i + 1) % n_arms;
        let target = j.cuts[next];
        let mut raw = vec![pb];
        let mut idx = c1;
        while idx != target && raw.len() <= m {
            idx = (idx + 1) % m;
            raw.push(outline[idx]);
        }
        // Keep intermediate boundary points at least `APART + 0.04` apart from the cut ends and
        // from each other, and subdivide any straight stretch longer than `STEP`.
        let mut chain: Vec<P> = Vec::new();
        for w in raw.windows(2) {
            let seg_len = len(sub(w[1], w[0]));
            let divs = (seg_len / STEP).ceil().max(1.0) as usize;
            for k in 1..=divs {
                let p = add(w[0], mul(sub(w[1], w[0]), k as f64 / divs as f64));
                chain.push(p);
            }
        }
        // Drop the final point (it is the start of the next cut, added in the next iteration) and
        // enforce `APART` spacing against cut endpoints and previous points.
        if !chain.is_empty() {
            chain.pop();
        }
        let next_cut_start = outline[target];
        let min_sep = APART + 0.04;
        for p in chain {
            let far_prev = ring.last().is_none_or(|q| len(sub(*q, p)) >= min_sep);
            let far_next = len(sub(next_cut_start, p)) >= min_sep;
            let far_all = ring.iter().all(|q| len(sub(*q, p)) >= min_sep);
            if far_prev && far_next && far_all {
                ring.push(p);
                on_cut.push(false);
            }
        }
    }
    // Deduplicate closing vertex if it coincides with vertex 0.
    while ring.len() > 3 && len(sub(*ring.last().unwrap(), ring[0])) < 1e-3 {
        ring.pop();
        on_cut.pop();
    }

    let mut pts = ring;
    let mut tris = triangulate(&pts);
    // Ensure every triangle faces up (+Y, anticlockwise in XZ).
    for t in &mut tris {
        let area = cross(sub(pts[t[1] as usize], pts[t[0] as usize]), sub(pts[t[2] as usize], pts[t[0] as usize]));
        if area < 0.0 {
            t.swap(1, 2);
        }
    }
    tris.retain(|t| cross(sub(pts[t[1] as usize], pts[t[0] as usize]), sub(pts[t[2] as usize], pts[t[0] as usize])) > 1e-5);

    // Iteratively split long interior edges (> 2.6 m) so the mesh conforms smoothly to rolling
    // terrain without ever touching boundary edges or creating T-junctions.
    // Maintain edge -> adjacent triangles incrementally (no Vec per edge, no full rebuild per step).
    let max_edge_sq = 2.6 * 2.6;
    let min_sep_sq = (APART + 0.08) * (APART + 0.08);
    let edge_key = |a: u32, b: u32| if a < b { (a, b) } else { (b, a) };
    let mut adj: BTreeMap<(u32, u32), (usize, Option<usize>)> = BTreeMap::new();
    let add_adj = |adj: &mut BTreeMap<(u32, u32), (usize, Option<usize>)>, a: u32, b: u32, ti: usize| {
        let key = edge_key(a, b);
        adj.entry(key)
            .and_modify(|e| {
                if e.0 != ti && e.1.is_none() {
                    e.1 = Some(ti);
                }
            })
            .or_insert((ti, None));
    };
    let replace_adj = |adj: &mut BTreeMap<(u32, u32), (usize, Option<usize>)>, a: u32, b: u32, old_t: usize, new_t: usize| {
        if let Some(e) = adj.get_mut(&edge_key(a, b)) {
            if e.0 == old_t {
                e.0 = new_t;
            } else if e.1 == Some(old_t) {
                e.1 = Some(new_t);
            }
        }
    };
    for (ti, t) in tris.iter().enumerate() {
        for e in 0..3 {
            add_adj(&mut adj, t[e], t[(e + 1) % 3], ti);
        }
    }
    for _ in 0..400 {
        let best = adj
            .iter()
            .filter_map(|(&(u, v), &(t0, t1_opt))| {
                let t1 = t1_opt?;
                let du = pts[v as usize][0] - pts[u as usize][0];
                let dv = pts[v as usize][1] - pts[u as usize][1];
                let l_sq = du * du + dv * dv;
                if l_sq <= max_edge_sq {
                    return None;
                }
                let mid = [(pts[u as usize][0] + pts[v as usize][0]) * 0.5, (pts[u as usize][1] + pts[v as usize][1]) * 0.5];
                if pts.iter().any(|q| {
                    let dx = q[0] - mid[0];
                    let dy = q[1] - mid[1];
                    dx * dx + dy * dy < min_sep_sq
                }) {
                    return None;
                }
                Some((l_sq, u, v, t0, t1, mid))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0));

        let Some((_, u, v, t0, t1, mid)) = best else { break };
        let mid_id = pts.len() as u32;
        pts.push(mid);
        let opp = |tri: [u32; 3]| tri.into_iter().find(|&x| x != u && x != v);
        let (Some(c0), Some(c1)) = (opp(tris[t0]), opp(tris[t1])) else { break };
        let make_tri = |a: u32, b: u32, c: u32| {
            if cross(sub(pts[b as usize], pts[a as usize]), sub(pts[c as usize], pts[a as usize])) >= 0.0 { [a, b, c] } else { [a, c, b] }
        };
        let t2 = tris.len();
        let t3 = t2 + 1;
        tris[t0] = make_tri(u, mid_id, c0);
        tris[t1] = make_tri(v, mid_id, c1);
        tris.push(make_tri(mid_id, v, c0));
        tris.push(make_tri(mid_id, u, c1));

        adj.remove(&edge_key(u, v));
        // Outer edges `(v, c0)` and `(u, c1)` moved from `t0`/`t1` to `t2`/`t3`.
        replace_adj(&mut adj, v, c0, t0, t2);
        replace_adj(&mut adj, u, c1, t1, t3);
        // Four new interior edges meeting at `mid_id`.
        adj.insert(edge_key(u, mid_id), (t0, Some(t3)));
        adj.insert(edge_key(v, mid_id), (t1, Some(t2)));
        adj.insert(edge_key(mid_id, c0), (t0, Some(t2)));
        adj.insert(edge_key(mid_id, c1), (t1, Some(t3)));
    }

    // Two passes of Delaunay edge flips on interior edges to eliminate skinny triangles.
    for _ in 0..2 {
        let mut adj: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
        for (ti, t) in tris.iter().enumerate() {
            for e in 0..3 {
                let (u, v) = (t[e], t[(e + 1) % 3]);
                let key = if u < v { (u, v) } else { (v, u) };
                adj.entry(key).or_default().push(ti);
            }
        }
        let edges: Vec<((u32, u32), usize, usize)> = adj.into_iter().filter_map(|(k, v)| (v.len() == 2).then(|| (k, v[0], v[1]))).collect();
        let min_sin = |a: P, b: P, c: P| -> f64 {
            let ab = len(sub(b, a));
            let bc = len(sub(c, b));
            let ca = len(sub(a, c));
            let area2 = cross(sub(b, a), sub(c, a)).abs();
            let d = (ab * bc).max(bc * ca).max(ca * ab).max(1e-12);
            area2 / d
        };
        for ((u, v), t0, t1) in edges {
            let tr0 = tris[t0];
            let tr1 = tris[t1];
            if !tr0.contains(&u) || !tr0.contains(&v) || !tr1.contains(&u) || !tr1.contains(&v) {
                continue;
            }
            let (Some(c0), Some(c1)) = (tr0.into_iter().find(|&x| x != u && x != v), tr1.into_iter().find(|&x| x != u && x != v)) else { continue };
            if c0 == c1 {
                continue;
            }
            let (pu, pv, pc0, pc1) = (pts[u as usize], pts[v as usize], pts[c0 as usize], pts[c1 as usize]);
            // Quad `(pu, pc0, pv, pc1)` must be strictly convex to flip diagonal `(u, v) -> (c0, c1)`.
            let s1 = cross(sub(pc1, pc0), sub(pu, pc0));
            let s2 = cross(sub(pc1, pc0), sub(pv, pc0));
            if s1 * s2 >= -1e-6 {
                continue;
            }
            let before = min_sin(pu, pv, pc0).min(min_sin(pu, pv, pc1));
            let after = min_sin(pc0, pc1, pu).min(min_sin(pc0, pc1, pv));
            if after > before + 1e-4 {
                let make_tri = |a: u32, b: u32, c: u32| {
                    if cross(sub(pts[b as usize], pts[a as usize]), sub(pts[c as usize], pts[a as usize])) >= 0.0 { [a, b, c] } else { [a, c, b] }
                };
                tris[t0] = make_tri(c0, c1, u);
                tris[t1] = make_tri(c0, c1, v);
            }
        }
    }

    (pts, tris)
}

/// Cache key describing the visual geometry and materials of junction `j` (independent of road
/// markings or signs so moving lines/signs never re-bakes the junction).
fn junction_cache_key(ctx: &BakedContext, folder: &str, full: bool) -> String {
    let mut s = format!("j1|{folder}|{full}|{}|{:?}|{:.3}|{:.3}", ctx.main_idx, ctx.through_idx, ctx.span_u, ctx.span_v);
    for p in &ctx.outline {
        s.push_str(&format!("|{:.3},{:.3}", p[0], p[1]));
    }
    for a in &ctx.arms {
        s.push_str(&format!("|{}|{:.3}|{:.3}|{:.4}|{:.4}|{}", a.src.name, a.width, a.cut_dist, a.v_cut, a.v_per_out, a.u_flip as u8));
    }
    format!("j_{:016x}", fnv(s.as_bytes()))
}

/// The model of junction `j` of the layout, and the unified texture set baked for it.
pub fn model(j: &JunctionShape, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str) -> Piece {
    let fallback = RoadStyle::builtin("asf2");
    let style = |a: &JunctionArm| styles.get(&a.family).unwrap_or(&fallback);
    let main = &j.arms[j.main];
    let ms = style(main);
    let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
    let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();

    let (pts, tris) = build_unified_mesh(j, &outline);
    let cuts: Vec<(P, P)> = j.cuts.iter().map(|&k| (outline[k], outline[(k + 1) % outline.len()])).collect();

    let (texture, material, uv, made, materials) = match textures.and_then(|tx| build_context(j, lay, styles, tx).map(|ctx| (tx, ctx))) {
        Some((tx, ctx)) => {
            let key = junction_cache_key(&ctx, &folder, tx.full);
            let found = tx.layers.lock().unwrap().get(&key);
            let layered = found.unwrap_or_else(|| {
                let (colour, normal, specular) = bake_junction(&ctx, tx.full);
                let stem = format!("{folder}\\j_{:016x}", fnv(&colour.rgba));
                let tex_name = format!("{stem}_ca.paa");
                let mut made = vec![(tex_name.clone(), Arc::new(colour))];
                let mut mats = Vec::new();
                let main_src = &ctx.arms[ctx.main_idx].src;
                let mat_name = if let Some(mut text) = main_src.material.clone() {
                    text = replace_rvmat_prop(&text, "specular[]", &format!("specular[] = {{{:.4}, {:.4}, {:.4}, 1}};", ctx.out_specular, ctx.out_specular, ctx.out_specular));
                    text = replace_rvmat_prop(&text, "specularPower", &format!("specularPower = {:.1};", ctx.out_specular_power));
                    if let Some((old, _)) = &main_src.normal {
                        let n_name = format!("{stem}_nohq.paa");
                        text = replace_any_case(&text, old, &n_name);
                        made.push((n_name, Arc::new(normal)));
                    }
                    if let Some((old, _)) = &main_src.specular {
                        let s_name = format!("{stem}_sm.paa");
                        text = replace_any_case(&text, old, &s_name);
                        made.push((s_name, Arc::new(specular)));
                    }
                    let m_name = format!("{stem}.rvmat");
                    mats.push((m_name.clone(), text));
                    m_name
                } else {
                    ms.material.clone()
                };
                let l = Arc::new(Layered { texture: tex_name, material: mat_name, made, materials: mats });
                tx.layers.lock().unwrap().put(key, l.clone());
                l
            });
            let uv: Vec<[f32; 2]> = pts
                .iter()
                .map(|p| {
                    let rel = sub(*p, ctx.box_origin);
                    [(dot(rel, ctx.axis_u) / ctx.span_u) as f32, (dot(rel, ctx.axis_v) / ctx.span_v) as f32]
                })
                .collect();
            (layered.texture.clone(), layered.material.clone(), uv, layered.made.clone(), layered.materials.clone())
        }
        None => {
            // Fallback when road textures are not available on the work drive (e.g. CI).
            let (along, across) = (unit(main.out), left(unit(main.out)));
            let center = [j.center[0] as f64, j.center[1] as f64];
            let uv: Vec<[f32; 2]> = pts
                .iter()
                .map(|p| {
                    let rel = sub(*p, center);
                    [(0.5 + dot(rel, across) / ms.width as f64).clamp(0.16, 0.84) as f32, (dot(rel, along) / ms.period as f64) as f32]
                })
                .collect();
            (ms.texture.clone(), ms.material.clone(), uv, Vec::new(), Vec::new())
        }
    };

    let mut piece = assemble_unified(&pts, &uv, &tris, &texture, &material, &outline, &cuts, &ms.roadway, &ms.map);
    (piece.textures, piece.materials) = (made, materials);
    piece
}

/// Assembles the single-layer visual LOD, geometry LOD and roadway LOD of a junction piece.
fn assemble_unified(pts: &[P], uv: &[[f32; 2]], tris: &[[u32; 3]], texture: &str, material: &str, outline: &[P], cuts: &[(P, P)], surface: &str, map: &str) -> Piece {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in pts.iter().chain(outline.iter()) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let local = |p: &P| [(p[0] - origin[0]) as f32, 0.0f32, (p[1] - origin[1]) as f32];

    let mut visual = Lod::new(0.0);
    if !tris.is_empty() {
        let vpts: Vec<[f32; 3]> = pts.iter().map(local).collect();
        visual.add_triangles(&vpts, uv, tris, POINT_ON_SURFACE, texture, material);
    }
    visual.set_property("class", "road");
    visual.set_property("map", map);
    visual.add_uv_set();

    let mut geometry = Lod::new(LOD_GEOMETRY);
    geometry.set_property("class", "road");
    geometry.set_property("map", map);
    geometry.set_property("autocenter", "0");
    geometry.add_empty_tag("#Mass#");
    geometry.add_uv_set();

    let mut road = Lod::new(LOD_ROADWAY);
    // Extend roadway slightly past cuts so the game never grows grass along the road-junction seam.
    let mut ground = outline.to_vec();
    let mut roadway = triangulate(outline);
    for (a, b) in cuts {
        let out = mul(unit(sub(*b, *a)), 0.8);
        let out = mul(left(out), -1.0);
        let first = ground.len() as u32;
        ground.extend([*a, add(*a, out), add(*b, out), *b]);
        roadway.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
    }
    let rpts: Vec<[f32; 3]> = ground.iter().map(local).collect();
    let ruv: Vec<[f32; 2]> = ground.iter().map(|p| [((p[0] - lo[0]) / 10.0) as f32, ((p[1] - lo[1]) / 10.0) as f32]).collect();
    road.add_triangles(&rpts, &ruv, &roadway, POINT_ON_SURFACE, surface, "");
    road.add_uv_set();

    Piece {
        origin: [origin[0] as f32, origin[1] as f32],
        height: None,
        underground: false,
        model: Model { lods: vec![visual, geometry, road] },
        textures: Vec::new(),
        materials: Vec::new(),
        over_roads: false,
        part: super::packing::Part::Roads,
    }
}

/// Length of the fading end piece placed at a free road end (same scale as DayZ `*_6konec`), m.
pub(super) const END_CAP_LEN: f64 = 6.25;

/// A fading end piece covering `shape` between `from` and `to`: joins the main road strip at
/// one end (`fade_to_start == true` joins at `to` and fades toward `from`; otherwise joins at
/// `from` and fades toward `to`), smoothly removing any centre line and tapering the paving to
/// alpha 0 so free road ends do not stop with a sharp rectangular cut.
pub(super) fn end_cap(
    shape: &super::EdgeShape,
    style: &RoadStyle,
    from: f64,
    to: f64,
    fade_to_start: bool,
    textures: Option<&Textures>,
    map_id: &str,
) -> Piece {
    let cap_len = (to - from).max(0.05);
    let n = (cap_len / 1.0).ceil().max(2.0) as usize;
    let stations: Vec<f64> = (0..=n).map(|k| from + (to - from) * k as f64 / n as f64).collect();
    let (ul, ur) = shape.u_pair();
    let width = shape.half * 2.0;
    let cols = columns(width);

    let (s_join, s_tip) = if fade_to_start { (to, from) } else { (from, to) };
    let v_join = shape.v_at(s_join);
    let dv_span = shape.v_at(s_tip) - v_join;
    let decreasing = dv_span < 0.0;

    let src = textures.and_then(|t| t.source(style));
    let mut made: Vec<(String, Arc<Image>)> = Vec::new();
    let mut materials: Vec<(String, String)> = Vec::new();

    let (tex_path, mat_path, use_cap_uv) = if let (Some(_t), Some(src)) = (textures, src) {
        // 512 px over the 6.25 m cap gives ~82 px/m (4x smaller in PBO than 1024 px).
        let side = (src.colour.w as u32).clamp(256, 512);
        // Inset the mesh's v range by 2 texels so GL_REPEAT bilinear filtering at the cut never
        // wraps around and blends with the alpha=0 tip on the opposite edge of the texture.
        let pad = 2.0 / side as f64;
        let v_span_uv = 1.0 - 2.0 * pad;
        let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
        // Quantise v phase to 32 buckets so dead ends of the same road type share cap textures.
        let phase_q = (v_join.rem_euclid(1.0) * 32.0).round() as i32 & 31;
        let len_q = (cap_len * 4.0).round() as i32;
        let w_q = (width * 4.0).round() as i32;
        let key = format!("endcap4|{side}|{w_q}|{len_q}|{phase_q}|{}|{}", u8::from(decreasing), u8::from(style.paved));
        let v_start = phase_q as f64 / 32.0;
        let dv_per_uv = dv_span.abs() / v_span_uv;
        let v_at_0 = if decreasing {
            v_start + dv_span - pad * dv_per_uv
        } else {
            v_start - pad * dv_per_uv
        };
        let paved = style.paved;
        let noise = Perlin::new(42);
        let draw = |tex: &Tex, kind: Map| -> Image {
            paint(side, side, |px, py| {
                let u = (px as f64 + 0.5) / side as f64;
                let v_cap = (py as f64 + 0.5) / side as f64;
                // t = 0 at the cut joining the main road strip, t = 1 at the fading free tip.
                let raw_t = if decreasing {
                    ((1.0 - pad) - v_cap) / v_span_uv
                } else {
                    (v_cap - pad) / v_span_uv
                };
                let t = raw_t.clamp(0.0, 1.0);
                let src_v = v_start + dv_span * raw_t;
                let mut px_val = tex.sample_rgba(u, src_v, false);

                // Gently erase any centre line on paved roads by shifting `u` into the adjacent
                // clean 2D asphalt patch (never collapsing to a single column).
                if paved && kind == Map::Colour {
                    let dist_mid = (u - 0.5).abs();
                    if dist_mid < 0.085 {
                        let band = 1.0 - smoothstep(0.035, 0.085, dist_mid);
                        let erase = smoothstep(0.10, 0.55, t) * band;
                        if erase > 1e-4 {
                            let clean_u = if u < 0.5 { (u - 0.11).max(0.22) } else { (u + 0.11).min(0.78) };
                            let clean = tex.sample_rgba(clean_u, src_v, false);
                            let e = erase as f32;
                            for k in 0..3 {
                                px_val[k] = px_val[k] * (1.0 - e) + clean[k] * e;
                            }
                        }
                    }
                }

                if kind == Map::Colour {
                    let u_edge = ((u - 0.5).abs() * 2.0).clamp(0.0, 1.0);
                    let edge_round = u_edge * u_edge;
                    let n1 = noise.fbm((u * width * 0.45 + 3.1) as f32, (t * cap_len * 0.45 + 7.3) as f32, 3, 0.5, 2.0) as f64;
                    let n2 = noise.fbm((u * width * 1.9 + 19.7) as f32, (t * cap_len * 1.9 + 11.1) as f32, 2, 0.5, 2.0) as f64;
                    let cut = if paved {
                        0.76 - 0.14 * edge_round + 0.14 * n1 + 0.06 * n2
                    } else {
                        0.68 - 0.12 * edge_round + 0.18 * n1 + 0.06 * n2
                    };
                    let soft = if paved { 0.18 } else { 0.28 };
                    let raw_fade = 1.0 - smoothstep(cut - soft, cut + soft * 0.7, t);
                    let tip_clear = 1.0 - smoothstep(0.90, 0.985, t);
                    // Keep the first 12% of the cap (and the 2-texel seam guard) strictly opaque.
                    let join_lock = smoothstep(0.10, 0.22, t);
                    let alpha_mult = (1.0 - join_lock) + join_lock * (raw_fade * tip_clear);
                    px_val[3] = (px_val[3] * alpha_mult as f32).clamp(0.0, 255.0);
                    if px_val[3] < 0.5 && t > 0.96 {
                        px_val[0] = 0.0;
                        px_val[1] = 0.0;
                        px_val[2] = 0.0;
                    }
                }

                [
                    px_val[0].round().clamp(0.0, 255.0) as u8,
                    px_val[1].round().clamp(0.0, 255.0) as u8,
                    px_val[2].round().clamp(0.0, 255.0) as u8,
                    px_val[3].round().clamp(0.0, 255.0) as u8,
                ]
            })
        };
        // Share the road's native high-resolution normal & specular maps via uvTransform so
        // lighting and surface detail match the connecting road strip with zero seam.
        let shared = Shared { of: None, at: [0.0, v_at_0], across: [1.0, 0.0], down: [0.0, dv_per_uv] };
        let (tex, mat) = layer(&src, &style.material, &folder, "e", &key, &draw, Some(&shared), &mut made, &mut materials);
        (tex, mat, Some(pad))
    } else {
        (style.texture.clone(), style.material.clone(), None)
    };

    let rows: Vec<Row> = stations
        .iter()
        .map(|&s| {
            let (l, r) = shape.section(s);
            let v = if let Some(pad) = use_cap_uv {
                let t = ((s - s_join) / (s_tip - s_join)).clamp(0.0, 1.0);
                let v_span = 1.0 - 2.0 * pad;
                (if decreasing { (1.0 - pad) - t * v_span } else { pad + t * v_span }) as f32
            } else {
                shape.v_at(s) as f32
            };
            (l, r, ul, ur, v, v)
        })
        .collect();
    let (points, uv, triangles) = strip_mesh(&rows, &cols);
    let across = (points.len() / rows.len()) as u32;
    let last = across * (rows.len() - 1) as u32;
    let mut piece = super::road_model(&points, &uv, &triangles, style, (&tex_path, &mat_path), Some([0, across - 1, last, last + across - 1]));
    piece.textures = made;
    piece.materials = materials;
    piece
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The see-through of texture `t` at `uv` (clamped), nearest texel.
    fn alpha_at(t: &Tex, uv: [f32; 2]) -> f64 {
        let x = ((uv[0] as f64).clamp(0.0, 0.9999) * t.w as f64) as usize % t.w;
        let y = ((uv[1] as f64).clamp(0.0, 0.9999) * t.h as f64) as usize % t.h;
        t.rgba[(y * t.w + x) * 4 + 3] as f64 / 255.0
    }

    fn inset_polygon(poly: &[P], by: f64) -> Vec<P> {
        let mut pts: Vec<P> = Vec::with_capacity(poly.len());
        for p in poly {
            if pts.last().is_none_or(|q| len(sub(*p, *q)) > 1e-4) {
                pts.push(*p);
            }
        }
        while pts.len() > 2 && len(sub(pts[0], pts[pts.len() - 1])) <= 1e-4 {
            pts.pop();
        }
        let n = pts.len();
        if n < 3 {
            return Vec::new();
        }
        (0..n)
            .map(|i| {
                let (prev, p, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
                let (n1, n2) = (left(unit(sub(p, prev))), left(unit(sub(next, p))));
                let sum = add(n1, n2);
                let b = if len(sum) < 1e-6 { n1 } else { unit(sum) };
                add(p, mul(b, by / dot(b, n1).max(0.35)))
            })
            .collect()
    }

    /// Inside a junction the paving is whole: nothing see-through is left, whatever the angle and
    /// the kinds of roads meeting. Needs the game's road textures on the work drive.
    #[test]
    fn junctions_leave_no_gaps() {
        let root = Path::new("P:\\");
        if !root.join("dz\\structures\\roads").exists() {
            return;
        }
        use super::super::{pieces, styles, RoadNet};
        let textures = Textures::new(root);
        let c = [1000.0f32, 1000.0];
        let at = |deg: f32, r: f32| [c[0] + deg.to_radians().cos() * r, c[1] + deg.to_radians().sin() * r];
        let chain = |n: &mut RoadNet, f: &str, pts: &[[f32; 2]]| {
            let mut last = None;
            for p in pts {
                let id = n.nearest_node(*p, 2.0).unwrap_or_else(|| n.add_node(*p));
                if let Some(l) = last {
                    n.connect(l, id, f);
                }
                last = Some(id);
            }
        };
        let mut cases: Vec<(&str, RoadNet)> = Vec::new();
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(90.0, 80.0), c, at(270.0, 80.0)]);
        chain(&mut n, "grav", &[c, at(180.0, 80.0)]);
        cases.push(("gravel into asphalt", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(180.0, 80.0), c, at(0.0, 80.0)]);
        chain(&mut n, "asf3", &[c, at(35.0, 80.0)]);
        cases.push(("35 degrees", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(150.0, 80.0), c, at(-30.0, 80.0)]);
        chain(&mut n, "grav", &[c, at(15.0, 80.0)]);
        cases.push(("gravel at 45 degrees", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(200.0, 70.0), c, at(40.0, 16.0), at(55.0, 60.0)]);
        chain(&mut n, "grav", &[c, at(-20.0, 70.0)]);
        cases.push(("bending road", n));
        let mut n = RoadNet::default();
        for a in [90.0, 210.0, 330.0] {
            chain(&mut n, "asf2", &[c, at(a, 80.0)]);
        }
        cases.push(("Y", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf3", &[at(250.0, 80.0), c, at(70.0, 80.0)]);
        chain(&mut n, "grav", &[at(190.0, 80.0), c, at(10.0, 80.0)]);
        cases.push(("gravel across asphalt", n));
        for (name, n) in &cases {
            let styles = styles(Some(root), n);
            let lay = super::super::layout(n, &styles);
            let all = pieces(n, &styles, Some(&textures), &Default::default(), "test");
            let piece = all.iter().find(|p| p.model.lod(super::super::LOD_MEMORY).is_none() && !p.textures.is_empty()).expect("a junction");
            let made: HashMap<String, Arc<Image>> = piece.textures.iter().map(|(k, i)| (k.to_ascii_lowercase(), i.clone())).collect();
            let visual = piece.model.lod(0.0).unwrap();
            let faces: Vec<([[f64; 2]; 3], [[f32; 2]; 3], [f64; 4], Arc<Tex>)> = visual
                .faces
                .iter()
                .filter_map(|f| {
                    let name = f.texture.to_ascii_lowercase();
                    let tex = match made.get(&name) {
                        Some(i) => Arc::new(Tex { w: i.width as usize, h: i.height as usize, rgba: i.rgba.clone() }),
                        None => textures.get(&name)?,
                    };
                    let p: [[f64; 2]; 3] = std::array::from_fn(|k| {
                        let q = visual.points[f.vertices[k].point as usize].0;
                        [(q[0] + piece.origin[0]) as f64, (q[2] + piece.origin[1]) as f64]
                    });
                    let uv: [[f32; 2]; 3] = std::array::from_fn(|k| f.vertices[k].uv);
                    let b = [
                        p.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
                        p.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
                        p.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
                        p.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
                    ];
                    Some((p, uv, b, tex))
                })
                .collect();
            let j = &lay.junctions[0];
            let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
            let keep_in = j.arms.iter().map(|a| PAVED * a.width).fold(0.3, f64::max) + 0.3;
            let inner = inset_polygon(&outline, keep_in);
            let inside = |p: P| {
                let mut k = false;
                for i in 0..inner.len() {
                    let (a, b) = (inner[i], inner[(i + 1) % inner.len()]);
                    if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                        k = !k;
                    }
                }
                k
            };
            let (x0, x1) = (inner.iter().map(|p| p[0]).fold(f64::MAX, f64::min), inner.iter().map(|p| p[0]).fold(f64::MIN, f64::max));
            let (y0, y1) = (inner.iter().map(|p| p[1]).fold(f64::MAX, f64::min), inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
            let (mut checked, mut holes) = (0, Vec::new());
            let mut y = y0;
            while y <= y1 {
                let mut x = x0;
                while x <= x1 {
                    let p = [x, y];
                    if inside(p) {
                        checked += 1;
                        let mut clear = 1.0;
                        for (t, uv, b, tex) in &faces {
                            if p[0] < b[0] || p[0] > b[1] || p[1] < b[2] || p[1] > b[3] {
                                continue;
                            }
                            let area = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                            if area.abs() < 1e-9 {
                                continue;
                            }
                            let l1 = cross(sub(t[2], t[1]), sub(p, t[1])) / area;
                            let l2 = cross(sub(t[0], t[2]), sub(p, t[2])) / area;
                            let l3 = 1.0 - l1 - l2;
                            if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                                continue;
                            }
                            let uv_at = |k: usize| uv[0][k] as f64 * l1 + uv[1][k] as f64 * l2 + uv[2][k] as f64 * l3;
                            clear *= 1.0 - alpha_at(tex, [uv_at(0) as f32, uv_at(1) as f32]);
                        }
                        if clear > 0.03 {
                            holes.push(p);
                        }
                    }
                    x += 0.25;
                }
                y += 0.25;
            }
            assert!(checked > 100, "{name}: {checked}");
            assert!(holes.is_empty(), "{name}: {} of {checked} points see-through, first at {:?}", holes.len(), holes.first());
        }
    }

    fn arm(marking: Marking, place: super::super::MarkPlace) -> JunctionArm {
        JunctionArm { edge: 1, family: "asf2".into(), marking, custom_marking: None, center: [0.0, 0.0], out: [0.0, 1.0], u_axis: [1.0, 0.0], width: 9.0, v_cut: 0.0, v_per_out: -0.12, mark_at: [0.0, -4.0], mark_along: [1.0, 0.0], mark_place: place, join: 4.0, index: 0, starts: true }
    }

    fn marking_polygons_alone(a: &JunctionArm) -> Vec<(Vec<P>, Vec<[f32; 2]>)> {
        marking_polygons(a, &[], &[], &[])
    }

    fn area(p: &[P]) -> f64 {
        (0..p.len()).map(|k| cross(p[k], p[(k + 1) % p.len()])).sum::<f64>() * 0.5
    }

    #[test]
    fn lines_lie_on_the_incoming_lane_back_from_the_edge_entered() {
        let place = super::super::MarkPlace { offset: 0.5, ..Default::default() };
        let stop = marking_polygons_alone(&arm(Marking::Stop, place));
        assert_eq!(stop.len(), 1);
        let p = &stop[0].0;
        assert!(p.iter().all(|q| q[0] <= -0.1 && q[0] >= -4.5 && q[1] >= -3.51 && q[1] <= -2.99), "{p:?}");
        assert!((area(p).abs() - 0.5 * (4.5 - 9.0 * EDGE * 0.75 - 0.15)).abs() < 1e-6);
        let far = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { offset: 2.0, ..place }));
        assert!(far[0].0.iter().all(|q| (q[1] - -2.0).abs() < 0.51));
        let past = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { offset: 9.0, ..place }));
        assert!(past[0].0.iter().all(|q| q[1] < -0.19));
        let turned = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { angle: 10.0, ..place }));
        let q = &turned[0].0;
        assert!((q[0][1] - q[1][1]).abs() > 0.3, "{q:?}");
        let blocks = marking_polygons_alone(&arm(Marking::GiveWayBlocks, place));
        assert_eq!(blocks.len(), 3);
        let tri = marking_polygons_alone(&arm(Marking::GiveWayTriangles, place));
        assert!(tri.len() >= 3 && tri.iter().all(|(p, _)| p.len() == 3));
        assert!(tri.iter().all(|(p, _)| p[2][1] > p[0][1]));
        let size = |b: &Vec<(Vec<P>, Vec<[f32; 2]>)>| len(sub(b[0].0[1], b[0].0[0]));
        let long = marking_polygons_alone(&arm(Marking::GiveWayBlocks, super::super::MarkPlace { length: 6.0, ..place }));
        assert!(long.len() > blocks.len() && (size(&long) - size(&blocks)).abs() < 1e-9, "{} {}", long.len(), blocks.len());
        let thick = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { thick: 2.0, ..place }));
        assert!((area(&thick[0].0).abs() - 2.0 * area(p).abs()).abs() < 1e-6);
        let moved = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { shift: 0.5, length: 1.0, ..place }));
        let mid_x = |q: &[P]| q.iter().map(|v| v[0]).sum::<f64>() / q.len() as f64;
        assert!((mid_x(&moved[0].0) - (mid_x(p) - 0.5)).abs() < 0.05, "{} {}", mid_x(&moved[0].0), mid_x(p));
        let all = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { length: 40.0, ..place }));
        assert!(all[0].0.iter().all(|q| q[0].abs() <= 4.5 - 9.0 * EDGE * 0.75 + 1e-9));
    }

    #[test]
    fn lines_reach_the_paving_edge_in_junctions() {
        let outline: Vec<P> = vec![[-20.0, -10.0], [20.0, -10.0], [20.0, 0.0], [-20.0, 0.0]];
        let arc: Vec<P> = (0..=16)
            .map(|k| {
                let t = k as f64 / 16.0 * std::f64::consts::FRAC_PI_2;
                [-8.5 + 4.0 * t.cos(), -4.0 * t.sin()]
            })
            .collect();
        let corners = vec![([-4.5, -4.0], arc)];
        let margin = 9.0 * EDGE * 0.75;
        let place = super::super::MarkPlace { offset: 0.5, ..Default::default() };
        let stop = marking_polygons(&arm(Marking::Stop, place), &outline, &[2], &corners);
        let p = &stop[0].0;
        let west = p.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
        assert!(west < -4.5 + margin - 0.5, "{p:?}");
        assert!(p.iter().all(|q| len(sub(*q, [-8.5, 0.0])) >= 4.0 + margin - 0.01), "{p:?}");
        let plain = marking_polygons(&arm(Marking::Stop, place), &outline, &[2], &[]);
        assert!((plain[0].0.iter().map(|q| q[0]).fold(f64::MAX, f64::min) + 4.5).abs() < 0.01);
        let narrow: Vec<P> = vec![[-5.0, -10.0], [20.0, -10.0], [20.0, 0.0], [-5.0, 0.0]];
        let near = marking_polygons(&arm(Marking::Stop, place), &narrow, &[2], &[]);
        assert!((near[0].0.iter().map(|q| q[0]).fold(f64::MAX, f64::min) + 5.0 - margin).abs() < 0.01);
        let moved = marking_polygons(&arm(Marking::Stop, super::super::MarkPlace { length: 3.0, shift: 0.3, ..place }), &outline, &[2], &corners);
        let q = &moved[0].0;
        assert!((len(sub(q[1], q[0])) - 3.0).abs() < 1e-6 && (len(sub(q[2], q[3])) - 3.0).abs() < 1e-6, "{q:?}");
        assert!(q.iter().map(|v| v[0]).fold(f64::MAX, f64::min) < -4.5 + margin);
    }

    /// A change to the lines of a junction paints none of its textures again: the baked texture
    /// stays cached and identical. Needs the game's road textures on the work drive.
    #[test]
    fn layers_are_painted_once() {
        let root = Path::new("P:\\");
        if !root.join("dz\\structures\\roads").exists() {
            return;
        }
        use super::super::{layout, pieces, styles, RoadNet};
        let mut n = RoadNet::default();
        let c = n.add_node([500.0, 500.0]);
        for p in [[500.0, 440.0], [500.0, 560.0], [440.0, 500.0]] {
            let o = n.add_node(p);
            n.connect(c, o, "asf2");
        }
        let st = styles(Some(root), &n);
        let textures = Textures::new(root);
        let edge = layout(&n, &st).junctions[0].arms[0].edge;
        n.set_marking(edge, c, Marking::GiveWayTriangles);
        let first = pieces(&n, &st, Some(&textures), &Default::default(), "test");
        let painted = textures.layers.lock().unwrap().kept.len();
        assert!(painted >= 2, "{painted}");
        let mut place = n.mark_place(edge, c);
        place.thick = 1.6;
        n.set_mark_place(edge, c, place);
        let second = pieces(&n, &st, Some(&textures), &Default::default(), "test");
        assert_eq!(textures.layers.lock().unwrap().kept.len(), painted);
        let names = |p: &[Piece]| p.iter().flat_map(|p| p.textures.iter().map(|t| t.0.clone())).collect::<Vec<_>>();
        assert_eq!(names(&first), names(&second));
        let shared = first.iter().flat_map(|p| &p.textures).zip(second.iter().flat_map(|p| &p.textures)).all(|(a, b)| Arc::ptr_eq(&a.1, &b.1));
        assert!(shared);
        // A wider corner re-bakes the junction, keeping the previous one cached.
        n.node_mut(c).unwrap().corner = 9.0;
        pieces(&n, &st, Some(&textures), &Default::default(), "test");
        assert!(textures.layers.lock().unwrap().kept.len() > painted);
    }

    #[test]
    fn edge_chain_nearest_is_strictly_monotonic_around_inner_arc_vertex() {
        // Two segments bending right (convex toward the road) around vertex `[1, 0]`.
        let n0 = [0.0, 1.0];
        let n1 = [1.0, 0.0];
        let nv = unit(add(n0, n1));
        let chain = EdgeChain {
            arm_a: 0,
            arm_b: 1,
            edge_a: (0.0, 0.0, 1.0),
            edge_b: (0.0, 2.0, 1.0),
            total_len: 2.0,
            has_corner: true,
            corner_s: (0.0, 2.0),
            segs: vec![
                EdgeSeg { a: [0.0, 0.0], b: [1.0, 0.0], in_a: n0, in_b: nv, len: 1.0, s0: 0.0, bbox: [0.0, 1.0, 0.0, 0.0] },
                EdgeSeg { a: [1.0, 0.0], b: [1.0, -1.0], in_a: nv, in_b: n1, len: 1.0, s0: 1.0, bbox: [1.0, 1.0, -1.0, 0.0] },
            ],
            bbox: [0.0, 1.0, -1.0, 0.0],
        };
        // Sweep across the Voronoi wedge of vertex `[1, 0]` at radius 0.8 m inside the road.
        let mut prev_s = -1.0;
        for step in 1..10 {
            let angle = std::f64::consts::FRAC_PI_2 * (1.0 - step as f64 / 10.0);
            let p = [1.0 + 0.8 * angle.cos(), 0.8 * angle.sin()];
            let (dist, s, _) = chain.nearest(p);
            assert!((dist - 0.8).abs() < 1e-6, "dist={dist}");
            assert!(s > prev_s + 1e-3, "s stalled or went backwards: prev={prev_s}, s={s} at step {step}");
            prev_s = s;
        }
    }
}
