//! The look of the satellite images of the maps of the game: Chernarus, Livonia and Sakhal
//! ([`SatGenStyle`](super::SatGenStyle)).
//!
//! Measured on the images and the masks of the game:
//! * They are dark: the game brightens the image when it draws the ground. Grass of Chernarus
//!   is 56, 55, 27 on average and forest 32, 30, 12; Livonia is greener, grass 50, 56, 27 and
//!   forest 33, 37, 16, with stubble 88, 81, 53. Sakhal is brown tundra (67, 57, 39) with snow
//!   (192, 192, 191) on the heights, birch forest 46, 43, 19 and spruce 32, 33, 19, with snow
//!   lying in the clearings.
//! * On Chernarus and Livonia a forest has the grain of its crowns and no more, whatever ground
//!   lies under them. The ground beside it is shaded: on Chernarus it clears over some 60 m
//!   (71 % as light 8 to 15 m away, 82 % at 15 to 25 m), on Livonia sooner (83 %, 89 %). On
//!   Sakhal the trees are too far apart to shade it.
//! * Open land is a patchwork of fields, each with its own colour and the marks of mowing and
//!   ploughing in its own direction, with hedges and tracks between them. The styles paint
//!   meadows only: the fields are laid where the user wants them, by the Fields generator
//!   ([`paint_fields`](super::paint_fields)), always as on Chernarus.
//! * Livonia (12.8 km) has its image at 0.83 m a pixel, Chernarus and Sakhal (15.36 km) at 1 m.
//!   Every image is cut into 32 × 32 tiles of 512 pixels, 480 of them their own.
//!
//! The grain of each look comes from places of those images, read from the work drive. Sakhal
//! has no WRP there, only these tiles. Without them simple patterns take their place.
use super::{hash, mips, FieldLook, FieldPaint, Mip, Plot, TexturePainter};
use crate::noise::Perlin;
use crate::world::World;
use rayon::prelude::*;
use std::path::Path;

/// What a surface is in a look, told by its name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Ground {
    Forest,
    /// Grass, where the fields lie.
    Grass,
    /// Bare soil and stubble.
    Soil,
    /// Rock, gravel and sand: their own texture with the grain of open land.
    Bare,
    Snow,
    /// Forest in the snow.
    SnowForest,
    /// Anything else, such as concrete: its own texture.
    Other,
}

pub(super) fn ground_of(name: &str) -> Ground {
    let n = name.to_ascii_lowercase();
    let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
    let forest = has(&["conifer", "pine", "spruce", "birch", "needle", "forest", "broadleaf", "leaf", "wood", "moss"]);
    if has(&["snow", "ice"]) && !has(&["price"]) {
        if forest { Ground::SnowForest } else { Ground::Snow }
    } else if has(&["asphalt", "tarmac", "concrete"]) {
        Ground::Other
    } else if has(&["rock", "stone", "gravel", "sand", "beach"]) {
        Ground::Bare
    } else if forest {
        Ground::Forest
    } else if has(&["stubble", "field", "crop", "wheat", "hay", "farm", "dirt", "soil", "deforest"]) {
        Ground::Soil
    } else if has(&["grass", "meadow", "lawn", "steppe", "heath", "flower"]) {
        Ground::Grass
    } else {
        Ground::Other
    }
}

/// The colours of the surfaces of a look, as dark as its image is.
#[derive(Debug)]
struct Palette {
    grass: [f32; 3],
    dry: [f32; 3],
    tall: [f32; 3],
    brown: [f32; 3],
    soil: [f32; 3],
    stubble: [f32; 3],
    forest: [f32; 3],
    /// Conifers, when they are darker than the other trees.
    conifer: Option<[f32; 3]>,
    rock: [f32; 3],
    gravel: [f32; 3],
    /// `None` takes the colour guessed for the surface, a little darker.
    snow: Option<[f32; 3]>,
    snow_forest: [f32; 3],
    water: [u8; 3],
}

/// A square of an image: tile, place in it and side in pixels.
type Window = (usize, usize, usize, usize, usize);

/// One map of the game as its satellite image shows it.
#[derive(Debug)]
pub(super) struct Look {
    /// Its folder under `DZ\worlds`.
    folder: &'static str,
    /// Metres a pixel of its image covers.
    mpp: f32,
    forest: &'static [Window],
    meadow: &'static [Window],
    /// Stubble, for soil; without it soil is worn grass.
    soil: &'static [Window],
    snow: &'static [Window],
    snow_forest: &'static [Window],
    palette: Palette,
    /// How much a forest shades the ground right beside it and some 60 m away; on Chernarus
    /// 0.2 and 0.3.
    shade: [f32; 2],
    /// The forest is a roof of crowns, which also covers small clearings in it.
    crowns: bool,
    /// How far meadows are greener in one place and drier in another, 1 as on Chernarus.
    patches: f32,
}

pub(super) const CHERNARUS: Look = Look {
    folder: "chernarusplus",
    mpp: 1.0,
    forest: &[(26, 23, 240, 16, 256), (17, 20, 240, 240, 256)],
    meadow: &[(18, 14, 128, 16, 256), (0, 15, 128, 128, 256)],
    soil: &[],
    snow: &[],
    snow_forest: &[],
    palette: Palette {
        grass: GRASS, dry: [80.0, 74.0, 43.0], tall: [54.0, 52.0, 26.0], brown: [72.0, 62.0, 36.0], soil: SOIL, stubble: [82.0, 74.0, 45.0],
        forest: [32.0, 30.0, 12.0], conifer: None, rock: [58.0, 53.0, 33.0], gravel: [70.0, 63.0, 42.0], snow: None, snow_forest: [32.0, 30.0, 12.0], water: [52, 62, 40],
    },
    shade: [0.2, 0.3],
    crowns: true,
    patches: 1.0,
};

pub(super) const LIVONIA: Look = Look {
    folder: "enoch",
    mpp: 12800.0 / 15360.0,
    forest: &[(9, 20, 240, 240, 256), (4, 4, 16, 240, 256)],
    meadow: &[(17, 11, 240, 240, 256), (27, 10, 16, 16, 256)],
    soil: &[(14, 7, 240, 240, 256), (2, 14, 16, 240, 256)],
    snow: &[],
    snow_forest: &[],
    palette: Palette {
        grass: [52.0, 57.0, 29.0], dry: [64.0, 64.0, 36.0], tall: [48.0, 54.0, 25.0], brown: [66.0, 61.0, 40.0], soil: [70.0, 65.0, 42.0], stubble: [88.0, 81.0, 53.0],
        forest: [32.0, 36.0, 15.0], conifer: None, rock: [48.0, 49.0, 27.0], gravel: [66.0, 62.0, 46.0], snow: None, snow_forest: [32.0, 36.0, 15.0], water: [38, 50, 36],
    },
    shade: [0.3, 0.07],
    crowns: true,
    patches: 0.8,
};

pub(super) const SAKHAL: Look = Look {
    folder: "sakhal",
    mpp: 1.0,
    forest: &[(16, 17, 16, 16, 256), (21, 18, 16, 16, 256)],
    meadow: &[(4, 24, 16, 200, 256), (4, 24, 240, 200, 256)],
    soil: &[],
    snow: &[(20, 6, 72, 16, 256), (21, 7, 240, 240, 256)],
    snow_forest: &[(14, 11, 128, 240, 256), (24, 12, 240, 16, 256)],
    palette: Palette {
        grass: [60.0, 52.0, 34.0], dry: [70.0, 60.0, 40.0], tall: [60.0, 54.0, 33.0], brown: [62.0, 52.0, 35.0], soil: [72.0, 60.0, 42.0], stubble: [80.0, 68.0, 45.0],
        forest: [46.0, 43.0, 19.0], conifer: Some([32.0, 33.0, 19.0]), rock: [58.0, 52.0, 44.0], gravel: [65.0, 55.0, 45.0], snow: Some([210.0, 210.0, 207.0]), snow_forest: [57.0, 58.0, 47.0], water: [30, 33, 34],
    },
    shade: [0.05, 0.03],
    crowns: false,
    patches: 0.5,
};

impl Look {
    /// The colour of a surface on the satellite image of this map. Surfaces it does not know
    /// get the colour guessed for them, as dark as that image is.
    pub(super) fn colour(&self, name: &str) -> [u8; 3] {
        let n = name.to_ascii_lowercase();
        let has = |k: &[&str]| k.iter().any(|w| n.contains(w));
        let guess = super::ground_colour(name).map(f32::from);
        let scaled = |k: f32| guess.map(|v| (v * k).round() as u8);
        let p = &self.palette;
        let c = match ground_of(name) {
            Ground::Forest if has(&["conifer", "spruce", "pine", "needle"]) => p.conifer.unwrap_or(p.forest),
            Ground::Forest => p.forest,
            Ground::SnowForest => p.snow_forest,
            Ground::Snow => return p.snow.map_or_else(|| scaled(0.78), |c| c.map(|v| v as u8)),
            Ground::Grass if has(&["brown"]) => p.brown,
            Ground::Grass if has(&["dry", "steppe"]) => p.dry,
            Ground::Grass if has(&["tall"]) => p.tall,
            Ground::Grass => p.grass,
            Ground::Soil if has(&["dirt", "soil", "deforest"]) => p.soil,
            Ground::Soil => p.stubble,
            Ground::Bare if has(&["rock", "stone"]) => p.rock,
            Ground::Bare if has(&["gravel"]) => p.gravel,
            Ground::Other if has(&["concrete", "asphalt", "tarmac"]) => return scaled(0.75),
            Ground::Bare | Ground::Other => return scaled(0.62),
        };
        c.map(|v| v as u8)
    }

    /// [`Look::colour`] with the grass gone to straw, the colour of the stubble of this map, by
    /// `dry`, 0 to 1. Tall grass grows where it is wetter and dries half as much.
    pub(super) fn dried(&self, name: &str, dry: f32) -> [u8; 3] {
        let c = self.colour(name);
        if ground_of(name) != Ground::Grass || dry <= 0.0 {
            return c;
        }
        let k = dry.min(1.0) * if name.to_ascii_lowercase().contains("tall") { 0.5 } else { 1.0 };
        std::array::from_fn(|i| (c[i] as f32 + (self.palette.stubble[i] - c[i] as f32) * k).round() as u8)
    }

    pub(super) fn water(&self) -> [u8; 3] {
        self.palette.water
    }
}

/// The colour of a surface on the satellite image of Chernarus.
pub fn chernarus_colour(name: &str) -> [u8; 3] {
    CHERNARUS.colour(name)
}

/// The average colour of the grass and soil of Chernarus, which the colours of the fields are
/// set against.
const GRASS: [f32; 3] = [56.0, 55.0, 27.0];
const SOIL: [f32; 3] = [72.0, 64.0, 40.0];

/// Fields of Chernarus, with the direction of their rows in degrees (from east, clockwise).
/// They are kept turned, rows from west to east, so a piece of [`ROWS`] metres is left of each.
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
const FIELD_COLOURS: [[f32; 3]; 7] = [[70.0, 68.0, 34.0], [76.0, 72.0, 37.0], [67.0, 62.0, 35.0], [66.0, 61.0, 33.0], SOIL, [51.0, 54.0, 25.0], [65.0, 62.0, 33.0]];

#[derive(Clone, Debug)]
struct Field {
    mips: Vec<Mip>,
    /// Its average colour against the surface it stands for.
    tint: [f32; 3],
}

/// The pieces of the images everything is painted from.
#[derive(Clone, Debug)]
pub(super) struct Samples {
    forest: Vec<Vec<Mip>>,
    meadow: Vec<Vec<Mip>>,
    soil: Vec<Vec<Mip>>,
    snow: Vec<Vec<Mip>>,
    snow_forest: Vec<Vec<Mip>>,
    /// Metres a piece of the look covers.
    piece_m: f32,
    fields: Vec<Field>,
}

/// Reads a window of the image of a world under `root`.
fn window(root: &Path, folder: &str, &(c, r, x, y, side): &Window) -> Option<Vec<u8>> {
    let path = root.join("DZ/worlds").join(folder).join(format!("data/layers/S_{c:03}_{r:03}_lco.paa"));
    let t = forest_core::paa::decode(&std::fs::read(path).ok()?, 8192).ok()?;
    let w = t.width as usize;
    if w < x + side || (t.height as usize) < y + side { return None; }
    Some((y..y + side).flat_map(|j| t.rgba[(j * w + x) * 4..(j * w + x + side) * 4].iter().copied()).collect())
}

impl Samples {
    /// Reads them under the work drive; also how many could not be read.
    pub(super) fn read(root: &Path, look: &Look) -> (Self, usize) {
        let groups = [look.forest, look.meadow, look.soil, look.snow, look.snow_forest];
        let read: Vec<Vec<Option<Vec<u8>>>> = groups.iter().map(|g| g.par_iter().map(|w| window(root, look.folder, w)).collect()).collect();
        let fields: Vec<Option<Vec<u8>>> = FIELDS.par_iter().map(|f| window(root, CHERNARUS.folder, &f.0)).collect();
        let missing = read.iter().flatten().chain(&fields).filter(|r| r.is_none()).count();
        (Self::from_pieces(look, read, fields), missing)
    }

    /// Simple patterns alone.
    pub(super) fn simple(look: &Look) -> Self {
        let groups = [look.forest, look.meadow, look.soil, look.snow, look.snow_forest];
        Self::from_pieces(look, groups.iter().map(|g| vec![None; g.len()]).collect(), vec![None; FIELDS.len()])
    }

    /// The pieces of a look in the order of its forest, meadow, soil, snow and snow forest,
    /// and those of the fields; a simple pattern stands for each that is missing.
    fn from_pieces(look: &Look, read: Vec<Vec<Option<Vec<u8>>>>, fields: Vec<Option<Vec<u8>>>) -> Self {
        let p = &look.palette;
        let colours = [p.forest, p.grass, p.stubble, p.snow.unwrap_or([200.0; 3]), p.snow_forest];
        let mut groups = read.into_iter().zip(colours).enumerate().map(|(g, (pieces, colour))| {
            pieces.into_iter().enumerate().map(|(i, r)| r.unwrap_or_else(|| pattern((g * 8 + i) as u64, 256, colour, None))).collect::<Vec<_>>()
        });
        let mut next = || groups.next().unwrap_or_default();
        let wild = |l: Vec<Vec<u8>>, k: f32, grain: f32| l.iter().map(|p| mips(&level(p, 256, average(p), 14.0, k, grain), 256, 2.0)).collect();
        let forest = wild(next(), 0.3, 1.0);
        let meadow = wild(next(), 0.8, 0.4);
        let soil = wild(next(), 0.8, 0.4);
        let snow = next().iter().map(|p| { let p = snow_only(p, 256); mips(&level(&p, 256, average(&p), 14.0, 0.5, 0.6), 256, 2.0) }).collect();
        let snow_forest = wild(next(), 0.3, 1.0);
        let fields = fields.into_iter().zip(&FIELDS).enumerate().map(|(i, (p, (w, rows)))| {
            let p = p.unwrap_or_else(|| pattern(40 + i as u64, w.4, FIELD_COLOURS[i], Some(*rows)));
            let against = if i == BARE { SOIL } else { GRASS };
            let mean = average(&p);
            Field { mips: mips(&level(&turned(&p, w.4, rows.to_radians()), ROWS, mean, 9.0, 1.0, 0.8), ROWS, 2.0), tint: std::array::from_fn(|c| mean[c] / against[c]) }
        }).collect();
        Self { forest, meadow, soil, snow, snow_forest, piece_m: 256.0 * look.mpp, fields }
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

/// A piece of snow with the rocks and trees in it taken out: each darker place takes the colour
/// of the snow round it. Snow without them is nowhere to be found on Sakhal, and they would show
/// as a repeat.
fn snow_only(p: &[u8], side: usize) -> Vec<u8> {
    let light: Vec<f32> = p.chunks_exact(4).map(|p| 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).collect();
    let mean = light.iter().sum::<f32>() / light.len().max(1) as f32;
    // Snow, a little round it too: the edges of a rock are darker than the snow.
    let snow: Vec<f32> = blurred(&light.iter().map(|l| (*l > mean * 0.85) as u8 as f32).collect::<Vec<_>>(), side, 1.0).iter().map(|v| (*v > 0.99) as u8 as f32).collect();
    let weight = blurred(&snow, side, 8.0);
    let mut out = p.to_vec();
    for c in 0..3 {
        let plane: Vec<f32> = p.iter().skip(c).step_by(4).zip(&snow).map(|(v, s)| *v as f32 * s).collect();
        let soft = blurred(&plane, side, 8.0);
        for i in 0..light.len() {
            if snow[i] < 1.0 {
                out[i * 4 + c] = if weight[i] > 0.01 { (soft[i] / weight[i]).round().clamp(0.0, 255.0) as u8 } else { mean as u8 };
            }
        }
    }
    out
}

/// A simple pattern for a piece that cannot be read: grain, with rows in the direction given
/// for fields.
fn pattern(seed: u64, side: usize, colour: [f32; 3], rows: Option<f32>) -> Vec<u8> {
    let noise = Perlin::new(0xc4e2 + seed);
    let (sin, cos) = rows.unwrap_or(0.0).to_radians().sin_cos();
    let mut out = Vec::with_capacity(side * side * 4);
    for y in 0..side {
        for x in 0..side {
            let (x, y) = (x as f32, y as f32);
            let fine = noise.get(x / 1.7, y / 1.7) * 0.16 + noise.get(x / 5.0, y / 5.0) * 0.14;
            let rows = if rows.is_some() { noise.get((x * cos + y * sin) / 70.0, (y * cos - x * sin) / 2.2) * 0.3 } else { 0.0 };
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
    look: &'a Look,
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
    pub(super) fn new(w: &World, look: &'a Look, kinds: &'a [Ground], samples: &'a Samples, seed: u32) -> Self {
        let size = w.meta.size_m();
        let side = ((size / 4.0).ceil() as usize).clamp(1, 4096);
        let cell = size / side as f32;
        let mut near = vec![0.0f32; side * side];
        if look.shade != [0.0; 2] && kinds.iter().any(|k| matches!(k, Ground::Forest | Ground::SnowForest)) {
            near.par_chunks_mut(side).enumerate().for_each(|(j, row)| for (i, v) in row.iter_mut().enumerate() {
                for (a, b) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let l = w.mask.sample((i as f32 + a) * cell, size - (j as f32 + b) * cell, size);
                    if matches!(kinds.get(l as usize), Some(Ground::Forest | Ground::SnowForest)) { *v += 0.25; }
                }
            });
        }
        // Two soft edges, one narrow and one wide, make the shade as it was measured.
        let wide = blurred(&near, side, 35.0 / cell);
        let close = blurred(&near, side, 9.0 / cell);
        let woods = close.par_iter().zip(&wide).map(|(a, b)| [*a, a * look.shade[0] + b * look.shade[1]]).collect();
        Self { look, samples, kinds, seed, noise: super::field_noise(seed), woods, side, cell }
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
            let m = self.samples.piece_m;
            let t = p.untiled(near(&self.samples.meadow[0], m, p.mpp), x / m, y / m, self.seed ^ 0x80);
            std::array::from_fn(|c| self.look.palette.grass[c] * t[c] * 0.92)
        } else {
            let kinds = crops(s.look, name);
            let k = kinds[((id.rotate_left(11) & 0xffff) as usize * kinds.len()) >> 16];
            let piece = &self.samples.fields[k];
            let ground = if k == BARE { SOIL } else { GRASS };
            let [u, v] = if unit(id.rotate_left(5)) < s.turned { [f.rows[1], f.rows[0]] } else { f.rows };
            // Laid mirrored beside itself, so that a large field has no seam.
            let fold = |v: f32| { let v = (v / ROWS as f32 + 0.5).rem_euclid(2.0); (if v > 1.0 { 2.0 - v } else { v }).clamp(0.01, 0.99) };
            // Strips of a pass or two of the machine, lighter and darker.
            let strips = 1.0 + super::field_strip_noise(&self.noise, f, self.seed, s.turned) * 0.22 * s.rows;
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
        let m = self.samples.piece_m;
        let wild_turned = |two: &[Vec<Mip>], seed: u32, spread: Option<f32>| {
            let at = |i: usize| p.untiled_turned(near(&two[i], m, p.mpp), x / m, y / m, seed + i as u32, spread);
            let k = (self.noise.fbm(x / 420.0 + seed as f32, y / 420.0, 2, 0.5, 2.0) * 4.0 + 0.5).clamp(0.0, 1.0);
            if k <= 0.0 { at(0) } else if k >= 1.0 { at(1) } else {
                let (a, b) = (at(0), at(1));
                std::array::from_fn::<f32, 4, _>(|c| a[c] * (1.0 - k) + b[c] * k)
            }
        };
        let wild = |two: &[Vec<Mip>], seed: u32| wild_turned(two, seed, None);
        let s = self.samples;
        let forest = matches!(kind, Ground::Forest | Ground::SnowForest);
        let (t, tint) = match kind {
            Ground::Bare | Ground::Other => return None,
            Ground::Snow if s.snow.is_empty() => return None,
            // The drifts all run one way, as wind lays them.
            Ground::Snow => (wild_turned(&s.snow, self.seed ^ 0x90, Some(0.25)), [1.0; 3]),
            Ground::SnowForest if !s.snow_forest.is_empty() => (wild(&s.snow_forest, self.seed ^ 0xa0), [1.0; 3]),
            Ground::Forest | Ground::SnowForest => (wild(&s.forest, self.seed ^ 0x40), [1.0; 3]),
            Ground::Grass => {
                // Green in one place, dry in another.
                let v = (self.noise.fbm(x / 380.0 + 7.7, y / 380.0, 4, 0.5, 2.0) * 2.4).clamp(-1.0, 1.0) * self.look.patches;
                (wild(&s.meadow, self.seed ^ 0x80), [1.0 + v * 0.16, 1.02 + v * 0.06, 1.0 + v * 0.2])
            }
            Ground::Soil if !s.soil.is_empty() => (wild(&s.soil, self.seed ^ 0xc0), [1.0; 3]),
            // Soil is worn grass with the soil showing through.
            Ground::Soil => (wild(&s.meadow, self.seed ^ 0x80), std::array::from_fn(|c| (colour[c] * 0.8 + self.look.palette.grass[c] * 0.2) / colour[c].max(1.0))),
        };
        let [close, shade] = self.woods(x, y);
        let k = if !forest { 1.0 - shade } else if self.look.crowns { 1.12 - 0.4 * shade } else { 1.0 };
        let c: [f32; 3] = std::array::from_fn(|c| colour[c] * tint[c] * (1.0 + (t[c] - 1.0) * p.detail).max(0.15) * k);
        Some((if forest || kind == Ground::Snow { c } else { self.crowns(p, c, close, x, y) }, t[3]))
    }

    /// Other ground is shaded by a forest too, and hidden in it.
    pub(super) fn shaded(&self, p: &TexturePainter, l: usize, mut c: [f32; 3], x: f32, y: f32) -> [f32; 3] {
        let [close, shade] = self.woods(x, y);
        if self.kind(l) == Ground::Bare {
            let m = self.samples.piece_m;
            let t = p.untiled(near(&self.samples.meadow[1], m, p.mpp), x / m, y / m, self.seed ^ 0xb0);
            let patch = 1.0 + self.noise.fbm(x / 60.0, y / 60.0, 4, 0.6, 2.0) * 0.4;
            for i in 0..3 { c[i] *= (1.0 + (t[i] - 1.0) * p.detail * 0.8).max(0.3) * patch; }
        }
        self.crowns(p, c.map(|v| v * (1.0 - shade * 0.6)), close, x, y)
    }

    /// Ground with a forest all round it lies under the crowns, all but tracks and clearings.
    fn crowns(&self, p: &TexturePainter, c: [f32; 3], close: f32, x: f32, y: f32) -> [f32; 3] {
        // Trees that stand apart, as on Sakhal, leave the ground between them.
        if !self.look.crowns { return c; }
        let k = ((close - 0.56) / 0.18).clamp(0.0, 1.0) * 0.95;
        if k <= 0.0 { return c; }
        let m = self.samples.piece_m;
        let t = p.untiled(near(&self.samples.forest[0], m, p.mpp), x / m, y / m, self.seed ^ 0x40);
        std::array::from_fn(|i| c[i] * (1.0 - k) + self.look.palette.forest[i] * 0.93 * (1.0 + (t[i] - 1.0) * p.detail).max(0.15) * k)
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
