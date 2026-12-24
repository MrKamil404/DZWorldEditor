//! The shape of the land by biome: how much of each step a place takes.
//!
//! There is one land and one net of rivers. The biomes only change how high the ground rises
//! in a place, how fast the rivers cut there and how much soil creeps, so valleys run on
//! through the borders of the biomes instead of meeting two lands made apart.
//!
//! What makes the borders look natural:
//!
//! - The numbers go from one biome to the next over a strip of land, and those that multiply
//!   are blended by their logarithm. The height of the hills then falls off fast at the
//!   mountains and slowly further out: foothills that end in a long, gentle foot, as a real
//!   mountain front does (the plains at the foot of mountains slope 0.5 to 7° and get steeper
//!   towards them), and not an even ramp.
//! - The strip winds in and out of the border the biomes were laid out with, so spurs reach
//!   out into the plain and the plain into the mountains.
//! - The land rises inland at the pace of the biomes on the way to the sea (see
//!   [`rise_inland`]), so a lowland behind hills never becomes a pit.
use super::*;
use crate::biomes::map::{BiomeMap, RegionMap};
use crate::biomes::{BiomeGen, BiomeRelief};
use crate::shapes::MapShape;

/// Places of the settings in [`Relief`].
pub(super) const HEIGHT: usize = 0;
pub(super) const RIVERS: usize = 1;
pub(super) const CREEP: usize = 2;
pub(super) const FLOORS: usize = 3;
pub(super) const CRESTS: usize = 4;
pub(super) const BENCHES: usize = 5;
pub(super) const ROUGHNESS: usize = 6;
pub(super) const DUNES: usize = 7;
pub(super) const HOLLOWS: usize = 8;
const KINDS: usize = 9;

/// The least a multiplier goes down to, so it has a logarithm.
const LEAST: f32 = 0.02;

/// Every setting of [`BiomeRelief`] over the map, on a grid of its own.
pub struct Relief {
    side: usize,
    cell: f32,
    maps: [Vec<f32>; KINDS],
    /// The most of each setting anywhere.
    top: [f32; KINDS],
}

fn values(r: &BiomeRelief) -> [f32; KINDS] {
    [r.height, r.rivers, r.creep, r.floors, r.crests, r.benches, r.roughness, r.dunes, r.hollows].map(|v| v.max(0.0))
}

impl Relief {
    const SIDE: usize = 512;

    /// The land of the biomes of `map` on a map of `size` metres, going from one to the next
    /// over about `blend` metres. Places without a biome take the steps as they are.
    pub fn of(map: &BiomeMap, g: &BiomeGen, size: f32, blend: f32, seed: u64) -> Self {
        let side = Self::SIDE;
        let cell = size / side as f32;
        // Wide strips would swallow small regions.
        let blend = blend.clamp(0.0, g.region_m.max(100.0) * 0.6).max(cell * 2.0);
        let kinds: Vec<[f32; KINDS]> = g.biomes.iter().map(|e| values(&e.biome.relief())).collect();
        let plain = values(&BiomeRelief::default());
        let wind = Perlin::new(seed ^ 0xb1e4d);
        let s = 1.0 / (blend * 2.5).max(200.0);
        let at: Vec<[f32; KINDS]> = (0..side * side).into_par_iter().map(|i| {
            let (x, z) = (((i % side) as f32 + 0.5) * cell, ((i / side) as f32 + 0.5) * cell);
            let (dx, dz) = (wind.fbm(x * s, z * s, 3, 0.5, 2.0), wind.fbm(x * s + 31.7, z * s - 8.3, 3, 0.5, 2.0));
            let place = |v: f32| v.clamp(0.0, size - 0.01);
            map.at(place(x + dx * blend * 0.7), place(z + dz * blend * 0.7)).map_or(plain, |b| kinds[b])
        }).collect();
        // Three blurs come close to a bell curve whose width, from a tenth to nine tenths of
        // the way, is about 2.6 times the radius.
        let blur = |mut v: Vec<f32>, metres: f32| {
            let r = ((metres / 2.6 / cell).round() as usize).max(1);
            for _ in 0..3 {
                v = crate::analysis::box_blur(&v, side, side, r);
            }
            v
        };
        let maps: [Vec<f32>; KINDS] = std::array::from_fn(|k| {
            let v = at.iter().map(|a| a[k]);
            match k {
                HEIGHT | RIVERS | CREEP | FLOORS => blur(v.map(|v| v.max(LEAST).ln()).collect(), blend).into_iter().map(f32::exp).collect(),
                // Sand and bogs keep to their own biome.
                DUNES | HOLLOWS => blur(v.collect(), blend * 0.35),
                _ => blur(v.collect(), blend),
            }
        });
        let top = std::array::from_fn(|k| maps[k].iter().copied().fold(0.0, f32::max));
        Self { side, cell, maps, top }
    }

    /// A setting at a place of the map.
    #[inline]
    pub(super) fn at(&self, kind: usize, x: f32, z: f32) -> f32 {
        let max = (self.side - 1) as f32;
        let (fx, fz) = ((x / self.cell - 0.5).clamp(0.0, max), (z / self.cell - 0.5).clamp(0.0, max));
        let (i, j) = ((fx as usize).min(self.side - 2), (fz as usize).min(self.side - 2));
        let (a, b) = (fx - i as f32, fz - j as f32);
        let (m, c) = (&self.maps[kind], j * self.side + i);
        (m[c] * (1.0 - a) + m[c + 1] * a) * (1.0 - b) + (m[c + self.side] * (1.0 - a) + m[c + self.side + 1] * a) * b
    }

    pub(super) fn top(&self, kind: usize) -> f32 {
        self.top[kind]
    }
}

/// The biomes a run shapes the land for, taken from the project.
#[derive(Clone)]
pub struct ReliefSource {
    /// The Biomes generator.
    pub id: u64,
    pub biomes: BiomeGen,
    chosen: Vec<(usize, MapShape)>,
    area: Option<PolygonIndex>,
    blend: f32,
    seed: u64,
}

/// A region needs room for the land of its biome: one narrower than the strip between two would
/// have mountains that are not there. Regions kept from an earlier run are taken as they are.
fn give_room(layout: &mut BiomeGen, blend: f32, size: f32) {
    if layout.regions.as_ref().is_some_and(|r| r.fits(layout, size)) {
        return;
    }
    let blend = blend.clamp(0.0, layout.region_m * 0.6);
    layout.regions = None;
    layout.min_region_ha = layout.min_region_ha.max(blend * blend * 0.7 / 10_000.0);
}

/// Makes the Biomes generator `id` lay its regions out as the Realistic terrain generator that
/// shapes the land for it does, when there is one, so both show and make the same regions
/// whichever runs first.
pub fn agree_with_terrain(w: &World, id: u64, biomes: &mut BiomeGen) {
    let blend = w.generators.iter().find_map(|g| match &g.kind {
        crate::library::GeneratorKind::Landform(l) if l.by_biome && l.biomes_source(w).is_some_and(|s| s.id == id) => Some(l.relief_blend_m),
        _ => None,
    });
    if let Some(blend) = blend {
        give_room(biomes, blend, w.meta.size_m());
    }
}

impl ReliefSource {
    /// `None` when `g` does not shape the land by biome or the map has no biomes.
    pub fn of(w: &World, g: &LandformGen) -> Option<Self> {
        if !g.by_biome {
            return None;
        }
        let inst = g.biomes_source(w)?;
        let crate::library::GeneratorKind::Biomes(b) = &inst.kind else { return None };
        b.active().next()?;
        let on = inst.target.shapes(w, ShapeKind::Polygon);
        let area = (!on.is_empty()).then(|| PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes: on }));
        Some(Self { id: inst.id, biomes: (**b).clone(), chosen: crate::biomes::map::chosen_shapes(w, b), area, blend: g.relief_blend_m, seed: g.seed })
    }

    /// A number that changes with all the shape of the land depends on besides the terrain.
    pub fn fingerprint(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut s = std::collections::hash_map::DefaultHasher::new();
        for (_, e) in self.biomes.active() {
            values(&e.biome.relief()).map(f32::to_bits).hash(&mut s);
        }
        RegionMap::key_of(&self.biomes, 0.0).hash(&mut s);
        self.biomes.regions.as_ref().map(|r| r.key).hash(&mut s);
        serde_json::to_string(&self.chosen).unwrap_or_default().hash(&mut s);
        self.blend.to_bits().hash(&mut s);
        s.finish()
    }

    /// Lays the biomes out on the terrain `ground` of `land` (a light copy of the project, see
    /// [`World::lite_land`]) and gives the shape of the land with the regions to keep.
    pub fn work_out(&self, mut land: World, ground: &Heightmap, job: &Job) -> Result<(Relief, RegionMap)> {
        land.height = ground.clone();
        let mut layout = self.biomes.clone();
        give_room(&mut layout, self.blend, land.meta.size_m());
        let marks = crate::analysis::Landmarks::default();
        let map = BiomeMap::build(&land, &layout, &marks, self.area.clone(), &self.chosen, job)?;
        let size = land.meta.size_m();
        Ok((Relief::of(&map, &self.biomes, size, self.blend, self.seed), map.keep_regions(&self.biomes, size)))
    }

    /// The biomes as they lie on `made`, the land shaped for `regions`: what the Biomes generator
    /// makes when it runs after the terrain.
    pub fn laid_out(&self, mut land: World, made: &Heightmap, regions: RegionMap, job: &Job) -> Result<BiomeMap> {
        (land.base, land.height) = (made.clone(), made.clone());
        let g = BiomeGen { regions: Some(regions), ..self.biomes.clone() };
        BiomeMap::build(&land, &g, &crate::analysis::Landmarks::default(), self.area.clone(), &self.chosen, job)
    }
}

/// Where the main river leaves a map without a sea: a short stretch of its edge in the lowest
/// biomes there, and where they are alike one the seed picks.
pub(super) fn way_out(lift: &[f32], cols: usize, rows: usize, seed: u64) -> Vec<bool> {
    let mut ring: Vec<usize> = (0..cols).collect();
    ring.extend((1..rows).map(|j| j * cols + cols - 1));
    ring.extend((0..cols - 1).rev().map(|i| (rows - 1) * cols + i));
    ring.extend((1..rows - 1).rev().map(|j| j * cols));
    let n = ring.len();
    let chance = Perlin::new(seed ^ 0x3a17);
    let reach = n / 24;
    let score = |k: usize| {
        let mean = (0..=2 * reach).map(|d| lift[ring[(k + n + d - reach) % n]].max(0.02).ln()).sum::<f32>() / (2 * reach + 1) as f32;
        let (s, c) = (k as f32 / n as f32 * std::f32::consts::TAU).sin_cos();
        mean + chance.fbm(s * 1.3 + 7.1, c * 1.3 - 3.7, 3, 0.5, 2.0) * 1.5
    };
    let best = (0..n).map(|k| (score(k), k)).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |b| b.1);
    let mut out = vec![false; cols * rows];
    for d in 0..=(n / 60).max(1) {
        out[ring[(best + d) % n]] = true;
    }
    out
}

/// How far each cell lies from the nearest of `from`, every metre counting as `pace` there: the
/// climb along the easiest way, so the ground falls all the way to where the water leaves.
pub(super) fn rise_inland(from: &[bool], pace: &[f32], cols: usize, rows: usize, cell: f32) -> Vec<f32> {
    use std::cmp::Reverse;
    let mut out = vec![f32::MAX; from.len()];
    let mut heap = std::collections::BinaryHeap::new();
    for c in (0..from.len()).filter(|c| from[*c]) {
        out[c] = 0.0;
        heap.push(Reverse((0u32, c as u32)));
    }
    // Eight neighbours alone would give the land eight flat sides; the moves of a knight round
    // it off.
    const STEPS: [(i64, i64); 16] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (1, -1), (-1, 1), (-1, -1), (2, 1), (2, -1), (-2, 1), (-2, -1), (1, 2), (1, -2), (-1, 2), (-1, -2)];
    while let Some(Reverse((bits, c))) = heap.pop() {
        let c = c as usize;
        // Floats of one sign sort as their bits do.
        if f32::from_bits(bits) > out[c] {
            continue;
        }
        let (i, j) = ((c % cols) as i64, (c / cols) as i64);
        for (dx, dz) in STEPS {
            let (a, b) = (i + dx, j + dz);
            if a < 0 || b < 0 || a >= cols as i64 || b >= rows as i64 {
                continue;
            }
            let n = b as usize * cols + a as usize;
            let v = out[c] + ((dx * dx + dz * dz) as f32).sqrt() * cell * (pace[c] + pace[n]) * 0.5;
            if v < out[n] {
                out[n] = v;
                heap.push(Reverse((v.to_bits(), n as u32)));
            }
        }
    }
    let smooth = crate::analysis::box_blur(&out.iter().map(|v| if *v < f32::MAX { *v } else { 0.0 }).collect::<Vec<_>>(), cols, rows, 3);
    out.iter().zip(smooth).map(|(v, s)| if *v > 0.0 { s } else { 0.0 }).collect()
}

/// How flat ground is, 1 up to 3° and 0 from 8°.
fn flat(slope: f32) -> f32 {
    1.0 - smooth(3.0, 8.0, slope)
}

/// Lays dunes and shallow basins on the flat ground of the biomes that have them, clear of the
/// streams. `after` is the land the rivers made, on the grid of the valleys, `shift` metres
/// from the corner of the map.
pub(super) fn sand_and_bogs(h: &mut Heightmap, after: &Heightmap, shift: f32, r: &Relief, inp: &Inputs, seed: u64) {
    if r.top(DUNES) < 0.2 && r.top(HOLLOWS) < 0.05 {
        return;
    }
    let (cols, rows, cell) = (after.cols, after.rows, after.cell);
    let soft = Heightmap { data: blurred(after, 60.0), ..after.clone() };
    let d = Drainage::new(after, inp.sea);
    let area = d.area(None);
    // Streams of more than half a square kilometre of land.
    let least = 0.5e6 / (cell * cell);
    let wet: Vec<bool> = (0..cols * rows).map(|c| area[c] >= least || after.data[c] < inp.sea).collect();
    let from_water = Heightmap { data: if wet.iter().any(|w| *w) { crate::analysis::distance_field(&wet, cols, rows, cell) } else { vec![1.0e6; cols * rows] }, ..after.clone() };
    let level: Vec<f32> = (0..cols * rows).into_par_iter().map(|c| flat(soft.slope((c % cols) as f32 * cell, (c / cols) as f32 * cell))).collect();
    // Sand needs room: strips of flat ground narrower than a few dunes stay bare.
    let r_open = ((180.0 / cell).round() as usize).max(1);
    let open: Vec<f32> = level.iter().zip(&from_water.data).map(|(l, d)| l * smooth(40.0, 160.0, *d)).collect();
    let open = crate::analysis::box_blur(&crate::analysis::box_blur(&open, cols, rows, r_open), cols, rows, r_open);
    let open = Heightmap { data: open.into_iter().map(|v| smooth(0.35, 0.75, v)).collect(), ..after.clone() };
    let level = Heightmap { data: level, ..after.clone() };

    // Dunes across the wind. Real ones are about ten times as long on the side that faces it as
    // they are high and one and a half times on the lee side, which stands at the angle sand
    // comes to rest at (34°).
    const WINDWARD: f32 = 10.0;
    const LEE: f32 = 1.5;
    let tall = r.top(DUNES);
    let spacing = (tall * (WINDWARD + LEE) * 1.25).max(1.0);
    let crest = WINDWARD / ((WINDWARD + LEE) * 1.25);
    let foot = 1.0 / 1.25;
    let (s, c) = inp.climate.wind_from.to_radians().sin_cos();
    let wander = Perlin::new(seed ^ 0xd0e5);
    let fields = Perlin::new(seed ^ 0x5a4d);
    let basins = Perlin::new(seed ^ 0xb06);
    let (full_cols, full_cell) = (h.cols, h.cell);
    h.data.par_chunks_mut(full_cols).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            if *v <= inp.sea + 1.0 {
                continue;
            }
            let (x, z) = (i as f32 * full_cell, j as f32 * full_cell);
            let (dune, hollow) = (r.at(DUNES, x, z), r.at(HOLLOWS, x, z));
            if dune < 0.2 && hollow < 0.05 {
                continue;
            }
            if dune >= 0.2 {
                // Sand gathers in fields with bare ground between them.
                let field = smooth(-0.12, 0.22, fields.fbm(x / 1400.0, z / 1400.0, 3, 0.5, 2.0)) * open.sample(x - shift, z - shift);
                if field > 0.0 {
                    let (along, across) = (-(x * s + z * c), x * c - z * s);
                    let turn = wander.fbm(along / (spacing * 9.0), across / (spacing * 5.0), 3, 0.5, 2.0) * 1.6;
                    let t = (along / spacing + turn).rem_euclid(1.0);
                    let shape = if t < crest { let q = t / crest; q * (0.55 + 0.9 * q - 0.45 * q * q) } else if t < foot { (foot - t) / (foot - crest) } else { 0.0 };
                    let size = 0.65 + 0.7 * wander.fbm(across / (spacing * 2.2) + 50.0, along / (spacing * 2.2), 2, 0.5, 2.0);
                    *v += dune * field * shape * size.clamp(0.15, 1.0);
                }
            }
            if hollow >= 0.05 {
                let n = basins.fbm(x / 230.0, z / 230.0, 3, 0.5, 2.0);
                let water = from_water.sample(x - shift, z - shift);
                *v -= (hollow * level.sample(x - shift, z - shift) * smooth(0.02, 0.24, n) * smooth(20.0, 70.0, water)).min((*v - inp.sea - 0.6).max(0.0));
            }
        }
    });
}
