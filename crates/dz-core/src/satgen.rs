//! A satellite image made from the surface mask, and a surface mask read from the satellite
//! image.
//!
//! The game draws the satellite image on the terrain far from the camera and mixes it with the
//! surface textures close by, so a satellite made of the colours of the surfaces themselves
//! fits what the player sees near and far. Each pixel takes the colour of the surfaces around
//! it (with ragged, soft edges between them), a little of the texture's own pattern, larger
//! lighter and darker patches, and the shading of the hills.
//!
//! It can also be painted with the textures themselves ([`SatGenStyle::Textures`]). The colour
//! textures of the game are much darker and browner than its satellite images (the grass of
//! Livonia is 25, 30, 10 on average), so a texture is toned to the colour of its surface and
//! keeps its own shades round it. It is laid at its own size and once more much larger, turned
//! and moved from place to place so that no repeat shows, and where two surfaces meet the
//! parts of them that stand out reach into each other.
//!
//! [`SatGenStyle::Chernarus`], [`SatGenStyle::Livonia`] and [`SatGenStyle::Sakhal`] make the
//! same ground look like the satellite image of that map (see `looks`).
//!
//! The other way round, the satellite is first pushed to a few strong colours with a
//! brightness and contrast as Photoshop's legacy one does it, and each of the eight colours
//! that can come out (every channel off or full) is then given a surface.
use crate::noise::Perlin;
use crate::satmod::{Adjust, Key, Tile, TILE};
use crate::terrain::RgbImage;
use crate::world::World;
use crate::Job;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

mod looks;
pub use looks::chernarus_colour;

/// The colour texture of a surface layer read from the work drive, as a square of `size`
/// RGBA pixels, with its average colour; `fallback` when the file cannot be read.
pub fn layer_texture(root: &Path, texture: &str, fallback: [u8; 3], size: usize) -> (Vec<u8>, [u8; 3], bool) {
    let file = root.join(texture.replace('\\', "/"));
    let decoded = std::fs::read(&file).ok().and_then(|b| forest_core::paa::decode(&b, size as u32).ok());
    let mut rgba = Vec::with_capacity(size * size * 4);
    let mut sum = [0u64; 3];
    let found = decoded.is_some();
    match decoded {
        Some(t) => {
            let (w, h) = (t.width as usize, t.height as usize);
            for y in 0..size {
                for x in 0..size {
                    let p = (y * h / size * w + x * w / size) * 4;
                    rgba.extend_from_slice(&[t.rgba[p], t.rgba[p + 1], t.rgba[p + 2], t.rgba[p + 3]]);
                    for c in 0..3 {
                        sum[c] += t.rgba[p + c] as u64;
                    }
                }
            }
        }
        None => {
            for _ in 0..size * size {
                rgba.extend_from_slice(&[fallback[0], fallback[1], fallback[2], 255]);
            }
            for c in 0..3 {
                sum[c] = fallback[c] as u64 * (size * size) as u64;
            }
        }
    }
    let n = (size * size).max(1) as u64;
    (rgba, [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8], found)
}

/// How a surface looks from above: its colour, and the pattern of light and dark of its
/// texture, small enough that a texel is about a pixel of the satellite.
///
/// The colour textures of the game's surfaces are dark and brownish on purpose: in the game the
/// colour of the ground comes from the satellite image, and the texture adds its pattern. So
/// the colour is chosen for each surface (see `ground_colour`), and only the pattern is taken
/// from the texture.
#[derive(Clone, Debug)]
pub struct LayerLook {
    pub colour: [u8; 3],
    /// Brightness of each texel against the texture's average, `side` × `side`.
    pub pattern: Vec<f32>,
    pub side: usize,
    /// The texture for [`SatGenStyle::Textures`], from the largest copy to the smallest.
    mips: Vec<Mip>,
}

/// A copy of a surface texture of `side` × `side` texels: red, green and blue against the
/// texture's average, and how far the texel stands out (its brightness, about -1 to 1).
#[derive(Clone, Debug)]
struct Mip {
    side: usize,
    texels: Vec<[f32; 4]>,
}

impl Mip {
    /// The texture at `u`, `v` (in repeats), smooth between texels.
    #[inline]
    fn at(&self, u: f32, v: f32) -> [f32; 4] {
        let n = self.side;
        let (fx, fy) = (u.rem_euclid(1.0) * n as f32, v.rem_euclid(1.0) * n as f32);
        let (x0, y0) = (fx as usize % n, fy as usize % n);
        let (a, b) = (fx.fract(), fy.fract());
        let (x1, y1) = ((x0 + 1) % n, (y0 + 1) % n);
        let (p, q) = (&self.texels[y0 * n + x0], &self.texels[y0 * n + x1]);
        let (r, s) = (&self.texels[y1 * n + x0], &self.texels[y1 * n + x1]);
        std::array::from_fn(|i| (p[i] * (1.0 - a) + q[i] * a) * (1.0 - b) + (r[i] * (1.0 - a) + s[i] * a) * b)
    }
}

/// The copies of an RGBA texture of `size` × `size`, each half the side of the one before. The
/// textures are dark: `lift` is added so that a step of one in a channel near black does not
/// become a strong colour.
fn mips(rgba: &[u8], size: usize, lift: f32) -> Vec<Mip> {
    let px: Vec<[f32; 3]> = rgba.chunks_exact(4).take(size * size).map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    if size == 0 || px.len() < size * size {
        return vec![Mip { side: 1, texels: vec![[1.0, 1.0, 1.0, 0.0]] }];
    }
    let mut mean = [0.0f64; 3];
    for p in &px {
        for c in 0..3 {
            mean[c] += p[c] as f64;
        }
    }
    let mean = mean.map(|v| (v / px.len() as f64) as f32);
    let (mut side, mut level) = (size, px);
    let mut out = Vec::new();
    loop {
        let lum = |p: &[f32; 3]| 0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2];
        let middle = lum(&mean);
        let spread = (level.iter().map(|p| (lum(p) - middle).powi(2)).sum::<f32>() / level.len() as f32).sqrt();
        let texels = level.iter().map(|p| {
            let k: [f32; 3] = std::array::from_fn(|c| ((p[c] + lift) / (mean[c] + lift)).clamp(0.2, 3.0));
            let out = if spread > 0.1 { ((lum(p) - middle) / (2.0 * spread)).clamp(-1.0, 1.0) } else { 0.0 };
            [k[0], k[1], k[2], out]
        }).collect();
        out.push(Mip { side, texels });
        if side < 2 {
            return out;
        }
        let half = side / 2;
        level = (0..half * half).map(|i| {
            let (x, y) = (i % half * 2, i / half * 2);
            let q = [&level[y * side + x], &level[y * side + x + 1], &level[(y + 1) * side + x], &level[(y + 1) * side + x + 1]];
            std::array::from_fn(|c| q.iter().map(|p| p[c]).sum::<f32>() / 4.0)
        }).collect();
        side = half;
    }
}

impl LayerLook {
    /// A look of `colour` with the pattern of an RGBA texture of `size` × `size`, scaled down
    /// to `side` texels.
    pub fn new(colour: [u8; 3], rgba: &[u8], size: usize, side: usize) -> Self {
        let side = side.clamp(1, size.max(1));
        let step = size / side;
        let lum = |p: usize| 0.299 * rgba[p] as f32 + 0.587 * rgba[p + 1] as f32 + 0.114 * rgba[p + 2] as f32;
        let mut pattern = Vec::with_capacity(side * side);
        for y in 0..side {
            for x in 0..side {
                let (mut s, mut n) = (0.0f32, 0u32);
                for sy in (y * step..(y + 1) * step).step_by((step / 4).max(1)) {
                    for sx in (x * step..(x + 1) * step).step_by((step / 4).max(1)) {
                        let p = (sy * size + sx) * 4;
                        if p + 2 < rgba.len() {
                            s += lum(p);
                            n += 1;
                        }
                    }
                }
                pattern.push(s / n.max(1) as f32);
            }
        }
        let mean = pattern.iter().sum::<f32>() / pattern.len().max(1) as f32;
        for v in &mut pattern {
            *v = if mean > 1.0 { (*v / mean).clamp(0.3, 2.5) } else { 1.0 };
        }
        Self { colour, pattern, side, mips: mips(rgba, size, 8.0) }
    }
    /// A plain colour without a pattern.
    pub fn plain(colour: [u8; 3]) -> Self {
        Self { colour, pattern: vec![1.0], side: 1, mips: vec![Mip { side: 1, texels: vec![[1.0, 1.0, 1.0, 0.0]] }] }
    }
    /// The look whose colour goes from the one chosen for the surface (0) to the average of
    /// its texture (1).
    pub fn toned(mut self, average: [u8; 3], k: f32) -> Self {
        let k = k.clamp(0.0, 1.0);
        self.colour = std::array::from_fn(|c| (self.colour[c] as f32 * (1.0 - k) + average[c] as f32 * k).round() as u8);
        self
    }
    /// The copy of the texture with the detail pixels of `metres_per_pixel` can show, when one
    /// repeat covers `repeat_m`. It is a little sharper than that, which gives the fine grain
    /// of a photo.
    fn mip_for(&self, repeat_m: f32, metres_per_pixel: f32) -> &Mip {
        let need = repeat_m / metres_per_pixel.max(0.01) * 1.4;
        self.mips.iter().rev().find(|m| m.side as f32 >= need).unwrap_or(&self.mips[0])
    }
    #[inline]
    fn pattern_at(&self, u: f32, v: f32) -> f32 {
        let x = (u.rem_euclid(1.0) * self.side as f32) as usize % self.side;
        let y = (v.rem_euclid(1.0) * self.side as f32) as usize % self.side;
        self.pattern[y * self.side + x]
    }
}

/// A colour of the ground as seen from above for a surface, guessed from its name; grey when
/// the name says nothing known.
pub fn ground_colour(name: &str) -> [u8; 3] {
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    if has(&["asphalt", "tarmac"]) || (has(&["road"]) && !has(&["broad"])) {
        [62, 62, 60]
    } else if has(&["concrete", "pavement", "tiles", "sidewalk", "plaster", "industr"]) {
        [118, 114, 106]
    } else if has(&["rock", "stone", "stony", "cliff", "boulder"]) {
        [112, 108, 98]
    } else if has(&["sand", "beach", "dune"]) {
        [172, 156, 118]
    } else if has(&["gravel"]) {
        [124, 114, 96]
    } else if has(&["desert"]) {
        [160, 138, 100]
    } else if has(&["volcanic", "lava"]) {
        [94, 78, 66]
    } else if has(&["mud", "swamp", "marsh", "bog", "wet"]) {
        [74, 70, 48]
    } else if has(&["dirt", "soil", "ground", "path", "track"]) {
        [112, 92, 66]
    } else if has(&["stubble", "field", "crop", "wheat", "hay", "farm"]) {
        [150, 138, 84]
    } else if has(&["snow", "ice"]) {
        [222, 226, 232]
    } else if has(&["conifer", "pine", "spruce", "needle"]) {
        [48, 62, 36]
    } else if has(&["forest", "broadleaf", "leaf", "wood", "moss"]) {
        [62, 76, 40]
    } else if has(&["grass_brown"]) {
        [112, 98, 64]
    } else if has(&["grass_dry", "dry", "steppe", "heath"]) {
        [128, 122, 72]
    } else if has(&["grass", "meadow", "lawn", "green"]) {
        [84, 102, 52]
    } else {
        [110, 108, 92]
    }
}

/// How the surfaces of a map are painted, as [`read_looks`] reads it.
#[derive(Clone, Debug)]
pub struct Looks {
    pub layers: Vec<LayerLook>,
    samples: Option<looks::Samples>,
    /// Pieces of the satellite images of the game that could not be read.
    missing_pieces: usize,
}

impl From<Vec<LayerLook>> for Looks {
    fn from(layers: Vec<LayerLook>) -> Self {
        Self { layers, samples: None, missing_pieces: 0 }
    }
}

/// The colour a surface is painted in: `chosen`, unless it is still the one guessed from the
/// name and the style has its own.
pub fn style_colour(style: SatGenStyle, name: &str, chosen: [u8; 3]) -> [u8; 3] {
    dried_colour(style, name, chosen, 0.0)
}

/// [`style_colour`] with the grass dried to straw by `dry`, 0 to 1. Tall grass stays greener.
fn dried_colour(style: SatGenStyle, name: &str, chosen: [u8; 3], dry: f32) -> [u8; 3] {
    match style.look() {
        Some(look) if chosen == ground_colour(name) => look.dried(name, dry),
        _ => chosen,
    }
}

/// How each surface layer is painted, from the textures on the work drive under `root` and the
/// colour of each layer, for an image of `mpp` metres a pixel; and how many textures could not
/// be read. The style Colours needs none of them, so it counts none.
pub fn read_looks(root: &std::path::Path, layers: &[crate::world::SurfaceLayer], colours: &[[u8; 3]], s: &SatGenSettings, mpp: f32) -> (Looks, usize) {
    let side = s.texture_side(mpp);
    let mut missing = 0;
    let looks = layers.iter().zip(colours).map(|(l, colour)| {
        let colour = dried_colour(s.style, &l.name, *colour, s.dry_grass);
        let (rgba, average, found) = layer_texture(root, &l.texture, colour, 512);
        let look = LayerLook::new(colour, &rgba, 512, side);
        if s.style == SatGenStyle::Colours {
            return look;
        }
        missing += !found as usize;
        if s.style.look().is_some() { look } else { look.toned(average, s.texture_colour) }
    }).collect();
    let samples = s.style.look().map(|look| looks::Samples::read(root, look));
    let (samples, missing_pieces) = samples.map_or((None, 0), |(s, n)| (Some(s), n));
    (Looks { layers: looks, samples, missing_pieces }, missing)
}

/// The average colour of the satellite image over each surface of the mask, for surfaces that
/// cover enough of it to tell; read on a grid of about `samples` points a side.
pub fn colours_from_satellite(w: &World, samples: usize) -> Vec<Option<[u8; 3]>> {
    let Some(sat) = &w.satellite else { return vec![None; w.layers.len()] };
    let size = w.meta.size_m();
    let mut sum = vec![[0u64; 4]; w.layers.len()];
    let n = samples.max(2);
    for j in 0..n {
        for i in 0..n {
            let (x, z) = ((i as f32 + 0.5) / n as f32 * size, (j as f32 + 0.5) / n as f32 * size);
            let l = w.mask.sample(x, z, size) as usize;
            let Some(s) = sum.get_mut(l) else { continue };
            let px = ((x / size * sat.width as f32) as usize).min(sat.width - 1);
            let py = (((1.0 - z / size) * sat.height as f32) as usize).min(sat.height - 1);
            let p = (py * sat.width + px) * 3;
            for c in 0..3 {
                s[c] += sat.data[p + c] as u64;
            }
            s[3] += 1;
        }
    }
    sum.iter().map(|s| (s[3] >= 20).then(|| [(s[0] / s[3]) as u8, (s[1] / s[3]) as u8, (s[2] / s[3]) as u8])).collect()
}

/// How the surfaces are painted into a satellite made from the mask.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SatGenStyle {
    /// The colour of each surface with the light and dark pattern of its texture.
    #[default]
    Colours,
    /// The textures of the surfaces, toned to their colours and grown into each other.
    Textures,
    /// The dark meadows and forests of the satellite image of Chernarus.
    Chernarus,
    /// The greener meadows, stubble and forests of Livonia.
    Livonia,
    /// The brown tundra, snow and lone trees of Sakhal.
    Sakhal,
}

impl SatGenStyle {
    /// The map of the game the style looks like.
    /// The colour of inland water in the satellite of a map of the game.
    pub fn water_colour(self) -> Option<[u8; 3]> {
        self.look().map(|l| l.water())
    }

    fn look(self) -> Option<&'static looks::Look> {
        match self {
            Self::Colours | Self::Textures => None,
            Self::Chernarus => Some(&looks::CHERNARUS),
            Self::Livonia => Some(&looks::LIVONIA),
            Self::Sakhal => Some(&looks::SAKHAL),
        }
    }
    /// Whether it looks like a map of the game.
    pub fn is_map(self) -> bool {
        self.look().is_some()
    }
}

/// The settings of a satellite made from the mask.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SatGenSettings {
    pub style: SatGenStyle,
    /// With [`SatGenStyle::Textures`]: how far the colour goes from the one chosen for the
    /// surface (0) to the average of its texture (1).
    pub texture_colour: f32,
    /// Metres one repeat of a surface texture covers.
    pub texture_m: f32,
    /// How much of the light and dark pattern of the texture shows, 0 to 1.
    pub detail: f32,
    /// Width of the ragged, soft edge between two surfaces, in metres.
    pub blend_m: f32,
    /// How much larger patches are lighter or darker, 0 to 1, and their size in metres.
    pub variation: f32,
    pub variation_m: f32,
    /// How strongly the hills are shaded, 0 to 1, and where the sun stands (degrees from north,
    /// clockwise).
    pub hillshade: f32,
    pub sun_deg: f32,
    /// Ground under the sea level is drawn as water, darker the deeper it is.
    pub water: bool,
    pub water_colour: [u8; 3],
    pub seed: u32,
    /// How a satellite made on shapes fades into the image round it.
    pub edge: SoftEdge,
    /// How far the grass has dried to straw in the styles of a map, 0 to 1; a biome sets it.
    #[serde(skip_serializing_if = "no_straw")]
    pub dry_grass: f32,
}

fn no_straw(v: &f32) -> bool {
    *v == 0.0
}

/// How a satellite painted on part of the map fades into the image already there: over a band
/// `width_m` wide inside its outline, which reaches in by up to 1.5 × `ragged_m` in tongues, as
/// two biomes meet.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SoftEdge {
    pub width_m: f32,
    pub ragged_m: f32,
}

impl Default for SoftEdge {
    fn default() -> Self {
        Self { width_m: 30.0, ragged_m: 25.0 }
    }
}

impl SoftEdge {
    /// How much of the new image shows `d` metres inside its outline, 0 to 1.
    #[inline]
    fn strength(&self, noise: &Perlin, d: f32, x: f32, z: f32) -> f32 {
        let (ragged, width) = (self.ragged_m.max(0.0), self.width_m.max(0.5));
        // Large tongues, then patches within the band, so that it does not look blurred.
        let mut d = d;
        if ragged > 0.0 {
            let s = (ragged * 4.0).max(20.0);
            d -= (noise.fbm(x / s, z / s, 3, 0.5, 2.0) * 1.4 + 1.0).clamp(0.0, 2.0) * ragged * 0.75;
        }
        let f = (width * 0.4).max(4.0);
        d -= (noise.fbm(x / f + 57.3, z / f - 21.9, 3, 0.6, 2.1) * 1.6 + 1.0).clamp(0.0, 2.0) * width * 0.5;
        if d <= 0.0 {
            return 0.0;
        }
        let t = (d / (width * 0.35)).min(1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// How far into the area the edge can reach, in metres.
    fn reach(&self) -> f32 {
        self.width_m.max(0.5) * 1.35 + self.ragged_m.max(0.0) * 1.5
    }
}

/// Fades the tiles of a new satellite of `width` × `height` pixels, `mpp` metres a pixel, into
/// the image round them: each pixel is weakened by how far it lies inside the area the tiles
/// cover (where their alpha is above 0). The edge of the image counts as inside, so the area
/// does not fade where it meets the edge of the map.
pub fn soften_edges(tiles: &mut HashMap<Key, Tile>, width: usize, height: usize, mpp: f32, edge: SoftEdge, seed: u32) {
    if tiles.is_empty() || mpp <= 0.0 {
        return;
    }
    let noise = Perlin::new(seed as u64 ^ 0xed6e);
    let reach_px = (edge.reach() / mpp).ceil() as i64;
    // The distances are found on a grid of `step` pixels, at most about 48 cells round a tile.
    let step = (reach_px / 48).max(1);
    let margin = (reach_px / step + 2) * step;
    let inside = |px: i64, py: i64| -> bool {
        if px < 0 || py < 0 || px >= width as i64 || py >= height as i64 {
            return true;
        }
        let key = ((px as usize / TILE) as u16, (py as usize / TILE) as u16);
        tiles.get(&key).is_some_and(|t| t[((py as usize % TILE) * TILE + px as usize % TILE) * 4 + 3] > 0)
    };
    let new: Vec<(Key, Tile)> = tiles.par_iter().filter_map(|(&key, tile)| {
        let (ox, oy) = (key.0 as i64 * TILE as i64 - margin, key.1 as i64 * TILE as i64 - margin);
        let n = ((TILE as i64 + 2 * margin) / step + 1) as usize;
        // Chamfer distance, in cells, to the nearest cell outside.
        const FAR: f32 = 1e9;
        let mut d = vec![FAR; n * n];
        let mut any = false;
        for j in 0..n {
            for i in 0..n {
                if !inside(ox + i as i64 * step + step / 2, oy + j as i64 * step + step / 2) {
                    d[j * n + i] = 0.0;
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }
        let (a, b) = (1.0f32, std::f32::consts::SQRT_2);
        for j in 0..n {
            for i in 0..n {
                let mut v = d[j * n + i];
                if i > 0 { v = v.min(d[j * n + i - 1] + a); }
                if j > 0 {
                    v = v.min(d[(j - 1) * n + i] + a);
                    if i > 0 { v = v.min(d[(j - 1) * n + i - 1] + b); }
                    if i + 1 < n { v = v.min(d[(j - 1) * n + i + 1] + b); }
                }
                d[j * n + i] = v;
            }
        }
        for j in (0..n).rev() {
            for i in (0..n).rev() {
                let mut v = d[j * n + i];
                if i + 1 < n { v = v.min(d[j * n + i + 1] + a); }
                if j + 1 < n {
                    v = v.min(d[(j + 1) * n + i] + a);
                    if i + 1 < n { v = v.min(d[(j + 1) * n + i + 1] + b); }
                    if i > 0 { v = v.min(d[(j + 1) * n + i - 1] + b); }
                }
                d[j * n + i] = v;
            }
        }
        let at = |fx: f32, fy: f32| {
            let (i, j) = ((fx.max(0.0) as usize).min(n - 2), (fy.max(0.0) as usize).min(n - 2));
            let (s, t) = ((fx - i as f32).clamp(0.0, 1.0), (fy - j as f32).clamp(0.0, 1.0));
            let row = |j: usize| d[j * n + i] * (1.0 - s) + d[j * n + i + 1] * s;
            row(j) * (1.0 - t) + row(j + 1) * t
        };
        let mut out = tile.as_ref().clone();
        let mut changed = false;
        for (k, p) in out.chunks_exact_mut(4).enumerate() {
            if p[3] == 0 {
                continue;
            }
            let (px, py) = (key.0 as i64 * TILE as i64 + (k % TILE) as i64, key.1 as i64 * TILE as i64 + (k / TILE) as i64);
            let cell = |v: i64, o: i64| (v - o) as f32 / step as f32 - 0.5;
            // Half a cell: a pixel next to the outline is half a cell from it.
            let metres = ((at(cell(px, ox), cell(py, oy)) - 0.5) * step as f32 + 0.5).max(0.0) * mpp;
            if metres >= edge.reach() {
                continue;
            }
            let (x, z) = ((px as f32 + 0.5) * mpp, (height as f32 - py as f32 - 0.5) * mpp);
            p[3] = (p[3] as f32 * edge.strength(&noise, metres, x, z)).round() as u8;
            changed = true;
        }
        changed.then(|| (key, Arc::new(out)))
    }).collect();
    for (key, tile) in new {
        if tile.chunks_exact(4).any(|p| p[3] > 0) {
            tiles.insert(key, tile);
        } else {
            tiles.remove(&key);
        }
    }
}

impl Default for SatGenSettings {
    fn default() -> Self {
        Self { style: SatGenStyle::Colours, texture_colour: 0.25, texture_m: 8.0, detail: 0.6, blend_m: 3.0, variation: 0.18, variation_m: 140.0, hillshade: 0.4, sun_deg: 315.0, water: true, water_colour: [44, 66, 74], seed: 1, edge: SoftEdge::default(), dry_grass: 0.0 }
    }
}

impl SatGenSettings {
    /// The usual settings of a style. Textures look best laid larger than in the game, with
    /// more of their pattern and a wider edge.
    pub fn for_style(style: SatGenStyle) -> Self {
        match style {
            SatGenStyle::Colours => Self::default(),
            SatGenStyle::Textures => Self { style, texture_m: 16.0, detail: 0.75, blend_m: 8.0, ..Self::default() },
            SatGenStyle::Chernarus | SatGenStyle::Livonia | SatGenStyle::Sakhal => {
                let water_colour = style.look().map_or([52, 62, 40], |l| l.water());
                Self { style, texture_m: 16.0, detail: 1.0, blend_m: 5.0, variation: 0.14, hillshade: 0.2, water_colour, ..Self::default() }
            }
        }
    }
    /// Changes the style. The settings the styles differ in take the usual value of the new
    /// one, unless they were changed from that of the old one.
    pub fn set_style(&mut self, style: SatGenStyle) {
        let (old, new) = (Self::for_style(self.style), Self::for_style(style));
        self.style = style;
        for (v, from, to) in [
            (&mut self.texture_m, old.texture_m, new.texture_m),
            (&mut self.detail, old.detail, new.detail),
            (&mut self.blend_m, old.blend_m, new.blend_m),
            (&mut self.variation, old.variation, new.variation),
            (&mut self.hillshade, old.hillshade, new.hillshade),
        ] {
            if *v == from {
                *v = to;
            }
        }
        if self.water_colour == old.water_colour {
            self.water_colour = new.water_colour;
        }
    }
    /// Texels a surface texture needs for one of them to fall on about one pixel of an image
    /// of `metres_per_pixel`.
    pub fn texture_side(&self, metres_per_pixel: f32) -> usize {
        ((self.texture_m / metres_per_pixel.max(0.01)).round() as usize).clamp(2, 512)
    }
}

/// How many times larger than its own size a texture is laid the second time.
const LARGE: f32 = 7.3;

/// Paints the ground with the textures of the surfaces ([`SatGenStyle::Textures`]), or as the
/// countryside of a map of the game.
struct TexturePainter<'a> {
    w: &'a World,
    size: f32,
    looks: &'a [LayerLook],
    country: Option<looks::Country<'a>>,
    /// Metres a pixel of the image covers.
    mpp: f32,
    /// The copies of each texture for its own size and for the large one.
    mips: Vec<(&'a Mip, &'a Mip)>,
    turns: [(f32, f32); 64],
    texture_m: f32,
    detail: f32,
    blend: f32,
    noise: Perlin,
    seed: u32,
}

/// Points of a disc of radius one a pixel reads the mask at, with their weights.
const DISC: [[f32; 3]; 9] = [
    [0.0, 0.0, 2.0],
    [0.35, 0.0, 0.9],
    [-0.258, 0.236, 0.9],
    [0.031, -0.353, 0.9],
    [0.43, 0.561, 0.6],
    [-0.696, -0.123, 0.6],
    [0.596, -0.38, 0.6],
    [-0.234, 0.863, 0.4],
    [-0.35, -0.87, 0.4],
];

#[inline]
fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

impl<'a> TexturePainter<'a> {
    fn new(w: &'a World, looks: &'a [LayerLook], country: Option<looks::Country<'a>>, s: &SatGenSettings, metres_per_pixel: f32) -> Self {
        let texture_m = s.texture_m.max(0.1);
        Self {
            w,
            size: w.meta.size_m(),
            looks,
            country,
            mpp: metres_per_pixel,
            mips: looks.iter().map(|l| (l.mip_for(texture_m, metres_per_pixel), l.mip_for(texture_m * LARGE, metres_per_pixel))).collect(),
            turns: std::array::from_fn(|i| (i as f32 / 64.0 * std::f32::consts::TAU).sin_cos()),
            texture_m,
            detail: s.detail.clamp(0.0, 1.0),
            blend: s.blend_m.max(0.0),
            noise: Perlin::new(s.seed as u64 ^ 0xb1e4d),
            seed: s.seed,
        }
    }

    /// A texture at `u`, `v` (in repeats) without a repeat that shows: the plane is cut into
    /// triangles, each corner has the texture turned and moved its own way, and the three are
    /// mixed.
    #[inline]
    fn untiled(&self, mip: &Mip, u: f32, v: f32, seed: u32) -> [f32; 4] {
        self.untiled_turned(mip, u, v, seed, None)
    }

    /// The same, with each copy turned by at most `spread` radians to either side instead of
    /// any way: a texture with streaks in one direction, as drifts of snow, would show straight
    /// seams where copies turned apart meet.
    #[inline]
    fn untiled_turned(&self, mip: &Mip, u: f32, v: f32, seed: u32, spread: Option<f32>) -> [f32; 4] {
        if mip.side == 1 {
            return mip.texels[0];
        }
        let (gx, gy) = (u * 1.3 - v * 0.7506, v * 1.5011);
        let (ix, iy) = (gx.floor(), gy.floor());
        let (a, b) = (gx - ix, gy - iy);
        let (ix, iy) = (ix as i32, iy as i32);
        let corners = if a + b < 1.0 {
            [(ix, iy, 1.0 - a - b), (ix + 1, iy, a), (ix, iy + 1, b)]
        } else {
            [(ix + 1, iy + 1, a + b - 1.0), (ix, iy + 1, 1.0 - a), (ix + 1, iy, 1.0 - b)]
        };
        let (mut sum, mut total, mut squares) = ([0.0f32; 4], 0.0f32, 0.0f32);
        for (cx, cy, k) in corners {
            let k = k * k * k;
            if k < 0.004 {
                continue;
            }
            let h = hash(cx, cy, seed);
            let (sin, cos) = match spread {
                None => self.turns[(h >> 26) as usize],
                Some(s) => (((h >> 26) as f32 / 63.0 * 2.0 - 1.0) * s).sin_cos(),
            };
            let (du, dv) = ((h & 0xfff) as f32 / 4096.0, ((h >> 12) & 0xfff) as f32 / 4096.0);
            let t = mip.at(u * cos - v * sin + du, u * sin + v * cos + dv);
            for c in 0..4 {
                sum[c] += t[c] * k;
            }
            total += k;
            squares += k * k;
        }
        // Mixing evens the texture out; its contrast is brought back.
        let back = total / squares.sqrt();
        let middle = [1.0, 1.0, 1.0, 0.0];
        std::array::from_fn(|c| middle[c] + (sum[c] / total - middle[c]) * back)
    }

    /// The colour of surface `l` at a place, and how far its texture stands out there.
    #[inline]
    fn surface(&self, l: usize, x: f32, z: f32) -> ([f32; 3], f32) {
        if let (Some(country), Some(look)) = (&self.country, self.looks.get(l)) {
            if let Some(c) = country.surface(self, l, look.colour.map(f32::from), x, z) {
                return c;
            }
        }
        let (Some(look), Some((own, large))) = (self.looks.get(l), self.mips.get(l)) else { return ([128.0; 3], 0.0) };
        let seed = self.seed.wrapping_mul(31).wrapping_add(l as u32);
        let a = self.untiled(own, x / self.texture_m, z / self.texture_m, seed);
        let far = self.texture_m * LARGE;
        let b = self.untiled(large, x / far, z / far, seed ^ 0x5bd1);
        let c = std::array::from_fn(|c| {
            let k = (1.0 + (a[c] - 1.0) * self.detail) * (1.0 + (b[c] - 1.0) * self.detail * 0.6);
            look.colour[c] as f32 * k.max(0.15)
        });
        let c = match &self.country { Some(o) => o.shaded(self, l, c, x, self.size - z), None => c };
        (c, a[3] * 0.6 + b[3] * 0.4)
    }

    /// The colour of the ground at a place, with the mask read `wander` metres away from it.
    fn ground(&self, x: f32, z: f32, wander: (f32, f32), pixel: (usize, usize)) -> [f32; 3] {
        let (mx, mz) = (x + wander.0, z + wander.1);
        if self.blend <= 0.0 {
            let l = self.w.mask.sample(mx, mz, self.size);
            return self.surface(l as usize, x, z).0;
        }
        // How much of each surface lies round the place. The disc is turned for every pixel, so
        // the few points it has leave no steps.
        let (sin, cos) = self.turns[(hash(pixel.0 as i32, pixel.1 as i32, self.seed) >> 26) as usize];
        let mut near: [(u8, f32); DISC.len()] = [(0, 0.0); DISC.len()];
        let mut n = 0;
        for [dx, dz, k] in DISC {
            let (dx, dz) = ((dx * cos - dz * sin) * self.blend, (dx * sin + dz * cos) * self.blend);
            let l = self.w.mask.sample(mx + dx, mz + dz, self.size);
            match near[..n].iter_mut().find(|(o, _)| *o == l) {
                Some((_, sum)) => *sum += k,
                None => {
                    near[n] = (l, k);
                    n += 1;
                }
            }
        }
        if n == 1 {
            return self.surface(near[0].0 as usize, x, z).0;
        }
        // The surface that stands out more wins more of the edge, as grass grows over soil and
        // stones show through grass, in tongues a few metres wide.
        let step = self.blend * 1.5;
        let (mut sum, mut total) = ([0.0f32; 3], 0.0f32);
        for &(l, k) in &near[..n] {
            let (c, out) = self.surface(l as usize, x, z);
            let shift = l as f32 * 37.7;
            let tongue = self.noise.fbm(x / step + shift, z / step - shift, 2, 0.5, 2.0);
            let k = k * (out * 1.2 + tongue * 1.5).exp();
            let k = k * k;
            for i in 0..3 {
                sum[i] += c[i] * k;
            }
            total += k;
        }
        sum.map(|v| v / total.max(1e-6))
    }
}

/// The tiles of a satellite of `width` × `height` pixels made from the mask, the terrain and
/// the looks of the surfaces. `cover` says how much of each pixel it covers (0 to 255, by
/// tile); `None` covers the whole image.
pub fn from_mask(w: &World, looks: &Looks, s: &SatGenSettings, width: usize, height: usize, cover: Option<&HashMap<Key, Vec<u8>>>, job: &Job) -> HashMap<Key, Tile> {
    let size = w.meta.size_m();
    let (cols, rows) = (width.div_ceil(TILE), height.div_ceil(TILE));
    let keys: Vec<Key> = match cover {
        Some(c) => c.keys().copied().collect(),
        None => (0..rows).flat_map(|y| (0..cols).map(move |x| (x as u16, y as u16))).collect(),
    };
    let noise = Perlin::new(s.seed as u64);
    let warp = Perlin::new(s.seed as u64 ^ 0x5eed);
    let light = sun(s.sun_deg);
    let fallback = LayerLook::plain([128, 128, 128]);
    let look = |l: u8| looks.layers.get(l as usize).unwrap_or(&fallback);
    let (px_x, px_z) = (size / width as f32, size / height as f32);
    let blend = s.blend_m.max(0.0);
    // Points round a pixel whose surfaces it mixes, as offsets in units of the blend width.
    const AROUND: [[f32; 2]; 5] = [[0.0, 0.0], [0.5, 0.0], [-0.5, 0.0], [0.0, 0.5], [0.0, -0.5]];
    let kinds: Vec<looks::Ground> = w.layers.iter().map(|l| looks::ground_of(&l.name)).collect();
    if looks.missing_pieces > 0 {
        job.log(missing_pieces(looks.missing_pieces));
    }
    let map = s.style.look();
    let simple = map.filter(|_| looks.samples.is_none()).map(looks::Samples::simple);
    let country = map.zip(looks.samples.as_ref().or(simple.as_ref())).map(|(look, p)| looks::Country::new(w, look, &kinds, p, s.seed));
    let painter = (s.style != SatGenStyle::Colours).then(|| TexturePainter::new(w, &looks.layers, country, s, px_x));
    let tint = Perlin::new(s.seed as u64 ^ 0x7147);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let total = keys.len().max(1);
    keys.par_iter().filter_map(|&key| {
        if job.cancelled() {
            return None;
        }
        let cov = cover.and_then(|c| c.get(&key));
        let mut tile = vec![0u8; TILE * TILE * 4];
        let mut any = false;
        for ty in 0..TILE {
            let py = key.1 as usize * TILE + ty;
            if py >= height {
                break;
            }
            for tx in 0..TILE {
                let px = key.0 as usize * TILE + tx;
                if px >= width {
                    break;
                }
                let t = ty * TILE + tx;
                let alpha = cov.map_or(255, |c| c[t]);
                if alpha == 0 {
                    continue;
                }
                let x = (px as f32 + 0.5) * px_x;
                let z = size - (py as f32 + 0.5) * px_z;
                // Ragged edges: the points the mask is read at wander with the noise.
                let (wx, wz) = if blend > 0.0 {
                    (warp.fbm(x / (blend * 4.0), z / (blend * 4.0), 3, 0.5, 2.0) * blend, warp.fbm(z / (blend * 4.0) + 31.7, x / (blend * 4.0) - 11.3, 3, 0.5, 2.0) * blend)
                } else {
                    (0.0, 0.0)
                };
                let mut c = if let Some(p) = &painter {
                    p.ground(x, z, (wx, wz), (px, py))
                } else {
                    let (u, v) = (x / s.texture_m.max(0.1), z / s.texture_m.max(0.1));
                    let mut c = [0.0f32; 3];
                    let samples: &[[f32; 2]] = if blend > 0.0 { &AROUND } else { &AROUND[..1] };
                    for o in samples {
                        let l = look(w.mask.sample(x + wx + o[0] * blend, z + wz + o[1] * blend, size));
                        let k = 1.0 + (l.pattern_at(u, v) - 1.0) * s.detail;
                        for (c, v) in c.iter_mut().zip(l.colour) {
                            *c += v as f32 * k;
                        }
                    }
                    let n = samples.len() as f32;
                    c.map(|v| v / n)
                };
                if s.variation > 0.0 && s.variation_m > 0.0 {
                    let v = noise.fbm(x / s.variation_m, z / s.variation_m, 4, 0.5, 2.0);
                    let k = 1.0 + v * s.variation;
                    c = c.map(|x| x * k);
                    if painter.is_some() {
                        // Some meadows are greener, others drier; grey ground and snow keep their colour.
                        let far = s.variation_m * 1.7;
                        let v = tint.fbm(x / far, z / far, 3, 0.5, 2.0) * s.variation;
                        let v = v * ((c[1] - c[2]) / c[1].max(1.0) * 2.5).clamp(0.0, 1.0);
                        c = [c[0] * (1.0 + v * 0.8), c[1], c[2] * (1.0 - v * 0.3)];
                    }
                }
                if s.hillshade > 0.0 {
                    let k = hill(w, x, z, light, s.hillshade);
                    c = c.map(|x| x * k);
                }
                if s.water {
                    let depth = w.meta.sea_level - w.height.sample(x, z);
                    if depth > 0.0 {
                        // Shallow water shows the ground through it; deeper it is the water's colour.
                        let a = (0.45 + depth / 6.0).min(1.0);
                        let deep = (1.0 - (depth / 40.0).min(0.6)).max(0.4);
                        for k in 0..3 {
                            c[k] = c[k] * (1.0 - a) + s.water_colour[k] as f32 * deep * a;
                        }
                    }
                }
                let p = t * 4;
                for k in 0..3 {
                    tile[p + k] = c[k].round().clamp(0.0, 255.0) as u8;
                }
                tile[p + 3] = alpha;
                any = true;
            }
        }
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        job.set_progress(n as f32 / total as f32);
        any.then(|| (key, Arc::new(tile)))
    }).collect()
}

/// Said when pieces of the satellite images of the game could not be read.
pub fn missing_pieces(n: usize) -> String {
    format!("{n} pieces of the satellite images of the game could not be read from the work drive: simple patterns take their place")
}

/// Where the light of the hill shading comes from, for a sun `deg` degrees from north.
fn sun(deg: f32) -> [f32; 3] {
    let (az, el) = (deg.to_radians(), 45f32.to_radians());
    [az.sin() * el.cos(), el.sin(), az.cos() * el.cos()]
}

/// How light a slope is in that light, shaded with `strength` 0 to 1.
fn hill(w: &World, x: f32, z: f32, light: [f32; 3], strength: f32) -> f32 {
    let n = w.height.normal(x, z);
    let lit = (n[0] * light[0] + n[1] * light[1] + n[2] * light[2]).max(0.0) / light[1];
    1.0 + (lit - 1.0) * strength
}

/// The field a place lies in, as [`paint_fields`] needs it.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    /// The surface layer it is sown with.
    pub surface: u8,
    /// Tells one field from another, and one border from another.
    pub id: u32,
    pub border: u32,
    /// Metres to the nearest border, and to the edge of the whole polygon.
    pub border_m: f32,
    pub edge_m: f32,
    /// Metres from the middle of the field along its rows and across them; they bend with it.
    pub rows: [f32; 2],
}

/// The Perlin noise used for field row bands on both the satellite image and multi-surface masks.
pub fn field_noise(seed: u32) -> crate::noise::Perlin {
    crate::noise::Perlin::new(seed as u64 ^ 0xf1e1d)
}

/// Wavy pass-of-the-machine band value at `f`, roughly in `-1..1` (positive on lighter lines,
/// negative on darker lines). Shared by the satellite painter and the multi-surface field mask so
/// both follow the exact same lines.
pub fn field_strip_noise(noise: &crate::noise::Perlin, f: &Plot, seed: u32, turned: f32) -> f32 {
    let unit = |h: u32| (h & 0xffff) as f32 / 65536.0;
    let id = hash(f.id as i32, (f.id >> 16) as i32, seed ^ 0x77);
    let [u, v] = if unit(id.rotate_left(5)) < turned { [f.rows[1], f.rows[0]] } else { f.rows };
    noise.fbm(u / 160.0 + unit(id) * 91.0, v / 13.0, 3, 0.6, 2.2)
}

/// What the fields look like on the satellite.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldLook {
    /// As the surface each is sown with: soil is ploughed, stubble ripe or mown.
    #[default]
    Surface,
    Mixed,
    Green,
    Ripe,
    Mown,
    Ploughed,
}

/// How fields are painted into the satellite.
#[derive(Clone, Copy, Debug)]
pub struct FieldPaint {
    /// 1 is as dark as the satellite of Chernarus.
    pub brightness: f32,
    pub look: FieldLook,
    /// How strongly the rows show, and how much lighter or darker one field is than another;
    /// 1 is as on Chernarus.
    pub rows: f32,
    pub variety: f32,
    /// Share of the fields worked across, 0 to 1.
    pub turned: f32,
    /// Shares of the borders with a hedge and with a track, 0 to 1 together.
    pub hedges: f32,
    pub tracks: f32,
    pub balk_m: f32,
    pub seed: u32,
}

/// Paints fields as the satellite image of Chernarus shows them. `areas` are the rectangles
/// (west, south, east, north) with fields in them, `plot` tells the field at a place. Also
/// returns how many pieces of that image could not be read under `root`.
#[allow(clippy::too_many_arguments)]
pub fn paint_fields(w: &World, root: &Path, s: &FieldPaint, areas: &[[f32; 4]], plot: impl Fn(f32, f32) -> Option<Plot> + Sync, width: usize, height: usize, job: &Job) -> (HashMap<Key, Tile>, usize) {
    let size = w.meta.size_m();
    let (px_x, px_z) = (size / width as f32, size / height as f32);
    let mut keys = std::collections::BTreeSet::new();
    for [x0, z0, x1, z1] in areas {
        let tile = |v: f32, n: usize| (v.clamp(0.0, n as f32 - 1.0) as usize / TILE) as u16;
        for r in tile((size - z1) / px_z, height)..=tile((size - z0) / px_z, height) {
            for c in tile(x0 / px_x, width)..=tile(x1 / px_x, width) {
                keys.insert((c, r));
            }
        }
    }
    let (samples, missing) = looks::Samples::read(root, &looks::CHERNARUS);
    let kinds: Vec<looks::Ground> = w.layers.iter().map(|l| looks::ground_of(&l.name)).collect();
    let usual = SatGenSettings { seed: s.seed, ..SatGenSettings::for_style(SatGenStyle::Chernarus) };
    let painter = TexturePainter::new(w, &[], Some(looks::Country::new(w, &looks::CHERNARUS, &kinds, &samples, s.seed)), &usual, px_x);
    let Some(country) = &painter.country else { return (HashMap::new(), missing) };
    let light = sun(usual.sun_deg);
    let tiles = keys.into_iter().collect::<Vec<_>>().into_par_iter().filter_map(|key| {
        if job.cancelled() {
            return None;
        }
        let mut tile = vec![0u8; TILE * TILE * 4];
        let mut any = false;
        for (t, out) in tile.chunks_exact_mut(4).enumerate() {
            let (px, py) = (key.0 as usize * TILE + t % TILE, key.1 as usize * TILE + t / TILE);
            if px >= width || py >= height {
                continue;
            }
            let (x, z) = ((px as f32 + 0.5) * px_x, size - (py as f32 + 0.5) * px_z);
            let Some(f) = plot(x, z) else { continue };
            let name = w.layers.get(f.surface as usize).map_or("", |l| l.name.as_str());
            let k = s.brightness * hill(w, x, z, light, usual.hillshade);
            let c = country.field(&painter, &f, name, s, x, z);
            for i in 0..3 {
                out[i] = (c[i] * k).round().clamp(0.0, 255.0) as u8;
            }
            out[3] = ((f.edge_m / 2.0).clamp(0.0, 1.0) * 255.0) as u8;
            any |= out[3] > 0;
        }
        any.then(|| (key, Arc::new(tile)))
    }).collect();
    (tiles, missing)
}

/// Groups pixels with a strength (as `satmod::shape_pixels` gives them) into tiles of coverage.
pub fn cover_tiles(pixels: &[(usize, usize, u32)]) -> HashMap<Key, Vec<u8>> {
    let mut out: HashMap<Key, Vec<u8>> = HashMap::new();
    for &(x, y, a) in pixels {
        let key = ((x / TILE) as u16, (y / TILE) as u16);
        let t = out.entry(key).or_insert_with(|| vec![0u8; TILE * TILE]);
        let i = (y % TILE) * TILE + x % TILE;
        t[i] = t[i].max(a.min(255) as u8);
    }
    out
}

// ---------------------------------------------------------------- mask from the satellite

/// The eight colours a pixel can come out as when every channel is either off or full, in the
/// order of `colour_class`.
pub const CLASS_COLOURS: [[u8; 3]; 8] = [
    [0, 0, 0],
    [255, 0, 0],
    [0, 255, 0],
    [255, 255, 0],
    [0, 0, 255],
    [255, 0, 255],
    [0, 255, 255],
    [255, 255, 255],
];

/// Names of the classes, in English for the interface to translate.
pub const CLASS_NAMES: [&str; 8] = ["Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White"];

/// Which of the eight colours a colour is nearest to: every channel off or full.
#[inline]
pub fn colour_class(c: [u8; 3]) -> u8 {
    (c[0] >= 128) as u8 | ((c[1] >= 128) as u8) << 1 | ((c[2] >= 128) as u8) << 2
}

/// The settings of a mask read from the satellite.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SatClassify {
    /// What is done to the colours before they are sorted into classes; its `legacy` mode
    /// works as Photoshop's legacy brightness and contrast.
    pub adjust: Adjust,
    /// The surface layer each class becomes; `None` leaves the mask there as it is.
    pub surfaces: [Option<usize>; 8],
    /// Radius in mask pixels of the smoothing that takes away specks: each pixel takes the
    /// class most pixels round it have.
    pub smooth: u32,
    /// How the pixels are sorted into classes.
    pub mode: ClassifyMode,
    /// The colours of [`ClassifyMode::Picked`], each with its surface; at most [`MAX_PICKED`].
    pub picked: Vec<PickedColour>,
}

/// How the pixels of the satellite are sorted into classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClassifyMode {
    /// Brightness and contrast push each channel off or full: eight strong colours.
    #[default]
    Colours,
    /// Kinds of ground of a real photo ([`natural_classes`]).
    Natural,
    /// Each pixel takes the nearest of colours the user chose ([`picked_classes`]).
    Picked,
}

/// A colour of [`ClassifyMode::Picked`] and the surface it becomes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PickedColour {
    pub colour: [u8; 3],
    pub surface: Option<usize>,
}

/// Most colours of [`ClassifyMode::Picked`].
pub const MAX_PICKED: usize = 16;

impl Default for SatClassify {
    fn default() -> Self {
        Self { adjust: Adjust { brightness: 0.37, contrast: 1.0, legacy: true, ..Adjust::default() }, surfaces: [None; 8], smooth: 1, mode: ClassifyMode::Colours, picked: Vec::new() }
    }
}

impl SatClassify {
    /// Kinds of ground of a real photo, each given to the surface whose name fits it.
    pub fn natural(layers: &[crate::world::SurfaceLayer]) -> Self {
        Self { adjust: Adjust::default(), surfaces: natural_surfaces(layers), smooth: 2, mode: ClassifyMode::Natural, picked: Vec::new() }
    }
    /// `n` colours found in the satellite ([`find_colours`]), each given a surface by
    /// [`guess_surface`].
    pub fn picked(sat: &RgbImage, n: usize, layers: &[crate::world::SurfaceLayer]) -> Self {
        let picked = find_colours(sat, n).into_iter().map(|colour| PickedColour { colour, surface: guess_surface(sat, colour, layers) }).collect();
        Self { adjust: Adjust::default(), surfaces: [None; 8], smooth: 2, mode: ClassifyMode::Picked, picked }
    }
    /// How many classes there are.
    pub fn count(&self) -> usize {
        match self.mode {
            ClassifyMode::Picked => self.picked.len().min(MAX_PICKED),
            _ => 8,
        }
    }
    /// The surface class `k` becomes.
    pub fn surface(&self, k: usize) -> Option<usize> {
        match self.mode {
            ClassifyMode::Picked => self.picked.get(k).and_then(|p| p.surface),
            _ => self.surfaces.get(k).copied().flatten(),
        }
    }
    /// The class of every pixel of the satellite at `width` × `height`.
    pub fn classes(&self, sat: &RgbImage, width: usize, height: usize) -> Vec<u8> {
        match self.mode {
            ClassifyMode::Colours => classes(sat, &self.adjust, width, height),
            ClassifyMode::Natural => natural_classes(sat, &self.adjust, width, height),
            ClassifyMode::Picked => picked_classes(sat, &self.picked.iter().take(MAX_PICKED).map(|p| p.colour).collect::<Vec<_>>(), width, height),
        }
    }
    /// Names of the classes, in English for the interface to translate; none for picked colours.
    pub fn names(&self) -> &'static [&'static str] {
        match self.mode {
            ClassifyMode::Colours => &CLASS_NAMES,
            ClassifyMode::Natural => &NATURAL_NAMES,
            ClassifyMode::Picked => &[],
        }
    }
    /// The colour class `k` is shown in.
    pub fn colour(&self, k: usize) -> [u8; 3] {
        match self.mode {
            ClassifyMode::Colours => CLASS_COLOURS[k & 7],
            ClassifyMode::Natural => NATURAL_COLOURS[k & 7],
            ClassifyMode::Picked => self.picked.get(k).map_or([0, 0, 0], |p| p.colour),
        }
    }
}

/// A colour in CIE L*a*b*, where equal distances look about equally different.
fn lab(c: [u8; 3]) -> [f32; 3] {
    let lin = |v: u8| {
        let v = v as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    let (r, g, b) = (lin(c[0]), lin(c[1]), lin(c[2]));
    let x = (0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047;
    let y = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let z = (0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883;
    let f = |t: f32| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let (fx, fy, fz) = (f(x), f(y), f(z));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn lab_distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// Each pixel of the satellite at `width` × `height` takes the nearest of `colours` (by how
/// different they look), so a mask of four surfaces needs only four colours.
pub fn picked_classes(sat: &RgbImage, colours: &[[u8; 3]], width: usize, height: usize) -> Vec<u8> {
    let small = if sat.width == width && sat.height == height { sat.clone() } else { sat.resized(width, height) };
    if colours.is_empty() {
        return vec![0; width * height];
    }
    let targets: Vec<[f32; 3]> = colours.iter().map(|c| lab(*c)).collect();
    small
        .data
        .par_chunks(3)
        .map(|c| {
            let l = lab([c[0], c[1], c[2]]);
            let mut best = (0usize, f32::MAX);
            for (k, t) in targets.iter().enumerate() {
                let d = lab_distance(l, *t);
                if d < best.1 {
                    best = (k, d);
                }
            }
            best.0 as u8
        })
        .collect()
}

/// The `n` colours that stand for the satellite best (k-means in L*a*b* over a sample of its
/// pixels), darkest first. The same picture always gives the same colours.
pub fn find_colours(sat: &RgbImage, n: usize) -> Vec<[u8; 3]> {
    use rand::{Rng, SeedableRng};
    let n = n.clamp(1, MAX_PICKED);
    let px = sat.data.len() / 3;
    if px == 0 {
        return vec![[128, 128, 128]; n];
    }
    let step = (px / 40_000).max(1);
    let rgb: Vec<[u8; 3]> = (0..px).step_by(step).map(|i| [sat.data[i * 3], sat.data[i * 3 + 1], sat.data[i * 3 + 2]]).collect();
    let sample: Vec<[f32; 3]> = rgb.iter().map(|c| lab(*c)).collect();
    let mut rng = rand::rngs::StdRng::seed_from_u64(7);
    // k-means++: each next centre far from those already taken.
    let mut centres = vec![sample[rng.gen_range(0..sample.len())]];
    let mut near = vec![f32::MAX; sample.len()];
    while centres.len() < n {
        let last = *centres.last().unwrap();
        for (d, s) in near.iter_mut().zip(&sample) {
            *d = d.min(lab_distance(*s, last));
        }
        let total: f32 = near.iter().sum();
        if total <= 0.0 {
            break;
        }
        let mut pick = rng.gen_range(0.0..total);
        let mut chosen = sample.len() - 1;
        for (i, d) in near.iter().enumerate() {
            if pick < *d {
                chosen = i;
                break;
            }
            pick -= d;
        }
        centres.push(sample[chosen]);
    }
    let k = centres.len();
    let mut owner = vec![0usize; sample.len()];
    for _ in 0..25 {
        owner.par_iter_mut().zip(&sample).for_each(|(o, s)| {
            *o = (0..k).min_by(|a, b| lab_distance(*s, centres[*a]).total_cmp(&lab_distance(*s, centres[*b]))).unwrap_or(0);
        });
        let mut sum = vec![[0f32; 4]; k];
        for (o, s) in owner.iter().zip(&sample) {
            for c in 0..3 {
                sum[*o][c] += s[c];
            }
            sum[*o][3] += 1.0;
        }
        for (c, s) in centres.iter_mut().zip(&sum) {
            if s[3] > 0.0 {
                *c = [s[0] / s[3], s[1] / s[3], s[2] / s[3]];
            }
        }
    }
    // Each colour is the average of the real pixels it took, darkest first.
    let mut sum = vec![[0u64; 4]; k];
    for (o, c) in owner.iter().zip(&rgb) {
        for i in 0..3 {
            sum[*o][i] += c[i] as u64;
        }
        sum[*o][3] += 1;
    }
    let mut out: Vec<([u8; 3], f32)> = sum.iter().zip(&centres).filter(|(s, _)| s[3] > 0).map(|(s, c)| ([(s[0] / s[3]) as u8, (s[1] / s[3]) as u8, (s[2] / s[3]) as u8], c[0])).collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out.into_iter().map(|o| o.0).collect()
}

/// The surface a colour of the satellite most likely is: the kind of ground it looks like in
/// that picture ([`natural_kinds`]) given to the surface whose name fits, or else the surface
/// whose colour is nearest.
pub fn guess_surface(sat: &RgbImage, colour: [u8; 3], layers: &[crate::world::SurfaceLayer]) -> Option<usize> {
    let kind = natural_kinds(sat, &[colour])[0];
    natural_surfaces(layers)[kind as usize].or_else(|| nearest_layer(colour, layers))
}

/// The surface whose colour looks nearest to `colour`.
pub fn nearest_layer(colour: [u8; 3], layers: &[crate::world::SurfaceLayer]) -> Option<usize> {
    let c = lab(colour);
    (0..layers.len()).min_by(|a, b| lab_distance(c, lab(layers[*a].color)).total_cmp(&lab_distance(c, lab(layers[*b].color))))
}

/// Names of the kinds of ground of [`natural`], in English for the interface to translate.
pub const NATURAL_NAMES: [&str; 8] = ["Dense forest", "Leafy forest", "Grass", "Pale grass", "Soil", "Fields", "Rock", "Roads and roofs"];

/// Colours the kinds of ground of [`natural`] are shown in.
pub const NATURAL_COLOURS: [[u8; 3]; 8] = [[30, 70, 34], [92, 120, 40], [90, 170, 60], [170, 210, 120], [140, 100, 60], [225, 200, 90], [190, 190, 190], [80, 80, 90]];

/// The surface each kind of ground of [`natural`] goes to, found by words in the names of
/// the layers (`forest_con`, `cp_broadleaf_dense1`, `en_stubble`...); `None` where none fits.
pub fn natural_surfaces(layers: &[crate::world::SurfaceLayer]) -> [Option<usize>; 8] {
    const WORDS: [&[&str]; 8] = [
        &["forest_con", "conifer", "spruce", "pine", "forest"],
        &["forest_dec", "broadleaf", "decid", "leaf", "forest"],
        &["grass1", "grass"],
        &["grass2", "grass_dry", "dry", "meadow", "tall", "grass"],
        &["soil", "dirt", "mud", "ground"],
        &["stubble", "field", "farm", "crop", "wheat"],
        &["stone", "rock", "gravel", "cliff"],
        &["tarmac", "asphalt", "concrete", "paving", "stone"],
    ];
    let names: Vec<String> = layers.iter().map(|l| l.name.to_ascii_lowercase()).collect();
    let mut out = [None; 8];
    for (k, words) in WORDS.iter().enumerate() {
        // The first word some layer has; a layer another kind already took only if nothing else fits.
        out[k] = words.iter().find_map(|w| {
            let mut hits = names.iter().enumerate().filter(|(_, n)| n.contains(w)).map(|(i, _)| i);
            let all: Vec<usize> = hits.by_ref().collect();
            all.iter().copied().find(|i| !out.contains(&Some(*i))).or(all.first().copied())
        });
    }
    out
}

/// The class of every pixel of an image of `width` × `height` made from the satellite (each
/// pixel the average of the satellite pixels under it).
pub fn classes(sat: &RgbImage, adjust: &Adjust, width: usize, height: usize) -> Vec<u8> {
    let small = if sat.width == width && sat.height == height { sat.clone() } else { sat.resized(width, height) };
    small.data.par_chunks(3).map(|c| colour_class(adjust.apply([c[0], c[1], c[2]]))).collect()
}

/// Kinds of ground of a real (natural colour) satellite photo, from
/// [`natural_classes`].
pub mod natural {
    pub const DENSE_FOREST: u8 = 0;
    pub const FOREST: u8 = 1;
    pub const GRASS: u8 = 2;
    pub const PALE_GRASS: u8 = 3;
    pub const SOIL: u8 = 4;
    pub const FIELD: u8 = 5;
    pub const ROCK: u8 = 6;
    pub const PAVED: u8 = 7;
}

/// The kind of ground (see [`natural`]) of every pixel of a real satellite photo at
/// `width` × `height`. Photos differ in brightness, so lightness is measured against the
/// darkest and lightest twentieth of the picture; plants are told apart by how much greener
/// than red and blue they are, bare ground by how much redder than blue, and rock and paving
/// by having little colour. `adjust` changes the colours after that measure is taken, so
/// lighter makes less forest and more grass and rock.
pub fn natural_classes(sat: &RgbImage, adjust: &Adjust, width: usize, height: usize) -> Vec<u8> {
    let small = if sat.width == width && sat.height == height { sat.clone() } else { sat.resized(width, height) };
    let range = lightness_range(&small);
    small.data.par_chunks(3).map(|c| natural_kind(adjust.apply([c[0], c[1], c[2]]), range)).collect()
}

/// The kind of ground (see [`natural`]) each colour looks like in this satellite photo.
pub fn natural_kinds(sat: &RgbImage, colours: &[[u8; 3]]) -> Vec<u8> {
    let range = lightness_range(sat);
    colours.iter().map(|c| natural_kind(*c, range)).collect()
}

fn lum(c: [u8; 3]) -> f32 {
    (c[0] as f32 + c[1] as f32 + c[2] as f32) / 3.0
}

/// The lightness of the darkest and the lightest twentieth of a picture.
fn lightness_range(img: &RgbImage) -> (f32, f32) {
    let mut sample: Vec<f32> = img.data.chunks(3).step_by(((img.data.len() / 3) / 200_000).max(1)).map(|c| lum([c[0], c[1], c[2]])).collect();
    sample.sort_by(f32::total_cmp);
    let at = |q: f32| sample.get(((sample.len() as f32 - 1.0) * q) as usize).copied().unwrap_or(0.0);
    (at(0.05), at(0.95).max(at(0.05) + 1.0))
}

fn natural_kind(c: [u8; 3], (lo, hi): (f32, f32)) -> u8 {
    use natural::*;
    let (r, g, b) = (c[0] as f32, c[1] as f32, c[2] as f32);
    let sum = r + g + b + 1.0;
    let l = ((lum(c) - lo) / (hi - lo)).clamp(0.0, 1.0);
    let green = (2.0 * g - r - b) / sum;
    let red = (r - b) / sum;
    let chroma = (r.max(g).max(b) - r.min(g).min(b)) / (r.max(g).max(b) + 1.0);
    if l < 0.22 {
        if red > 0.12 { FOREST } else { DENSE_FOREST }
    } else if chroma < 0.12 && l > 0.45 {
        if l > 0.75 { ROCK } else { PAVED }
    } else if green > 0.06 {
        if l > 0.6 { PALE_GRASS } else if l < 0.35 { FOREST } else { GRASS }
    } else if red > 0.1 {
        if l > 0.5 { FIELD } else if l < 0.35 { FOREST } else { SOIL }
    } else if l > 0.65 {
        ROCK
    } else if l < 0.35 {
        FOREST
    } else {
        PALE_GRASS
    }
}

/// Each pixel takes the class most pixels within `radius` have, which takes away specks.
pub fn smooth_classes(classes: &[u8], width: usize, height: usize, radius: u32) -> Vec<u8> {
    if radius == 0 {
        return classes.to_vec();
    }
    let r = radius as i64;
    let mut out = vec![0u8; classes.len()];
    out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
        for (x, v) in row.iter_mut().enumerate() {
            let mut count = [0u16; MAX_PICKED];
            for dy in -r..=r {
                let yy = (y as i64 + dy).clamp(0, height as i64 - 1) as usize;
                for dx in -r..=r {
                    if dx * dx + dy * dy > r * r {
                        continue;
                    }
                    let xx = (x as i64 + dx).clamp(0, width as i64 - 1) as usize;
                    count[(classes[yy * width + xx] as usize).min(MAX_PICKED - 1)] += 1;
                }
            }
            let own = classes[y * width + x].min(MAX_PICKED as u8 - 1);
            // The pixel's own class wins a tie, so edges do not creep.
            let mut best = own;
            for k in 0..MAX_PICKED as u8 {
                if count[k as usize] > count[best as usize] {
                    best = k;
                }
            }
            *v = best;
        }
    });
    out
}

/// The mask with every pixel whose class has a surface set to it, inside `area` when given
/// (a test of world x and z).
pub fn mask_from_classes(w: &World, classes: &[u8], c: &SatClassify, area: Option<&(dyn Fn(f32, f32) -> bool + Sync)>) -> Vec<u8> {
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let layers = w.layers.len();
    let mut out = w.mask.data.clone();
    out.par_chunks_mut(mw).enumerate().for_each(|(y, row)| {
        let wz = (1.0 - (y as f32 + 0.5) / mh as f32) * size;
        for (x, v) in row.iter_mut().enumerate() {
            let Some(class) = classes.get(y * mw + x) else { continue };
            let Some(layer) = c.surface(*class as usize).filter(|l| *l < layers) else { continue };
            if let Some(a) = area {
                if !a((x as f32 + 0.5) / mw as f32 * size, wz) {
                    continue;
                }
            }
            *v = layer as u8;
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{SurfaceLayer, WorldMeta};

    fn world() -> World {
        let mut w = World::new(WorldMeta::new("T", 64, 4.0), 10.0);
        w.mask = crate::terrain::MaskMap::new(64, 64, 0);
        w.layers = vec![
            SurfaceLayer { name: "grass".into(), texture: String::new(), material: String::new(), color: [0, 255, 0] },
            SurfaceLayer { name: "sand".into(), texture: String::new(), material: String::new(), color: [255, 255, 0] },
        ];
        // The east half is sand.
        for y in 0..64 {
            for x in 32..64 {
                w.mask.data[y * 64 + x] = 1;
            }
        }
        w
    }

    #[test]
    fn satellite_takes_the_colours_of_the_surfaces() {
        let w = world();
        let looks = Looks::from(vec![LayerLook::plain([40, 120, 40]), LayerLook::plain([200, 180, 120])]);
        let s = SatGenSettings { variation: 0.0, hillshade: 0.0, blend_m: 0.0, water: false, ..Default::default() };
        let tiles = from_mask(&w, &looks, &s, 256, 256, None, &Job::default());
        let t = &tiles[&(0, 0)];
        let px = |x: usize, y: usize| { let p = (y * TILE + x) * 4; [t[p], t[p + 1], t[p + 2], t[p + 3]] };
        assert_eq!(px(10, 10), [40, 120, 40, 255]);
        let t = &tiles[&(1, 0)];
        let p = (10 * TILE + 100) * 4;
        assert_eq!([t[p], t[p + 1], t[p + 2]], [200, 180, 120]);
    }

    #[test]
    fn satellite_only_where_it_is_asked_for() {
        let w = world();
        let looks = Looks::from(vec![LayerLook::plain([40, 120, 40]), LayerLook::plain([200, 180, 120])]);
        let cover = cover_tiles(&[(5, 5, 255), (6, 5, 100)]);
        let tiles = from_mask(&w, &looks, &SatGenSettings::default(), 256, 256, Some(&cover), &Job::default());
        assert_eq!(tiles.len(), 1);
        let t = &tiles[&(0, 0)];
        assert_eq!(t[(5 * TILE + 5) * 4 + 3], 255);
        assert_eq!(t[(5 * TILE + 6) * 4 + 3], 100);
        assert_eq!(t[(5 * TILE + 7) * 4 + 3], 0);
    }

    /// A texture of `size` × `size` of dark grey, `light` in its left half.
    fn texture(size: usize, light: [u8; 3]) -> Vec<u8> {
        (0..size * size).flat_map(|i| if i % size < size / 2 { [light[0], light[1], light[2], 255] } else { [20, 20, 20, 255] }).collect()
    }

    /// The pixels of row `y` of an image `n` wide.
    fn row(tiles: &HashMap<Key, Tile>, y: usize, n: usize) -> Vec<[u8; 3]> {
        (0..n).map(|x| {
            let p = (y % TILE * TILE + x % TILE) * 4;
            let t = &tiles[&((x / TILE) as u16, (y / TILE) as u16)];
            [t[p], t[p + 1], t[p + 2]]
        }).collect()
    }

    #[test]
    fn textures_keep_the_colour_of_the_surface_on_average() {
        let w = world();
        let looks = Looks::from(vec![LayerLook::new([84, 102, 52], &texture(64, [60, 40, 20]), 64, 8), LayerLook::plain([200, 180, 120])]);
        let s = SatGenSettings { variation: 0.0, hillshade: 0.0, water: false, detail: 0.5, ..SatGenSettings::for_style(SatGenStyle::Textures) };
        let tiles = from_mask(&w, &looks, &s, 256, 256, None, &Job::default());
        let px: Vec<[u8; 3]> = (0..256).flat_map(|y| row(&tiles, y, 256)[..100].to_vec()).collect();
        for (c, want) in [84.0, 102.0, 52.0].into_iter().enumerate() {
            let mean = px.iter().map(|p| p[c] as f32).sum::<f32>() / px.len() as f32;
            assert!((mean - want).abs() < want * 0.12, "channel {c}: {mean} instead of {want}");
        }
        let (dark, light) = px.iter().fold((255, 0), |r, p| (r.0.min(p[0]), r.1.max(p[0])));
        assert!(light - dark > 25, "the texture does not show: {dark} to {light}");
        // The same settings always give the same picture.
        let again = from_mask(&w, &looks, &s, 256, 256, None, &Job::default());
        assert_eq!(tiles, again);
    }

    #[test]
    fn textures_mix_only_near_the_edge() {
        let w = world();
        let looks = Looks::from(vec![LayerLook::plain([40, 120, 40]), LayerLook::plain([200, 180, 120])]);
        let s = SatGenSettings { variation: 0.0, hillshade: 0.0, water: false, ..SatGenSettings::for_style(SatGenStyle::Textures) };
        let tiles = from_mask(&w, &looks, &s, 256, 256, None, &Job::default());
        let mut mixed = 0;
        for y in 0..256 {
            let r = row(&tiles, y, 256);
            // A pixel is a metre and the edge is at 128: twice its width away nothing mixes.
            assert!(r[..112].iter().all(|p| *p == [40, 120, 40]) && r[144..].iter().all(|p| *p == [200, 180, 120]));
            mixed += r[112..144].iter().filter(|p| **p != [40, 120, 40] && **p != [200, 180, 120]).count();
        }
        assert!(mixed > 256 * 4, "{mixed}");
        let hard = from_mask(&w, &looks, &SatGenSettings { blend_m: 0.0, ..s }, 256, 256, None, &Job::default());
        let r = row(&hard, 50, 256);
        assert_eq!((r[127], r[128]), ([40, 120, 40], [200, 180, 120]));
    }

    #[test]
    fn looks_are_toned_to_the_average_of_the_texture() {
        let l = LayerLook::plain([100, 100, 100]);
        assert_eq!(l.clone().toned([50, 0, 200], 0.0).colour, [100, 100, 100]);
        assert_eq!(l.clone().toned([50, 0, 200], 0.5).colour, [75, 50, 150]);
        assert_eq!(l.toned([50, 0, 200], 1.0).colour, [50, 0, 200]);
    }

    /// Forest in the east half, grass in the west, a kilometre each.
    fn countryside() -> World {
        let mut w = World::new(WorldMeta::new("T", 128, 16.0), 50.0);
        w.mask = crate::terrain::MaskMap::new(256, 256, 0);
        w.layers = ["cp_grass", "cp_conifer_common1"].map(|n| SurfaceLayer { name: n.into(), texture: String::new(), material: String::new(), color: [0; 3] }).to_vec();
        for (i, v) in w.mask.data.iter_mut().enumerate() {
            *v = (i % 256 >= 128) as u8;
        }
        w
    }

    /// Without the work drive, so from the simple patterns: two metres a pixel.
    fn chernarus(w: &World) -> HashMap<Key, Tile> {
        in_style(w, SatGenStyle::Chernarus)
    }

    fn in_style(w: &World, style: SatGenStyle) -> HashMap<Key, Tile> {
        let s = SatGenSettings { variation: 0.0, hillshade: 0.0, ..SatGenSettings::for_style(style) };
        let colours: Vec<_> = w.layers.iter().map(|l| ground_colour(&l.name)).collect();
        let (looks, _) = read_looks(Path::new("no such drive"), &w.layers, &colours, &s, 2.0);
        assert!(looks.missing_pieces > 0);
        from_mask(w, &looks, &s, 1024, 1024, None, &Job::default())
    }

    #[test]
    fn chernarus_has_dark_forests_that_shade_the_grass_beside_them() {
        let tiles = chernarus(&countryside());
        let light = |from: usize, to: usize| {
            let px: Vec<[u8; 3]> = (0..1024).step_by(7).flat_map(|y| row(&tiles, y, 1024)[from..to].to_vec()).collect();
            px.iter().map(|p| p[1] as f32).sum::<f32>() / px.len() as f32
        };
        let (open, beside, forest) = (light(100, 400), light(505, 511), light(560, 1000));
        assert!((50.0..62.0).contains(&open), "{open}");
        assert!((24.0..33.0).contains(&forest), "{forest}");
        assert!(beside < open * 0.9 && beside > forest, "{beside} between {forest} and {open}");
    }

    /// A satellite made on a square fades into the image round it in a ragged band, and stays
    /// whole inside the band and at the edge of the map.
    #[test]
    fn a_satellite_on_a_shape_fades_into_the_image_round_it() {
        let n = 1024;
        // A square from 200 to 800 pixels, and one at the corner of the map.
        let pixels: Vec<(usize, usize, u32)> = (0..n * n).map(|i| (i % n, i / n)).filter(|(x, y)| (200..800).contains(x) && (200..800).contains(y) || *x < 100 && *y < 100).map(|(x, y)| (x, y, 255)).collect();
        let cover = cover_tiles(&pixels);
        let mut tiles: HashMap<Key, Tile> = cover.iter().map(|(k, c)| (*k, Arc::new(c.iter().flat_map(|a| [100, 100, 100, *a]).collect()))).collect();
        let edge = SoftEdge { width_m: 30.0, ragged_m: 20.0 };
        soften_edges(&mut tiles, n, n, 1.0, edge, 3);
        let alpha = |x: usize, y: usize| tiles.get(&((x / TILE) as u16, (y / TILE) as u16)).map_or(0, |t| t[((y % TILE) * TILE + x % TILE) * 4 + 3]);
        assert_eq!(alpha(500, 500), 255);
        assert_eq!(alpha(500, 200 + 71), 255, "past the band");
        assert_eq!(alpha(150, 500), 0);
        for x in (210..790).step_by(10) {
            assert!(alpha(x, 200) < 10, "{x}: on the outline");
        }
        // The band is ragged: at the same depth some places are faded more than others.
        let row: Vec<u8> = (220..780).map(|x| alpha(x, 230)).collect();
        let (lo, hi) = (*row.iter().min().unwrap(), *row.iter().max().unwrap());
        assert!(lo < 60 && hi > 150, "{lo} {hi}");
        // At the corner of the map only its own edge in the map fades.
        assert_eq!(alpha(2, 2), 255);
        assert!(alpha(99, 50) < 10);
    }

    #[test]
    fn livonia_is_greener_and_sakhal_has_snow_and_no_shade_beside_its_forests() {
        let w = countryside();
        let light = |tiles: &HashMap<Key, Tile>, from: usize, to: usize| {
            let px: Vec<[u8; 3]> = (0..1024).step_by(7).flat_map(|y| row(tiles, y, 1024)[from..to].to_vec()).collect();
            std::array::from_fn::<f32, 3, _>(|c| px.iter().map(|p| p[c] as f32).sum::<f32>() / px.len() as f32)
        };
        let (cher, liv, sak) = (in_style(&w, SatGenStyle::Chernarus), in_style(&w, SatGenStyle::Livonia), in_style(&w, SatGenStyle::Sakhal));
        let (c, l) = (light(&cher, 100, 400), light(&liv, 100, 400));
        assert!(l[1] - l[0] > c[1] - c[0] + 3.0, "{l:?} {c:?}");
        // Livonia shades a narrower band than Chernarus.
        let near = |t: &HashMap<Key, Tile>, open: [f32; 3]| light(t, 495, 505)[1] / open[1];
        assert!(near(&liv, l) > near(&cher, c), "{} {}", near(&liv, l), near(&cher, c));
        let open = light(&sak, 100, 400);
        assert!(open[0] > open[1] && open[1] > open[2], "brown tundra {open:?}");
        assert!(light(&sak, 505, 511)[1] > open[1] * 0.93, "trees that stand apart shade nothing");
        assert!(style_colour(SatGenStyle::Sakhal, "sakhal_snow", ground_colour("sakhal_snow"))[0] > 200);
        assert_eq!(style_colour(SatGenStyle::Sakhal, "sakhal_forest_spruce", ground_colour("sakhal_forest_spruce")), [32, 33, 19]);
        // Dried grass is straw, tall grass half way there, and nothing else changes.
        let dried = |n: &str, dry: f32| dried_colour(SatGenStyle::Livonia, n, ground_colour(n), dry);
        assert_eq!((dried("grass2", 0.0), dried("grass2", 1.0)), ([52, 57, 29], [88, 81, 53]));
        assert!(dried("cp_grass_tall", 1.0)[0] < 70 && dried("cp_grass_tall", 1.0)[0] > 60);
        assert_eq!(dried("en_forest_dec", 1.0), dried("en_forest_dec", 0.0));
        // Fresh grass writes nothing, so projects without a dry biome stay as they were.
        assert!(!serde_json::to_string(&SatGenSettings::default()).unwrap().contains("dry_grass"));
        assert_eq!(SatGenSettings::for_style(SatGenStyle::Sakhal).water_colour, [30, 33, 34]);
    }

    #[test]
    fn a_colour_chosen_by_hand_stays_in_every_style() {
        let guess = ground_colour("cp_grass");
        assert_eq!(style_colour(SatGenStyle::Textures, "cp_grass", guess), guess);
        assert_eq!(style_colour(SatGenStyle::Chernarus, "cp_grass", guess), chernarus_colour("cp_grass"));
        assert_eq!(style_colour(SatGenStyle::Chernarus, "cp_grass", [1, 2, 3]), [1, 2, 3]);
    }

    #[test]
    fn a_style_brings_its_values_but_keeps_those_that_were_changed() {
        let mut s = SatGenSettings { blend_m: 5.0, ..Default::default() };
        s.set_style(SatGenStyle::Textures);
        assert_eq!((s.texture_m, s.detail, s.blend_m), (16.0, 0.75, 5.0));
        s.set_style(SatGenStyle::Colours);
        assert_eq!(s, SatGenSettings { blend_m: 5.0, ..Default::default() });
        let mut s = SatGenSettings { hillshade: 0.9, ..Default::default() };
        s.set_style(SatGenStyle::Chernarus);
        assert_eq!((s.hillshade, s.water_colour), (0.9, [52, 62, 40]));
        s.set_style(SatGenStyle::Textures);
        assert_eq!(s, SatGenSettings { hillshade: 0.9, ..SatGenSettings::for_style(SatGenStyle::Textures) });
    }

    #[test]
    fn surfaces_get_colours_by_name_and_from_the_satellite() {
        assert_eq!(ground_colour("cp_grass"), [84, 102, 52]);
        // "broadleaf" is no road.
        assert_eq!(ground_colour("cp_broadleaf_dense1"), [62, 76, 40]);
        assert_eq!(ground_colour("road_old"), [62, 62, 60]);
        assert_eq!(ground_colour("cp_conifer_common1"), [48, 62, 36]);
        let mut w = world();
        w.satellite = Some(RgbImage::new(64, 64, [10, 200, 30]));
        let c = colours_from_satellite(&w, 32);
        assert_eq!(c, vec![Some([10, 200, 30]), Some([10, 200, 30])]);
    }

    #[test]
    fn legacy_contrast_splits_colours_into_eight_classes() {
        let a = Adjust { contrast: 1.0, legacy: true, ..Adjust::default() };
        assert_eq!(colour_class(a.apply([200, 190, 40])), 3); // yellow
        assert_eq!(colour_class(a.apply([30, 40, 20])), 0); // black
        assert_eq!(colour_class(a.apply([140, 60, 50])), 1); // red
    }

    #[test]
    fn picked_colours_split_the_picture() {
        // Dark forest on the left, a pale field on the right, with some noise.
        let mut img = RgbImage::new(64, 32, [0, 0, 0]);
        for y in 0..32 {
            for x in 0..64 {
                let n = ((x * 7 + y * 13) % 9) as u8;
                let c = if x < 32 { [30 + n, 50 + n, 30] } else { [195 + n, 165, 110 + n] };
                img.data[(y * 64 + x) * 3..(y * 64 + x) * 3 + 3].copy_from_slice(&c);
            }
        }
        let found = find_colours(&img, 2);
        assert_eq!(found.len(), 2);
        assert!(found[0][1] < 60 && found[1][0] > 180, "{found:?}");
        let cls = picked_classes(&img, &found, 64, 32);
        assert_eq!((cls[5], cls[60]), (0, 1));
        let w = world();
        let c = SatClassify::picked(&img, 2, &w.layers);
        assert_eq!(c.count(), 2);
        // The field looks like none of the named kinds the layers have, so it takes the nearest
        // colour: the sand, not the grass.
        assert_eq!(c.surface(1), Some(1));
    }

    #[test]
    fn classes_become_surfaces_and_specks_go() {
        let w = world();
        let mut cls = vec![2u8; 64 * 64];
        cls[10 * 64 + 10] = 3; // one speck
        for y in 40..60 {
            for x in 0..20 {
                cls[y * 64 + x] = 3;
            }
        }
        let cls = smooth_classes(&cls, 64, 64, 1);
        assert_eq!(cls[10 * 64 + 10], 2);
        let c = SatClassify { surfaces: [None, None, None, Some(1), None, None, None, None], ..Default::default() };
        let mask = mask_from_classes(&w, &cls, &c, None);
        assert_eq!(mask[50 * 64 + 10], 1);
        assert_eq!(mask[10 * 64 + 10], 0);
        // Classes without a surface leave the mask as it was: the sand of the east half stays.
        assert_eq!(mask[10 * 64 + 50], 1);
    }
}

/// Paints water of `colour` into the satellite tiles under the outline `ring` (in metres): the
/// ground shows through the first metres from the shore, and the water darkens with the distance
/// from it up to 40 m, unless it is `even` (ice). Only pixels the tiles already hold are painted.
pub fn paint_water(tiles: &mut HashMap<Key, Tile>, ring: &[[f32; 2]], colour: [f32; 3], even: bool, width: usize, height: usize, size: f32) {
    paint_water_with_holes(tiles, ring, &[], colour, even, width, height, size);
}

/// Same as [`paint_water`], leaving any island `holes` unpainted and lightening the water next
/// to island shores as well as the outer shore.
#[allow(clippy::too_many_arguments)]
pub fn paint_water_with_holes(tiles: &mut HashMap<Key, Tile>, ring: &[[f32; 2]], holes: &[Vec<[f32; 2]>], colour: [f32; 3], even: bool, width: usize, height: usize, size: f32) {
    const DEEP: f32 = 40.0;
    const CELL: f32 = 20.0;
    if ring.len() < 3 || width == 0 || height == 0 {
        return;
    }
    let (px_x, px_z) = (size / width as f32, size / height as f32);
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in ring {
        lo = [lo[0].min(q[0]), lo[1].min(q[1])];
        hi = [hi[0].max(q[0]), hi[1].max(q[1])];
    }
    // Index outer and island shore edges by 20 m cells so each pixel checks only nearby segments.
    let mut edges: Vec<([f32; 2], [f32; 2])> = Vec::with_capacity(ring.len() + holes.iter().map(|h| h.len()).sum::<usize>());
    for k in 0..ring.len() {
        edges.push((ring[k], ring[(k + 1) % ring.len()]));
    }
    for hole in holes.iter().filter(|h| h.len() >= 3) {
        for k in 0..hole.len() {
            edges.push((hole[k], hole[(k + 1) % hole.len()]));
        }
    }
    let (cols, rows) = (((hi[0] - lo[0]) / CELL) as usize + 1, ((hi[1] - lo[1]) / CELL) as usize + 1);
    let cell = |x: f32, z: f32| ((((x - lo[0]) / CELL).max(0.0) as usize).min(cols - 1), (((z - lo[1]) / CELL).max(0.0) as usize).min(rows - 1));
    let mut grid: Vec<Vec<usize>> = vec![Vec::new(); cols * rows];
    for (k, &(a, b)) in edges.iter().enumerate() {
        let (c0, r0) = cell(a[0].min(b[0]), a[1].min(b[1]));
        let (c1, r1) = cell(a[0].max(b[0]), a[1].max(b[1]));
        for r in r0..=r1 {
            for c in c0..=c1 {
                grid[r * cols + c].push(k);
            }
        }
    }
    let reach = (DEEP / CELL).ceil() as usize;
    let shore = |x: f32, z: f32| {
        let (c, r) = cell(x, z);
        let mut d = DEEP;
        for rr in r.saturating_sub(reach)..=(r + reach).min(rows - 1) {
            for cc in c.saturating_sub(reach)..=(c + reach).min(cols - 1) {
                for &k in &grid[rr * cols + cc] {
                    let (a, b) = edges[k];
                    let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], z - a[1]]);
                    let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                    d = d.min((ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t));
                }
            }
        }
        d
    };
    let (c0, c1) = ((lo[0] / px_x).floor().max(0.0) as usize, ((hi[0] / px_x).ceil() as usize).min(width - 1));
    let (r0, r1) = (((size - hi[1]) / px_z).floor().max(0.0) as usize, (((size - lo[1]) / px_z).ceil() as usize).min(height - 1));
    for py in r0..=r1 {
        for px in c0..=c1 {
            let key = ((px / TILE) as u16, (py / TILE) as u16);
            let Some(tile) = tiles.get_mut(&key) else { continue };
            let i = ((py % TILE) * TILE + px % TILE) * 4;
            if tile[i + 3] == 0 {
                continue;
            }
            let (x, z) = ((px as f32 + 0.5) * px_x, size - (py as f32 + 0.5) * px_z);
            if !crate::shapes::point_in_polygon(ring, x, z) || holes.iter().any(|h| h.len() >= 3 && crate::shapes::point_in_polygon(h, x, z)) {
                continue;
            }
            let d = shore(x, z);
            let t = Arc::make_mut(tile);
            // The shore shows through the shallows; ice is even, water darkens with depth.
            let a = (d / 3.0).clamp(0.0, 1.0) * 0.85 + if d > 0.5 { 0.15 } else { 0.0 };
            let deep = if even { 1.0 } else { 1.0 - (d / DEEP).min(0.35) };
            for k in 0..3 {
                t[i + k] = (t[i + k] as f32 * (1.0 - a) + colour[k] * deep * a).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}
