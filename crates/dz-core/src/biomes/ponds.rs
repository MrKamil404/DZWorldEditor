//! Ponds and lakes of the Biomes generator.
//!
//! Each pond is an outline found on ground that is flat and low enough: the ground along its
//! shore may rise no more than `max_slope` across its width, and places lower than the ground
//! round them are taken first. The water itself is the custom pond model of the Pond generator
//! ([`crate::ponds`]), so it reaches the game in `generated_ponds.pbo` on Build, and the basin is
//! its terrain modifier ([`crate::gen::pond_modifier`]). Each biome sets how many ponds it has
//! against the number of the generator, and the look of their water.

use super::map::BiomeMap;
use super::BiomeGen;
use crate::gen::KeepOut;
use crate::noise::Perlin;
use crate::ponds::PondStyle;
use crate::satgen::SatGenStyle;
use crate::shapes::{MapShape, ShapeKind};
use crate::world::World;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

/// How the generator lays out ponds and lakes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PondSettings {
    /// About how many on a square kilometre of a biome with an amount of 1.
    pub per_km2: f32,
    /// Length of the smallest and the largest, in metres.
    pub min_m: f32,
    pub max_m: f32,
    /// 0 makes them all about as small as the smallest, 1 spreads them evenly up to the largest.
    pub lakes: f32,
    /// How much longer than wide they may be, 1 round.
    pub elongation: f32,
    /// How uneven the shore is, 0 smooth to 1 with deep bays.
    pub irregular: f32,
    /// How steep the ground under a pond may be, in degrees.
    pub max_slope: f32,
    /// How much low places are preferred, 0 to 1.
    pub lowland: f32,
    /// Distance from one pond to the next, and from roads and buildings, in metres.
    pub gap_m: f32,
    /// The basin dug under the water: depth, width of the slope at the shore and of the bank
    /// raised where the ground is too low, in metres.
    pub dig: bool,
    pub depth: f32,
    pub blend: f32,
    pub bank: f32,
    /// The bed and shore painted into the mask, and the stones and reeds along the water.
    pub shore: crate::pond_shore::PondShore,
    /// The share of them, 0 to 1, made first in the hollows of the ground (see
    /// [`crate::lakes`]), shaped as the water would stand there; the rest go on flat, low land.
    pub from_hollows: f32,
}

impl Default for PondSettings {
    fn default() -> Self {
        Self { per_km2: 0.5, min_m: 15.0, max_m: 160.0, lakes: 0.3, elongation: 2.0, irregular: 0.5, max_slope: 3.0, lowland: 0.7, gap_m: 30.0, dig: true, depth: 2.5, blend: 6.0, bank: 16.0, shore: Default::default(), from_hollows: 0.0 }
    }
}

/// A pond of a biome.
pub struct Pond {
    pub shape: MapShape,
    pub style: PondStyle,
    pub biome: usize,
}

/// The water of a biome without a look of its own, by its satellite style.
pub fn style_for(g: &BiomeGen, biome: usize) -> PondStyle {
    let e = &g.biomes[biome].biome;
    e.pond_style.unwrap_or(match e.sat_style.unwrap_or(g.sat.style) {
        SatGenStyle::Livonia => PondStyle::LivoniaPond,
        SatGenStyle::Sakhal => PondStyle::SakhalIce,
        _ => PondStyle::ChernarusPond,
    })
}

/// The outline of a pond `length` metres long round `c`.
fn outline(c: [f32; 2], length: f32, s: &PondSettings, rng: &mut impl Rng, noise: &Perlin) -> Vec<[f32; 2]> {
    let stretch = rng.gen_range(1.0..=s.elongation.max(1.0));
    let turn: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
    let (sin, cos) = turn.sin_cos();
    let half = length * 0.5;
    let (a, b) = (half, half / stretch);
    let seed: f32 = rng.gen_range(0.0..1000.0);
    // More points on larger ponds, so that their shore stays smooth.
    let n = ((length / 4.0) as usize).clamp(16, 64);
    let uneven = s.irregular.clamp(0.0, 1.0);
    (0..n).map(|k| {
        let t = k as f32 / n as f32 * std::f32::consts::TAU;
        let (st, ct) = t.sin_cos();
        // Noise round the circle: bays and points, a few of them large and more small.
        let r = 1.0 + noise.fbm(ct * 1.3 + seed, st * 1.3 - seed, 3, 0.55, 2.2) * uneven * 0.9;
        let r = r.max(0.35);
        let (x, z) = (ct * a * r, st * b * r);
        [c[0] + x * cos - z * sin, c[1] + x * sin + z * cos]
    }).collect()
}

/// How many ponds go in `bounds`, by the land of each biome there and its amount of ponds:
/// the amount of each biome, the largest, and the number.
fn wanted(w: &World, g: &BiomeGen, map: &BiomeMap, bounds: [f32; 4]) -> (Vec<f32>, f32, usize) {
    let s = &g.ponds;
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let amount: Vec<f32> = g.biomes.iter().map(|e| if e.on { e.biome.ponds.unwrap_or(1.0).max(0.0) } else { 0.0 }).collect();
    let most = amount.iter().copied().fold(0.0f32, f32::max);
    if s.per_km2 <= 0.0 || most <= 0.0 || s.max_m <= 0.0 {
        return (amount, most, 0);
    }
    let [x0, z0, x1, z1] = [bounds[0].max(0.0), bounds[1].max(0.0), bounds[2].min(size), bounds[3].min(size)];
    if x1 <= x0 || z1 <= z0 {
        return (amount, most, 0);
    }
    // By the land of each biome in the box, from a grid of samples.
    let (mut land, mut weighted) = (0usize, 0.0f32);
    const GRID: usize = 64;
    for j in 0..GRID {
        for i in 0..GRID {
            let (x, z) = (x0 + (i as f32 + 0.5) / GRID as f32 * (x1 - x0), z0 + (j as f32 + 0.5) / GRID as f32 * (z1 - z0));
            if w.height.sample(x, z) <= sea + 0.5 {
                continue;
            }
            if let Some(b) = map.at(x, z) {
                land += 1;
                weighted += amount.get(b).copied().unwrap_or(0.0);
            }
        }
    }
    let km2 = (x1 - x0) * (z1 - z0) / 1e6 / (GRID * GRID) as f32;
    let want = if land == 0 { 0 } else { (weighted * km2 * s.per_km2).round() as usize };
    (amount, most, want)
}

/// The share `from_hollows` of the ponds of `bounds`, in the hollows of the ground, filled as
/// water would stand there, as many in each biome as its amount of ponds gives. They come
/// before the streams, which run into them and out again.
pub fn in_hollows(w: &World, g: &BiomeGen, map: &BiomeMap, keep_out: &KeepOut, existing: &[[f32; 2]], bounds: [f32; 4]) -> Vec<Pond> {
    let s = &g.ponds;
    let (amount, most, want) = wanted(w, g, map, bounds);
    let mine = (want as f32 * s.from_hollows.clamp(0.0, 1.0)).round() as usize;
    if mine == 0 {
        return Vec::new();
    }
    let size = w.meta.size_m();
    let [x0, z0, x1, z1] = [bounds[0].max(0.0), bounds[1].max(0.0), bounds[2].min(size), bounds[3].min(size)];
    let (lo, hi) = (s.min_m.max(4.0), s.max_m.max(s.min_m.max(4.0)));
    let lakes = crate::lakes::LakeGen { min_ha: lo * lo * 0.5 / 10_000.0, max_ha: hi * hi * 2.0 / 10_000.0, min_depth: 0.5, fill: 0.9, road_gap: s.gap_m.max(0.0), most: u32::MAX, ..Default::default() };
    let inside = |x: f32, z: f32| x >= x0 && z >= z0 && x <= x1 && z <= z1 && map.at(x, z).is_some();
    let found = crate::lakes::find(&w.height, w.meta.sea_level, &lakes, &inside, &keep_out.roads, &crate::Job::default());
    let (side, blocked) = keep_out.raster(size);
    let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
    let mut rng = rand::rngs::StdRng::seed_from_u64(g.seed as u64 ^ 0x401105);
    let mut out: Vec<Pond> = Vec::new();
    let mut taken: Vec<([f32; 2], f32)> = Vec::new();
    for l in found {
        if out.len() >= mine {
            break;
        }
        let n = l.points.len() as f32;
        let c = l.points.iter().fold([0.0, 0.0], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
        let Some(b) = map.at(c[0], c[1]) else { continue };
        if rng.gen::<f32>() * most > amount[b] {
            continue;
        }
        let r = l.points.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1])).fold(0.0, f32::max);
        if taken.iter().any(|(p, q)| (p[0] - c[0]).hypot(p[1] - c[1]) < r + q + s.gap_m.max(0.0)) {
            continue;
        }
        if l.points.iter().any(|p| blocked[at(p[1]) * side + at(p[0])]) || existing.iter().any(|p| crate::shapes::point_in_polygon(&l.points, p[0], p[1])) {
            continue;
        }
        taken.push((c, r));
        out.push(Pond { shape: MapShape { holes: l.holes, heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: l.points, attributes: Vec::new() }, style: style_for(g, b), biome: b });
    }
    out
}

/// Ponds on flat, low land in `bounds`, the rest of those the biomes want after `held` (the
/// ponds in hollows), apart from them.
#[allow(clippy::too_many_arguments)]
pub fn place(w: &World, g: &BiomeGen, map: &BiomeMap, keep_out: &KeepOut, in_river: &crate::rivers::Footprint, existing: &[[f32; 2]], bounds: [f32; 4], held: &[Pond]) -> Vec<Pond> {
    let s = &g.ponds;
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let (amount, most, want) = wanted(w, g, map, bounds);
    let want = want.saturating_sub(held.len());
    if want == 0 {
        return Vec::new();
    }
    let [x0, z0, x1, z1] = [bounds[0].max(0.0), bounds[1].max(0.0), bounds[2].min(size), bounds[3].min(size)];
    let (side, blocked) = keep_out.raster(size);
    let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
    let mut near: std::collections::HashMap<(i32, i32), Vec<[f32; 2]>> = std::collections::HashMap::new();
    const CELL: f32 = 64.0;
    for p in existing {
        near.entry(((p[0] / CELL) as i32, (p[1] / CELL) as i32)).or_default().push(*p);
    }
    let mut rng = rand::rngs::StdRng::seed_from_u64(g.seed as u64 ^ 0x9071d);
    let noise = Perlin::new(g.seed as u64 ^ 0x5407e);
    let (lo, hi) = (s.min_m.max(4.0), s.max_m.max(s.min_m.max(4.0)));
    let tan = s.max_slope.max(0.0).to_radians().tan();
    let mut out: Vec<Pond> = Vec::new();
    let mut taken: Vec<([f32; 2], f32)> = held.iter().map(|p| {
        let n = p.shape.points.len().max(1) as f32;
        let c = p.shape.points.iter().fold([0.0, 0.0], |a, q| [a[0] + q[0] / n, a[1] + q[1] / n]);
        (c, p.shape.points.iter().map(|q| (q[0] - c[0]).hypot(q[1] - c[1])).fold(0.0, f32::max))
    }).collect();
    let over_existing = |ring: &[[f32; 2]], c: [f32; 2], length: f32| {
        let (bx0, bz0, bx1, bz1) = ((c[0] - length) / CELL, (c[1] - length) / CELL, (c[0] + length) / CELL, (c[1] + length) / CELL);
        (bz0 as i32..=bz1 as i32).any(|j| (bx0 as i32..=bx1 as i32).any(|i| near.get(&(i, j)).is_some_and(|l| l.iter().any(|p| crate::shapes::point_in_polygon(ring, p[0], p[1])))))
    };
    let tries = want * 60 + 200;
    for _ in 0..tries {
        if out.len() >= want {
            break;
        }
        let c = [rng.gen_range(x0..x1), rng.gen_range(z0..z1)];
        let Some(b) = map.at(c[0], c[1]) else { continue };
        if rng.gen::<f32>() * most > amount[b] {
            continue;
        }
        // Many small ponds and few large lakes: the larger, the rarer.
        let u: f32 = rng.gen();
        let length = lo * (hi / lo).powf(u.powf(1.0 + (1.0 - s.lakes.clamp(0.0, 1.0)) * 4.0));
        let ring = outline(c, length, s, &mut rng, &noise);
        let reach = length * 0.5 + s.gap_m.max(0.0);
        if taken.iter().any(|(p, r)| (p[0] - c[0]).hypot(p[1] - c[1]) < reach + r) {
            continue;
        }
        // The shore and a ring round it: all in the land of this area, off roads, buildings and rivers.
        if in_river.contains(c[0], c[1]) {
            continue;
        }
        let mut shore = Vec::with_capacity(ring.len());
        let mut fits = true;
        for p in &ring {
            let away = |k: f32| [c[0] + (p[0] - c[0]) * k, c[1] + (p[1] - c[1]) * k];
            let far = away(1.0 + s.gap_m.max(0.0) / (length * 0.5).max(1.0));
            if p[0] < 0.0 || p[1] < 0.0 || p[0] >= size || p[1] >= size || map.at(p[0], p[1]).is_none() || blocked[at(p[1]) * side + at(p[0])] || blocked[at(far[1]) * side + at(far[0])] || in_river.contains(p[0], p[1]) || in_river.contains(far[0], far[1]) {
                fits = false;
                break;
            }
            shore.push(w.height.sample(p[0], p[1]));
        }
        if !fits {
            continue;
        }
        let (low, high) = shore.iter().fold((f32::MAX, f32::MIN), |(a, b), h| (a.min(*h), b.max(*h)));
        if low <= sea + 1.0 || high - low > tan * length {
            continue;
        }
        // Inside it may not stand above the water much, nor fall far below it, nor cross a river.
        let inside_pts: Vec<[f32; 2]> = (1..4).flat_map(|k| ring.iter().step_by(4).map(move |p| (p, k as f32 / 4.0))).map(|(p, k)| [c[0] + (p[0] - c[0]) * k, c[1] + (p[1] - c[1]) * k]).collect();
        if inside_pts.iter().any(|p| in_river.contains(p[0], p[1])) {
            continue;
        }
        if inside_pts.iter().map(|p| w.height.sample(p[0], p[1])).chain(std::iter::once(w.height.sample(c[0], c[1]))).any(|h| h > low + 1.5 + tan * length * 0.5) {
            continue;
        }
        // Lower than the ground round it is better: a hollow keeps its chance, a crest loses it.
        let round: f32 = (0..8).map(|k| {
            let t = k as f32 / 8.0 * std::f32::consts::TAU;
            w.height.sample(c[0] + t.cos() * length * 1.5, c[1] + t.sin() * length * 1.5)
        }).sum::<f32>() / 8.0;
        let hollow = ((round - low) / (length * 0.05).max(1.0)).clamp(-1.0, 1.0) * 0.5 + 0.5;
        if rng.gen::<f32>() > 1.0 - s.lowland.clamp(0.0, 1.0) * (1.0 - hollow) {
            continue;
        }
        if over_existing(&ring, c, length) {
            continue;
        }
        taken.push((c, length * 0.5));
        out.push(Pond { shape: MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: ring, attributes: Vec::new() }, style: style_for(g, b), biome: b });
    }
    out
}

/// The settings of the Pond generator for these ponds.
pub fn pond_gen(s: &PondSettings, style: PondStyle) -> crate::library::PondGen {
    crate::library::PondGen { style, modify_terrain: s.dig, depth: s.depth, blend: s.blend, bank: s.bank, ..Default::default() }
}

/// Whether a place is in a pond or within `margin` metres of its shore, for what may not stand
/// there.
/// Each pond with the look of its water, as the shore of [`crate::pond_shore`] takes them.
pub fn with_styles(ponds: &[Pond]) -> Vec<(&MapShape, PondStyle)> {
    ponds.iter().map(|p| (&p.shape, p.style)).collect()
}

pub fn in_any(ponds: &[Pond], x: f32, z: f32, margin: f32) -> bool {
    ponds.iter().any(|p| {
        let r = &p.shape.points;
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for q in r {
            lo = [lo[0].min(q[0]), lo[1].min(q[1])];
            hi = [hi[0].max(q[0]), hi[1].max(q[1])];
        }
        if x < lo[0] - margin || z < lo[1] - margin || x > hi[0] + margin || z > hi[1] + margin {
            return false;
        }
        let near_ring = |ring: &[[f32; 2]]| {
            (0..ring.len()).any(|k| {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], z - a[1]]);
                let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t) < margin
            })
        };
        if p.shape.holes.iter().any(|h| crate::shapes::point_in_polygon(h, x, z) && !near_ring(h)) {
            return false;
        }
        if crate::shapes::point_in_polygon(r, x, z) {
            return true;
        }
        near_ring(r)
    })
}

/// The colour of the water of a pond on the satellite image.
fn water_colour(g: &BiomeGen, p: &Pond) -> [f32; 3] {
    p.style.satellite_colour(g.biomes[p.biome].biome.sat_style.unwrap_or(g.sat.style))
}

/// Paints the water of the ponds into the satellite tiles that lie under them, darker away from
/// the shore and soft along it.
pub fn paint_water(tiles: &mut std::collections::HashMap<crate::satmod::Key, crate::satmod::Tile>, ponds: &[Pond], g: &BiomeGen, width: usize, height: usize, size: f32) {
    for p in ponds {
        crate::satgen::paint_water_with_holes(tiles, &p.shape.points, &p.shape.holes, water_colour(g, p), p.style == PondStyle::SakhalIce, width, height, size);
    }
}
