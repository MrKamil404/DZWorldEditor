//! The look of the satellite image of Chernarus ([`SatGenStyle::Chernarus`](super::SatGenStyle)).
//!
//! Measured on the image and the mask of the game (1 m a pixel):
//! * It is dark. Grass is 56, 55, 27 on average and forest 32, 30, 12, whatever the trees are:
//!   the game brightens the image when it draws the ground.
//! * A forest has the grain of its crowns and no more, whatever ground lies under them. The
//!   ground beside it is shaded and clears over some 60 m.
//! * Open land is a patchwork of fields, each with its own colour (from 45, 45, 21 to
//!   77, 73, 45) and the marks of mowing and ploughing in its own direction, with hedges and
//!   tracks between them. The style paints meadows only: the fields are laid where the user
//!   wants them, by the Fields generator ([`paint_fields`](super::paint_fields)).
//!
//! The grain of the forest, of wild meadows and of the fields comes from places of that image,
//! read from the work drive. Without them simple patterns take their place.
use super::{hash, mips, FieldLook, FieldPaint, Mip, Plot, TexturePainter};
use crate::noise::Perlin;
use crate::world::World;
use rayon::prelude::*;
use std::path::Path;

/// What a surface is in this look, told by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    Forest,
    /// Grass, where the fields lie.
    Grass,
    /// Bare soil and stubble.
    Soil,
    /// Rock, gravel and sand: their own texture with the grain of open land.
    Bare,
    /// Anything else, such as concrete and snow: its own texture.
    Other,
}

pub(super) fn ground_of(name: &str) -> Ground {
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    if has(&["snow", "ice", "asphalt", "tarmac", "concrete"]) {
        Ground::Other
    } else if has(&["rock", "stone", "gravel", "sand", "beach"]) {
        Ground::Bare
    } else if has(&["conifer", "pine", "spruce", "needle", "forest", "broadleaf", "leaf", "wood", "moss"]) {
        Ground::Forest
    } else if has(&["stubble", "field", "crop", "wheat", "hay", "farm", "dirt", "soil"]) {
        Ground::Soil
    } else if has(&["grass", "meadow", "lawn", "steppe", "heath"]) {
        Ground::Grass
    } else {
        Ground::Other
    }
}

/// The average colour of the grass of Chernarus, which the colours of the fields are set against.
const GRASS: [f32; 3] = [56.0, 55.0, 27.0];
const SOIL: [f32; 3] = [72.0, 64.0, 40.0];
const FOREST_COLOUR: [f32; 3] = [32.0, 30.0, 12.0];

/// The colour of a surface on the satellite image of Chernarus. Surfaces of other worlds get
/// the colour guessed for them, as dark as that image is.
pub fn chernarus_colour(name: &str) -> [u8; 3] {
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    let guess = super::ground_colour(name).map(f32::from);
    let scaled = |k: f32| guess.map(|v| (v * k).round() as u8);
    match ground_of(name) {
        Ground::Forest => FOREST_COLOUR.map(|v| v as u8),
        Ground::Grass if has(&["brown"]) => [72, 62, 36],
        Ground::Grass if has(&["dry", "steppe"]) => [80, 74, 43],
        Ground::Grass if has(&["tall"]) => [54, 52, 26],
        Ground::Grass => GRASS.map(|v| v as u8),
        Ground::Soil if has(&["dirt", "soil"]) => SOIL.map(|v| v as u8),
        Ground::Soil => [82, 74, 45],
        Ground::Bare if has(&["rock", "stone"]) => [58, 53, 33],
        Ground::Bare if has(&["gravel"]) => [70, 63, 42],
        Ground::Other if has(&["concrete", "asphalt", "tarmac"]) => scaled(0.75),
        Ground::Other if has(&["snow", "ice"]) => scaled(0.78),
        Ground::Bare | Ground::Other => scaled(0.62),
    }
}

/// A square of the image: tile, place in it and side in pixels, which are metres.
type Window = (usize, usize, usize, usize, usize);
const FOREST: [Window; 2] = [(26, 23, 240, 16, 256), (17, 20, 240, 240, 256)];
const MEADOW: [Window; 2] = [(18, 14, 128, 16, 256), (0, 15, 128, 128, 256)];
/// Fields, with the direction of their rows in degrees (from east, clockwise). They are kept
/// turned, rows from west to east, so a piece of [`ROWS`] metres is left of each.
const FIELDS: [(Window, f32); 7] = [
    ((11, 15, 286, 156, 160), 37.0),
    ((22, 14, 306, 278, 160), 148.0),
    ((7, 17, 296, 54, 160), 42.5),
    ((7, 16, 156, 256, 160), 38.0),
    ((7, 13, 20, 150, 160), 150.0),
    ((8, 15, 36, 46, 160), 25.0),
    ((8, 16, 30, 278, 160), 45.0),
];
/// The field of bare soil among [`FIELDS`].
const BARE: usize = 4;
const ROWS: usize = 112;

#[derive(Clone, Debug)]
struct Field {
    mips: Vec<Mip>,
    /// Its average colour against the surface it stands for.
    tint: [f32; 3],
}

/// The pieces of the image everything is painted from.
#[derive(Clone, Debug)]
pub(super) struct Samples {
    forest: Vec<Vec<Mip>>,
    meadow: Vec<Vec<Mip>>,
    fields: Vec<Field>,
}

impl Samples {
    /// Reads them under the work drive; also how many could not be read.
    pub(super) fn read(root: &Path) -> (Self, usize) {
        let dir = root.join("DZ/worlds/chernarusplus/data/layers");
        let window = |&(c, r, x, y, side): &Window| -> Option<Vec<u8>> {
            let t = forest_core::paa::decode(&std::fs::read(dir.join(format!("S_{c:03}_{r:03}_lco.paa"))).ok()?, 8192).ok()?;
            let w = t.width as usize;
            if w < x + side || (t.height as usize) < y + side { return None; }
            Some((y..y + side).flat_map(|j| t.rgba[(j * w + x) * 4..(j * w + x + side) * 4].iter().copied()).collect())
        };
        let all: Vec<&Window> = FOREST.iter().chain(&MEADOW).chain(FIELDS.iter().map(|f| &f.0)).collect();
        let read: Vec<Option<Vec<u8>>> = all.par_iter().map(|w| window(w)).collect();
        let missing = read.iter().filter(|r| r.is_none()).count();
        (Self::from_pieces(read.into_iter().zip(&all).enumerate().map(|(i, (r, w))| r.unwrap_or_else(|| pattern(i, w.4)))), missing)
    }

    /// Simple patterns alone.
    pub(super) fn simple() -> Self {
        Self::from_pieces(FOREST.iter().chain(&MEADOW).chain(FIELDS.iter().map(|f| &f.0)).enumerate().map(|(i, w)| pattern(i, w.4)))
    }

    /// The pieces in the order of [`FOREST`], [`MEADOW`] and [`FIELDS`].
    fn from_pieces(mut read: impl Iterator<Item = Vec<u8>>) -> Self {
        let mut take = |n: usize| -> Vec<Vec<u8>> { read.by_ref().take(n).collect() };
        let wild = |l: Vec<Vec<u8>>, k: f32, grain: f32| l.iter().map(|p| mips(&level(p, 256, average(p), 14.0, k, grain), 256, 2.0)).collect();
        let forest = wild(take(FOREST.len()), 0.3, 1.0);
        let meadow = wild(take(MEADOW.len()), 0.8, 0.4);
        let fields = take(FIELDS.len()).iter().zip(&FIELDS).enumerate().map(|(i, (p, (w, rows)))| {
            let against = if i == BARE { SOIL } else { GRASS };
            let mean = average(p);
            Field { mips: mips(&level(&turned(p, w.4, rows.to_radians()), ROWS, mean, 9.0, 1.0, 0.8), ROWS, 2.0), tint: std::array::from_fn(|c| mean[c] / against[c]) }
        }).collect();
        Self { forest, meadow, fields }
    }
}

/// The middle of a piece, turned so that its rows run from west to east.
fn turned(p: &[u8], side: usize, rows: f32) -> Vec<u8> {
    let (sin, cos) = rows.sin_cos();
    let middle = (side - 1) as f32 * 0.5;
    let mut out = Vec::with_capacity(ROWS * ROWS * 4);
    for j in 0..ROWS {
        for i in 0..ROWS {
            let (u, v) = (i as f32 - (ROWS - 1) as f32 * 0.5, j as f32 - (ROWS - 1) as f32 * 0.5);
            let last = (side - 1) as f32;
            let (x, y) = ((middle + u * cos - v * sin).clamp(0.0, last), (middle + u * sin + v * cos).clamp(0.0, last));
            let (x0, y0) = (x as usize, y as usize);
            let (x1, y1) = ((x0 + 1).min(side - 1), (y0 + 1).min(side - 1));
            let (a, b) = (x.fract(), y.fract());
            for c in 0..4 {
                let at = |x: usize, y: usize| p[(y * side + x) * 4 + c] as f32;
                out.push(((at(x0, y0) * (1.0 - a) + at(x1, y0) * a) * (1.0 - b) + (at(x0, y1) * (1.0 - a) + at(x1, y1) * a) * b).round() as u8);
            }
        }
    }
    out
}

fn average(p: &[u8]) -> [f32; 3] {
    let n = (p.len() / 4).max(1) as f32;
    std::array::from_fn(|c| p.iter().skip(c).step_by(4).map(|v| *v as f32).sum::<f32>() / n)
}

/// A piece with its places lighter, darker or of another colour, larger than `sigma` pixels,
/// taken out (`k` 1) or weakened: they would show as a repeat. The finest grain is made
/// stronger by `grain`, as turning and mixing the pieces takes half of it away.
fn level(p: &[u8], side: usize, mean: [f32; 3], sigma: f32, k: f32, grain: f32) -> Vec<u8> {
    let mut out = p.to_vec();
    let light: Vec<f32> = p.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    let fine = blurred(&light, side, 1.0);
    for c in 0..3 {
        let plane: Vec<f32> = p.iter().skip(c).step_by(4).map(|v| *v as f32).collect();
        let soft = blurred(&plane, side, sigma);
        for (i, v) in plane.iter().enumerate() {
            out[i * 4 + c] = (v * (1.0 + (light[i] - fine[i]) / light[i].max(4.0) * grain).max(0.3) * (mean[c] / soft[i].max(1.0)).powf(k)).round().clamp(0.0, 255.0) as u8;
        }
    }
    out
}

/// A simple pattern for a piece that cannot be read: grain for forests and meadows, rows for
/// fields.
fn pattern(i: usize, side: usize) -> Vec<u8> {
    let noise = Perlin::new(0xc4e2 + i as u64);
    let field = i.checked_sub(FOREST.len() + MEADOW.len());
    let colour = match field {
        None if i < FOREST.len() => FOREST_COLOUR,
        None => GRASS,
        Some(BARE) => SOIL,
        Some(k) => [[70.0, 68.0, 34.0], [76.0, 72.0, 37.0], [67.0, 62.0, 35.0], [66.0, 61.0, 33.0], SOIL, [51.0, 54.0, 25.0], [65.0, 62.0, 33.0]][k],
    };
    let (sin, cos) = field.map_or(0.0, |k| FIELDS[k].1.to_radians()).sin_cos();
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (x, y) = (x as f32, y as f32);
            let fine = noise.get(x / 1.7, y / 1.7) * 0.16 + noise.get(x / 5.0, y / 5.0) * 0.14;
            let rows = if field.is_some() { noise.get((x * cos + y * sin) / 70.0, (y * cos - x * sin) / 2.2) * 0.3 } else { 0.0 };
            let k = 1.0 + fine + rows + noise.get(x / 45.0, y / 45.0) * 0.12;
            out.extend(colour.map(|c| (c * k).clamp(0.0, 255.0) as u8));
            out.push(255);
        }
    }
    out
}

/// The pieces a field may look like: those of the look asked for, or of the surface it is sown
/// with.
fn crops(look: FieldLook, name: &str) -> &'static [usize] {
    match look {
        FieldLook::Surface => {}
        FieldLook::Mixed => return &[0, 1, 2, 3, BARE, 5, 6],
        FieldLook::Green => return &[0, 5],
        FieldLook::Ripe => return &[0, 1],
        FieldLook::Mown => return &[2, 3, 6],
        FieldLook::Ploughed => return &[BARE],
    }
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    if has(&["dirt", "soil", "mud"]) {
        &[BARE]
    } else if has(&["stubble", "wheat", "hay", "dry"]) {
        // Ripe and mown, some of it ploughed already.
        &[0, 1, 2, 3, BARE, 6]
    } else if has(&["grass", "meadow"]) {
        &[0, 1, 2, 3, 5, 6]
    } else {
        &[0, 1, 2, 3, BARE, 5, 6]
    }
}

/// The countryside of one map: what its surfaces are, and the shade of its forests.
pub(super) struct Country<'a> {
    samples: &'a Samples,
    kinds: &'a [Ground],
    seed: u32,
    noise: Perlin,
    /// How much of the ground close by is forest, and how much darker the forest near makes it,
    /// on a grid from the north west.
    woods: Vec<[f32; 2]>,
    side: usize,
    cell: f32,
}

impl<'a> Country<'a> {
    pub(super) fn new(w: &World, kinds: &'a [Ground], samples: &'a Samples, seed: u32) -> Self {
        let size = w.meta.size_m();
        let side = ((size / 4.0).ceil() as usize).clamp(1, 4096);
        let cell = size / side as f32;
        let mut near = vec![0.0f32; side * side];
        if kinds.contains(&Ground::Forest) {
            near.par_chunks_mut(side).enumerate().for_each(|(j, row)| for (i, v) in row.iter_mut().enumerate() {
                for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let l = w.mask.sample((i as f32 + a) * cell, size - (j as f32 + b) * cell, size);
                    if kinds.get(l as usize) == Some(&Ground::Forest) { *v += 0.25; }
                }
            });
        }
        // Two soft edges, one narrow and one wide, make the shade as it was measured.
        let wide = blurred(&near, side, 35.0 / cell);
        let close = blurred(&near, side, 9.0 / cell);
        let woods = close.par_iter().zip(&wide).map(|(a, b)| [*a, a * 0.2 + b * 0.3]).collect();
        Self { samples, kinds, seed, noise: Perlin::new(seed as u64 ^ 0xf1e1d), woods, side, cell }
    }

    fn kind(&self, l: usize) -> Ground {
        self.kinds.get(l).copied().unwrap_or(Ground::Other)
    }

    /// How much forest is close to a place, and its shade there; `y` runs from the north edge
    /// down.
    fn woods(&self, x: f32, y: f32) -> [f32; 2] {
        let last = (self.side - 1) as f32;
        let (fx, fy) = ((x / self.cell - 0.5).clamp(0.0, last), (y / self.cell - 0.5).clamp(0.0, last));
        let (x0, y0) = (fx as usize, fy as usize);
        let (x1, y1) = ((x0 + 1).min(self.side - 1), (y0 + 1).min(self.side - 1));
        let (a, b) = (fx.fract(), fy.fract());
        let at = |x: usize, y: usize, c: usize| self.woods[y * self.side + x][c];
        std::array::from_fn(|c| (at(x0, y0, c) * (1.0 - a) + at(x1, y0, c) * a) * (1.0 - b) + (at(x0, y1, c) * (1.0 - a) + at(x1, y1, c) * a) * b)
    }

    /// The colour of a field of the Fields generator at a place.
    pub(super) fn field(&self, p: &TexturePainter, f: &Plot, name: &str, s: &FieldPaint, x: f32, z: f32) -> [f32; 3] {
        let (hedges, tracks, balk) = (s.hedges, s.tracks, s.balk_m * 0.5);
        let unit = |h: u32| (h & 0xffff) as f32 / 65536.0;
        let y = p.size - z;
        let id = hash(f.id as i32, (f.id >> 16) as i32, self.seed ^ 0x77);
        let rough = self.noise.fbm(x / 9.0, y / 9.0, 2, 0.5, 2.0);
        let mut c = if f.border_m < balk * (1.0 + rough * 0.6) {
            let t = p.untiled(near(&self.samples.meadow[0], 256.0, p.mpp), x / 256.0, y / 256.0, self.seed ^ 0x80);
            std::array::from_fn(|c| GRASS[c] * t[c] * 0.92)
        } else {
            let kinds = crops(s.look, name);
            let k = kinds[((id.rotate_left(11) & 0xffff) as usize * kinds.len()) >> 16];
            let piece = &self.samples.fields[k];
            let ground = if k == BARE { SOIL } else { GRASS };
            let [u, v] = if unit(id.rotate_left(5)) < s.turned { [f.rows[1], f.rows[0]] } else { f.rows };
            // Laid mirrored beside itself, so that a large field has no seam.
            let fold = |v: f32| { let v = (v / ROWS as f32 + 0.5).rem_euclid(2.0); (if v > 1.0 { 2.0 - v } else { v }).clamp(0.01, 0.99) };
            // Strips of a pass or two of the machine, lighter and darker.
            let strips = 1.0 + self.noise.fbm(u / 160.0 + unit(id) * 91.0, v / 13.0, 3, 0.6, 2.2) * 0.22 * s.rows;
            let t = near(&piece.mips, ROWS as f32, p.mpp).at(fold(u), fold(v));
            let light = (1.0 + (unit(id.rotate_left(3)) - 0.5) * 0.2 * s.variety).max(0.2) * strips;
            std::array::from_fn(|c| ground[c] * piece.tint[c] * (1.0 + (t[c] - 1.0) * s.rows).max(0.15) * light)
        };
        let soft = |w: f32, b: f32| (1.0 - (f.border_m - w) / b).clamp(0.0, 1.0);
        let kind = unit(hash(f.border as i32, 7, self.seed ^ 0x1d9e));
        let k = if kind < hedges {
            1.0 - 0.42 * soft(3.0 + rough * 5.0, 2.5)
        } else if kind < hedges + tracks {
            1.0 + 0.38 * soft(1.2 + rough * 0.5, 1.2) - 0.14 * soft(4.5 + rough * 2.0, 2.5)
        } else {
            1.0 - 0.16 * soft(0.8 + rough, 1.6)
        };
        let [close, shade] = self.woods(x, y);
        c = c.map(|v| v * k * (1.0 - shade));
        self.crowns(p, c, close, x, y)
    }

    /// The colour of surface `l`, given as `colour`, at a place and how far it stands out;
    /// `None` when its own texture has to tell.
    pub(super) fn surface(&self, p: &TexturePainter, l: usize, colour: [f32; 3], x: f32, z: f32) -> Option<([f32; 3], f32)> {
        let kind = self.kind(l);
        let y = p.size - z;
        let wild = |two: &[Vec<Mip>], seed: u32| {
            let at = |i: usize| p.untiled(near(&two[i], 256.0, p.mpp), x / 256.0, y / 256.0, seed + i as u32);
            let k = (self.noise.fbm(x / 420.0 + seed as f32, y / 420.0, 2, 0.5, 2.0) * 4.0 + 0.5).clamp(0.0, 1.0);
            if k <= 0.0 { at(0) } else if k >= 1.0 { at(1) } else {
                let (a, b) = (at(0), at(1));
                std::array::from_fn::<f32, 4, _>(|c| a[c] * (1.0 - k) + b[c] * k)
            }
        };
        let (t, tint) = match kind {
            Ground::Bare | Ground::Other => return None,
            Ground::Forest => (wild(&self.samples.forest, self.seed ^ 0x40), [1.0; 3]),
            Ground::Grass => {
                // Green in one place, dry in another.
                let v = (self.noise.fbm(x / 380.0 + 7.7, y / 380.0, 4, 0.5, 2.0) * 2.4).clamp(-1.0, 1.0);
                (wild(&self.samples.meadow, self.seed ^ 0x80), [1.0 + v * 0.16, 1.02 + v * 0.06, 1.0 + v * 0.2])
            }
            // Soil is worn grass with the soil showing through.
            Ground::Soil => (wild(&self.samples.meadow, self.seed ^ 0x80), std::array::from_fn(|c| (colour[c] * 0.8 + GRASS[c] * 0.2) / colour[c].max(1.0))),
        };
        let [close, shade] = self.woods(x, y);
        let k = if kind == Ground::Forest { 1.12 - 0.4 * shade } else { 1.0 - shade };
        let c: [f32; 3] = std::array::from_fn(|c| colour[c] * tint[c] * (1.0 + (t[c] - 1.0) * p.detail).max(0.15) * k);
        Some((if kind == Ground::Forest { c } else { self.crowns(p, c, close, x, y) }, t[3]))
    }

    /// Other ground is shaded by a forest too, and hidden in it.
    pub(super) fn shaded(&self, p: &TexturePainter, l: usize, mut c: [f32; 3], x: f32, y: f32) -> [f32; 3] {
        let [close, shade] = self.woods(x, y);
        if self.kind(l) == Ground::Bare {
            let t = p.untiled(near(&self.samples.meadow[1], 256.0, p.mpp), x / 256.0, y / 256.0, self.seed ^ 0xb0);
            let patch = 1.0 + self.noise.fbm(x / 60.0, y / 60.0, 4, 0.6, 2.0) * 0.4;
            for i in 0..3 { c[i] *= (1.0 + (t[i] - 1.0) * p.detail * 0.8).max(0.3) * patch; }
        }
        self.crowns(p, c.map(|v| v * (1.0 - shade * 0.6)), close, x, y)
    }

    /// Ground with a forest all round it lies under the crowns, all but tracks and clearings.
    fn crowns(&self, p: &TexturePainter, c: [f32; 3], close: f32, x: f32, y: f32) -> [f32; 3] {
        let k = ((close - 0.56) / 0.18).clamp(0.0, 1.0) * 0.95;
        if k <= 0.0 { return c; }
        let t = p.untiled(near(&self.samples.forest[0], 256.0, p.mpp), x / 256.0, y / 256.0, self.seed ^ 0x40);
        std::array::from_fn(|i| c[i] * (1.0 - k) + FOREST_COLOUR[i] * 0.93 * (1.0 + (t[i] - 1.0) * p.detail).max(0.15) * k)
    }
}

/// The copy of a piece of `side` metres for an image of `mpp` metres a pixel.
fn near(mips: &[Mip], side: f32, mpp: f32) -> &Mip {
    let need = side / mpp.max(0.01) * 0.9;
    mips.iter().rev().find(|m| m.side as f32 >= need).unwrap_or(&mips[0])
}

/// A picture of `side` × `side` blurred with a bell curve of `sigma` cells (three passes of a box).
fn blurred(data: &[f32], side: usize, sigma: f32) -> Vec<f32> {
    let r = sigma.round().max(1.0) as usize;
    let mut a = data.to_vec();
    // Each pass blurs the rows and turns the picture, so two of them do both ways.
    for _ in 0..6 {
        let mut rows = vec![0.0f32; side * side];
        rows.par_chunks_mut(side).zip(a.par_chunks(side)).for_each(|(to, from)| {
            let n = (2 * r + 1) as f32;
            let at = |i: isize| from[i.clamp(0, side as isize - 1) as usize];
            let mut sum: f32 = (-(r as isize)..=r as isize).map(at).sum();
            for (i, v) in to.iter_mut().enumerate() {
                *v = sum / n;
                let i = i as isize;
                sum += at(i + r as isize + 1) - at(i - r as isize);
            }
        });
        a.par_chunks_mut(side).enumerate().for_each(|(j, row)| for (i, v) in row.iter_mut().enumerate() { *v = rows[i * side + j]; });
    }
    a
}
