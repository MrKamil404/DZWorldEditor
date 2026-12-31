//! Generators: terrain shapes, erosion, surface painting and object placement.
use crate::assets::AssetIndex;
use crate::noise::Perlin;
use crate::objects::Obj;
use crate::terrain::Heightmap;
use crate::world::{MapLine, ModMode, ModShape, TerrainModifier, World};
use crate::Job;
use anyhow::{bail, Context, Result};
use rand::prelude::*;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

// ---------------------------------------------------------------- terrain shapes

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TerrainKind {
    Hills,
    Mountains,
    Plains,
    Island,
    Archipelago,
    Valley,
    Canyons,
    Coast,
    /// A plateau cut by branching valleys.
    Highlands,
    /// Lowland left by an ice sheet: low rolling ground with kettle holes and eskers.
    Moraine,
    /// Volcanic island rising to a sharp caldera rim with a sunken crater lake in the middle.
    Caldera,
    /// Coastal highland cut by deep, narrow, steep-walled sea inlets.
    Fjords,
    /// Wind-sculpted sand sea with asymmetric dune ridges and flat interdune flats.
    Erg,
    /// Limestone plateau pitted with sinkholes, dry hollows and rocky ridges.
    Karst,
}
impl TerrainKind {
    pub const ALL: [TerrainKind; 14] = [
        Self::Hills,
        Self::Mountains,
        Self::Highlands,
        Self::Moraine,
        Self::Plains,
        Self::Island,
        Self::Archipelago,
        Self::Caldera,
        Self::Fjords,
        Self::Valley,
        Self::Canyons,
        Self::Coast,
        Self::Erg,
        Self::Karst,
    ];
    /// Shapes added after 0.4.4, stored in `extra_generators` so older versions still open the file.
    pub fn is_extended(self) -> bool {
        matches!(self, Self::Caldera | Self::Fjords | Self::Erg | Self::Karst)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Hills => "Hills",
            Self::Mountains => "Mountains",
            Self::Plains => "Plains",
            Self::Island => "Island",
            Self::Archipelago => "Archipelago",
            Self::Valley => "River valley",
            Self::Canyons => "Canyons",
            Self::Coast => "Coast",
            Self::Highlands => "Highlands",
            Self::Moraine => "Moraine lowland",
            Self::Caldera => "Volcanic island",
            Self::Fjords => "Fjords",
            Self::Erg => "Sand desert",
            Self::Karst => "Karst",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TerrainParams {
    pub kind: TerrainKind,
    pub seed: u64,
    /// Height of the mean surface in metres.
    pub base: f32,
    /// Peak-to-valley range in metres.
    pub amplitude: f32,
    /// Size of the largest features in metres.
    pub feature: f32,
    pub octaves: u32,
    pub roughness: f32,
    /// Domain warp in metres, bends the features.
    pub warp: f32,
    /// Blend with what is already there: 1 replaces it.
    pub blend: f32,
    /// How far slopes are worn smooth, leaving detail on flats and crests; 0 is plain noise.
    pub erosion: f32,
    /// Width over which the result fades into the terrain at the edge of a shape, in metres.
    pub edge: f32,
}
impl Default for TerrainParams {
    fn default() -> Self {
        Self { kind: TerrainKind::Hills, seed: 1, base: 120.0, amplitude: 160.0, feature: 2400.0, octaves: 8, roughness: 0.5, warp: 200.0, blend: 1.0, erosion: 0.5, edge: 150.0 }
    }
}

pub fn generate_terrain(h: &mut Heightmap, p: &TerrainParams, job: &Job) {
    generate_terrain_in(h, p, None, job)
}

/// Like `generate_terrain`, shaped to fit `frame` (west, south, east, north in metres): an
/// island or a valley then lies within that rectangle, and nothing outside it is touched.
pub fn generate_terrain_in(h: &mut Heightmap, p: &TerrainParams, frame: Option<[f32; 4]>, job: &Job) {
    let noise = Perlin::new(p.seed);
    let warp_x = Perlin::new(p.seed ^ 0xA5A5);
    let warp_z = Perlin::new(p.seed ^ 0x5A5A);
    let (cols, rows, cell) = (h.cols, h.rows, h.cell);
    let side = cols.max(rows) as f32 * cell;
    let [fx0, fz0, fx1, fz1] = frame.unwrap_or([0.0, 0.0, side, side]);
    let f = 1.0 / p.feature.max(10.0);
    let done = std::sync::atomic::AtomicUsize::new(0);
    h.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            let (mut x, mut z) = (i as f32 * cell, j as f32 * cell);
            if x < fx0 - cell || z < fz0 - cell || x > fx1 + cell || z > fz1 + cell {
                continue;
            }
            let (u, w) = ((x - fx0) / (fx1 - fx0).max(1.0) * 2.0 - 1.0, (z - fz0) / (fz1 - fz0).max(1.0) * 2.0 - 1.0);
            if p.warp > 0.0 {
                let (ox, oz) = (x, z);
                x += warp_x.fbm(ox * f * 1.7, oz * f * 1.7, 3, 0.5, 2.0) * p.warp;
                z += warp_z.fbm(ox * f * 1.7, oz * f * 1.7, 3, 0.5, 2.0) * p.warp;
            }
            let (nx, nz) = (x * f, z * f);
            let fbm = noise.fbm(nx, nz, p.octaves, p.roughness, 2.0);
            // The same sum with its slopes worn smooth, for the land that should look weathered.
            let worn = noise.eroded(nx, nz, p.octaves, p.roughness, 2.0, p.erosion);
            let radial = (u * u + w * w).sqrt();
            let height = match p.kind {
                TerrainKind::Hills => p.base + worn * p.amplitude * 0.75,
                TerrainKind::Plains => p.base + noise.fbm(nx * 0.6, nz * 0.6, p.octaves, p.roughness * 0.7, 2.0) * p.amplitude * 0.25,
                TerrainKind::Mountains => {
                    let r = noise.ridged(nx, nz, p.octaves, p.roughness + 0.05, 2.1);
                    let mask = (noise.fbm(nx * 0.35 + 9.0, nz * 0.35, 3, 0.5, 2.0) + 0.55).clamp(0.0, 1.0);
                    // Crests stay sharp, the flanks between them are worn and valley floors widen.
                    let relief = r.powf(1.4) * mask * 1.4 + worn * 0.2;
                    let floor = smooth(0.0, 0.22, relief);
                    p.base + relief * (0.55 + 0.45 * floor) * p.amplitude
                }
                TerrainKind::Highlands => {
                    let plateau = 0.72 + worn * 0.14;
                    // Valleys follow the crest lines of a coarse ridged noise and branch with it.
                    let lines = noise.ridged(nx * 0.8 + 3.0, nz * 0.8, 4, 0.5, 2.0);
                    let cut = smooth(0.58, 0.93, lines);
                    p.base + (plateau - cut * (0.6 + 0.15 * fbm)) * p.amplitude
                }
                TerrainKind::Moraine => {
                    let rolling = noise.eroded(nx * 1.6, nz * 1.6, p.octaves, p.roughness * 0.9, 2.0, p.erosion) * 0.22;
                    // Kettle holes where blocks of ice melted, and eskers left by the streams under it.
                    let kettles = smooth(0.52, 0.8, noise.get(nx * 6.0 + 40.0, nz * 6.0)) * 0.11;
                    let eskers = smooth(0.84, 0.96, noise.ridged(nx * 2.3, nz * 2.3 + 11.0, 2, 0.5, 2.0)) * 0.07;
                    p.base + (rolling - kettles + eskers) * p.amplitude
                }
                TerrainKind::Island => {
                    let edge = 1.0 - smooth(0.45, 0.95, radial + fbm * 0.18);
                    -18.0 + edge * (p.base + 18.0 + (worn + 0.25).max(0.0) * p.amplitude * edge)
                }
                TerrainKind::Archipelago => {
                    let n = noise.fbm(nx * 2.2, nz * 2.2, p.octaves, p.roughness, 2.0);
                    let edge = 1.0 - smooth(0.7, 1.05, radial);
                    let land = smooth(0.02, 0.2, n);
                    -22.0 + land * edge * (p.base * 0.4 + 22.0 + n.max(0.0) * p.amplitude)
                }
                TerrainKind::Valley => {
                    let line = noise.fbm(z * f * 0.5, 3.0, 4, 0.5, 2.0) * 0.45;
                    let d = (u - line).abs();
                    let walls = smooth(0.05, 0.75, d);
                    p.base * 0.25 + walls * (p.base * 0.75 + (fbm * 0.5 + 0.5) * p.amplitude) + fbm * 4.0
                }
                TerrainKind::Canyons => {
                    let r = 1.0 - noise.ridged(nx, nz, 4, 0.45, 2.0);
                    let plateau = smooth(0.25, 0.42, r);
                    let step = ((plateau * 3.0).floor() + smooth(0.75, 1.0, (plateau * 3.0).fract())) / 3.0;
                    p.base * 0.4 + step * p.amplitude + fbm * 8.0
                }
                TerrainKind::Coast => {
                    let shore = u + fbm * 0.35;
                    let land = smooth(-0.15, 0.25, shore);
                    -20.0 + land * (p.base + 20.0 + (worn + 0.3).max(0.0) * p.amplitude * smooth(0.0, 0.8, shore))
                }
                TerrainKind::Caldera => {
                    // Volcanic island with a sharp caldera rim, sunken crater basin and small central cone.
                    let r_dist = radial + fbm * 0.14;
                    let island = 1.0 - smooth(0.55, 0.94, r_dist);
                    let ridges = noise.ridged(nx * 1.4, nz * 1.4, p.octaves.min(6), p.roughness, 2.0);
                    let rim = 1.0 - smooth(0.0, 0.36, (r_dist - 0.30).abs());
                    let pit = 1.0 - smooth(0.12, 0.30, r_dist);
                    let central_cone = (1.0 - smooth(0.0, 0.10, r_dist)) * 0.28;
                    let flank = island * (0.28 + 0.72 * (1.0 - smooth(0.28, 0.82, r_dist)));
                    let h_rel = (flank + rim * 0.55 + ridges * 0.28 * island - pit * 0.95 + central_cone).max(0.0);
                    -22.0 + island * (22.0 + p.base * 0.35 + h_rel * p.amplitude)
                }
                TerrainKind::Fjords => {
                    // Steep coastal highland carved by deep, winding sea inlets.
                    let coast = smooth(-0.35, 0.05, u + fbm * 0.25);
                    let fjord_line = noise.ridged(nx * 1.15, nz * 1.15 + 5.0, 4, 0.5, 2.0);
                    let inlet = smooth(0.68, 0.90, fjord_line) * (1.0 - smooth(0.35, 0.95, u));
                    let plateau = 0.65 + 0.35 * noise.ridged(nx * 0.9, nz * 0.9, p.octaves.min(6), p.roughness, 2.0);
                    let land = (coast - inlet * 1.15).clamp(0.0, 1.0);
                    -20.0 + land * (20.0 + p.base * 0.5 + plateau * p.amplitude * 0.85)
                }
                TerrainKind::Erg => {
                    // Wind-sculpted sand desert: asymmetric barchan dune waves + rocky outcrops.
                    let phase = (nx * 4.5 + nz * 1.6 + noise.fbm(nx * 1.2, nz * 1.2, 3, 0.5, 2.0) * 1.8).rem_euclid(1.0);
                    let wave = if phase < 0.74 { phase / 0.74 } else { (1.0 - phase) / 0.26 };
                    let macro_dune = (noise.fbm(nx * 0.6, nz * 0.6, 4, 0.5, 2.0) * 0.5 + 0.5).clamp(0.0, 1.0);
                    let outcrop = smooth(0.62, 0.85, noise.ridged(nx * 0.8 + 7.0, nz * 0.8, 3, 0.5, 2.0)) * 0.45;
                    p.base + (macro_dune * 0.35 + wave * 0.22 * (0.4 + 0.6 * macro_dune) + outcrop) * p.amplitude
                }
                TerrainKind::Karst => {
                    // Limestone plateau pitted with multi-scale sinkholes and rocky ridges.
                    let base_land = 0.55 + worn * 0.25;
                    let big_sinks = smooth(0.42, 0.72, noise.get(nx * 3.8 + 13.0, nz * 3.8 + 7.0)).powf(1.4) * 0.42;
                    let small_sinks = smooth(0.48, 0.78, noise.get(nx * 9.5 + 29.0, nz * 9.5 + 19.0)).powf(1.3) * 0.18;
                    let lapiaz = smooth(0.72, 0.95, noise.ridged(nx * 2.5, nz * 2.5, 3, 0.5, 2.0)) * 0.16;
                    p.base + (base_land - big_sinks - small_sinks + lapiaz) * p.amplitude
                }
            };
            *v += (height - *v) * p.blend;
        }
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        job.set_progress(n as f32 / rows as f32);
    });
}

/// Keeps `result` only inside `area`, fading into `original` over `feather` metres at its edge.
pub fn blend_in_area(original: &Heightmap, result: &mut Heightmap, area: &crate::shapes::PolygonIndex, feather: f32) {
    let (cols, rows, cell) = (original.cols, original.rows, original.cell);
    let reach = (feather / cell).max(0.0);
    // Distance of every vertex from the outside of the area, in cells, by two sweeps.
    let mut dist: Vec<f32> = (0..rows * cols).into_par_iter().map(|k| if area.contains((k % cols) as f32 * cell, (k / cols) as f32 * cell) { f32::MAX } else { 0.0 }).collect();
    const DIAGONAL: f32 = std::f32::consts::SQRT_2;
    for j in 0..rows {
        for i in 0..cols {
            let k = j * cols + i;
            if dist[k] == 0.0 {
                continue;
            }
            let mut d = dist[k];
            if i > 0 { d = d.min(dist[k - 1] + 1.0); }
            if j > 0 { d = d.min(dist[k - cols] + 1.0); }
            if i > 0 && j > 0 { d = d.min(dist[k - cols - 1] + DIAGONAL); }
            if i + 1 < cols && j > 0 { d = d.min(dist[k - cols + 1] + DIAGONAL); }
            dist[k] = d;
        }
    }
    for j in (0..rows).rev() {
        for i in (0..cols).rev() {
            let k = j * cols + i;
            if dist[k] == 0.0 {
                continue;
            }
            let mut d = dist[k];
            if i + 1 < cols { d = d.min(dist[k + 1] + 1.0); }
            if j + 1 < rows { d = d.min(dist[k + cols] + 1.0); }
            if i + 1 < cols && j + 1 < rows { d = d.min(dist[k + cols + 1] + DIAGONAL); }
            if i > 0 && j + 1 < rows { d = d.min(dist[k + cols - 1] + DIAGONAL); }
            dist[k] = d;
        }
    }
    for (k, v) in result.data.iter_mut().enumerate() {
        let w = if dist[k] == 0.0 { 0.0 } else if reach <= 0.0 { 1.0 } else { smooth(0.0, reach, dist[k]) };
        *v = original.data[k] + (*v - original.data[k]) * w;
    }
}

#[inline]
pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ErosionParams {
    pub droplets: u32,
    pub seed: u64,
    pub erode: f32,
    pub deposit: f32,
    pub capacity: f32,
    pub evaporate: f32,
    pub inertia: f32,
    pub radius: i32,
}
impl Default for ErosionParams {
    fn default() -> Self {
        Self { droplets: 300_000, seed: 1, erode: 0.3, deposit: 0.3, capacity: 4.0, evaporate: 0.02, inertia: 0.05, radius: 2 }
    }
}

/// Particle based hydraulic erosion over the whole heightmap.
pub fn hydraulic_erosion(h: &mut Heightmap, p: &ErosionParams, job: &Job) {
    let (cols, rows) = (h.cols as f32, h.rows as f32);
    erode_droplets(h, p, job, |rng| (rng.gen_range(1.0..cols - 2.0), rng.gen_range(1.0..rows - 2.0)));
}

/// The droplets of hydraulic erosion, each starting where `start` says, in cells of `h`, at
/// least one cell from its first edge and two from its last.
pub fn erode_droplets(h: &mut Heightmap, p: &ErosionParams, job: &Job, mut start: impl FnMut(&mut StdRng) -> (f32, f32)) {
    /// Cells along the edge that droplets do not dig.
    const RIM: i32 = 3;
    let mut rng = StdRng::seed_from_u64(p.seed);
    let (cols, rows) = (h.cols as i32, h.rows as i32);
    // Weights of the erosion brush, by offset.
    let mut brush = Vec::new();
    let mut total = 0.0;
    for dy in -p.radius..=p.radius {
        for dx in -p.radius..=p.radius {
            let d = ((dx * dx + dy * dy) as f32).sqrt();
            if d <= p.radius as f32 {
                let w = 1.0 - d / (p.radius as f32 + 1.0);
                brush.push((dx, dy, w));
                total += w;
            }
        }
    }
    for b in &mut brush {
        b.2 /= total;
    }
    let scale = h.cell / 8.0;
    for n in 0..p.droplets {
        if n % 4096 == 0 {
            job.set_progress(n as f32 / p.droplets as f32);
            if job.cancelled() {
                return;
            }
        }
        let (mut x, mut y) = start(&mut rng);
        let (mut dx, mut dy, mut speed, mut water, mut sediment) = (0.0f32, 0.0f32, 1.0f32, 1.0f32, 0.0f32);
        for _ in 0..64 {
            let (ix, iy) = (x as i32, y as i32);
            if ix < 1 || iy < 1 || ix >= cols - 2 || iy >= rows - 2 {
                break;
            }
            let (u, v) = (x - ix as f32, y - iy as f32);
            let g = |a: i32, b: i32| h.at(a as usize, b as usize);
            let (h00, h10, h01, h11) = (g(ix, iy), g(ix + 1, iy), g(ix, iy + 1), g(ix + 1, iy + 1));
            let gx = (h10 - h00) * (1.0 - v) + (h11 - h01) * v;
            let gy = (h01 - h00) * (1.0 - u) + (h11 - h10) * u;
            let height = h00 * (1.0 - u) * (1.0 - v) + h10 * u * (1.0 - v) + h01 * (1.0 - u) * v + h11 * u * v;
            dx = dx * p.inertia - gx * (1.0 - p.inertia);
            dy = dy * p.inertia - gy * (1.0 - p.inertia);
            let l = (dx * dx + dy * dy).sqrt();
            if l < 1e-5 {
                break;
            }
            dx /= l;
            dy /= l;
            let (nx, ny) = (x + dx, y + dy);
            if nx < 1.0 || ny < 1.0 || nx >= cols as f32 - 2.0 || ny >= rows as f32 - 2.0 {
                break;
            }
            let (jx, jy) = (nx as i32, ny as i32);
            let (a, b) = (nx - jx as f32, ny - jy as f32);
            let new_height = g(jx, jy) * (1.0 - a) * (1.0 - b) + g(jx + 1, jy) * a * (1.0 - b) + g(jx, jy + 1) * (1.0 - a) * b + g(jx + 1, jy + 1) * a * b;
            let delta = new_height - height;
            let cap = (-delta).max(0.01) * speed * water * p.capacity;
            if sediment > cap || delta > 0.0 {
                let amount = if delta > 0.0 { delta.min(sediment) } else { (sediment - cap) * p.deposit };
                sediment -= amount;
                for (px, py, w) in [(ix, iy, (1.0 - u) * (1.0 - v)), (ix + 1, iy, u * (1.0 - v)), (ix, iy + 1, (1.0 - u) * v), (ix + 1, iy + 1, u * v)] {
                    let i = (py * cols + px) as usize;
                    h.data[i] += amount * w;
                }
            } else {
                let amount = ((cap - sediment) * p.erode).min(-delta).max(0.0);
                for (ox, oy, w) in &brush {
                    let (px, py) = (ix + ox, iy + oy);
                    // What droplets carry over the edge never comes back: without a rim that
                    // stays, the ground there would sink deeper with every one of them.
                    if px >= RIM && py >= RIM && px < cols - RIM && py < rows - RIM {
                        let i = (py * cols + px) as usize;
                        h.data[i] -= amount * w;
                    }
                }
                sediment += amount;
            }
            speed = (speed * speed + delta.abs() * 4.0 / scale.max(0.1)).sqrt().min(16.0);
            if delta > 0.0 {
                speed = (speed * speed - delta * 4.0).max(0.0).sqrt();
            }
            water *= 1.0 - p.evaporate;
            x = nx;
            y = ny;
        }
    }
}

/// Moves material from slopes steeper than `talus` degrees down to their neighbours.
pub fn thermal_erosion(h: &mut Heightmap, iterations: u32, talus: f32, job: &Job) {
    let limit = talus.to_radians().tan() * h.cell;
    let (cols, rows) = (h.cols, h.rows);
    if cols < 3 || rows < 3 || iterations == 0 {
        return;
    }
    // Double-buffer instead of cloning the full heightmap on every iteration.
    let mut dst = h.data.clone();
    for it in 0..iterations {
        job.set_progress(it as f32 / iterations as f32);
        let src = &h.data;
        dst.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
            for i in 0..cols {
                let c = src[j * cols + i];
                let mut change = 0.0;
                let mut step = |a: usize, b: usize| {
                    let d = c - src[b * cols + a];
                    if d > limit {
                        change -= (d - limit) * 0.2;
                    } else if -d > limit {
                        change += (-d - limit) * 0.2;
                    }
                };
                if i > 0 { step(i - 1, j); }
                if i + 1 < cols { step(i + 1, j); }
                if j > 0 { step(i, j - 1); }
                if j + 1 < rows { step(i, j + 1); }
                row[i] = c + change;
            }
        });
        std::mem::swap(&mut h.data, &mut dst);
    }
}

/// Quantises heights into steps with soft edges.
pub fn terrace(h: &mut Heightmap, step: f32, sharpness: f32) {
    let step = step.max(0.5);
    h.data.par_iter_mut().for_each(|v| {
        let k = *v / step;
        let f = k.fract();
        let t = smooth(0.5 - 0.5 * (1.0 - sharpness), 0.5 + 0.5 * (1.0 - sharpness), f);
        *v = (k.floor() + t) * step;
    });
}

/// Rivers traced downhill from high ground and carved into the terrain.
pub fn carve_rivers(h: &mut Heightmap, count: u32, width: f32, depth: f32, seed: u64) -> Vec<MapLine> {
    let mut rng = StdRng::seed_from_u64(seed);
    let cell = h.cell;
    let (w, d) = (h.width_m(), h.height_m());
    let (lo, hi) = h.min_max();
    let mut lines = Vec::new();
    let threshold = lo + (hi - lo) * 0.45;
    let mut guard = 0;
    while (lines.len() as u32) < count && guard < count * 400 {
        guard += 1;
        let (mut x, mut z) = (rng.gen_range(cell..w - cell), rng.gen_range(cell..d - cell));
        if h.sample(x, z) < threshold {
            continue;
        }
        let mut points = vec![[x, z]];
        let step = (cell * 2.0).max(8.0);
        let mut last = h.sample(x, z);
        let mut angle = rng.gen_range(0.0..std::f32::consts::TAU);
        for _ in 0..6000 {
            // Pick the lowest of several directions around the previous heading.
            let mut best = (f32::MAX, angle);
            for k in -6..=6 {
                let a = angle + k as f32 * 0.22;
                let (nx, nz) = (x + a.cos() * step * 3.0, z + a.sin() * step * 3.0);
                let c = h.sample(nx, nz) + (k as f32).abs() * 0.05;
                if c < best.0 {
                    best = (c, a);
                }
            }
            angle = best.1 + rng.gen_range(-0.12..0.12);
            x += angle.cos() * step;
            z += angle.sin() * step;
            if x < 0.0 || z < 0.0 || x >= w || z >= d {
                break;
            }
            points.push([x, z]);
            let height = h.sample(x, z);
            last = last.min(height);
            if last <= 0.0 {
                break;
            }
        }
        if points.len() < 24 {
            continue;
        }
        carve_line(h, &points, width, depth);
        lines.push(MapLine { name: format!("River {}", lines.len() + 1), family: "river".into(), points, width });
    }
    lines
}

/// Cuts a smooth channel following the line, with a monotonically falling bed.
fn carve_line(h: &mut Heightmap, points: &[[f32; 2]], width: f32, depth: f32) {
    let mut bed = f32::MAX;
    let cell = h.cell;
    let reach = width * 2.5;
    let n = points.len().max(2) as f32;
    for (k, p) in points.iter().enumerate() {
        let local = h.sample(p[0], p[1]);
        bed = bed.min(local - depth * (0.4 + 0.6 * (k as f32 / n)));
        let Some(r) = h.rect_around(p[0], p[1], reach) else { continue };
        for j in r.y0..=r.y1 {
            for i in r.x0..=r.x1 {
                let dist = ((i as f32 * cell - p[0]).powi(2) + (j as f32 * cell - p[1]).powi(2)).sqrt();
                let t = 1.0 - smooth(width * 0.5, reach, dist);
                if t > 0.0 {
                    let v = h.at(i, j);
                    if v > bed {
                        h.set(i, j, v + (bed - v) * t);
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------- surface painting

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct PaintRule {
    pub layer: usize,
    pub min_height: f32,
    pub max_height: f32,
    pub min_slope: f32,
    pub max_slope: f32,
    /// Blotch size in metres; 0 disables.
    pub noise_scale: f32,
    /// Share of the area the rule covers, 0..1.
    pub coverage: f32,
    /// Hollows and ridges, where water gathers, distances to water and roads.
    #[serde(default)]
    pub conditions: crate::analysis::Conditions,
}

impl Default for PaintRule {
    fn default() -> Self {
        Self { layer: 0, min_height: -1000.0, max_height: 9000.0, min_slope: 0.0, max_slope: 90.0, noise_scale: 0.0, coverage: 1.0, conditions: Default::default() }
    }
}

/// Default rules using layer names, later rules win.
pub fn default_paint_rules(w: &World) -> Vec<PaintRule> {
    let rule = |name: &str, h0: f32, h1: f32, s0: f32, s1: f32, n: f32, c: f32| {
        w.layer_index(name).map(|layer| PaintRule { layer, min_height: h0, max_height: h1, min_slope: s0, max_slope: s1, noise_scale: n, coverage: c, ..Default::default() })
    };
    [
        rule("grass1", -1000.0, 9000.0, 0.0, 90.0, 0.0, 1.0),
        rule("grass2", -1000.0, 9000.0, 0.0, 30.0, 180.0, 0.45),
        rule("stubble", 1.0, 180.0, 0.0, 8.0, 500.0, 0.25),
        rule("soil", -1000.0, 9000.0, 26.0, 90.0, 0.0, 1.0),
        rule("stones", -1000.0, 9000.0, 38.0, 90.0, 0.0, 1.0),
        rule("stones", -1000.0, 1.2, 0.0, 90.0, 0.0, 1.0),
    ].into_iter().flatten().collect()
}

/// The maps the conditions of some rules need, or none.
pub(crate) fn maps_for(w: &World, marks: &crate::analysis::Landmarks, conditions: &[&crate::analysis::Conditions], job: &Job) -> Option<crate::analysis::TerrainMaps> {
    let needs = conditions.iter().fold(crate::analysis::Needs::default(), |n, c| n.or(c.needs()));
    needs.any().then(|| {
        job.stage("Reading the shape of the terrain");
        crate::analysis::TerrainMaps::new(w, marks, needs, crate::analysis::HOLLOW_RADIUS)
    })
}

/// Finds the surface some paint rules give a place.
pub(crate) struct RulePainter<'a> {
    rules: &'a [PaintRule],
    maps: &'a crate::analysis::TerrainMaps,
    edge: Perlin,
    noise: Perlin,
    /// The noise each rule holds below.
    below: Vec<f32>,
}

impl<'a> RulePainter<'a> {
    pub fn new(rules: &'a [PaintRule], maps: &'a crate::analysis::TerrainMaps, seed: u64) -> Self {
        let below = rules.iter().map(|r| (r.coverage + 0.25) * 2.0 - 1.0).collect();
        Self { rules, maps, edge: Perlin::new(seed ^ 0xed6e), noise: Perlin::new(seed), below }
    }
    /// Blotches that cover just the part of the ground their rule says. Those of [`Self::new`]
    /// cover more, which the surface painting generator keeps so that its results stay the same.
    pub fn exact(rules: &'a [PaintRule], maps: &'a crate::analysis::TerrainMaps, seed: u64) -> Self {
        let mut p = Self::new(rules, maps, seed);
        let even = crate::noise::Even::new(|x, z| p.noise.fbm(x, z, 4, 0.55, 2.0));
        p.below = rules.iter().map(|r| even.below(r.coverage)).collect();
        p
    }
    /// The layer at a place, of the last rule that holds there.
    #[inline]
    pub fn layer(&self, w: &World, x: f32, z: f32) -> Option<u8> {
        let (h, s) = (w.height.sample(x, z), w.height.slope(x, z));
        self.rules.iter().zip(&self.below).rev().find(|(r, below)| {
            if h < r.min_height || h > r.max_height || s < r.min_slope || s > r.max_slope || !r.conditions.test(&w.height, self.maps, &self.edge, x, z) {
                return false;
            }
            r.noise_scale <= 0.0 || self.noise.fbm(x / r.noise_scale + r.layer as f32 * 3.1, z / r.noise_scale, 4, 0.55, 2.0) <= **below
        }).map(|(r, _)| r.layer as u8)
    }
}

pub fn auto_paint(w: &World, rules: &[PaintRule], seed: u64, area: Option<&crate::shapes::PolygonIndex>, marks: &crate::analysis::Landmarks, job: &Job) -> Vec<u8> {
    let maps = maps_for(w, marks, &rules.iter().map(|r| &r.conditions).collect::<Vec<_>>(), job).unwrap_or_default();
    let painter = RulePainter::new(rules, &maps, seed);
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let mut out = w.mask.data.clone();
    let done = std::sync::atomic::AtomicUsize::new(0);
    out.par_chunks_mut(mw).enumerate().for_each(|(y, row)| {
        let wz = (1.0 - (y as f32 + 0.5) / mh as f32) * size;
        for (x, v) in row.iter_mut().enumerate() {
            let wx = (x as f32 + 0.5) / mw as f32 * size;
            if area.is_some_and(|a| !a.contains(wx, wz)) {
                continue;
            }
            if let Some(l) = painter.layer(w, wx, wz) {
                *v = l;
            }
        }
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        job.set_progress(n as f32 / mh as f32);
    });
    out
}

// ---------------------------------------------------------------- object generators

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ScatterRule {
    /// (model, weight)
    pub models: Vec<(String, f32)>,
    /// Object preset used instead of `models`.
    pub preset: Option<u64>,
    /// Objects per hectare.
    pub density: f32,
    pub min_distance: f32,
    pub min_slope: f32,
    pub max_slope: f32,
    pub min_height: f32,
    pub max_height: f32,
    /// Surface layers to scatter on, by name; empty allows every one.
    pub layers: Vec<String>,
    pub scale_min: f32,
    pub scale_max: f32,
    pub align_to_slope: bool,
    pub seed: u64,
    /// Hollows and ridges, where water gathers, distances to water and roads.
    pub conditions: crate::analysis::Conditions,
}

impl Default for ScatterRule {
    fn default() -> Self {
        Self { models: Vec::new(), preset: None, density: 40.0, min_distance: 3.0, min_slope: 0.0, max_slope: 35.0, min_height: 0.5, max_height: 9000.0, layers: Vec::new(), scale_min: 0.9, scale_max: 1.1, align_to_slope: false, seed: 1, conditions: Default::default() }
    }
}

/// Scatters objects inside polygons, or over the whole map without any.
pub fn scatter(w: &mut World, rule: &ScatterRule, area: Option<&crate::shapes::PolygonIndex>, bounds: [f32; 4], marks: &crate::analysis::Landmarks, job: &Job) -> Result<Vec<Obj>> {
    let maps = maps_for(w, marks, &[&rule.conditions], job).unwrap_or_default();
    scatter_on(w, rule, area, bounds, &maps, job)
}

/// [`scatter`] with the maps of the terrain worked out already.
pub(crate) fn scatter_on(w: &mut World, rule: &ScatterRule, area: Option<&crate::shapes::PolygonIndex>, bounds: [f32; 4], maps: &crate::analysis::TerrainMaps, job: &Job) -> Result<Vec<Obj>> {
    let edge = Perlin::new(rule.seed ^ 0xed6e);
    let total: f32 = rule.models.iter().map(|m| m.1).sum();
    if rule.models.is_empty() || total <= 0.0 {
        bail!("Choose at least one model");
    }
    let models: Vec<(u32, f32)> = rule.models.iter().map(|(m, k)| (w.objects.intern(m), *k)).collect();
    let layers: Vec<usize> = rule.layers.iter().filter_map(|n| w.layer_index(n)).collect();
    let mut rng = StdRng::seed_from_u64(rule.seed);
    let size = w.meta.size_m();
    let [x0, z0, x1, z1] = [bounds[0].max(0.0), bounds[1].max(0.0), bounds[2].min(size), bounds[3].min(size)];
    let hectares = ((x1 - x0) * (z1 - z0)).max(0.0) / 10_000.0;
    let tries = (hectares * rule.density * 2.5) as usize;
    let cell = rule.min_distance.max(0.5);
    let mut grid: HashMap<(i32, i32), Vec<[f32; 2]>> = HashMap::new();
    let limit = (hectares * rule.density) as usize;
    let mut out = Vec::new();
    let min2 = rule.min_distance * rule.min_distance;
    for n in 0..tries {
        if n % 8192 == 0 {
            job.set_progress(n as f32 / tries.max(1) as f32);
            job.check()?;
        }
        if out.len() >= limit {
            break;
        }
        let (x, z) = (rng.gen_range(x0..x1.max(x0 + 0.01)), rng.gen_range(z0..z1.max(z0 + 0.01)));
        if area.is_some_and(|a| !a.contains(x, z)) {
            continue;
        }
        let h = w.height.sample(x, z);
        if h < rule.min_height || h > rule.max_height {
            continue;
        }
        let slope = w.height.slope(x, z);
        if slope < rule.min_slope || slope > rule.max_slope {
            continue;
        }
        if !layers.is_empty() && !layers.contains(&(w.mask.sample(x, z, size) as usize)) {
            continue;
        }
        if !rule.conditions.test(&w.height, maps, &edge, x, z) {
            continue;
        }
        let key = ((x / cell).floor() as i32, (z / cell).floor() as i32);
        let near = (-1..=1).any(|dz| (-1..=1).any(|dx| grid.get(&(key.0 + dx, key.1 + dz)).is_some_and(|c| c.iter().any(|p| (p[0] - x).powi(2) + (p[1] - z).powi(2) < min2))));
        if near {
            continue;
        }
        grid.entry(key).or_default().push([x, z]);
        let yaw = rng.gen_range(0.0..360.0);
        let (pitch, roll) = if rule.align_to_slope { slope_angles(&w.height, x, z, yaw) } else { (0.0, 0.0) };
        let mut pick = rng.gen_range(0.0..total);
        let mut model = models[0].0;
        for (m, k) in &models {
            model = *m;
            pick -= k;
            if pick <= 0.0 { break; }
        }
        out.push(Obj { x, z, elevation: 0.0, yaw, pitch, roll, scale: rng.gen_range(rule.scale_min..=rule.scale_max.max(rule.scale_min + 1e-4)), model, flags: 0 });
    }
    Ok(out)
}

/// Pitch and roll laying a model flat on the terrain, for a given yaw.
pub fn slope_angles(h: &Heightmap, x: f32, z: f32, yaw: f32) -> (f32, f32) {
    let n = h.normal(x, z);
    let (s, c) = yaw.to_radians().sin_cos();
    let forward = n[0] * s + n[2] * c;
    let right = n[0] * c - n[2] * s;
    (forward.atan2(n[1]).to_degrees(), (-right).clamp(-1.0, 1.0).asin().to_degrees())
}

/// Forest generation through the DayZForests engine, with a whole DayZForests project.
#[derive(Clone)]
pub struct ForestRequest {
    pub project: forest_core::preset::ForestProject,
    /// (mask layer, forest preset name)
    pub zones: Vec<(usize, String)>,
    /// (polygons, forest preset name)
    pub areas: Vec<(crate::shapes::ShapeLayer, String)>,
    /// Density of the areas in place of what their preset says.
    pub area_density: Option<f32>,
    /// Needed by areas that follow the colours of the satellite image.
    pub satellite: Option<forest_core::mask::MaskImage>,
    /// Applied to the areas made from shapes.
    pub color_filter: Option<forest_core::preset::ColorFilter>,
    /// (preset, share) planted along the edges.
    pub edge_presets: Vec<(String, f32)>,
    /// Rings behind the edge, from the edge inwards.
    pub rings: Vec<crate::library::ForestRing>,
    /// Where the forest grows; see [`forest_ground`].
    pub conditions: crate::analysis::Conditions,
    /// The water and roads the conditions are about.
    pub marks: crate::analysis::Landmarks,
    pub user_presets: Vec<forest_core::user_presets::UserPreset>,
    /// (surface layer, margin in metres) kept free of trees.
    pub skip_surfaces: Vec<(usize, f32)>,
    pub keep_out: Option<KeepOut>,
}

/// Roads and buildings a forest stays away from.
#[derive(Clone, Default)]
pub struct KeepOut {
    pub roads: Vec<Vec<[f32; 2]>>,
    pub road_margin: f32,
    /// (x, z, yaw, half x, half z)
    pub buildings: Vec<[f32; 5]>,
    pub building_margin: f32,
    /// Areas that are off limits whole, as the fields.
    pub areas: Vec<Vec<[f32; 2]>>,
}

impl KeepOut {
    /// Marks what is off limits on a 2 m grid.
    pub(crate) fn raster(&self, size: f32) -> (usize, Vec<bool>) {
        self.raster_with_cell(size, 2.0)
    }

    /// Marks what is off limits on a `cell`-metre grid using parallel row bands and scanline polygon fill.
    pub(crate) fn raster_with_cell(&self, size: f32, cell: f32) -> (usize, Vec<bool>) {
        let cell = cell.max(0.5);
        let side = (size / cell).ceil() as usize + 1;
        let mut grid = vec![false; side * side];
        let inv_cell = 1.0 / cell;
        let span = |a: f32, b: f32| -> (usize, usize) {
            let lo = (a * inv_cell).floor().max(0.0) as usize;
            let hi = ((b * inv_cell).ceil().max(0.0) as usize).min(side - 1);
            (lo, hi)
        };

        // Precompute road segments: (j0, j1, i0, i1, ax, az, dx, dz, inv_l2).
        let reach = self.road_margin + 4.0;
        let reach_sq = reach * reach;
        let mut segs: Vec<(usize, usize, usize, usize, f32, f32, f32, f32, f32)> = Vec::new();
        for line in &self.roads {
            for s in line.windows(2) {
                let (a, b) = (s[0], s[1]);
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let l2 = (dx * dx + dz * dz).max(1e-4);
                let (i0, i1) = span(a[0].min(b[0]) - reach, a[0].max(b[0]) + reach);
                let (j0, j1) = span(a[1].min(b[1]) - reach, a[1].max(b[1]) + reach);
                if i0 <= i1 && j0 <= j1 {
                    segs.push((j0, j1, i0, i1, a[0], a[1], dx, dz, 1.0 / l2));
                }
            }
        }

        // Precompute polygon bounds: (j0, j1, ring).
        let mut polys: Vec<(usize, usize, &[[f32; 2]])> = Vec::new();
        for ring in self.areas.iter().filter(|r| r.len() > 2) {
            let b = ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| {
                [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]
            });
            let (j0, j1) = span(b[1], b[3]);
            if j0 <= j1 {
                polys.push((j0, j1, ring.as_slice()));
            }
        }

        // Precompute oriented building boxes: (j0, j1, i0, i1, bx, bz, s, c, hx, hz).
        let mut obbs: Vec<(usize, usize, usize, usize, f32, f32, f32, f32, f32, f32)> = Vec::with_capacity(self.buildings.len());
        for b in &self.buildings {
            let (hx, hz) = (b[3] + self.building_margin, b[4] + self.building_margin);
            let r = (hx * hx + hz * hz).sqrt();
            let (s, c) = b[2].to_radians().sin_cos();
            let (i0, i1) = span(b[0] - r, b[0] + r);
            let (j0, j1) = span(b[1] - r, b[1] + r);
            if i0 <= i1 && j0 <= j1 {
                obbs.push((j0, j1, i0, i1, b[0], b[1], s, c, hx, hz));
            }
        }

        const BAND: usize = 64;
        grid.par_chunks_mut(BAND * side).enumerate().for_each(|(bi, chunk)| {
            let row_start = bi * BAND;
            let row_end = (row_start + chunk.len() / side).min(side);
            if row_start >= row_end {
                return;
            }
            let r_last = row_end - 1;
            let mut xs: Vec<f32> = Vec::new();

            for &(j0, j1, i0, i1, ax, az, dx, dz, inv_l2) in &segs {
                if j1 < row_start || j0 > r_last {
                    continue;
                }
                let ys = j0.max(row_start);
                let ye = j1.min(r_last);
                for j in ys..=ye {
                    let z = j as f32 * cell;
                    let row = &mut chunk[(j - row_start) * side..(j - row_start + 1) * side];
                    let dz_a = z - az;
                    let cz = dz * dz_a;
                    for i in i0..=i1 {
                        if row[i] {
                            continue;
                        }
                        let x = i as f32 * cell;
                        let dx_a = x - ax;
                        let t = ((dx_a * dx + cz) * inv_l2).clamp(0.0, 1.0);
                        let px = ax + dx * t - x;
                        let pz = az + dz * t - z;
                        if px * px + pz * pz <= reach_sq {
                            row[i] = true;
                        }
                    }
                }
            }

            for &(j0, j1, ring) in &polys {
                if j1 < row_start || j0 > r_last {
                    continue;
                }
                let ys = j0.max(row_start);
                let ye = j1.min(r_last);
                let n = ring.len();
                for j in ys..=ye {
                    let z = j as f32 * cell;
                    xs.clear();
                    let mut prev = ring[n - 1];
                    for &cur in ring {
                        let (az, bz) = (prev[1], cur[1]);
                        if (az > z) != (bz > z) {
                            let t = (z - az) / (bz - az);
                            xs.push(prev[0] + (cur[0] - prev[0]) * t);
                        }
                        prev = cur;
                    }
                    if xs.len() < 2 {
                        continue;
                    }
                    xs.sort_unstable_by(|a, b| a.total_cmp(b));
                    let row = &mut chunk[(j - row_start) * side..(j - row_start + 1) * side];
                    for pair in xs.chunks_exact(2) {
                        let x_lo = pair[0];
                        let x_hi = pair[1];
                        let i0 = (x_lo * inv_cell).ceil().max(0.0) as usize;
                        let i1 = ((x_hi * inv_cell).floor().max(0.0) as usize).min(side - 1);
                        if i0 <= i1 && x_hi >= 0.0 && i0 < side {
                            row[i0..=i1].fill(true);
                        }
                    }
                }
            }

            for &(j0, j1, i0, i1, bx, bz, s, c, hx, hz) in &obbs {
                if j1 < row_start || j0 > r_last {
                    continue;
                }
                let ys = j0.max(row_start);
                let ye = j1.min(r_last);
                for j in ys..=ye {
                    let dz = j as f32 * cell - bz;
                    let dz_s = dz * s;
                    let dz_c = dz * c;
                    let row = &mut chunk[(j - row_start) * side..(j - row_start + 1) * side];
                    for i in i0..=i1 {
                        if row[i] {
                            continue;
                        }
                        let dx = i as f32 * cell - bx;
                        if (dx * c - dz_s).abs() <= hx && (dx * s + dz_c).abs() <= hz {
                            row[i] = true;
                        }
                    }
                }
            }
        });
        (side, grid)
    }
}

pub fn forest_preset_names() -> Vec<String> {
    forest_core::species::zone_presets().iter().map(|z| z.name.to_string()).collect()
}

/// The satellite image in the form the forest engine samples.
pub fn satellite_for_forest(img: &crate::terrain::RgbImage) -> forest_core::mask::MaskImage {
    let side = img.width.max(img.height).min(8192);
    let (w, h) = (side, side * img.height / img.width.max(1));
    let mut rgba = vec![255u8; w * h * 4];
    rgba.par_chunks_mut(w * 4).enumerate().for_each(|(y, row)| {
        let sy = y * img.height / h;
        for x in 0..w {
            let p = (sy * img.width + x * img.width / w) * 3;
            row[x * 4..x * 4 + 3].copy_from_slice(&img.data[p..p + 3]);
        }
    });
    forest_core::mask::MaskImage { width: w as u32, height: h as u32, rgba }
}

/// Finds a forest preset by name, the user's own first, then those the program comes with.
pub fn find_forest_preset(name: &str, user: &[forest_core::user_presets::UserPreset]) -> Option<forest_core::user_presets::UserPreset> {
    use forest_core::user_presets::UserPreset;
    user.iter().find(|p| p.name == name).cloned().or_else(|| forest_core::species::zone_presets().iter().find(|p| p.name == name).map(UserPreset::from_builtin))
}

/// Weights of a preset for the project's own species list, adding what it lacks.
fn preset_weights(project: &mut forest_core::preset::ForestProject, preset: &forest_core::user_presets::UserPreset, vanilla: &[forest_core::species::SpeciesDef]) -> Vec<(usize, f32)> {
    let mut out = Vec::with_capacity(preset.weights.len());
    for (model, weight) in &preset.weights {
        let at = match project.species.iter().position(|x| x.model.eq_ignore_ascii_case(model)) {
            Some(at) => at,
            None => {
                let Some(s) = vanilla.iter().find(|x| x.model.eq_ignore_ascii_case(model)) else { continue };
                project.species.push(s.clone());
                project.species.len() - 1
            }
        };
        out.push((at, *weight));
    }
    out
}

/// Whether the project reads the satellite image.
pub fn forest_needs_satellite(p: &forest_core::preset::ForestProject) -> bool {
    p.areas.iter().any(|a| a.color_filter.as_ref().is_some_and(|f| !f.samples.is_empty()) || a.preset_mix.iter().any(|m| m.color_filter.as_ref().is_some_and(|f| !f.samples.is_empty())))
}

/// The conditions of a forest together with the height limits of its project.
pub fn forest_ground(p: &forest_core::preset::ForestProject, c: &crate::analysis::Conditions) -> crate::analysis::Conditions {
    let mut c = c.clone();
    if p.min_altitude.is_some() || p.max_altitude.is_some() {
        c.height = Some([p.min_altitude.map_or(f32::MIN, |h| h as f32), p.max_altitude.map_or(f32::MAX, |h| h as f32)]);
    }
    c
}

/// The noise of the ragged edges of a forest's conditions.
pub fn forest_ground_noise(p: &forest_core::preset::ForestProject) -> Perlin {
    Perlin::new(p.seed ^ 0xed6e)
}

/// A forest and the further passes over its shapes, each with settings of its own.
pub fn generate_forest_layers(w: &mut World, assets: &AssetIndex, req: ForestRequest, shapes: Option<crate::shapes::ShapeLayer>, layers: &[crate::library::ForestLayer], job: &Job) -> Result<(Vec<Obj>, Vec<String>)> {
    // What grows on the wrong ground is taken out at the end. The engine would plant as many trees
    // whatever the limits are, and crowd them all into the ground that is left.
    let mut req = req;
    let (ground, noise) = (forest_ground(&req.project, &req.conditions), forest_ground_noise(&req.project));
    (req.project.min_altitude, req.project.max_altitude) = (None, None);
    let maps = maps_for(w, &req.marks, &[&ground], job).unwrap_or_default();
    let (mut objects, mut notes) = forest_passes(w, assets, req, shapes, layers, job)?;
    if !ground.is_empty() {
        let total = objects.len();
        objects = objects.into_par_iter().filter(|o| ground.test(&w.height, &maps, &noise, o.x, o.z)).collect();
        notes.push(format!("Left out where the conditions are not met: {}", total - objects.len()));
    }
    Ok((objects, notes))
}

fn forest_passes(w: &mut World, assets: &AssetIndex, req: ForestRequest, shapes: Option<crate::shapes::ShapeLayer>, layers: &[crate::library::ForestLayer], job: &Job) -> Result<(Vec<Obj>, Vec<String>)> {
    let base = (!layers.is_empty()).then(|| req.clone());
    let (mut objects, mut notes) = generate_forest(w, assets, req, job)?;
    let (Some(base), Some(shapes)) = (base, shapes) else { return Ok((objects, notes)) };
    for l in layers {
        job.check()?;
        let mut r = base.clone();
        let p = &mut r.project;
        p.areas.clear();
        p.zones.clear();
        p.generation_order.clear();
        p.edges.enabled = false;
        p.edges.preset_mix.clear();
        (p.seed, p.spacing_multiplier, p.scale_min, p.scale_max) = (l.seed, l.spacing, l.scale_min, l.scale_max);
        (p.clearing_strength, p.clearing_scale_m, p.edge_padding_m) = (l.clearing_strength, l.clearing_scale_m, l.edge_padding_m);
        p.max_slope_deg = (l.max_slope_deg < 90.0).then_some(l.max_slope_deg);
        r.zones.clear();
        r.edge_presets.clear();
        r.areas = vec![(shapes.clone(), l.preset.clone())];
        r.area_density = (l.density_per_ha > 0.0).then_some(l.density_per_ha);
        let (more, n) = generate_forest(w, assets, r, job)?;
        notes.extend(n);
        let more = keep_apart(objects.iter().map(|o| [o.x, o.z]), more, l.gap);
        objects.extend(more);
    }
    Ok((objects, notes))
}

/// What is at least `gap` metres from everything already planted.
/// Reusable 2D spatial hash grid for fast clearance checks.
pub(crate) struct SpatialGrid {
    gap: f32,
    gap_sq: f32,
    inv_gap: f32,
    cells: std::collections::HashMap<(i32, i32), Vec<[f32; 2]>>,
}

impl SpatialGrid {
    pub(crate) fn new(gap: f32) -> Self {
        let gap = gap.max(0.0);
        let inv_gap = if gap > 0.0 { 1.0 / gap } else { 0.0 };
        Self { gap, gap_sq: gap * gap, inv_gap, cells: std::collections::HashMap::new() }
    }

    #[inline]
    fn key(&self, x: f32, z: f32) -> (i32, i32) {
        ((x * self.inv_gap).floor() as i32, (z * self.inv_gap).floor() as i32)
    }

    pub(crate) fn insert_iter(&mut self, pts: impl Iterator<Item = [f32; 2]>) {
        if self.gap <= 0.0 {
            return;
        }
        for p in pts {
            self.cells.entry(self.key(p[0], p[1])).or_default().push(p);
        }
    }

    #[inline]
    pub(crate) fn is_clear(&self, x: f32, z: f32) -> bool {
        self.is_clear_within(x, z, self.gap)
    }

    #[inline]
    pub(crate) fn is_clear_within(&self, x: f32, z: f32, dist: f32) -> bool {
        if self.gap <= 0.0 || dist <= 0.0 || self.cells.is_empty() {
            return true;
        }
        let d2 = dist * dist;
        let reach = (dist * self.inv_gap).ceil() as i32;
        let (cx, cz) = self.key(x, z);
        for gz in (cz - reach)..=(cz + reach) {
            for gx in (cx - reach)..=(cx + reach) {
                if let Some(cell) = self.cells.get(&(gx, gz)) {
                    for p in cell {
                        let dx = p[0] - x;
                        let dz = p[1] - z;
                        if dx * dx + dz * dz < d2 {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    pub(crate) fn filter_apart(&self, new: Vec<Obj>) -> Vec<Obj> {
        if self.gap <= 0.0 || self.cells.is_empty() {
            return new;
        }
        let _ = self.gap_sq;
        if new.len() >= 2048 {
            new.into_par_iter().filter(|o| self.is_clear(o.x, o.z)).collect()
        } else {
            new.into_iter().filter(|o| self.is_clear(o.x, o.z)).collect()
        }
    }

    pub(crate) fn filter_apart_within(&self, new: Vec<Obj>, dist: f32) -> Vec<Obj> {
        if self.gap <= 0.0 || dist <= 0.0 || self.cells.is_empty() {
            return new;
        }
        if new.len() >= 2048 {
            new.into_par_iter().filter(|o| self.is_clear_within(o.x, o.z, dist)).collect()
        } else {
            new.into_iter().filter(|o| self.is_clear_within(o.x, o.z, dist)).collect()
        }
    }
}

pub(crate) fn keep_apart(planted: impl Iterator<Item = [f32; 2]>, new: Vec<Obj>, gap: f32) -> Vec<Obj> {
    if gap <= 0.0 {
        return new;
    }
    let mut grid = SpatialGrid::new(gap);
    grid.insert_iter(planted);
    grid.filter_apart(new)
}

pub fn generate_forest(w: &mut World, assets: &AssetIndex, req: ForestRequest, job: &Job) -> Result<(Vec<Obj>, Vec<String>)> {
    let (objects, mut notes, missing) = generate_forest_found(w, assets, req, job)?;
    if !missing.is_empty() {
        notes.push(format!("Models not found on P:\\ and skipped: {}", missing.join(", ")));
    }
    Ok((objects, notes))
}

/// [`generate_forest`] with the models that were not found in a list of their own.
pub(crate) fn generate_forest_found(w: &mut World, assets: &AssetIndex, req: ForestRequest, job: &Job) -> Result<(Vec<Obj>, Vec<String>, Vec<String>)> {
    use forest_core::mask::{MaskImage, Rgb8};
    use forest_core::preset::{AreaDef, GenStep, MixEntry, ZoneDef};
    let size = w.meta.size_m() as f64;
    let vanilla = forest_core::species::vanilla_library();
    let mut project = req.project;
    project.map_size_m = size;
    // Without an edge a forest fills its whole shape, right up to the outline.
    if project.edges.enabled {
        project.edges.outside_m.get_or_insert(0.0);
    } else {
        project.edges.jagged_m = 0.0;
        project.edges.blend_inside_m = 0.0;
    }
    project.easting_offset = 0.0;
    project.northing_offset = 0.0;
    for (layer, name) in &req.zones {
        let preset = find_forest_preset(name, &req.user_presets).with_context(|| format!("Unknown forest preset {name}"))?;
        let color = w.layers.get(*layer).context("Unknown surface layer")?.color;
        let species_weights = preset_weights(&mut project, &preset, &vanilla);
        project.zones.push(ZoneDef { color: Rgb8(color), label: preset.name.clone(), density_per_ha: preset.density_per_ha, species_weights, preset_mix: Vec::new() });
    }
    for (layer, name) in &req.areas {
        let preset = find_forest_preset(name, &req.user_presets).with_context(|| format!("Unknown forest preset {name}"))?;
        let species_weights = preset_weights(&mut project, &preset, &vanilla);
        // An outline that crosses itself would stop the whole forest; it is left out instead,
        // and a hole that does is dropped, as many shapes of a layer (from OpenStreetMap, say)
        // seldom are all clean.
        let mut crossed = 0;
        for (i, s) in layer.shapes.iter().enumerate().filter(|(_, s)| s.kind == crate::shapes::ShapeKind::Polygon) {
            let ring = |r: &[[f32; 2]]| -> Vec<[f64; 2]> { r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect() };
            let polygon = ring(&s.points);
            if forest_core::scatter::find_self_intersection(&polygon).is_some() {
                crossed += 1;
                continue;
            }
            let holes = s.holes.iter().map(|h| ring(h)).filter(|h| h.len() >= 3 && forest_core::scatter::find_self_intersection(h).is_none()).collect();
            project.areas.push(AreaDef { label: format!("{} {}", layer.name, i + 1), density_per_ha: req.area_density.unwrap_or(preset.density_per_ha), species_weights: species_weights.clone(), polygon, holes, color_filter: req.color_filter.clone(), ..Default::default() });
            project.generation_order.push(GenStep::Area(project.areas.len() - 1));
        }
        if crossed > 0 {
            job.warn(format!("{crossed} shapes of {} cross themselves and were left out", layer.name));
        }
    }
    for (layer, margin) in &req.skip_surfaces {
        let color = w.layers.get(*layer).context("Unknown surface layer")?.color;
        project.cut_zones.push(forest_core::preset::CutZone { color: Rgb8(color), margin_m: *margin });
        // Cutting has to come after every area, whatever order the project had.
        project.generation_order.retain(|s| *s != GenStep::Cut);
        project.generation_order.push(GenStep::Cut);
    }
    if !req.edge_presets.is_empty() {
        project.edges.preset_mix.clear();
        for (name, share) in &req.edge_presets {
            let preset = find_forest_preset(name, &req.user_presets).with_context(|| format!("Unknown forest preset {name}"))?;
            let species_weights = preset_weights(&mut project, &preset, &vanilla);
            project.edges.preset_mix.push(MixEntry { name: name.clone(), share: *share, spatial: false, color_filter: None, density_per_ha: project.edges.density_per_ha, species_weights });
        }
    }
    if project.edges.enabled {
        for r in req.rings.iter().filter(|r| !r.preset.is_empty() && r.width_m > 0.0) {
            let preset = find_forest_preset(&r.preset, &req.user_presets).with_context(|| format!("Unknown forest preset {}", r.preset))?;
            let species_weights = preset_weights(&mut project, &preset, &vanilla);
            let density_per_ha = if r.density_per_ha > 0.0 { r.density_per_ha } else { preset.density_per_ha };
            project.edges.rings.push((r.width_m as f64, MixEntry { name: r.preset.clone(), density_per_ha, species_weights, ..Default::default() }));
        }
    }
    project.sanitize();
    if project.zones.is_empty() && project.areas.is_empty() {
        bail!("Add at least one zone or area");
    }
    // The engine reads RGB masks in the colours of the map's surface layers.
    let mask = (!project.zones.is_empty() || !project.cut_zones.is_empty() || !project.exclusion_colors.is_empty()).then(|| {
        let side = w.mask.width.min(8192) as u32;
        let mut mask = MaskImage { width: side, height: side, rgba: vec![255; (side * side * 4) as usize] };
        let (mw, mh) = (w.mask.width, w.mask.height);
        let src = &w.mask.data;
        let colors: Vec<[u8; 3]> = w.layers.iter().map(|l| l.color).collect();
        mask.rgba.par_chunks_mut(side as usize * 4).enumerate().for_each(|(y, row)| {
            let sy = y * mh / side as usize;
            for x in 0..side as usize {
                let c = colors.get(src[sy * mw + x * mw / side as usize] as usize).copied().unwrap_or([0, 0, 0]);
                row[x * 4..x * 4 + 3].copy_from_slice(&c);
            }
        });
        mask
    });
    let values: Vec<f32> = (0..w.height.rows).rev().flat_map(|j| (0..w.height.cols).map(move |i| (i, j))).map(|(i, j)| w.height.at(i, j)).collect();
    let hm = forest_core::heightmap::AscHeightmap {
        ncols: w.height.cols, nrows: w.height.rows, xllcorner: 0.0, yllcorner: 0.0,
        cellsize: w.height.cell as f64, nodata: -9999.0, values, x_origin_offset: 0.0, y_origin_offset: 0.0,
    };
    let j2 = job.clone();
    let progress = move |v: f64| j2.set_progress(v as f32);
    let (placed, stats) = forest_core::scatter::generate(&project, mask.as_ref(), req.satellite.as_ref(), Some(&hm), None, &progress).map_err(anyhow::Error::msg)?;
    // The engine plants edges on both sides of a boundary; a forest ends at its area.
    let areas = crate::shapes::PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes: project.areas.iter().filter(|a| a.enabled && !a.cutting).map(|a| crate::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: a.polygon.iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), attributes: Vec::new() }).collect() });
    let zone_colors: Vec<[u8; 3]> = project.zones.iter().map(|z| z.color.0).collect();
    let in_zone = |x: f32, z: f32| {
        mask.as_ref().is_some_and(|m| {
            let (px, py) = (((x as f64 / size * m.width as f64) as usize).min(m.width as usize - 1), (((1.0 - z as f64 / size) * m.height as f64) as usize).min(m.height as usize - 1));
            let at = (py * m.width as usize + px) * 4;
            zone_colors.iter().any(|c| c[0] == m.rgba[at] && c[1] == m.rgba[at + 1] && c[2] == m.rgba[at + 2])
        })
    };
    let blocked = req.keep_out.as_ref().map(|k| k.raster(size as f32));
    let free = |x: f32, z: f32| blocked.as_ref().is_none_or(|(side, grid)| {
        let (i, j) = (((x / 2.0).round().max(0.0) as usize).min(side - 1), ((z / 2.0).round().max(0.0) as usize).min(side - 1));
        !grid[j * side + i]
    });
    let beyond = if project.edges.enabled { project.edges.outside_m.unwrap_or(0.0) as f32 } else { 0.0 };
    let near_area = |x: f32, z: f32| project.areas.iter().filter(|a| a.enabled && !a.cutting).any(|a| {
        let n = a.polygon.len();
        (0..n).any(|i| {
            let (p, q) = (a.polygon[i], a.polygon[(i + 1) % n]);
            let (ax, az, dx, dz) = (p[0] as f32, p[1] as f32, (q[0] - p[0]) as f32, (q[1] - p[1]) as f32);
            let t = (((x - ax) * dx + (z - az) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
            (ax + dx * t - x).powi(2) + (az + dz * t - z).powi(2) <= beyond * beyond
        })
    });
    let near_zone = |x: f32, z: f32| [1.0f32, 0.5].iter().any(|r| (0..8).any(|k| {
        let a = k as f32 * std::f32::consts::FRAC_PI_4;
        let (px, pz) = (x + a.cos() * beyond * r, z + a.sin() * beyond * r);
        (0.0..size as f32).contains(&px) && (0.0..size as f32).contains(&pz) && in_zone(px, pz)
    }));
    let inside: Vec<_> = placed.into_iter().filter(|p| {
        let (x, z) = (p.x as f32, p.y as f32);
        areas.contains(x, z) || in_zone(x, z) || (beyond > 0.0 && (near_area(x, z) || near_zone(x, z)))
    }).collect();
    let total = inside.len();
    let placed: Vec<_> = inside.into_iter().filter(|p| free(p.x as f32, p.y as f32)).collect();
    let kept_away = total - placed.len();
    let mut missing: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::with_capacity(placed.len());
    for p in placed {
        let Some(path) = assets.resolve(&p.model) else {
            *missing.entry(p.model.to_string()).or_default() += 1;
            continue;
        };
        let model = w.objects.intern(path);
        let (yaw, pitch, roll) = crate::objects::from_terrain_builder(p.yaw as f32, p.pitch as f32, p.roll as f32);
        out.push(Obj { x: p.x as f32, z: p.y as f32, elevation: p.elevation as f32, yaw, pitch, roll, scale: p.scale as f32, model, flags: 0 });
    }
    let mut notes = vec![stats.summary()];
    if kept_away > 0 {
        notes.push(format!("Left out near roads and buildings: {kept_away}"));
    }
    let mut missing: Vec<_> = missing.into_keys().collect();
    missing.sort();
    Ok((out, notes, missing))
}

/// Objects along a polyline: fences, walls, poles.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LineRule {
    pub model: String,
    /// Distance between objects along the line.
    pub spacing: f32,
    pub offset: f32,
    pub jitter: f32,
    /// Added to the heading.
    pub yaw_offset: f32,
    pub follow_slope: bool,
}

pub fn along_line(w: &mut World, points: &[[f32; 2]], rule: &LineRule, seed: u64) -> Vec<Obj> {
    let model = w.objects.intern(&rule.model);
    let mut rng = StdRng::seed_from_u64(seed);
    let mut out = Vec::new();
    let mut carried = 0.0f32;
    for seg in points.windows(2) {
        let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-3 {
            continue;
        }
        let (ux, uz) = (dx / len, dz / len);
        let heading = ux.atan2(uz).to_degrees();
        let mut t = carried;
        while t <= len {
            let j = if rule.jitter > 0.0 { rng.gen_range(-rule.jitter..rule.jitter) } else { 0.0 };
            let side = rule.offset + j;
            let (x, z) = (seg[0][0] + ux * t + uz * side, seg[0][1] + uz * t - ux * side);
            let yaw = heading + rule.yaw_offset;
            let (pitch, roll) = if rule.follow_slope { slope_angles(&w.height, x, z, yaw) } else { (0.0, 0.0) };
            out.push(Obj { x, z, elevation: 0.0, yaw, pitch, roll, scale: 1.0, model, flags: 0 });
            t += rule.spacing.max(0.25);
        }
        carried = t - len;
    }
    out
}

/// A village: plots beside a road network growing from a centre.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct SettlementRule {
    pub buildings: Vec<String>,
    pub radius: f32,
    pub streets: u32,
    pub plot: f32,
    pub setback: f32,
    pub seed: u64,
    pub max_slope: f32,
    pub flatten: bool,
    /// Fence models laid round the back and sides of plots, and the share of plots fenced.
    #[serde(default)]
    pub fences: Vec<(String, f32)>,
    #[serde(default)]
    pub fence_share: f32,
    /// Metres of yard round each building, inside its fence.
    #[serde(default = "default_yard")]
    pub yard: f32,
    /// Surface of the yards; empty paints none.
    #[serde(default)]
    pub yard_surface: String,
}
fn default_yard() -> f32 {
    5.0
}
impl Default for SettlementRule {
    fn default() -> Self {
        let fences = vec![("dz\\structures\\walls\\wall_fen1_5.p3d".to_string(), 1.0), ("dz\\structures\\walls\\wall_vilvar1_6.p3d".to_string(), 1.0)];
        Self { buildings: Vec::new(), radius: 200.0, streets: 4, plot: 26.0, setback: 12.0, seed: 3, max_slope: 18.0, flatten: true, fences, fence_share: 0.5, yard: default_yard(), yard_surface: String::new() }
    }
}

/// Kinds of places whose buildings can be taken from the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettlementStyle {
    Village,
    Town,
    Farm,
    Industrial,
    Military,
}

impl SettlementStyle {
    pub const ALL: [SettlementStyle; 5] = [SettlementStyle::Village, SettlementStyle::Town, SettlementStyle::Farm, SettlementStyle::Industrial, SettlementStyle::Military];
    pub fn name(self) -> &'static str {
        match self {
            SettlementStyle::Village => "Village",
            SettlementStyle::Town => "Town",
            SettlementStyle::Farm => "Farm",
            SettlementStyle::Industrial => "Industrial",
            SettlementStyle::Military => "Military",
        }
    }
    /// Folders of the game's buildings of this kind.
    fn folders(self) -> &'static [&'static str] {
        match self {
            SettlementStyle::Village => &["dz\\structures\\residential\\houses", "dz\\structures\\residential\\sheds"],
            SettlementStyle::Town => &["dz\\structures\\residential\\houses", "dz\\structures\\residential\\tenements", "dz\\structures\\residential\\houseblocks", "dz\\structures\\residential\\stores", "dz\\structures\\residential\\offices"],
            SettlementStyle::Farm => &["dz\\structures\\industrial\\farms", "dz\\structures\\residential\\sheds"],
            SettlementStyle::Industrial => &["dz\\structures\\industrial\\sheds", "dz\\structures\\industrial\\garages", "dz\\structures\\industrial\\houses", "dz\\structures\\industrial\\containers"],
            SettlementStyle::Military => &["dz\\structures\\military\\houses"],
        }
    }
}

/// The game's buildings of a kind found on the work drive, as model paths.
pub fn vanilla_buildings(root: &std::path::Path, style: SettlementStyle) -> Vec<String> {
    let mut out = Vec::new();
    for folder in style.folders() {
        let Ok(rd) = std::fs::read_dir(root.join(folder.replace('\\', "/"))) else { continue };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            // Ruins, proxies and the parts of buildings are left out.
            if !name.ends_with(".p3d") || ["proxy", "ruin", "ghost", "basement", "_lod", "_d.p3d"].iter().any(|k| name.contains(k)) {
                continue;
            }
            out.push(format!("{folder}\\{name}"));
        }
    }
    out.sort();
    out
}

pub struct Settlement {
    pub objects: Vec<Obj>,
    pub streets: Vec<MapLine>,
    /// (index in `objects`, footprint half x, half z)
    pub pads: Vec<(usize, f32, f32)>,
    /// The yard of each plot.
    pub yards: Vec<Vec<[f32; 2]>>,
}

pub fn settlement(w: &mut World, db: &crate::model_info::ModelDb, cx: f32, cz: f32, rule: &SettlementRule) -> Result<Settlement> {
    if rule.buildings.is_empty() {
        bail!("Choose at least one building");
    }
    let models: Vec<(u32, crate::model_info::ModelInfo)> = rule.buildings.iter().map(|b| (w.objects.intern(b), db.get(&ObjectStorePath::norm(b)))).collect();
    let mut rng = StdRng::seed_from_u64(rule.seed);
    let (mut objects, mut streets, mut pads, mut yards) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut fenced = Vec::new();
    let mut taken: Vec<[f32; 3]> = Vec::new();
    for s in 0..rule.streets.max(1) {
        let base = s as f32 / rule.streets.max(1) as f32 * std::f32::consts::TAU + rng.gen_range(-0.3..0.3);
        let mut points = vec![[cx, cz]];
        let (mut x, mut z, mut a) = (cx, cz, base);
        let step = rule.plot;
        let count = (rule.radius / step) as i32;
        for k in 0..count {
            a += rng.gen_range(-0.14..0.14);
            let (dx, dz) = (a.sin(), a.cos());
            x += dx * step;
            z += dz * step;
            points.push([x, z]);
            if k == 0 {
                continue;
            }
            for side in [-1.0f32, 1.0] {
                if rng.gen_bool(0.15) {
                    continue;
                }
                let (m, info) = models.choose(&mut rng).copied().unwrap();
                let (hx, hz) = if info.known { info.footprint() } else { (6.0, 6.0) };
                let d = rule.setback + hz;
                let (px, pz) = (x + dz * side * d, z - dx * side * d);
                let r = hx.max(hz);
                if w.height.slope(px, pz) > rule.max_slope || w.height.sample(px, pz) < 1.0 {
                    continue;
                }
                if taken.iter().any(|t| (t[0] - px).powi(2) + (t[1] - pz).powi(2) < (t[2] + r + 2.0).powi(2)) {
                    continue;
                }
                taken.push([px, pz, r]);
                // Face the street.
                let yaw = (-dz * side).atan2(dx * side).to_degrees() + 90.0;
                let yaw = if side > 0.0 { a.to_degrees() - 90.0 } else { a.to_degrees() + 90.0 } + (yaw - yaw);
                if rule.flatten {
                    pads.push((objects.len(), hx, hz));
                }
                objects.push(Obj { x: px, z: pz, elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
                // The yard round the building; its fence leaves the side to the street open.
                let (s, c) = yaw.to_radians().sin_cos();
                let (yx, yz) = (hx + rule.yard, hz + rule.yard);
                let corner = |lx: f32, lz: f32| [px + lx * c + lz * s, pz - lx * s + lz * c];
                let ring = vec![corner(-yx, -yz), corner(yx, -yz), corner(yx, yz), corner(-yx, yz)];
                if !rule.fences.is_empty() && rng.gen::<f32>() < rule.fence_share {
                    let near = (0..4).min_by(|a, b| {
                        let mid = |k: usize| { let (p, q) = (ring[k], ring[(k + 1) % 4]); ((p[0] + q[0]) * 0.5 - x).hypot((p[1] + q[1]) * 0.5 - z) };
                        mid(*a).total_cmp(&mid(*b))
                    }).unwrap_or(0);
                    // From the far corner of the street side round to the near one.
                    fenced.push((0..4).map(|k| ring[(near + 1 + k) % 4]).collect::<Vec<_>>());
                }
                yards.push(ring);
            }
        }
        streets.push(MapLine { name: format!("Street {}", s + 1), family: "street".into(), points, width: 6.0 });
    }
    // Neighbouring yards that meet share one fence.
    let fence = crate::library::FenceGen { resolved: rule.fences.clone(), ..Default::default() };
    objects.extend(fences_along(w, db, &fenced, &fence));
    Ok(Settlement { objects, streets, pads, yards })
}

struct ObjectStorePath;
impl ObjectStorePath {
    fn norm(p: &str) -> String {
        crate::objects::ObjectStore::normalize_path(p)
    }
}

/// Modifier that levels the ground under an object.
pub fn pad_modifier(w: &mut World, object: u32, half_x: f32, half_z: f32, margin: f32, falloff: f32) -> Option<TerrainModifier> {
    let o = *w.objects.get(object)?;
    let id = w.new_modifier_id();
    let model = w.objects.models.get(o.model as usize).map(|m| m.path.rsplit('\\').next().unwrap_or("").to_string()).unwrap_or_default();
    Some(TerrainModifier {
        id, name: format!("Pad: {model}"), enabled: true, x: o.x, z: o.z, yaw: o.yaw,
        shape: ModShape::Rect { half_x: half_x + margin, half_z: half_z + margin },
        mode: ModMode::Flatten, target: None, amount: 0.0, falloff, attached: Some(object), follow: false })
}

// ---------------------------------------------------------------- roads

/// Folders of the road pieces that come with DayZ, on the work drive: Chernarus, Livonia,
/// Sakhal and Takistan. The first one is where pieces named without a folder are looked for.
pub const VANILLA_ROAD_FOLDERS: [&str; 4] = [
    r"dz\structures\roads\parts",
    r"dz\structures_bliss\roads\parts",
    r"dz\structures_sakhal\roads\parts",
    r"dz\structures_takistan\roads\parts",
];

/// What a road piece is by its file name: its family and whether it is an end piece, or a
/// crossroad (family `kr`). None for models that are no road pieces (runways, their centre
/// line markings, paths), and
/// for variants of other pieces (crosswalks, lane exits and merges) a road is never fitted
/// from. Families are named by everything before the last `_`, as `asf1sakhal_dashedline_25`
/// or Takistan's `asf2takistan_1575`, which writes curves without the space.
pub fn road_piece_kind(file: &str) -> Option<(String, bool)> {
    let lower = file.rsplit(['\\', '/']).next().unwrap_or(file).to_ascii_lowercase();
    let stem = lower.strip_suffix(".p3d")?;
    if stem.starts_with("kr_") {
        return Some(("kr".into(), false));
    }
    let (family, rest) = stem.rsplit_once('_')?;
    // Pieces are named by their length (and radius); `6konec` closes a road.
    if !rest.starts_with(|c: char| c.is_ascii_digit()) || family.split('_').skip(1).any(|w| w.starts_with(|c: char| c.is_ascii_digit())) {
        return None;
    }
    if family.is_empty() || ["runway", "path", "crosswalk", "centerline"].iter().any(|w| family.starts_with(w)) || family.contains("crosswalk") {
        return None;
    }
    // Takistan's `6End1`..`6End3` are kerbed ends of a lane, not caps of a whole road.
    if rest.contains("end") {
        return None;
    }
    Some((family.to_string(), rest.contains("konec")))
}

/// Parts of a road folder. `prefix` is how their paths are written: empty for the folder
/// pieces are looked for in by name, else the folder on the work drive.
fn road_catalog_in(lib: &mut dayz_road_tool::geometry::Library, folder: &Path, prefix: &str, out: &mut Vec<dayz_road_tool::roads::CatalogPart>) -> Result<()> {
    use dayz_road_tool::roads::{CatalogPart, CROSSROAD};
    let mut names: Vec<String> = std::fs::read_dir(folder).with_context(|| format!("{}", folder.display()))?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.sort();
    for name in names {
        let Some((family, cap)) = road_piece_kind(&name) else { continue };
        let path = if prefix.is_empty() { name.clone() } else { format!(r"{prefix}\{name}") };
        let Ok(model) = lib.model(&path) else { continue };
        let category = if family == "kr" {
            if model.ports[2].is_none() && model.ports[3].is_none() { continue; }
            CROSSROAD
        } else if cap {
            6
        } else {
            // A piece turns when its two ends do not face opposite ways, by more than 0.1°:
            // the gentlest curves (`0 2000`) bend 0.5°.
            let (Some(a), Some(b)) = (model.ports[0], model.ports[1]) else { continue };
            if (a.outward[0] * b.outward[0] + a.outward[1] * b.outward[1]) > -0.9999985 { 4 } else { 3 }
        };
        out.push(CatalogPart { path, family, category, index: out.len() as u32, road_type_index: 0, model });
    }
    Ok(())
}

/// Parts of the road family folder, grouped by the Road Tool's naming scheme.
pub fn road_catalog(folder: &Path) -> Result<Vec<dayz_road_tool::roads::CatalogPart>> {
    let mut lib = dayz_road_tool::geometry::Library::new(folder.to_path_buf());
    let mut out = Vec::new();
    road_catalog_in(&mut lib, folder, "", &mut out)?;
    Ok(out)
}

/// The road pieces of every map that comes with DayZ, from the work drive `drive`.
pub fn vanilla_road_catalog(drive: &Path) -> Vec<dayz_road_tool::roads::CatalogPart> {
    let main = drive.join(VANILLA_ROAD_FOLDERS[0]);
    let mut lib = dayz_road_tool::geometry::Library::new(main.clone());
    let mut out = Vec::new();
    for (k, folder) in VANILLA_ROAD_FOLDERS.iter().enumerate() {
        let prefix = if k == 0 { "" } else { folder };
        let _ = road_catalog_in(&mut lib, &drive.join(folder), prefix, &mut out);
    }
    out
}

/// Completes the road types of a Terrain Builder project with those of the game it does not
/// define: every vanilla road family none of whose pieces the project has, with all its
/// pieces, and the crossroads it lacks. They are marked as no type of the project
/// (`road_type_index` `u32::MAX`), so saving the project's types leaves them out.
pub fn add_vanilla_roads(catalog: &mut Vec<dayz_road_tool::roads::CatalogPart>, drive: &Path) {
    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase();
    let have: std::collections::HashSet<String> = catalog.iter().map(|c| file(&c.path)).collect();
    let vanilla = vanilla_road_catalog(drive);
    let defined: std::collections::HashSet<&str> = vanilla.iter().filter(|c| have.contains(&file(&c.path))).map(|c| c.family.as_str()).collect();
    let extra: Vec<_> = vanilla.iter().filter(|c| if c.family == "kr" { !have.contains(&file(&c.path)) } else { !defined.contains(c.family.as_str()) }).cloned().collect();
    for mut c in extra {
        c.index = catalog.len() as u32;
        c.road_type_index = u32::MAX;
        catalog.push(c);
    }
}

pub fn road_families(catalog: &[dayz_road_tool::roads::CatalogPart]) -> Vec<String> {
    let mut f: Vec<String> = catalog.iter().filter(|c| c.category == 6 || dayz_road_tool::rails::is_track_family(&c.family)).map(|c| c.family.clone()).collect();
    f.sort();
    f.dedup();
    f
}

/// All road families usable in the project: catalog families plus any custom roads or families
/// that have added parts.
pub fn road_families_with_custom(catalog: &[dayz_road_tool::roads::CatalogPart], custom: &[crate::world::CustomRoad], added: &[crate::world::RoadPart]) -> Vec<String> {
    let mut f = road_families(catalog);
    for c in custom {
        let name = c.family.trim();
        if !name.is_empty() {
            f.push(name.to_string());
        }
    }
    for a in added {
        let name = a.family.trim();
        if !name.is_empty() {
            f.push(name.to_string());
        }
    }
    f.sort();
    f.dedup();
    f
}

/// A road through the points built from real road pieces, with the terrain graded under it.
pub struct RoadResult {
    pub objects: Vec<Obj>,
    pub centerline: Vec<[f32; 2]>,
    pub decks: Vec<crate::world::BridgeDeck>,
    /// (x, z, height) of the designed line, empty when the road just follows the terrain.
    pub profile: Vec<[f32; 3]>,
    /// The road pieces laid, in order, for going on from either end later.
    pub parts: Vec<dayz_road_tool::roads::PlacedPart>,
}

/// Length of the end pieces of roads, which are all `*_6konec`.
const CAP_LENGTH: f64 = 6.25;

/// Where a road's closing cap stands: `position` and `yaw` are given as for the cap that opens
/// a road, the way road tools record both. Its origin is its outer end, so it moves there and
/// faces back along the road.
pub fn closing_cap(position: [f64; 2], yaw: f64) -> ([f64; 2], f64) {
    let (s, c) = yaw.to_radians().sin_cos();
    ([position[0] + s * CAP_LENGTH, position[1] + c * CAP_LENGTH], yaw + 180.0)
}

/// The pose a closing cap was placed with, from the pose of its object: the reverse of
/// [`closing_cap`].
pub fn closing_cap_placement(at: [f64; 2], yaw: f64) -> ([f64; 2], f64) {
    let yaw = yaw - 180.0;
    let (s, c) = yaw.to_radians().sin_cos();
    ([at[0] - s * CAP_LENGTH, at[1] - c * CAP_LENGTH], yaw)
}

/// How far along and how turned an end piece stands from where it was fitted: its object
/// stands `along` metres on along the yaw of the fitted piece and is turned by `turn` degrees.
/// The opening piece was fitted from the road's open end inwards, the closing one from the
/// road outwards; either way the piece is set so that its road meets the rest at its hard
/// edge and fades out away from it. `span` is the sum of the z of its two ports: turned
/// round about the middle between them, its origin moves that far.
fn cap_shift(closing: bool, layout: crate::model_info::CapLayout, span: f64) -> (f64, f64) {
    let inset = layout.inset;
    match (closing, layout.joint_at_end) {
        (false, true) => (inset, 0.0),
        (false, false) => (span + inset, 180.0),
        (true, true) => (span - inset, 180.0),
        (true, false) => (-inset, 0.0),
    }
}

/// Where an end piece fitted at `position` with `yaw` stands as an object.
pub fn cap_pose(position: [f64; 2], yaw: f64, closing: bool, layout: crate::model_info::CapLayout, span: f64) -> ([f64; 2], f64) {
    let (along, turn) = cap_shift(closing, layout, span);
    let (s, c) = yaw.to_radians().sin_cos();
    ([position[0] + s * along, position[1] + c * along], yaw + turn)
}

/// The pose an end piece was fitted with, from the pose of its object: the reverse of [`cap_pose`].
pub fn cap_placement(at: [f64; 2], yaw: f64, closing: bool, layout: crate::model_info::CapLayout, span: f64) -> ([f64; 2], f64) {
    let (along, turn) = cap_shift(closing, layout, span);
    let yaw = yaw - turn;
    let (s, c) = yaw.to_radians().sin_cos();
    ([at[0] - s * along, at[1] - c * along], yaw)
}

/// How the road of end piece `model` of `catalog` lies along it, and the span of its ports.
pub fn cap_layout(db: &crate::model_info::ModelDb, catalog: &[dayz_road_tool::roads::CatalogPart], model: &str, prefix: &str) -> Option<(crate::model_info::CapLayout, f64)> {
    let m = &catalog.iter().find(|c| c.path == model)?.model;
    let (a, b) = (m.ports[0]?.p[1], m.ports[1]?.p[1]);
    Some((db.cap_layout(&road_model_path(model, prefix), a, b - a), a + b))
}

/// Makes the drawn line of a road longer at its capped ends by the stretch of the end piece
/// that nothing of the road shows on, so the road that can be seen ends where it was drawn
/// to. A road drawn up to the edge of another one meets it without a strip of grass between
/// them, the bare end of its end piece lying unseen over the other road.
/// The end of the drawn line always closes with an end piece; `start` says the start does too.
pub fn reach_past_caps(line: &mut [[f32; 2]], start: bool, tail: f64) {
    let n = line.len();
    if n < 2 || tail <= 0.0 {
        return;
    }
    let reach = |end: [f32; 2], before: [f32; 2]| {
        let (dx, dz) = (end[0] - before[0], end[1] - before[1]);
        let d = dx.hypot(dz).max(1e-6);
        [end[0] + dx / d * tail as f32, end[1] + dz / d * tail as f32]
    };
    line[n - 1] = reach(line[n - 1], line[n - 2]);
    if start {
        line[0] = reach(line[0], line[1]);
    }
}

/// How long the stretch at the far end of the end piece of road type `family` is, that nothing
/// of the road shows on; 0 for types without end pieces.
pub fn cap_tail(db: &crate::model_info::ModelDb, catalog: &[dayz_road_tool::roads::CatalogPart], family: &str, prefix: &str) -> f64 {
    catalog.iter().find(|c| c.family == family && c.category == 6 && c.path.to_ascii_lowercase().contains("konec")).and_then(|cap| cap_layout(db, catalog, &cap.path, prefix)).map_or(0.0, |(l, _)| l.tail)
}

/// How long the stretch at the far end of the end piece of road type `family` is where the road is
/// not at its full width: its ragged tips and the bare stretch beyond them.
pub fn cap_fade(db: &crate::model_info::ModelDb, catalog: &[dayz_road_tool::roads::CatalogPart], family: &str, prefix: &str) -> f64 {
    catalog.iter().find(|c| c.family == family && c.category == 6 && c.path.to_ascii_lowercase().contains("konec")).and_then(|cap| cap_layout(db, catalog, &cap.path, prefix)).map_or(0.0, |(l, _)| l.fade)
}

/// Position and yaw of a piece of a road laid by the editor as an object. End pieces are set
/// by how their own road lies along them, `cap(model)` giving that and the span of their ports
/// (see [`cap_shift`]).
pub fn road_part_pose_laid(parts: &[dayz_road_tool::roads::PlacedPart], k: usize, cap: impl Fn(&str) -> Option<(crate::model_info::CapLayout, f64)>) -> ([f64; 2], f32) {
    let is_cap = |i: usize| parts[i].model.to_ascii_lowercase().contains("konec");
    let p = &parts[k];
    let (position, yaw) = match is_cap(k).then(|| cap(&p.model)).flatten() {
        Some((layout, length)) => cap_pose(p.position, p.rotation, k > 0 && !is_cap(k - 1), layout, length),
        None => {
            let (at, yaw) = road_part_pose(parts, k);
            (at, yaw as f64)
        }
    };
    (position, yaw.rem_euclid(360.0) as f32)
}

/// Position and yaw of a piece of a road as an object, with end pieces set as road tools set
/// them.
pub fn road_part_pose(parts: &[dayz_road_tool::roads::PlacedPart], k: usize) -> ([f64; 2], f32) {
    let is_cap = |i: usize| parts[i].model.to_ascii_lowercase().contains("konec");
    let (position, yaw) = if k > 0 && is_cap(k) && !is_cap(k - 1) { closing_cap(parts[k].position, parts[k].rotation) } else { (parts[k].position, parts[k].rotation) };
    (position, yaw.rem_euclid(360.0) as f32)
}

pub fn build_road(w: &mut World, points: &[[f32; 2]], family: &str, catalog: &[dayz_road_tool::roads::CatalogPart], models_prefix: &str, min_radius: f64) -> Result<RoadResult> {
    use dayz_road_tool::{document::RoutingSettings, roads};
    let settings = RoutingSettings { min_radius, ..Default::default() };
    let line: Vec<[f64; 2]> = points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let parts = roads::fit(&line, family, catalog, &settings, |_, _| true)?;
    let center = roads::centerline(&parts, catalog);
    let mut objects = Vec::with_capacity(parts.len());
    for (k, p) in parts.iter().enumerate() {
        let model = w.objects.intern(&road_model_path(&p.model, models_prefix));
        let (at, yaw) = road_part_pose(&parts, k);
        objects.push(Obj { x: at[0] as f32, z: at[1] as f32, elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
    }
    Ok(RoadResult { objects, centerline: center.iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), decks: Vec::new(), profile: Vec::new(), parts })
}

/// Road types of a Terrain Builder project, as Terrain Builder itself defines them.
pub fn road_catalog_from_project(project: &Path, folder: &Path) -> Result<Vec<dayz_road_tool::roads::CatalogPart>> {
    let mut lib = dayz_road_tool::geometry::Library::new(folder.to_path_buf());
    let (catalog, _) = dayz_road_tool::tv4p::catalog(project, &mut lib)?;
    Ok(catalog)
}

pub fn road_model_path(model: &str, models_prefix: &str) -> String {
    let lower = crate::objects::ObjectStore::normalize_path(model);
    // The work drive can also be a folder.
    if let Some(rest) = under_folder(&lower, &dayz_road_tool::drive::work_drive().to_string_lossy()) {
        return rest.to_string();
    }
    let rest = crate::objects::ObjectStore::strip_drive(&lower);
    // A path with a drive letter lies on the work drive, whichever letter that has.
    if rest.len() != lower.len() {
        rest.to_string()
    } else if lower.contains('\\') {
        // Pieces of other maps are named with their folder on the work drive.
        lower
    } else {
        format!("{models_prefix}\\{}", lower.rsplit('\\').next().unwrap_or(&lower))
    }
}

/// How far the deck of a bridge of the game lies over the end of its road, so the ground levelled
/// for the road does not show through it: the same as for generated bridges.
pub const BRIDGE_LIFT: f32 = crate::road_net::structure::LIFT as f32;

/// A lower-case path as it is inside `folder`, when it lies in there.
fn under_folder<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let folder = folder.replace('/', "\\").to_ascii_lowercase();
    path.strip_prefix(folder.trim_end_matches('\\')).and_then(|r| r.strip_prefix('\\'))
}

/// The bed under a track lies this far below its sleepers, so the ground cannot show through.
const RAIL_BED_SINK: f32 = 0.25;
/// Height of the running surface of a track above the origin of its models.
const RAIL_TOP: f32 = 0.23;
/// How much higher a road has to be than the terrain under a graded track to meet its rails.
pub const RAIL_CROSSING_LIFT: f32 = RAIL_BED_SINK + RAIL_TOP;
/// The same over terrain the track simply lies on.
pub const RAIL_CROSSING_LIFT_UNGRADED: f32 = RAIL_TOP;

/// Heights along a road or track within its limits of grade, cut and fill. Where the limits
/// cannot be met on the finer samples used here they are widened as little as it takes.
fn design_heights(base: &Heightmap, stretches: &[Vec<[f64; 2]>], s: &dayz_road_tool::document::RoutingSettings, rail: bool) -> Result<Vec<[f32; 3]>> {
    use dayz_road_tool::grading::{design_profile, Earthwork};
    let mut points: Vec<[f64; 2]> = Vec::new();
    for stretch in stretches {
        for w in stretch.windows(2) {
            let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let steps = ((dx * dx + dz * dz).sqrt() / 4.0).ceil().max(1.0) as usize;
            points.extend((0..steps).map(|k| { let t = k as f64 / steps as f64; [w[0][0] + dx * t, w[0][1] + dz * t] }));
        }
        points.extend(stretch.last().copied());
    }
    points.dedup_by(|a, b| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3);
    let ground: Vec<f64> = points.iter().map(|p| base.sample(p[0] as f32, p[1] as f32) as f64).collect();
    let mut step = vec![0.0];
    step.extend(points.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()));
    // Even without limits a track evens out the small bumps of the terrain.
    let least = if rail { 0.5 } else { 0.0 };
    let mut last = None;
    for extra in [0.0, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0] {
        let e = Earthwork { max_grade: s.max_grade, max_cut: s.max_cut.max(least) + extra, max_fill: s.max_fill.max(least) + extra, side_slope: 1.5 };
        match design_profile(&ground, &step, &e) {
            Ok(h) => return Ok(points.iter().zip(h).map(|(p, h)| [p[0] as f32, p[1] as f32, h as f32]).collect()),
            Err(e) => last = Some(e),
        }
    }
    Err(last.unwrap_or_else(|| anyhow::anyhow!("No profile")))
}

/// Height of a designed line at its point nearest to `p`.
fn height_along(line: &[[f32; 3]], p: [f64; 2]) -> f32 {
    let (x, z) = (p[0] as f32, p[1] as f32);
    let mut best = (f32::MAX, line.first().map_or(0.0, |a| a[2]));
    for s in line.windows(2) {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let t = (((x - s[0][0]) * dx + (z - s[0][1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
        let d = (s[0][0] + dx * t - x).powi(2) + (s[0][1] + dz * t - z).powi(2);
        if d < best.0 {
            best = (d, s[0][2] + (s[1][2] - s[0][2]) * t);
        }
    }
    best.1
}

/// The water of rivers, ponds and lakes. That placed as models is known as the rectangle each
/// covers on the ground: (centre x, centre z, sin, cos, half width, half length); that of the
/// generators by its outline.
#[derive(Clone, Default)]
pub struct InlandWater {
    rects: Vec<[f32; 6]>,
    /// Lakes and pieces of rivers, each with the box round it (x0, z0, x1, z1).
    areas: Vec<(Vec<[f32; 2]>, [f32; 4])>,
}

impl InlandWater {
    pub fn of(w: &World, db: &crate::model_info::ModelDb) -> InlandWater {
        let mut rects = Vec::new();
        // The model of a generated lake is a box round all of it; its outline says more.
        let outlined: std::collections::HashSet<u32> = w.generators.iter().filter(|g| !g.ponds.is_empty()).flat_map(|g| g.objects.iter().copied()).collect();
        for (id, o) in w.objects.iter() {
            let path = w.objects.model_path(o);
            if !crate::objects::is_water_model(path) || outlined.contains(&id) && crate::ponds::is_generated_pond(path) {
                continue;
            }
            let info = db.get(path);
            if !info.known {
                continue;
            }
            let (sin, cos) = o.yaw.to_radians().sin_cos();
            let (cx, cz) = ((info.min[0] + info.max[0]) * 0.5 * o.scale, (info.min[2] + info.max[2]) * 0.5 * o.scale);
            let (hx, hz) = ((info.max[0] - info.min[0]) * 0.5 * o.scale, (info.max[2] - info.min[2]) * 0.5 * o.scale);
            rects.push([o.x + cos * cx + sin * cz, o.z - sin * cx + cos * cz, sin, cos, hx, hz]);
        }
        let mut out = InlandWater { rects, areas: Vec::new() };
        for p in w.generators.iter().flat_map(|g| &g.ponds) {
            out.add_area(p.points.clone());
        }
        for c in w.generators.iter().flat_map(|g| &g.courses) {
            let sides = river_sides(&c.points, &c.half);
            // In short pieces, since the outline of a whole winding river runs over itself.
            for from in (0..sides.len().saturating_sub(1)).step_by(3) {
                let piece = &sides[from..(from + 4).min(sides.len())];
                out.add_area(piece.iter().map(|s| s[0]).chain(piece.iter().rev().map(|s| s[1])).collect());
            }
        }
        out
    }

    fn add_area(&mut self, points: Vec<[f32; 2]>) {
        if points.len() > 2 {
            let b = points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            self.areas.push((points, b));
        }
    }

    /// Adds the water of `other`.
    pub fn join(mut self, other: InlandWater) -> InlandWater {
        self.rects.extend(other.rects);
        self.areas.extend(other.areas);
        self
    }

    pub fn is_empty(&self) -> bool {
        self.rects.is_empty() && self.areas.is_empty()
    }

    /// All of it as polygons.
    pub fn polygons(&self) -> Vec<Vec<[f64; 2]>> {
        let areas = self.areas.iter().map(|a| a.0.iter().map(|p| [p[0] as f64, p[1] as f64]).collect());
        self.rects.iter().map(|r| {
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].iter().map(|(a, b)| {
                let (lx, lz) = (a * r[4], b * r[5]);
                [(r[0] + r[3] * lx + r[2] * lz) as f64, (r[1] - r[2] * lx + r[3] * lz) as f64]
            }).collect()
        }).chain(areas).collect()
    }

    /// Whether a point lies on the water of a river or pond.
    pub fn contains(&self, x: f32, z: f32) -> bool {
        self.rects.iter().any(|r| {
            let (dx, dz) = (x - r[0], z - r[1]);
            (dx * r[3] - dz * r[2]).abs() < r[4] && (dx * r[2] + dz * r[3]).abs() < r[5]
        }) || self.areas.iter().any(|(points, b)| x >= b[0] && x <= b[2] && z >= b[1] && z <= b[3] && crate::shapes::point_in_polygon(points, x, z))
    }
}

/// The left and right edge of the water of a river at each point of its line.
fn river_sides(line: &[[f32; 2]], half: &[f32]) -> Vec<[[f32; 2]; 2]> {
    let last = line.len().saturating_sub(1);
    line.iter().enumerate().filter_map(|(k, p)| {
        let (a, b) = (line[k.saturating_sub(1)], line[(k + 1).min(last)]);
        let (d, h) = ([b[0] - a[0], b[1] - a[1]], *half.get(k)?);
        let l = d[0].hypot(d[1]).max(1e-3);
        let n = [-d[1] / l * h, d[0] / l * h];
        Some([[p[0] + n[0], p[1] + n[1]], [p[0] - n[0], p[1] - n[1]]])
    }).collect()
}

/// What to build for a road or track.
#[derive(Clone, Default)]
pub struct RouteRequest {
    pub family: String,
    pub points: Vec<[f32; 2]>,
    pub terrain_route: bool,
    pub settings: dayz_road_tool::document::RoutingSettings,
    /// Polygons the route must keep out of.
    pub forbidden: Vec<Vec<[f32; 2]>>,
    /// Centre lines of roads, for level crossings of tracks.
    pub roads: Vec<Vec<[f32; 2]>>,
    /// The open end of a road this one goes on from: it starts there with that heading and
    /// without an end piece.
    pub start: Option<dayz_road_tool::geometry::Port>,
    /// Pieces laid by hand, built as they are instead of fitted.
    pub laid: Vec<dayz_road_tool::roads::PlacedPart>,
    /// The bridges between them, each with the height of its deck; NaN for one worked out from
    /// its banks.
    pub decks: Vec<(dayz_road_tool::document::Bridge, f32)>,
    /// The rivers and lakes of the map, where the world the road is built in has no objects or
    /// generators, as [`World::lite`] has none.
    pub water: InlandWater,
    /// A motorway: the line is the middle between its carriageways.
    pub motorway: Option<crate::road_net::motorway::Motorway>,
}

/// Track pieces, which are not part of a road project.
pub fn rail_catalog() -> Vec<dayz_road_tool::roads::CatalogPart> {
    let folder = dayz_road_tool::drive::rails_folder();
    let folder = folder.as_path();
    let mut lib = dayz_road_tool::geometry::Library::new(folder.to_path_buf());
    dayz_road_tool::rails::catalog(folder, &mut lib).map(|(c, _)| c).unwrap_or_default()
}

/// Runs a search for the route of `req` over the terrain of `w`, kept out of the sea, of rivers
/// and ponds (`water`) and of its forbidden areas.
pub fn on_terrain<T>(
    w: &World,
    req: &RouteRequest,
    water: &InlandWater,
    job: &Job,
    search: impl FnOnce(&dayz_road_tool::terrain::Terrain, &dayz_road_tool::routing::Obstacles, &std::sync::atomic::AtomicBool) -> Result<T>,
) -> Result<T> {
    use dayz_road_tool::{document::WaterSettings, routing, terrain::{Meta, Terrain}};
    job.stage("Preparing the terrain");
    let dir = tempfile_dir()?;
    let result = (|| {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let cell = w.height.cell as f64;
        let meta = Meta { cols: w.height.cols, rows: w.height.rows, east: -cell * 0.5, north: -cell * 0.5, cell };
        std::fs::write(dir.join("terrain.json"), serde_json::to_vec(&meta)?)?;
        // Road Builder's terrain runs from the north edge; the map's from the south.
        let flipped: Vec<f32> = (0..w.height.rows).rev().flat_map(|j| (0..w.height.cols).map(move |i| (i, j))).map(|(i, j)| w.height.at(i, j)).collect();
        std::fs::write(dir.join("height.f32"), crate::fsutil::f32s_to_bytes(&flipped))?;
        let terrain = Terrain::open(&dir)?;
        job.stage("Finding the route");
        let mut polygons: Vec<Vec<[f64; 2]>> = req.forbidden.iter().map(|r| r.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()).collect();
        // Rivers and ponds count as water, as the sea does: kept out of, or bridged.
        polygons.extend(water.polygons());
        let sea = WaterSettings { enabled: true, level: w.meta.sea_level as f64 };
        let obstacles = routing::Obstacles::new(&polygons, &[], &sea, Some(&terrain), &cancel)?;
        search(&terrain, &obstacles, &cancel)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}

/// The points of `req` as a search takes them: a road reaches a little further than drawn, so it
/// is as wide as it gets where it should end.
fn route_line(db: &crate::model_info::ModelDb, req: &RouteRequest, catalog: &[dayz_road_tool::roads::CatalogPart]) -> Vec<[f64; 2]> {
    let mut drawn = req.points.clone();
    if !dayz_road_tool::rails::is_track_family(&req.family) && req.laid.is_empty() {
        reach_past_caps(&mut drawn, req.start.is_none(), cap_tail(db, catalog, &req.family, r"dz\structures\roads\parts"));
    }
    drawn.iter().map(|p| [p[0] as f64, p[1] as f64]).collect()
}

/// The parts of a road of the game searched inside [`on_terrain`], for many roads at once. They
/// are put in place by [`build_route`] with the request this gives back.
pub fn search_road(
    terrain: &dayz_road_tool::terrain::Terrain,
    obstacles: &dayz_road_tool::routing::Obstacles,
    cancel: &std::sync::atomic::AtomicBool,
    db: &crate::model_info::ModelDb,
    req: &RouteRequest,
    catalog: &[dayz_road_tool::roads::CatalogPart],
) -> Result<RouteRequest> {
    use dayz_road_tool::{drive, rails::{BridgeKit, Crossings}, routing};
    let bridge = if req.settings.bridge_max > 0.0 { BridgeKit::for_road_model(&drive::roads_folder(), &req.family, catalog, &req.settings.bridge_model) } else { None };
    let planned = routing::plan_with(terrain, &route_line(db, req, catalog), &req.family, catalog, &req.settings, obstacles, &Crossings::none().with_bridge(bridge), cancel, routing::Effort::Quick)?;
    Ok(RouteRequest { laid: planned.parts, decks: planned.bridges.into_iter().map(|b| (b, f32::NAN)).collect(), ..req.clone() })
}

/// [`search_road`] for a road whose bridges and tunnels are generated: the stretches of parts,
/// and from where to where each bridge or tunnel (`true`) between them runs. Without `kit` it
/// has no bridges.
pub fn search_stretches(
    terrain: &dayz_road_tool::terrain::Terrain,
    obstacles: &dayz_road_tool::routing::Obstacles,
    cancel: &std::sync::atomic::AtomicBool,
    db: &crate::model_info::ModelDb,
    req: &RouteRequest,
    catalog: &[dayz_road_tool::roads::CatalogPart],
    kit: Option<&dayz_road_tool::rails::BridgeKit>,
) -> Result<(Vec<RouteRequest>, Vec<([f32; 2], [f32; 2], bool)>)> {
    use dayz_road_tool::{roads, routing};
    let found = routing::plan_stretches(terrain, &route_line(db, req, catalog), &req.family, catalog, &req.settings, obstacles, kit, cancel, routing::Effort::Quick)?;
    let point = |p: [f64; 2]| [p[0] as f32, p[1] as f32];
    let settings = dayz_road_tool::document::RoutingSettings { tunnel_max: 0.0, ..req.settings.clone() };
    let single = found.parts.len() == 1;
    let stretches = found.parts.into_iter().map(|laid| {
        // The points it was searched through that lie on this stretch, between its ends.
        let line: Vec<[f32; 2]> = roads::centerline(&laid, catalog).into_iter().map(point).collect();
        let long: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
        let mut points = req.points.clone();
        if !single {
            points.retain(|p| nearest_along(&line, *p).is_some_and(|(d, t)| d < 4.0 && t > 15.0 && t < long - 15.0));
            points.insert(0, line.first().copied().unwrap_or_default());
            points.extend(line.last());
        }
        RouteRequest { laid, points, settings: settings.clone(), ..req.clone() }
    }).collect();
    Ok((stretches, found.spans.into_iter().map(|(a, b, n)| (point(a), point(b), n == routing::TUNNEL)).collect()))
}

/// Roads and tracks made the way Road Builder makes them: searched across the terrain within
/// the grade, around water and forbidden polygons, with bridges and level crossings. Tracks
/// and bridges are rigid and get a full pose on the terrain.
pub fn build_route(w: &mut World, db: &crate::model_info::ModelDb, req: &RouteRequest, catalog: &[dayz_road_tool::roads::CatalogPart], job: &Job) -> Result<RoadResult> {
    if let Some(m) = &req.motorway {
        return build_motorway(w, db, req, m, catalog, job);
    }
    use dayz_road_tool::{document::Route, rails::{self, BridgeKit, Crossings, RoadLine}, roads, routing::{self, Planned}};
    let rail = rails::is_track_family(&req.family);
    let prefix = if rail { r"dz\structures\rail\Tracks" } else { r"dz\structures\roads\parts" };
    let line = route_line(db, req, catalog);
    let tracks = dayz_road_tool::drive::rails_folder();
    let tracks = tracks.as_path();
    let road_folder = dayz_road_tool::drive::roads_folder();
    let crossings = if rail {
        let near: Vec<RoadLine> = req.roads.iter().enumerate().filter(|(_, l)| l.len() >= 2).map(|(road, l)| RoadLine { points: l.iter().map(|p| [p[0] as f64, p[1] as f64]).collect(), half_width: 4.0, road }).collect();
        Crossings::new(near, &req.family, catalog, tracks)
    } else {
        Crossings::none()
    };
    let planned = if !req.laid.is_empty() {
        Planned { parts: req.laid.clone(), bridges: req.decks.iter().map(|d| d.0.clone()).collect(), ..Default::default() }
    } else if req.terrain_route {
        let water = InlandWater::of(w, db).join(req.water.clone());
        on_terrain(w, req, &water, job, |terrain, obstacles, cancel| {
            if let Some(start) = req.start {
                let path = routing::find(terrain, &line, &req.settings, obstacles, cancel)?;
                let parts = roads::fit_path_from(start, &path, &req.family, catalog, &req.settings, |_, _| true)?;
                return Ok(Planned { parts, ..Default::default() });
            }
            let bridge = if rail { BridgeKit::for_track(tracks, &req.family) } else { BridgeKit::for_road_model(&road_folder, &req.family, catalog, &req.settings.bridge_model) };
            routing::plan(terrain, &line, &req.family, catalog, &req.settings, obstacles, &crossings.with_bridge(bridge), cancel)
        })?
    } else {
        // A crossing has to land inside one straight, so a track that puts a joint on a road
        // starts a little later and tries again.
        let attempt = |points: &[[f64; 2]]| -> Result<(Vec<_>, Vec<_>)> {
            let mut parts = match req.start {
                Some(start) => roads::fit_from(start, points, &req.family, catalog, &req.settings, |_, _| true)?,
                None => roads::fit(points, &req.family, catalog, &req.settings, |_, _| true)?,
            };
            let extras = crossings.apply(&mut parts, catalog)?;
            Ok((parts, extras))
        };
        let mut result = attempt(&line);
        let (dx, dz) = (line[1][0] - line[0][0], line[1][1] - line[0][1]);
        let first = dx.hypot(dz);
        for shift in (1..=12).map(|k| k as f64 * 2.0) {
            if result.is_ok() || crossings.is_empty() || req.start.is_some() || shift + 1.0 >= first {
                break;
            }
            let mut later = line.clone();
            later[0] = [line[0][0] + dx / first * shift, line[0][1] + dz / first * shift];
            result = attempt(&later);
        }
        let (parts, extras) = result?;
        // Gorges and water along the drawn line take bridges too, where a kit exists.
        let bridge = if rail { BridgeKit::for_track(tracks, &req.family) } else { BridgeKit::for_road_model(&road_folder, &req.family, catalog, &req.settings.bridge_model) };
        let bridged = bridge.as_ref().filter(|_| req.start.is_none()).and_then(|kit| {
            let (height, sea) = (&w.height, w.meta.sea_level);
            // Rivers and ponds are water too, though their beds lie above the sea.
            let inland = InlandWater::of(w, db).join(req.water.clone());
            let water = |p: [f64; 2]| height.sample(p[0] as f32, p[1] as f32) < sea || inland.contains(p[0] as f32, p[1] as f32);
            let (points, spans) = routing::waypoint_spans(&line, |p| height.sample(p[0] as f32, p[1] as f32) as f64, water, kit, &req.settings);
            if spans.is_empty() {
                return None;
            }
            let mut planned = routing::fit_waypoints_bridged(&points, &spans, kit, &req.family, catalog, &req.settings).ok()?;
            planned.extras = crossings.apply(&mut planned.parts, catalog).ok()?;
            Some(planned)
        });
        bridged.unwrap_or(Planned { parts, extras, ..Default::default() })
    };
    let route = Route { name: String::new(), family: req.family.clone(), points: line, parts: planned.parts, replaces: None, rail, extras: planned.extras, grading: None, bridges: planned.bridges };
    let stretches: Vec<Vec<[f64; 2]>> = route.stretches().into_iter().map(|s| roads::centerline(s, catalog)).collect();
    let center: Vec<[f64; 2]> = stretches.iter().flatten().copied().collect();
    // A road bridge has one level deck from bank to bank.
    let mut decks = Vec::new();
    let mut deck_of: Vec<f32> = Vec::new();
    for pair in stretches.windows(2) {
        let (Some(a), Some(b)) = (pair[0].last(), pair[1].first()) else { continue };
        let (from, to) = ([a[0] as f32, a[1] as f32], [b[0] as f32, b[1] as f32]);
        if rail {
            decks.push(crate::world::BridgeDeck { from, to, height: 0.0, free: true });
            continue;
        }
        // Between the banks, raised as the settings say, or at the height they give.
        let between = (w.height.sample(from[0], from[1]) + w.height.sample(to[0], to[1])) * 0.5 + req.settings.deck_raise as f32;
        let height = if req.settings.deck_fixed { req.settings.deck_height as f32 } else { between }.max(w.meta.sea_level + 1.0);
        let height = req.decks.get(deck_of.len()).map(|d| d.1).filter(|h| h.is_finite()).unwrap_or(height);
        decks.push(crate::world::BridgeDeck { from, to, height, free: false });
        deck_of.push(height);
    }
    // Track is rigid and the search counted on earthworks, so one designed line decides both
    // where the pieces lie and how the terrain is shaped under them.
    let designed = (rail || req.settings.max_cut + req.settings.max_fill > 0.0).then(|| design_heights(&w.base, &stretches, &req.settings, rail)).transpose()?;
    let height = &w.height;
    let ground = |p: [f64; 2]| Some(designed.as_deref().map_or_else(|| height.sample(p[0] as f32, p[1] as f32), |d| height_along(d, p)) as f64);
    let poses = rails::route_poses(&route, catalog, &ground)?;
    let spans = route.bridges.iter().flat_map(|b| &b.pieces);
    let mut objects = Vec::with_capacity(route.parts.len() + route.extras.len());
    let chained = route.parts.len() + route.extras.len();
    let mut level: Vec<Option<(f32, f32)>> = vec![None; chained];
    if !rail {
        for (b, height) in route.bridges.iter().zip(&deck_of) {
            level.extend(b.pieces.iter().map(|_| Some((*height, b.deck as f32))));
        }
    }
    // Rigid pieces are straight between their joints, and the bed under them has to be as well.
    let bed: Option<Vec<[f32; 3]>> = designed.as_ref().filter(|_| rail).map(|_| {
        let mut joints: Vec<[f32; 3]> = Vec::new();
        for (part, pose) in route.parts.iter().zip(&poses) {
            let Some(pose) = pose else { continue };
            for q in roads::centerline(std::slice::from_ref(part), catalog) {
                let z = pose.origin[2] - (pose.up[0] * (q[0] - pose.origin[0]) + pose.up[1] * (q[1] - pose.origin[1])) / pose.up[2].max(0.1);
                joints.push([q[0] as f32, q[1] as f32, z as f32 - RAIL_BED_SINK]);
            }
        }
        let mut dense = Vec::with_capacity(joints.len() * 2);
        for s in joints.windows(2) {
            let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let steps = ((dx * dx + dz * dz).sqrt() / 4.0).ceil().clamp(1.0, 64.0) as usize;
            dense.extend((0..steps).map(|k| { let t = k as f32 / steps as f32; [s[0][0] + dx * t, s[0][1] + dz * t, s[0][2] + (s[1][2] - s[0][2]) * t] }));
        }
        dense.extend(joints.last().copied());
        dense
    });
    for (i, p) in route.parts.iter().chain(&route.extras).chain(spans).enumerate() {
        let model = w.objects.intern(&road_model_path(&p.model, prefix));
        if let Some((height, deck)) = level.get(i).copied().flatten() {
            // A bridge is measured round the middle of its binarised model, as the game keeps
            // it; the object stands at the model's own origin, that far from the middle.
            let yaw = p.rotation.rem_euclid(360.0) as f32;
            let c = db.get(&w.objects.models[model as usize].path).center;
            let m = crate::objects::rotation(yaw, 0.0, 0.0, 1.0);
            let off = |k: usize| m[0][k] * c[0] + m[2][k] * c[2];
            objects.push(Obj { x: p.position[0] as f32 - off(0), z: p.position[1] as f32 - off(2), elevation: height + BRIDGE_LIFT - deck - c[1], yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
            continue;
        }
        let obj = match poses.get(i).copied().flatten() {
            Some(pose) => {
                // Pose axes are (east, north, up); the editor's are (east, up, north).
                let axis = |v: [f64; 3]| [v[0] as f32, v[2] as f32, v[1] as f32];
                let (yaw, pitch, roll, _) = crate::objects::angles(&[axis(pose.right), axis(pose.up), axis(pose.forward)]);
                // On a designed line the pieces stay put when the terrain is shaped under them.
                let (elevation, flags) = if designed.is_some() { (pose.origin[2] as f32, crate::objects::FLAG_ABSOLUTE) } else { (pose.origin[2] as f32 - w.height.sample(pose.origin[0] as f32, pose.origin[1] as f32), 0) };
                // Track geometry is measured from the middle of a model, objects from its own origin.
                let c = db.get(&w.objects.models[model as usize].path).center;
                let m = crate::objects::rotation(yaw, pitch, roll, 1.0);
                let off = |k: usize| m[0][k] * c[0] + m[2][k] * c[2];
                Obj { x: pose.origin[0] as f32 - off(0), z: pose.origin[1] as f32 - off(2), elevation: elevation - off(1), yaw, pitch, roll, scale: 1.0, model, flags }
            }
            None => {
                let cap = |model: &str| {
                    cap_layout(db, catalog, model, prefix)
                };
                let (at, yaw) = if i < route.parts.len() { road_part_pose_laid(&route.parts, i, cap) } else { (p.position, p.rotation.rem_euclid(360.0) as f32) };
                Obj { x: at[0] as f32, z: at[1] as f32, elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 }
            }
        };
        objects.push(obj);
    }
    Ok(RoadResult { objects, centerline: center.iter().map(|p| [p[0] as f32, p[1] as f32]).collect(), decks, profile: bed.or(designed).unwrap_or_default(), parts: route.parts.clone() })
}

/// Both carriageways of a motorway, each like a road of its own beside a line that is searched and
/// bridged as a road is. The result has that line; its barriers come when the ground is shaped
/// (`road_net::motorway::route_barriers`).
fn build_motorway(w: &mut World, db: &crate::model_info::ModelDb, req: &RouteRequest, m: &crate::road_net::motorway::Motorway, catalog: &[dayz_road_tool::roads::CatalogPart], job: &Job) -> Result<RoadResult> {
    use dayz_road_tool::{rails::BridgeKit, roads, routing};
    let one = RouteRequest { motorway: None, ..req.clone() };
    let middle = build_route(w, db, &one, catalog, job)?;
    let kit = BridgeKit::for_road_model(&dayz_road_tool::drive::roads_folder(), &req.family, catalog, &req.settings.bridge_model);
    // As close to the line as the parts can follow it, so the strip between them stays as wide.
    let settings = [1.0, 1.8, 3.0, 5.0].map(|tolerance| dayz_road_tool::document::RoutingSettings { tolerance, ..req.settings.clone() });
    let f = |p: [f32; 2]| [p[0] as f64, p[1] as f64];
    let mut objects = Vec::new();
    for by in [m.gap * 0.5, -m.gap * 0.5] {
        let line = crate::road_net::motorway::beside(&middle.centerline, by);
        // Where the line has a bridge, at the same place beside it.
        let at = |p: [f32; 2]| middle.centerline.iter().position(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.01);
        let mut spans: Vec<([f64; 2], [f64; 2], usize)> = Vec::new();
        let mut decks = Vec::new();
        if let Some(kit) = &kit {
            for d in &middle.decks {
                let (Some(a), Some(_)) = (at(d.from), at(d.to)) else { continue };
                let (dx, dz) = (d.to[0] - d.from[0], d.to[1] - d.from[1]);
                let long = dx.hypot(dz).max(1e-3);
                let side = |p: [f32; 2]| f([p[0] + dz / long * by, p[1] - dx / long * by]);
                spans.push((side(d.from), side(d.to), ((long as f64 / kit.length()).round() as usize).max(1)));
                decks.push((a, d.height));
            }
        }
        let mut points: Vec<[f64; 2]> = line.iter().map(|p| f(*p)).collect();
        for (s, (a, _)) in spans.iter().zip(&decks) {
            (points[*a], points[*a + 1]) = (s.0, s.1);
        }
        if by < 0.0 {
            points.reverse();
            spans = spans.into_iter().rev().map(|s| (s.1, s.0, s.2)).collect();
            decks.reverse();
        }
        points.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05);
        let fit = |s: &_| match kit.as_ref().filter(|_| !spans.is_empty()) {
            Some(kit) => routing::fit_bridged(&points, &spans, kit, &req.family, catalog, s, |_, _| true),
            None => Ok(routing::Planned { parts: roads::fit_path(&points, &req.family, catalog, s, |_, _| true)?, ..Default::default() }),
        };
        let planned = settings.iter().find_map(|s| fit(s).ok()).map_or_else(|| fit(&req.settings), Ok)?;
        let heights = decks.iter().map(|d| d.1).chain(std::iter::repeat(f32::NAN));
        let laid = RouteRequest { laid: planned.parts, decks: planned.bridges.into_iter().zip(heights).collect(), ..one.clone() };
        objects.extend(build_route(w, db, &laid, catalog, job)?.objects);
    }
    Ok(RoadResult { objects, parts: Vec::new(), ..middle })
}

/// The point `t` metres along a polyline, held to its ends.
pub fn point_along(line: &[[f32; 2]], t: f32) -> [f32; 2] {
    let mut left = t.max(0.0);
    for s in line.windows(2) {
        let len = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        if left <= len && len > 0.0 {
            let f = left / len;
            return [s[0][0] + (s[1][0] - s[0][0]) * f, s[0][1] + (s[1][1] - s[0][1]) * f];
        }
        left -= len;
    }
    *line.last().unwrap_or(&[0.0, 0.0])
}

/// The point of a polyline nearest to `p`: how far `p` lies from it, and how many metres along
/// the line that point is. None for a line without segments.
pub fn nearest_along(line: &[[f32; 2]], p: [f32; 2]) -> Option<(f32, f32)> {
    let mut best: Option<(f32, f32)> = None;
    let mut run = 0.0;
    for s in line.windows(2) {
        let (ab, ap) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [p[0] - s[0][0], p[1] - s[0][1]]);
        let len = ab[0].hypot(ab[1]);
        let u = ((ap[0] * ab[0] + ap[1] * ab[1]) / (len * len).max(1e-6)).clamp(0.0, 1.0);
        let off = (ap[0] - ab[0] * u).hypot(ap[1] - ab[1] * u);
        if best.is_none_or(|b| off < b.0) {
            best = Some((off, run + u * len));
        }
        run += len;
    }
    best
}

/// The part of a polyline from `a` to `b` metres along it.
pub fn cut_line(line: &[[f32; 2]], a: f32, b: f32) -> Vec<[f32; 2]> {
    let mut out = vec![point_along(line, a)];
    let mut t = 0.0;
    for s in line.windows(2) {
        t += (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        if t > a + 1e-3 && t < b - 1e-3 {
            out.push(s[1]);
        }
    }
    out.push(point_along(line, b));
    out
}

/// Where along a polyline, in metres from its start, other lines cross it.
pub fn line_crossings(line: &[[f32; 2]], others: &[Vec<[f32; 2]>]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut t = 0.0;
    for s in line.windows(2) {
        let (p, r) = (s[0], [s[1][0] - s[0][0], s[1][1] - s[0][1]]);
        let len = r[0].hypot(r[1]);
        for o in others {
            for q in o.windows(2) {
                let d = [q[1][0] - q[0][0], q[1][1] - q[0][1]];
                let den = r[0] * d[1] - r[1] * d[0];
                if den.abs() < 1e-9 { continue; }
                let w = [q[0][0] - p[0], q[0][1] - p[1]];
                let (u, v) = ((w[0] * d[1] - w[1] * d[0]) / den, (w[0] * r[1] - w[1] * r[0]) / den);
                if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                    out.push(t + u * len);
                }
            }
        }
        t += len;
    }
    out.sort_by(f32::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    out
}

/// The stretches of a polyline, in metres from its start, that run along one of `others`: no
/// further than `tolerance` from it and in line with it. Shorter ones, where lines only cross or
/// touch at a corner, are left out.
pub fn shared_ranges(line: &[[f32; 2]], others: &[Vec<[f32; 2]>], tolerance: f32) -> Vec<(f32, f32)> {
    let bounds = |l: &[[f32; 2]]| l.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let own = bounds(line);
    let near: Vec<&Vec<[f32; 2]>> = others.iter().filter(|o| {
        let b = bounds(o);
        b[0] <= own[2] + tolerance && b[2] >= own[0] - tolerance && b[1] <= own[3] + tolerance && b[3] >= own[1] - tolerance
    }).collect();
    let mut out: Vec<(f32, f32)> = Vec::new();
    if near.is_empty() {
        return out;
    }
    const STEP: f32 = 0.5;
    let mut run = 0.0;
    let mut open: Option<f32> = None;
    for s in line.windows(2) {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let len = dx.hypot(dz);
        if len < 1e-4 {
            continue;
        }
        let (ux, uz) = (dx / len, dz / len);
        let steps = (len / STEP).ceil() as usize;
        for k in 0..=steps {
            let t = (k as f32 * STEP).min(len);
            let p = [s[0][0] + ux * t, s[0][1] + uz * t];
            let along = near.iter().any(|o| o.windows(2).any(|q| {
                let (ex, ez) = (q[1][0] - q[0][0], q[1][1] - q[0][1]);
                let el = ex.hypot(ez);
                if el < 1e-4 || (ux * ex + uz * ez).abs() < el * 0.95 {
                    return false;
                }
                // Beside the other line, not beyond its end in line with it.
                let u = ((p[0] - q[0][0]) * ex + (p[1] - q[0][1]) * ez) / (el * el);
                (0.0..=1.0).contains(&u) && (q[0][0] + ex * u - p[0]).hypot(q[0][1] + ez * u - p[1]) <= tolerance
            }));
            match (along, open) {
                (true, None) => open = Some(run + t),
                (false, Some(a)) => {
                    out.push((a, run + t));
                    open = None;
                }
                _ => {}
            }
        }
        run += len;
    }
    if let Some(a) = open {
        out.push((a, run));
    }
    // Joined where a corner of the line splits one stretch in two.
    let mut joined: Vec<(f32, f32)> = Vec::new();
    for r in out {
        match joined.last_mut() {
            Some(l) if r.0 - l.1 <= STEP * 1.5 => l.1 = l.1.max(r.1),
            _ => joined.push(r),
        }
    }
    joined.retain(|r| r.1 - r.0 >= 2.0);
    joined
}

/// Fences along several lines, each left open where it runs along an earlier one or along
/// `laid_before`, when the generator asks for one fence on shared borders.
pub fn fences_along(w: &mut World, db: &crate::model_info::ModelDb, lines: &[Vec<[f32; 2]>], g: &crate::library::FenceGen) -> Vec<Obj> {
    let mut g = g.clone();
    let mut out = Vec::new();
    for l in lines {
        out.extend(fence_objects(w, db, l, &g));
        if g.one_fence_on_shared_borders {
            g.laid_before.push(prepare_line(l, &g.line));
        }
    }
    out
}

/// Keeps the points that matter to a line's shape, to `tolerance` metres.
pub fn simplify_line(points: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    fn mark(p: &[[f32; 2]], a: usize, b: usize, t: f32, keep: &mut [bool]) {
        if b <= a + 1 {
            return;
        }
        let (dx, dz) = (p[b][0] - p[a][0], p[b][1] - p[a][1]);
        let len = (dx * dx + dz * dz).sqrt().max(1e-3);
        let (mut far, mut at) = (0.0f32, a);
        for i in a + 1..b {
            let d = ((p[i][0] - p[a][0]) * dz - (p[i][1] - p[a][1]) * dx).abs() / len;
            if d > far {
                (far, at) = (d, i);
            }
        }
        if far > t {
            keep[at] = true;
            mark(p, a, at, t, keep);
            mark(p, at, b, t, keep);
        }
    }
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    (keep[0], keep[points.len() - 1]) = (true, true);
    mark(points, 0, points.len() - 1, tolerance, &mut keep);
    points.iter().zip(&keep).filter(|(_, k)| **k).map(|(p, _)| *p).collect()
}

fn tempfile_dir() -> Result<std::path::PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("dzwe_route_{}_{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A smooth curve through the points of a line, sampled about every 2 m.
fn bezier_through(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let at = |i: isize| points[i.clamp(0, points.len() as isize - 1) as usize];
    let mut out = Vec::new();
    for i in 0..points.len() as isize - 1 {
        let (p0, p1, p2, p3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let len = ((p2[0] - p1[0]).powi(2) + (p2[1] - p1[1]).powi(2)).sqrt();
        let steps = (len / 2.0).ceil().max(1.0) as usize;
        // The Bezier control points of a Catmull-Rom segment.
        let c1 = [p1[0] + (p2[0] - p0[0]) / 6.0, p1[1] + (p2[1] - p0[1]) / 6.0];
        let c2 = [p2[0] - (p3[0] - p1[0]) / 6.0, p2[1] - (p3[1] - p1[1]) / 6.0];
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            let u = 1.0 - t;
            let b = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            out.push([b[0] * p1[0] + b[1] * c1[0] + b[2] * c2[0] + b[3] * p2[0], b[0] * p1[1] + b[1] * c1[1] + b[2] * c2[1] + b[3] * p2[1]]);
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// The line a generator actually follows: curved if asked, moved sideways by its offset.
pub fn prepare_line(points: &[[f32; 2]], o: &crate::library::LineOptions) -> Vec<[f32; 2]> {
    let line = if o.mode == crate::library::LineMode::Bezier { bezier_through(points) } else { points.to_vec() };
    if o.offset == 0.0 || line.len() < 2 {
        return line;
    }
    let unit = |a: [f32; 2], b: [f32; 2]| { let (x, z) = (b[0] - a[0], b[1] - a[1]); let l = (x * x + z * z).sqrt().max(1e-4); [x / l, z / l] };
    let n = line.len();
    (0..n).map(|i| {
        let before = if i > 0 { unit(line[i - 1], line[i]) } else { unit(line[0], line[1]) };
        let after = if i + 1 < n { unit(line[i], line[i + 1]) } else { before };
        // Right-hand normals, averaged, and lengthened so straight parts keep their distance.
        let (r0, r1) = ([before[1], -before[0]], [after[1], -after[0]]);
        let mut m = [r0[0] + r1[0], r0[1] + r1[1]];
        let l = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-4);
        m = [m[0] / l, m[1] / l];
        let k = (m[0] * r0[0] + m[1] * r0[1]).max(0.35);
        [line[i][0] + m[0] * o.offset / k, line[i][1] + m[1] * o.offset / k]
    }).collect()
}

/// How thick a fence piece is where it starts and where it ends along the line.
fn piece_ends(db: &crate::model_info::ModelDb, path: &str, along_x: bool, depth: f32, yaw_offset: f32) -> [f32; 2] {
    // Laid along x, a model's high x end comes first on the line; along z its low end.
    let ends = match db.end_thickness(&crate::objects::ObjectStore::normalize_path(path), along_x) {
        Some([low, high]) if along_x => [high, low],
        Some(e) => e,
        None => [depth.max(0.05); 2],
    };
    // Turned round, its ends swap.
    if (yaw_offset.rem_euclid(360.0) - 180.0).abs() < 45.0 { [ends[1], ends[0]] } else { ends }
}

/// The thickest start and end of the pieces of a fence along its line, as the corners are
/// closed with them.
pub fn fence_ends(db: &crate::model_info::ModelDb, g: &crate::library::FenceGen) -> [f32; 2] {
    let list: Vec<(String, f32)> = if g.resolved.is_empty() { vec![(g.model.clone(), 1.0)] } else { g.resolved.clone() };
    list.iter().filter(|m| !m.0.is_empty() && m.1 > 0.0).fold([0.0f32; 2], |m, (path, _)| {
        let info = db.get(&crate::objects::ObjectStore::normalize_path(path));
        let (lx, lz) = if info.known { (info.max[0] - info.min[0], info.max[2] - info.min[2]) } else { (0.0, 4.0) };
        let along_x = lx > lz;
        let e = piece_ends(db, path, along_x, if along_x { lz } else { lx }, g.yaw_offset);
        [m[0].max(e[0]), m[1].max(e[1])]
    })
}

/// How far the piece coming into a corner and the piece leaving it reach past the corner,
/// from the thickness of the end coming in (`ends[1]`) and the start going out (`ends[0]`),
/// and the turn in radians.
pub fn corner_reach(ends: [f32; 2], turn: f32) -> [f32; 2] {
    let (out_of, into) = (ends[0], ends[1]);
    let thick = into.max(out_of);
    if (into - out_of).abs() <= thick * 0.15 {
        // The outer edges of two pieces of thickness d meet d/2 * tan(turn/2) past the corner.
        let reach = thick * 0.5 * (turn * 0.5).tan().min(2.0);
        return [reach, reach];
    }
    // A pillar at the end of one piece stands centred on the corner, and the thinner end of
    // the other runs into its middle, where the pillar hides it.
    if into > out_of { [into * 0.5, 0.0] } else { [0.0, out_of * 0.5] }
}

/// Degrees to turn one of the game's postboxes or bins by, from facing +z, so its front faces the
/// same way. Seen in the editor: `Misc_PostBox1` has its door and sticker on -x, the bins their
/// sticker on -z. Other models are taken to face +z.
fn gate_object_front(model: &str) -> f32 {
    let name = model.rsplit(['\\', '/']).next().unwrap_or(model).to_ascii_lowercase();
    match name.trim_end_matches(".p3d") {
        // Turned clockwise by 90°, -x faces where +z did.
        "misc_postbox1" => 90.0,
        "garbage_bin" | "garbage_bin2" => 180.0,
        _ => 0.0,
    }
}

/// Objects at regular steps along a line. Walls and fences have their pieces joined at corners.
pub fn fence_objects(w: &mut World, db: &crate::model_info::ModelDb, points: &[[f32; 2]], g: &crate::library::FenceGen) -> Vec<Obj> {
    use crate::library::{LineMode, OpeningKind};
    // `across` moves the model's middle onto the line; fence pieces keep their origin on it.
    // `ends`: its thickness where it starts and where it ends along the line.
    struct Piece { model: u32, length: f32, /* across the line */ depth: f32, ends: [f32; 2], along_x: bool, shift: f32, across: f32, weight: f32, skews: bool, contact_y: f32 }
    let piece_along = |w: &mut World, path: &str, weight: f32, axis: Option<bool>| {
        let key = crate::objects::ObjectStore::normalize_path(path);
        let mut info = db.get(&key);
        // A gate or wicket fills its gap with what can be seen of it: the box of its file holds
        // the whole swing of the leaf, which would leave a hole on each side.
        if axis.is_some() && info.known {
            if let Some((min, max)) = db.visual_box(&key) {
                (info.min, info.max) = (min, max);
            }
        }
        let (lx, lz) = if info.known { (info.max[0] - info.min[0], info.max[2] - info.min[2]) } else { (0.0, 4.0) };
        let along_x = axis.unwrap_or(lx > lz);
        // Where the model's own middle sits relative to its origin, along its length.
        let (cx, cz) = if info.known { ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5) } else { (0.0, 0.0) };
        let length = if axis.is_some() { if along_x { lx } else { lz } } else { lx.max(lz) };
        let across = if axis.is_some() { if along_x { cz } else { cx } } else { 0.0 };
        let depth = if along_x { lz } else { lx };
        let ends = piece_ends(db, path, along_x, depth, g.yaw_offset);
        let contact_y = if info.contact_count > 0 { info.contact_y } else { 0.0 };
        Piece { model: w.objects.intern(path), length: length.max(0.5), depth: depth.max(0.05), ends, along_x, shift: if along_x { -cx } else { cz }, across, weight, skews: info.placement.skews(), contact_y }
    };
    let piece_of = |w: &mut World, path: &str, weight: f32| piece_along(w, path, weight, None);
    let list: Vec<(String, f32)> = if g.resolved.is_empty() { vec![(g.model.clone(), 1.0)] } else { g.resolved.clone() };
    let used: Vec<&(String, f32)> = list.iter().filter(|m| !m.0.is_empty() && m.1 > 0.0).collect();
    let pieces: Vec<Piece> = used.iter().map(|(m, k)| piece_of(w, m, *k)).collect();
    // Wickets and gates come from the same sets as the fence: they lie along its axis, whatever
    // their own box says (an open gate is deeper than it is wide), and stand centred on the line.
    let axis = pieces.first().map(|p| p.along_x);
    let gate_of = |w: &mut World, path: &str| piece_along(w, path, 1.0, Some(axis.unwrap_or_else(|| {
        let info = db.get(&crate::objects::ObjectStore::normalize_path(path));
        !info.known || info.max[0] - info.min[0] > info.max[2] - info.min[2]
    })));
    let full = prepare_line(points, &g.line);
    let mut out = Vec::new();
    if full.len() < 2 {
        return out;
    }
    // Openings: their pieces, and the stretch of line each leaves free.
    let length: f32 = full.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    // Each is: where it starts and ends along the line, its objects with where their middles lie
    // from the middle of the opening and their turn in degrees, and whether it stands upright.
    let mut openings: Vec<(f32, f32, Vec<(Piece, f32, f32)>, bool)> = Vec::new();
    let mut wanted: Vec<crate::library::FenceOpening> = g.openings.clone();
    if let Some(gate) = &g.road_gate {
        wanted.extend(line_crossings(&full, &g.roads).into_iter().map(|at| crate::library::FenceOpening { at, ..gate.clone() }));
    }
    for o in &wanted {
        // Each object with the stretch of the gap it fills and its turn in degrees.
        let legacy = if o.flip { 180.0 } else { 0.0 };
        let leaves: Vec<(Piece, f32, f32)> = if o.kind == OpeningKind::Damaged {
            // Laid with the fence and broken afterwards.
            continue;
        } else if o.kind == OpeningKind::Gap {
            Vec::new()
        } else if o.two_leaves {
            let (l, r) = (o.left.trim(), o.right.trim());
            if l.is_empty() && r.is_empty() { continue; }
            let (pl, pr) = (gate_of(w, if l.is_empty() { r } else { l }), gate_of(w, if r.is_empty() { l } else { r }));
            // Each leaf fills its half of the gap: from its post to the middle.
            let width = if o.width > 0.0 { o.width } else { pl.length + pr.length };
            let split = if o.width > 0.0 { width * 0.5 } else { pl.length };
            let (span_l, span_r) = (split, width - split);
            vec![(pl, span_l, o.turn + legacy), (pr, span_r, o.turn_right + legacy)]
        } else {
            if o.model.trim().is_empty() { continue; }
            let p = gate_of(w, o.model.trim());
            let span = if o.width > 0.0 { o.width } else { p.length };
            vec![(p, span, o.turn + legacy)]
        };
        // A turned object takes less of the line, which the fence closes up instead of leaving
        // a hole: the gap shrinks to what the object covers along the line.
        let spans: Vec<f32> = leaves.iter().map(|(p, span, turn)| {
            let (sin, cos) = turn.to_radians().sin_cos();
            span * ((p.length * cos.abs() + p.depth * sin.abs()) / p.length).min(1.0)
        }).collect();
        // An empty gap is as wide as asked, or one fence piece.
        let width: f32 = if leaves.is_empty() { if o.width > 0.0 { o.width } else { pieces.first().map_or(4.0, |p| p.length) } } else { spans.iter().sum() };
        let mut from_edge = -width * 0.5;
        let mut parts = Vec::new();
        for ((p, _, turn), span) in leaves.into_iter().zip(spans) {
            parts.push((p, from_edge + span * 0.5, turn));
            from_edge += span;
        }
        let at = o.at.clamp(width * 0.5, (length - width * 0.5).max(width * 0.5));
        openings.push((at - width * 0.5, at + width * 0.5, parts, o.upright));
    }
    // Where it runs along a fence laid before, that fence serves both sides. Lines moved to their
    // right by an offset lie apart by twice the offset along a border two outlines share.
    if g.one_fence_on_shared_borders && !g.laid_before.is_empty() {
        let tolerance = 1.5 + 2.0 * g.line.offset.abs();
        openings.extend(shared_ranges(&full, &g.laid_before, tolerance).into_iter().map(|(a, b)| (a, b, Vec::new(), true)));
    }
    openings.sort_by(|a, b| a.0.total_cmp(&b.0));
    // Objects standing inside the line at its ends take their length off the fence.
    let end_piece = |w: &mut World, model: &str| (g.ends_inside && !model.is_empty()).then(|| piece_of(w, model, 1.0));
    let (start_piece, end_piece) = (end_piece(w, &g.start_model), end_piece(w, &g.end_model));
    let (reserve_start, reserve_end) = (start_piece.as_ref().map_or(0.0, |p| p.length.min(length * 0.5)), end_piece.as_ref().map_or(0.0, |p| p.length.min(length * 0.5)));
    let mut stretches: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut from = reserve_start;
    let fence_end = length - reserve_end;
    for (a, b, _, _) in &openings {
        if *a > from + 0.05 { stretches.push(cut_line(&full, from, a.min(fence_end))); }
        from = from.max(*b);
    }
    if fence_end > from + 0.05 { stretches.push(cut_line(&full, from, fence_end)); }
    let mut rng = StdRng::seed_from_u64(g.seed);
    let total: f32 = pieces.iter().map(|p| p.weight).sum();
    let choose = |rng: &mut StdRng| -> Option<usize> {
        if pieces.is_empty() {
            return None;
        }
        let mut pick = rng.gen_range(0.0..total);
        for (i, p) in pieces.iter().enumerate() {
            pick -= p.weight;
            if pick <= 0.0 {
                return Some(i);
            }
        }
        Some(0)
    };
    // From one end of a piece to the next, never standing still whatever the overlap.
    let pitch = |p: &Piece| (p.length + g.spacing).max(0.2);
    // Shorter pieces that end a stretch: the piece chosen by hand, the other pieces of the preset
    // and the same fence in other lengths on the work drive; never a damaged one. They follow the
    // fence's own pieces in their numbering.
    let fillers: Vec<Piece> = if g.fill_with_shorter && !pieces.is_empty() {
        let norm = crate::objects::ObjectStore::normalize_path;
        let own: Vec<String> = used.iter().map(|u| norm(&u.0)).collect();
        let mut names: Vec<String> = std::iter::once(g.short_piece.trim().to_string()).filter(|m| !m.is_empty()).collect();
        names.extend(list.iter().map(|m| m.0.trim().to_string()));
        for u in &used {
            names.extend(db.length_variants(&norm(&u.0)));
        }
        let mut seen = own.clone();
        let mut out = Vec::new();
        for n in names {
            let key = norm(&n);
            if n.is_empty() || seen.contains(&key) || own.iter().any(|o| crate::model_info::is_damaged_copy(&key, o)) {
                continue;
            }
            seen.push(key);
            out.push(piece_of(w, &n, 0.0));
        }
        out
    } else {
        Vec::new()
    };
    let n_own = pieces.len();
    let piece_at = |i: usize| if i < n_own { &pieces[i] } else { &fillers[i - n_own] };
    // One of each length, longest first and the fence's own pieces before the others.
    let mut longest: Vec<usize> = Vec::new();
    let mut by_length: Vec<usize> = (0..n_own + fillers.len()).collect();
    by_length.sort_by(|a, b| piece_at(*b).length.total_cmp(&piece_at(*a).length).then(a.cmp(b)));
    for i in by_length {
        if !longest.iter().any(|&j| (piece_at(j).length - piece_at(i).length).abs() < 0.02) {
            longest.push(i);
        }
    }
    const FIT: f32 = 0.15;
    let lengths: Vec<f32> = longest.iter().map(|&i| piece_at(i).length).collect();
    let pitches: Vec<f32> = longest.iter().map(|&i| pitch(piece_at(i))).collect();
    // Drops the pieces of `chosen` that run past `len`, then up to three more, until the fewest
    // pieces that fit end the stretch. False when no way fits.
    let fill = |chosen: &mut Vec<usize>, len: f32| -> bool {
        let mut base = chosen.clone();
        let start = |c: &[usize]| c.iter().map(|i| pitch(piece_at(*i))).sum::<f32>();
        while !base.is_empty() && start(&base[..base.len() - 1]) + piece_at(base[base.len() - 1]).length > len + FIT {
            base.pop();
        }
        for _ in 0..4 {
            let ends = base.last().map_or(0.0, |&i| start(&base[..base.len() - 1]) + piece_at(i).length);
            if !base.is_empty() && (ends - len).abs() <= FIT {
                *chosen = base;
                return true;
            }
            let mut best = None;
            fill_rest(&lengths, &pitches, start(&base), len, 0, 6, &mut Vec::new(), &mut best);
            if let Some(rest) = best {
                base.extend(rest.into_iter().map(|c| longest[c]));
                *chosen = base;
                return true;
            }
            if base.pop().is_none() {
                break;
            }
        }
        false
    };
    // The fewest pieces, of `lengths` and `pitches` (longest first), that starting at `start`
    // end within FIT of `len`, in at most `depth` pieces.
    fn fill_rest(lengths: &[f32], pitches: &[f32], start: f32, len: f32, from: usize, depth: usize, trial: &mut Vec<usize>, best: &mut Option<Vec<usize>>) {
        for c in from..lengths.len() {
            if best.as_ref().is_some_and(|b: &Vec<usize>| b.len() <= trial.len() + 1) {
                return;
            }
            let end = start + lengths[c];
            if end > len + FIT {
                continue;
            }
            trial.push(c);
            if (end - len).abs() <= FIT {
                *best = Some(trial.clone());
            } else if depth > 1 {
                fill_rest(lengths, pitches, start + pitches[c], len, c, depth - 1, trial, best);
            }
            trial.pop();
        }
    }
    // One piece, spanning from `a` to `b`.
    fn place(w: &World, g: &crate::library::FenceGen, out: &mut Vec<Obj>, rng: &mut StdRng, p: &Piece, a: [f32; 2], b: [f32; 2]) {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let span = (dx * dx + dz * dz).sqrt().max(0.01);
        let (ux, uz) = (dx / span, dz / span);
        let heading = ux.atan2(uz).to_degrees();
        let (x, z) = ((a[0] + b[0]) * 0.5 - ux * p.shift - uz * p.across, (a[1] + b[1]) * 0.5 - uz * p.shift + ux * p.across);
        let (ga, gb) = (w.height.sample(a[0], a[1]), w.height.sample(b[0], b[1]));
        // The game fits models with a placement property to the ground by itself.
        let follow = g.follow_slope && !p.skews;
        let tilt = if follow { ((gb - ga) / span).atan().to_degrees() } else { 0.0 };
        let (yaw, pitch, roll) = if p.along_x { (heading + 90.0, 0.0, -tilt) } else { (heading, -tilt, 0.0) };
        let elevation = if follow { (ga + gb) * 0.5 - w.height.sample(x, z) - p.contact_y } else { -p.contact_y };
        let spin = if g.random_rotation { rng.gen_range(0.0..360.0) } else { 0.0 };
        out.push(Obj { x, z, elevation, yaw: yaw + g.yaw_offset + spin, pitch, roll, scale: 1.0, model: p.model, flags: 0 });
    }
    // Turns an object by `deg` degrees about a point, as the gizmo turns a selection.
    fn turn_about(o: &mut Obj, about: [f32; 2], deg: f32) {
        let (sin, cos) = deg.to_radians().sin_cos();
        let (rx, rz) = (o.x - about[0], o.z - about[1]);
        o.x = about[0] + rx * cos + rz * sin;
        o.z = about[1] - rx * sin + rz * cos;
        o.yaw += deg;
    }
    // Where a circle of radius `r` around `from` first leaves the line, searching on from segment `i`.
    fn chord(line: &[[f32; 2]], from: [f32; 2], i: usize, r: f32) -> Option<([f32; 2], usize)> {
        for j in i..line.len().saturating_sub(1) {
            let (a, b) = (line[j], line[j + 1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let (fx, fz) = (a[0] - from[0], a[1] - from[1]);
            let qa = dx * dx + dz * dz;
            let qb = 2.0 * (fx * dx + fz * dz);
            let qc = fx * fx + fz * fz - r * r;
            let disc = qb * qb - 4.0 * qa * qc;
            if qa > 1e-6 && disc >= 0.0 {
                let t = (-qb + disc.sqrt()) / (2.0 * qa);
                if (0.0..=1.0).contains(&t) {
                    return Some(([a[0] + dx * t, a[1] + dz * t], j));
                }
            }
        }
        None
    }
    // Corners of joined pieces: an object standing on each, and how far the pieces keep off it.
    let corner = (!g.corner_model.trim().is_empty()).then(|| piece_of(w, g.corner_model.trim(), 1.0));
    let thickness = pieces.iter().map(|p| p.depth).fold(0.0f32, f32::max);
    // The thickest start and end of the pieces.
    let ends = pieces.iter().fold([0.0f32; 2], |m, p| [m[0].max(p.ends[0]), m[1].max(p.ends[1])]);
    let unit = |a: [f32; 2], b: [f32; 2]| { let (x, z) = (b[0] - a[0], b[1] - a[1]); let l = x.hypot(z).max(1e-4); [x / l, z / l] };
    // How far the piece coming into the corner at `v` (from `before`) and the one leaving it
    // (towards `after`) stop short of it; negative reaches past it.
    let corner_cut = |before: [f32; 2], v: [f32; 2], after: [f32; 2]| -> (f32, f32) {
        let post = corner.as_ref().map_or(0.0, |p| p.length * 0.5);
        if !g.close_corners {
            return (post, post);
        }
        let reach = if g.corner_by_hand {
            g.corner_reach
        } else {
            let (a, b) = (unit(before, v), unit(v, after));
            let turn = (a[0] * b[0] + a[1] * b[1]).clamp(-1.0, 1.0).acos();
            corner_reach([ends[0], ends[1].max(thickness * 0.25)], turn)
        };
        (post - reach[0], post - reach[1])
    };
    let corner_level = crate::library::FenceGen { follow_slope: false, ..g.clone() };
    // The fence pieces as laid: where in `out`, which piece, and its two ends.
    let mut laid: Vec<(usize, usize, [f32; 2], [f32; 2])> = Vec::new();
    // A closed line, such as the outline of a polygon, starts and ends on the same corner.
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.05;
    let n_full = full.len();
    let closed = n_full > 3 && near(full[0], full[n_full - 1]);
    for line in stretches.iter().filter(|l| l.len() >= 2) {
    if g.join_corners && g.line.mode == LineMode::Polyline {
        let m = line.len();
        // The point before the first one and after the last one, when they are a corner too.
        let before_start = (closed && near(line[0], full[0])).then(|| full[n_full - 2]);
        let after_end = (closed && near(line[m - 1], full[n_full - 1])).then(|| full[1]);
        // The corners: (point before, corner, point after).
        let mut corners: Vec<([f32; 2], [f32; 2], [f32; 2])> = (1..m - 1).map(|i| (line[i - 1], line[i], line[i + 1])).collect();
        if let Some(b) = before_start { corners.push((b, line[0], line[1])); }
        // The corner objects, square to the middle of the turn.
        if let Some(p) = &corner {
            for &(before, v, after) in &corners {
                let (a, b) = (unit(before, v), unit(v, after));
                let mut d = [a[0] + b[0], a[1] + b[1]];
                let l = d[0].hypot(d[1]);
                d = if l < 1e-3 { b } else { [d[0] / l, d[1] / l] };
                let half = p.length * 0.5;
                place(w, &corner_level, &mut out, &mut rng, p, [v[0] - d[0] * half, v[1] - d[1] * half], [v[0] + d[0] * half, v[1] + d[1] * half]);
            }
        }
        // Each stretch is divided so its first and last piece end exactly on the corners.
        for (k, s) in line.windows(2).enumerate() {
            let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let whole = (dx * dx + dz * dz).sqrt();
            if whole < 0.05 { continue; }
            let (ux, uz) = (dx / whole, dz / whole);
            let cut_a = if k > 0 { corner_cut(line[k - 1], line[k], line[k + 1]).1 } else { before_start.map_or(0.0, |b| corner_cut(b, line[0], line[1]).1) };
            let cut_b = if k + 2 < m { corner_cut(line[k], line[k + 1], line[k + 2]).0 } else { after_end.map_or(0.0, |a| corner_cut(line[m - 2], line[m - 1], a).0) };
            let len = whole - cut_a - cut_b;
            if len < 0.05 { continue; }
            let s = [[s[0][0] + ux * cut_a, s[0][1] + uz * cut_a], [s[1][0] - ux * cut_b, s[1][1] - uz * cut_b]];
            let mut chosen = Vec::new();
            let mut covered = 0.0;
            while let Some(i) = choose(&mut rng) {
                chosen.push(i);
                covered += pieces[i].length;
                if covered >= len || chosen.len() > 200_000 { break; }
                covered += g.spacing.max(0.2 - pieces[i].length);
            }
            if !fillers.is_empty() {
                fill(&mut chosen, len);
            }
            let Some(&last) = chosen.last() else { break };
            if chosen.len() == 1 {
                let middle = [(s[0][0] + s[1][0]) * 0.5, (s[0][1] + s[1][1]) * 0.5];
                let half = piece_at(last).length * 0.5;
                let (a, b) = ([middle[0] - ux * half, middle[1] - uz * half], [middle[0] + ux * half, middle[1] + uz * half]);
                laid.push((out.len(), last, a, b));
                place(w, g, &mut out, &mut rng, piece_at(last), a, b);
                continue;
            }
            let nominal: f32 = chosen[..chosen.len() - 1].iter().map(|i| pitch(piece_at(*i))).sum();
            let squeeze = (len - piece_at(last).length) / nominal.max(0.01);
            let mut t = 0.0;
            for i in chosen {
                let p = piece_at(i);
                let (a, b) = ([s[0][0] + ux * t, s[0][1] + uz * t], [s[0][0] + ux * (t + p.length), s[0][1] + uz * (t + p.length)]);
                laid.push((out.len(), i, a, b));
                place(w, g, &mut out, &mut rng, p, a, b);
                t += pitch(p) * squeeze;
            }
        }
    } else {
        // Each piece is a chord of the line, starting where the last one ended.
        let (mut from, mut i) = (line[0], 0usize);
        let mut guard = 0;
        while let (true, Some(k)) = (i + 1 < line.len() && guard < 400_000, choose(&mut rng)) {
            guard += 1;
            // Near the end, the last pieces are chosen together so they end on it.
            if !fillers.is_empty() {
                let rest = (line[i + 1][0] - from[0]).hypot(line[i + 1][1] - from[1]) + line[i + 1..].windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>();
                let mut plan = Vec::new();
                if rest <= pitches.first().copied().unwrap_or(0.0) * 4.0 && fill(&mut plan, rest) {
                    for f in plan {
                        let q = piece_at(f);
                        let (to, at) = chord(line, from, i, q.length).unwrap_or((*line.last().unwrap(), line.len() - 2));
                        laid.push((out.len(), f, from, to));
                        place(w, g, &mut out, &mut rng, q, from, to);
                        (from, i) = (to, at);
                        let gap = g.spacing.max(0.2 - q.length);
                        if gap > 0.0 {
                            if let Some((next, j)) = chord(line, from, i, gap) { (from, i) = (next, j); }
                        }
                    }
                    break;
                }
            }
            let p = &pieces[k];
            match chord(line, from, i, p.length) {
                Some((to, at)) => {
                    laid.push((out.len(), k, from, to));
                    place(w, g, &mut out, &mut rng, p, from, to);
                    let gap = g.spacing.max(0.2 - p.length);
                    if gap > 0.0 {
                        // The gap follows the line too, so the next piece starts on it even
                        // where the line bends: a straight step would leave a curve behind.
                        match chord(line, to, at, gap) {
                            Some((next, j)) => { from = next; i = j; }
                            None => break,
                        }
                    } else {
                        let (dx, dz) = (to[0] - from[0], to[1] - from[1]);
                        let d = (dx * dx + dz * dz).sqrt().max(1e-3);
                        from = [to[0] + dx / d * gap, to[1] + dz / d * gap];
                        i = at;
                    }
                }
                None => {
                    let end = *line.last().unwrap();
                    // The last, shorter stretch: shorter pieces that fit it, one after another.
                    let left = |from: [f32; 2]| (end[0] - from[0]).hypot(end[1] - from[1]);
                    while !fillers.is_empty() && left(from) > FIT {
                        let Some(&f) = longest.iter().find(|&&f| piece_at(f).length <= left(from) + FIT) else { break };
                        let q = piece_at(f);
                        let to = chord(line, from, i, q.length.min(left(from))).map_or((end, line.len() - 2), |c| c);
                        laid.push((out.len(), f, from, to.0));
                        place(w, g, &mut out, &mut rng, q, from, to.0);
                        (from, i) = (to.0, to.1);
                        let gap = g.spacing.max(0.2 - q.length);
                        if gap > 0.0 {
                            match chord(line, from, i, gap) {
                                Some((next, j)) => (from, i) = (next, j),
                                None => from = end,
                            }
                        }
                    }
                    if !fillers.is_empty() && left(from) <= FIT {
                        break;
                    }
                    // Else one more piece ending on the line's end.
                    let (dx, dz) = (end[0] - from[0], end[1] - from[1]);
                    let d = (dx * dx + dz * dz).sqrt();
                    if g.join_corners && d > p.length * 0.25 {
                        let a = [end[0] - dx / d * p.length, end[1] - dz / d * p.length];
                        laid.push((out.len(), k, a, end));
                        place(w, g, &mut out, &mut rng, p, a, end);
                    }
                    break;
                }
            }
        }
    }
    }
    // Damaged stretches: each piece whose middle lies in one, or the piece nearest to it when it
    // has no width, is laid again over the same span as a damaged piece. That is the model
    // chosen by hand; else a damaged copy of the piece from the preset, or any damaged piece of
    // the preset (named as a damaged copy of another of its pieces, so the preset can keep it
    // rare elsewhere); else the damaged copies of the piece on the work drive.
    let broken: Vec<&crate::library::FenceOpening> = g.openings.iter().filter(|o| o.kind == OpeningKind::Damaged).collect();
    if !broken.is_empty() && !laid.is_empty() {
        let middles: Vec<f32> = laid.iter().map(|(_, _, a, b)| nearest_along(&full, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]).map_or(0.0, |n| n.1)).collect();
        let named: Vec<&str> = list.iter().map(|m| m.0.trim()).filter(|m| !m.is_empty()).collect();
        let copy = crate::model_info::is_damaged_copy;
        let is_damaged = |m: &str| named.iter().any(|o| *o != m && copy(m, o));
        let preset_damaged: Vec<&str> = named.iter().copied().filter(|m| is_damaged(m)).collect();
        let mut stand_ins: Vec<Option<Vec<Piece>>> = (0..pieces.len()).map(|_| None).collect();
        for o in broken {
            let hand = (!o.damaged_model.trim().is_empty()).then(|| piece_of(w, o.damaged_model.trim(), 1.0));
            let off = |i: usize| (middles[i] - o.at).abs();
            let hit: Vec<usize> = if o.width > 0.0 {
                (0..laid.len()).filter(|&i| off(i) <= o.width * 0.5).collect()
            } else {
                (0..laid.len()).min_by(|&a, &b| off(a).total_cmp(&off(b))).into_iter().collect()
            };
            for i in hit {
                let (slot, k, a, b) = laid[i];
                // A shorter piece ending a stretch stays whole: the damaged pieces are longer.
                let Some(path) = used.get(k).map(|u| u.0.trim()) else { continue };
                let p = match &hand {
                    Some(h) => h,
                    None => {
                        if is_damaged(path) {
                            continue;
                        }
                        let found = stand_ins[k].get_or_insert_with(|| {
                            let own: Vec<String> = named.iter().filter(|m| copy(m, path)).map(|m| m.to_string()).collect();
                            let names = if !own.is_empty() {
                                own
                            } else if !preset_damaged.is_empty() {
                                preset_damaged.iter().map(|m| m.to_string()).collect()
                            } else {
                                db.damaged_variants(&crate::objects::ObjectStore::normalize_path(path))
                            };
                            names.iter().map(|m| piece_of(w, m, 1.0)).collect()
                        });
                        if found.is_empty() {
                            continue;
                        }
                        let n = rng.gen_range(0..found.len());
                        &found[n]
                    }
                };
                let mut one = Vec::with_capacity(1);
                place(w, g, &mut one, &mut rng, p, a, b);
                out[slot] = one[0];
            }
        }
    }
    // The wickets and gates, in line with the fence.
    // An upright gate stands level on the ground at its middle, however the fence leans.
    let level = crate::library::FenceGen { follow_slope: false, ..g.clone() };
    for (a, b, parts, upright) in &openings {
        let middle = (a + b) * 0.5;
        for (p, offset, turn) in parts {
            let centre = middle + offset;
            let half = p.length * 0.5;
            let (s, e) = (point_along(&full, centre - half), point_along(&full, centre + half));
            let before = out.len();
            place(w, if *upright { &level } else { g }, &mut out, &mut rng, p, s, e);
            if let (Some(o), true) = (out.get_mut(before), *turn != 0.0) { turn_about(o, [(s[0] + e[0]) * 0.5, (s[1] + e[1]) * 0.5], *turn); }
        }
    }
    // Postboxes and bins beside some of the wickets and gates, outside the fence, facing away
    // from it. Outside a closed line is away from its middle: to the right of a line drawn
    // anticlockwise (seen from above, x east and z north), else to its left.
    let picker = if g.gate_object_share > 0.0 { crate::modules::Picker::new(w, &g.gate_objects).ok() } else { None };
    if let Some(picker) = picker {
        let area: f32 = full.windows(2).map(|s| s[0][0] * s[1][1] - s[1][0] * s[0][1]).sum();
        let outside = if closed && area < 0.0 { -1.0 } else { 1.0 } * if g.gate_objects_inside { -1.0 } else { 1.0 };
        for (a, b, parts, _) in &openings {
            if parts.is_empty() || rng.gen::<f32>() >= g.gate_object_share {
                continue;
            }
            let model = picker.model(&mut rng);
            let info = db.get(&crate::objects::ObjectStore::normalize_path(&w.objects.models[model as usize].path));
            let r = if info.known { let (hx, hz) = info.footprint(); hx.max(hz) } else { 0.4 };
            // Beside the post on one side or the other of the opening.
            let t = if rng.gen_bool(0.5) { b + 0.3 + r } else { a - 0.3 - r }.clamp(0.0, length);
            let u = unit(point_along(&full, (t - 0.5).max(0.0)), point_along(&full, (t + 0.5).min(length)));
            let n = [u[1] * outside, -u[0] * outside];
            let (at, off) = (point_along(&full, t), thickness * 0.5 + 0.3 + r);
            let away = n[0].atan2(n[1]).to_degrees() + gate_object_front(&w.objects.models[model as usize].path) + g.gate_object_turn;
            out.push(picker.object(w, &mut rng, model, at[0] + n[0] * off, at[1] + n[1] * off, (!g.gate_objects.random_yaw).then_some(away)));
        }
    }
    let line = full;
    // Objects closing the line, facing along it.
    let ends = [(&g.start_model, line[0], line[1], g.flip_start), (&g.end_model, *line.last().unwrap(), line[line.len() - 2], g.flip_end)];
    for (i, (model, at, next, flip)) in ends.into_iter().enumerate() {
        if model.is_empty() {
            continue;
        }
        let p = piece_of(w, model, 1.0);
        // Inside the line: from its end inwards, where the fence stops short of it.
        if g.ends_inside {
            let len = p.length.min(length * 0.5);
            let (a, b) = if i == 0 { (line[0], point_along(&line, len)) } else { (point_along(&line, length - len), *line.last().unwrap()) };
            let before = out.len();
            place(w, &level, &mut out, &mut rng, &p, a, b);
            if let (Some(o), true) = (out.get_mut(before), flip) { turn_about(o, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], 180.0); }
            continue;
        }
        // Both ends face the direction of the line.
        let (dx, dz) = if i == 0 { (next[0] - at[0], next[1] - at[1]) } else { (at[0] - next[0], at[1] - next[1]) };
        let heading = dx.atan2(dz).to_degrees() + if p.along_x { 90.0 } else { 0.0 };
        out.push(Obj { x: at[0], z: at[1], elevation: 0.0, yaw: heading + g.yaw_offset + if flip { 180.0 } else { 0.0 }, pitch: 0.0, roll: 0.0, scale: 1.0, model: p.model, flags: 0 });
    }
    out
}

/// Poles along a line, joined by one wire model per conductor, as Terrain Processor does it.
pub fn power_objects(w: &mut World, db: &crate::model_info::ModelDb, assets: &AssetIndex, points: &[[f32; 2]], g: &crate::library::PowerGen) -> Result<Vec<Obj>> {
    use crate::library::PolePreset;
    let path_of = |name: &str| assets.resolve(name).map(str::to_string).with_context(|| format!("Model {name} not found on P:\\"));
    let straight = g.poles.iter().find(|p| p.kind > 0).or(g.poles.first()).context("No pole in this configuration")?;
    let has = |p: &&PolePreset, incoming: bool, outgoing: bool| p.joints.iter().any(|j| j.incoming == incoming && j.outgoing == outgoing);
    let junction = g.poles.iter().find(|p| p.kind < 0 && p.joints.iter().any(|j| j.outgoing)).unwrap_or(straight);
    let end = g.poles.iter().find(|p| p.kind < 0 && has(p, true, false) && !p.joints.iter().any(|j| j.outgoing)).unwrap_or(straight);
    let plain = g.wires.iter().find(|x| !x.main).or(g.wires.first()).context("No wire in this configuration")?;
    let main = g.wires.iter().find(|x| x.main).unwrap_or(plain);
    let spacing = if g.spacing > 0.0 { g.spacing } else { plain.length.max(5.0) };
    let line = prepare_line(points, &g.line);
    if line.len() < 2 {
        return Ok(Vec::new());
    }
    // A curve is followed by its chords, each a whole number of spans long.
    let mut stations: Vec<([f32; 2], bool)> = vec![(line[0], false)];
    if g.line.mode == crate::library::LineMode::Bezier {
        let mut run = 0.0f32;
        for s in line.windows(2) {
            run += ((s[1][0] - s[0][0]).powi(2) + (s[1][1] - s[0][1]).powi(2)).sqrt();
            if run >= spacing {
                stations.push((s[1], false));
                run = 0.0;
            }
        }
        let last = *line.last().unwrap();
        if stations.last().is_some_and(|s| ((s.0[0] - last[0]).powi(2) + (s.0[1] - last[1]).powi(2)).sqrt() > spacing * 0.3) {
            stations.push((last, false));
        }
    } else {
        for (k, seg) in line.windows(2).enumerate() {
            let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
            let n = ((dx * dx + dz * dz).sqrt() / spacing).round().max(1.0) as usize;
            for i in 1..=n {
                let t = i as f32 / n as f32;
                stations.push(([seg[0][0] + dx * t, seg[0][1] + dz * t], i == n && k + 2 < line.len()));
            }
        }
    }
    let heading = |a: [f32; 2], b: [f32; 2]| (b[0] - a[0]).atan2(b[1] - a[1]).to_degrees();
    let mut out = Vec::new();
    struct Placed<'a> { pos: [f32; 3], yaw: f32, preset: &'a PolePreset }
    let mut poles: Vec<Placed> = Vec::with_capacity(stations.len());
    let last = stations.len() - 1;
    for (i, (p, bend)) in stations.iter().enumerate() {
        let before = i.checked_sub(1).map(|k| stations[k].0);
        let after = stations.get(i + 1).map(|s| s.0);
        let along = match (before, after) {
            (Some(a), Some(b)) => { let (h0, h1) = (heading(a, *p), heading(*p, b)); h0 + ((h1 - h0 + 540.0).rem_euclid(360.0) - 180.0) * 0.5 }
            (None, Some(b)) => heading(*p, b),
            (Some(a), None) => heading(a, *p),
            _ => 0.0,
        };
        let is_end = i == 0 || i == last;
        let preset = if is_end { end } else if *bend { junction } else { straight };
        // A pole's model angle is measured from a line running along its X axis. An end pole
        // takes its wires from one side only, so at the start of a line it faces the other way.
        let flip = if i == 0 && std::ptr::eq(preset, end) && !std::ptr::eq(end, straight) { 180.0 } else { 0.0 };
        let yaw = along - 90.0 + preset.model_angle + flip;
        let (s, c) = yaw.to_radians().sin_cos();
        let (ox, oz) = (preset.offset[0], preset.offset[2]);
        let (x, z) = (p[0] + c * ox + s * oz, p[1] - s * ox + c * oz);
        let ground = w.height.sample(x, z);
        let model = w.objects.intern(&path_of(&preset.name)?);
        out.push(Obj { x, z, elevation: preset.offset[1], yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
        poles.push(Placed { pos: [x, ground + preset.offset[1], z], yaw, preset });
    }
    let joint = |p: &Placed, j: &crate::library::WireJoint| {
        let (s, c) = p.yaw.to_radians().sin_cos();
        [p.pos[0] + c * j.at[0] + s * j.at[2], p.pos[1] + j.at[1], p.pos[2] - s * j.at[0] + c * j.at[2]]
    };
    for pair in poles.windows(2) {
        let from: Vec<_> = pair[0].preset.joints.iter().filter(|j| j.outgoing || (j.incoming && !pair[0].preset.joints.iter().any(|k| k.outgoing))).collect();
        let to: Vec<_> = pair[1].preset.joints.iter().filter(|j| j.incoming).collect();
        for (n, (ja, jb)) in from.iter().zip(&to).enumerate() {
            let wire = if n == 0 { main } else { plain };
            let (a, b) = (joint(&pair[0], ja), joint(&pair[1], jb));
            out.push(wire_between(w, db, &path_of(&wire.name)?, wire.length, wire.height, a, b));
        }
    }
    Ok(out)
}

/// The wire model `path`, `length` metres long and `height` over its fastenings, strung from `a`
/// to `b` (x, height, z). A wire that is made shorter hangs less, and its ends lie lower too.
pub fn wire_between(w: &mut World, db: &crate::model_info::ModelDb, path: &str, length: f32, height: f32, a: [f32; 3], b: [f32; 3]) -> Obj {
    let info = db.get(path);
    let flat = ((b[0] - a[0]).powi(2) + (b[2] - a[2]).powi(2)).sqrt().max(0.1);
    let span = (flat * flat + (b[1] - a[1]).powi(2)).sqrt();
    let scale = span / length.max(1.0);
    let along_x = info.known && info.max[0] - info.min[0] > info.max[2] - info.min[2];
    let tilt = ((b[1] - a[1]) / flat).atan().to_degrees();
    let h = (b[0] - a[0]).atan2(b[2] - a[2]).to_degrees();
    let (yaw, pitch, roll) = if along_x { (h + 90.0, 0.0, -tilt) } else { (h, -tilt, 0.0) };
    // The wire model may have its origin anywhere along its length.
    let (cx, cz) = if info.known { ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5) } else { (0.0, 0.0) };
    let shift = if along_x { -cx } else { cz } * scale;
    let (ux, uz) = ((b[0] - a[0]) / flat, (b[2] - a[2]) / flat);
    let (x, z) = ((a[0] + b[0]) * 0.5 - ux * shift, (a[2] + b[2]) * 0.5 - uz * shift);
    let elevation = (a[1] + b[1]) * 0.5 + height * scale - w.height.sample(x, z);
    let model = w.objects.intern(path);
    Obj { x, z, elevation, yaw, pitch, roll, scale, model, flags: 0 }
}

/// A river bed along a line: it only ever runs downhill, `depth` under the bank.
pub fn river_modifier(base: &Heightmap, id: u64, name: &str, line: &[[f32; 2]], g: &crate::library::RiverGen) -> Option<(TerrainModifier, Vec<f32>)> {
    if line.len() < 2 {
        return None;
    }
    let mut points: Vec<[f32; 2]> = Vec::with_capacity(line.len() * 2);
    for w in line.windows(2) {
        let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let steps = ((dx * dx + dz * dz).sqrt() / 6.0).ceil().max(1.0) as usize;
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            points.push([w[0][0] + dx * t, w[0][1] + dz * t]);
        }
    }
    points.push(*line.last().unwrap());
    let mut surface: Vec<f32> = points.iter().map(|p| base.sample(p[0], p[1])).collect();
    for _ in 0..16 {
        let prev = surface.clone();
        for k in 1..prev.len() - 1 {
            surface[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) / 4.0;
        }
    }
    for k in 1..surface.len() {
        surface[k] = surface[k].min(surface[k - 1]);
    }
    let heights: Vec<f32> = surface.iter().map(|h| h - g.depth).collect();
    // The whole cut, banks included, stays under the water model.
    let half = g.width * 0.5;
    let blend = g.falloff.clamp(0.0, half * 0.75);
    let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &points {
        (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
    }
    Some((TerrainModifier { id, name: name.to_string(), enabled: true, x: (x0 + x1) * 0.5, z: (z0 + z1) * 0.5, yaw: 0.0, shape: ModShape::Line { points, heights, half_width: half - blend, gaps: Vec::new(), bank: None, channel: None }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff: blend, attached: None, follow: false }, surface))
}

/// Water models along a river bed, at a fixed height so they do not follow the carved ground.
pub fn river_objects(w: &mut World, db: &crate::model_info::ModelDb, modifier: &TerrainModifier, surface: &[f32], g: &crate::library::RiverGen) -> Vec<Obj> {
    let ModShape::Line { points, .. } = &modifier.shape else { return Vec::new() };
    if g.model.is_empty() {
        return Vec::new();
    }
    let info = db.get(&crate::objects::ObjectStore::normalize_path(&g.model));
    let (lx, lz) = if info.known { (info.max[0] - info.min[0], info.max[2] - info.min[2]) } else { (24.0, 24.0) };
    let length = lx.max(lz).max(2.0);
    let width = lx.min(lz).max(1.0);
    let model = w.objects.intern(&g.model);
    let scale = g.width / width;
    let step = (length * scale - g.join_offset).max(1.0);
    let (mut out, mut run, mut next) = (Vec::new(), 0.0f32, 0.0f32);
    for k in 0..points.len() - 1 {
        let (a, b) = (points[k], points[k + 1]);
        let seg = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt().max(0.01);
        while next <= run + seg {
            let t = (next - run) / seg;
            let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            // The water stands a little under the banks.
            let h = surface[k] + (surface[k + 1] - surface[k]) * t - g.depth * 0.4 + g.water_offset;
            let heading = (b[0] - a[0]).atan2(b[1] - a[1]).to_degrees();
            let tilt = ((surface[k + 1] - surface[k]) / seg).clamp(-0.5, 0.5).asin().to_degrees();
            out.push(Obj { x, z, elevation: h, yaw: heading, pitch: -tilt, roll: 0.0, scale, model, flags: crate::objects::FLAG_ABSOLUTE });
            next += step;
        }
        run += seg;
    }
    out
}

/// The water models of the game, with their two open ends as `[x, z, outward x, outward z]`.
const WATER_PIECES: &[(&str, [f32; 4], [f32; 4])] = &[
    ("river_24_6", [0.000, -3.136, 0.0, -1.0], [0.000, 2.894, 0.0, 1.0]),
    ("river_24_12", [0.000, -5.787, 0.0, -1.0], [0.000, 6.223, 0.0, 1.0]),
    ("river_24_24", [0.000, -12.000, 0.0, -1.0], [0.000, 12.000, 0.0, 1.0]),
    ("river_24_24_L10", [-0.097, -4.395, 0.0960, -0.9954], [0.223, 5.408, 0.1883, 0.9821]),
    ("river_24_24_L30", [-2.160, -10.841, 0.0960, -0.9954], [1.610, 8.992, 0.5235, 0.8520]),
    ("river_24_24_R10", [-0.345, -4.567, -0.0960, -0.9954], [-0.665, 5.236, -0.1883, 0.9821]),
    ("river_24_24_R30", [0.000, -10.841, -0.0960, -0.9954], [-3.770, 8.992, -0.5235, 0.8520]),
    ("stream_14_6", [0.000, -3.136, 0.0, -1.0], [0.000, 2.894, 0.0, 1.0]),
    ("stream_14_12", [0.000, -5.787, 0.0, -1.0], [0.000, 6.223, 0.0, 1.0]),
    ("stream_14_24", [0.000, -12.000, 0.0, -1.0], [0.000, 12.000, 0.0, 1.0]),
    ("stream_14_16_L45", [0.002, -9.273, 0.0, -1.0], [-6.293, 7.055, -0.6815, 0.7318]),
    ("stream_14_16_L90", [1.796, -8.780, 0.0, -1.0], [-9.507, 2.552, -1.0, 0.0028]),
    ("stream_14_16_R45", [-1.119, -9.273, 0.0, -1.0], [5.176, 7.055, 0.6815, 0.7318]),
    ("stream_14_16_R90", [-1.639, -8.823, 0.0, -1.0], [9.671, 2.515, 1.0, 0.0028]),
    ("stream_14_24_L10", [-0.120, -5.727, -0.0992, -0.9951], [-0.412, 6.305, -0.1830, 0.9831]),
    ("stream_14_24_L30", [-0.148, -11.496, -0.0992, -0.9951], [-5.166, 11.779, -0.4694, 0.8830]),
    ("stream_14_24_L45", [-0.001, -15.096, 0.0, -1.0], [-9.878, 10.714, -0.6815, 0.7318]),
    ("stream_14_24_R10", [-0.015, -5.703, 0.0992, -0.9951], [0.435, 6.695, 0.1754, 0.9845]),
    ("stream_14_24_R30", [-0.765, -11.498, 0.0992, -0.9951], [4.258, 11.759, 0.4871, 0.8734]),
    ("stream_14_24_R45", [-1.577, -15.096, 0.0, -1.0], [8.300, 10.714, 0.6815, 0.7318]),
];

/// The shapes of the stream beds of `dz\water\streambed` (14 m wide, water included), the
/// same for every ground (`leaf`, `moss`, `sand`), with their ends as in [`WATER_PIECES`].
/// They have no memory points; the ends are the 14 m edges of their water, moved by the
/// centre of the model. Each shape lists its models: the first, then look-alikes swapped in
/// along the bed so it does not repeat itself (`_2` only for leaf and moss).
const STREAMBED_SHAPES: &[(&[&str], [f32; 4], [f32; 4])] = &[
    (&["long_straight", "long_straight_2", "long_snake"], [0.000, -12.000, 0.0, -1.0], [0.000, 12.000, 0.0, 1.0]),
    (&["short_straight"], [0.000, -5.998, 0.0, -1.0], [0.000, 6.002, 0.0, 1.0]),
    (&["long_curve_left", "long_curve_left_2"], [0.003, -12.000, 0.0, -1.0], [9.108, 9.985, 0.6993, 0.7150]),
    (&["long_curve_right", "long_curve_right_2"], [-0.001, -11.997, 0.0, -1.0], [-9.471, 10.378, -0.7012, 0.7134]),
];

/// The models a water line of `file`'s family is laid from: (model file stems, ends). `None`
/// for a model that is not one of the game's rivers, streams or stream beds.
fn water_family(file: &str) -> Option<(Vec<(Vec<String>, [f32; 4], [f32; 4])>, f32)> {
    let stem = |s: &str| vec![s.to_string()];
    if let Some(rest) = file.strip_prefix("streambed_") {
        let ground = rest.split('_').next().filter(|g| !g.is_empty())?;
        let table = STREAMBED_SHAPES.iter().map(|(names, a, b)| {
            let names = names.iter().filter(|n| ground != "sand" || !n.ends_with("_2")).map(|n| format!("streambed_{ground}_{n}")).collect();
            (names, *a, *b)
        }).collect();
        return Some((table, 14.0));
    }
    let (family, native) = if file.starts_with("river_24") { ("river_24", 24.0) } else if file.starts_with("stream_14") { ("stream_14", 14.0) } else { return None };
    Some((WATER_PIECES.iter().filter(|p| p.0.starts_with(family)).map(|(n, a, b)| (stem(n), *a, *b)).collect(), native))
}

/// One water model of a river, joined end to end with the next.
#[derive(Clone, Debug)]
pub struct RiverPiece {
    pub model: String,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub from: [f32; 2],
    pub to: [f32; 2],
}

/// Water models following a line, and the line they really make.
#[derive(Clone, Debug)]
pub struct RiverChain {
    pub pieces: Vec<RiverPiece>,
    pub center: Vec<[f32; 2]>,
    pub scale: f32,
}

struct RiverFit<'a> {
    line: &'a [[f32; 2]],
    run: Vec<f32>,
    options: Vec<(usize, [f32; 4], [f32; 4])>,
    scale: f32,
    overlap: f32,
}

impl RiverFit<'_> {
    /// Where the next model starts after one that ended at `exit`.
    fn next_start(&self, exit: [f32; 2], out: [f32; 2]) -> [f32; 2] {
        [exit[0] - out[0] * self.overlap, exit[1] - out[1] * self.overlap]
    }

    /// Whether a model got far enough along the line to be worth placing.
    fn advances(&self, reached: f32, s: f32, chord: f32) -> bool {
        reached >= s + ((chord - self.overlap) * 0.4).max(1.0)
    }

    /// Distance to the line near `from` along it, the place reached and the way the line goes.
    fn near(&self, p: [f32; 2], from: f32) -> (f32, f32, [f32; 2]) {
        let start = self.run.partition_point(|r| *r < from - 8.0).saturating_sub(1);
        let mut best = (f32::MAX, from, [0.0, 1.0]);
        for k in start..self.line.len() - 1 {
            if self.run[k] > from + 90.0 * self.scale.max(1.0) {
                break;
            }
            let (a, b) = (self.line[k], self.line[k + 1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len = (dx * dx + dz * dz).sqrt().max(1e-4);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / (len * len)).clamp(0.0, 1.0);
            let d = (a[0] + dx * t - p[0]).hypot(a[1] + dz * t - p[1]);
            if d < best.0 {
                best = (d, self.run[k] + len * t, [dx / len, dz / len]);
            }
        }
        best
    }

    /// Where a model entered by `a` and left by `b` stands: origin, yaw, exit and heading.
    fn place(&self, at: [f32; 2], heading: [f32; 2], a: &[f32; 4], b: &[f32; 4]) -> ([f32; 2], f32, [f32; 2], [f32; 2]) {
        let yaw = (-heading[0]).atan2(-heading[1]) - a[2].atan2(a[3]);
        let (s, c) = yaw.sin_cos();
        let turn = |x: f32, z: f32| [c * x + s * z, -s * x + c * z];
        let (pa, pb) = (turn(a[0], a[1]), turn(b[0], b[1]));
        let origin = [at[0] - pa[0] * self.scale, at[1] - pa[1] * self.scale];
        (origin, yaw, [origin[0] + pb[0] * self.scale, origin[1] + pb[1] * self.scale], turn(b[2], b[3]))
    }

    fn cost_ahead(&self, at: [f32; 2], heading: [f32; 2], s: f32, depth: u32, sum: f32, len: f32, count: f32) -> f32 {
        let total = *self.run.last().unwrap();
        let mut best = f32::MAX;
        if depth > 0 && s < total {
            for (_, a, b) in &self.options {
                let (_, _, exit, out) = self.place(at, heading, a, b);
                let (d, reached, _) = self.near(exit, s);
                let chord = (exit[0] - at[0]).hypot(exit[1] - at[1]);
                if self.advances(reached, s, chord) {
                    best = best.min(self.cost_ahead(self.next_start(exit, out), out, reached, depth - 1, sum + d * d * chord, len + chord, count + 1.0));
                }
            }
        }
        if best < f32::MAX {
            return best;
        }
        let way = self.near(at, s).2;
        let off = (heading[0] * way[1] - heading[1] * way[0]).atan2(heading[0] * way[0] + heading[1] * way[1]);
        sum / len.max(1.0) + (off * 10.0).powi(2) + 16.0 * count / len.max(1.0)
    }
}

/// Joins water models end to end along a line, bends included. `None` for a model that is
/// not one of the game's rivers, streams or stream beds.
pub fn fit_river(line: &[[f32; 2]], g: &crate::library::RiverGen) -> Option<RiverChain> {
    if line.len() < 2 || g.model.is_empty() {
        return None;
    }
    let path = g.model.replace('/', "\\");
    let (folder, file) = path.rsplit_once('\\').unwrap_or(("", &path));
    let file = file.to_ascii_lowercase();
    let (table, native) = water_family(&file)?;
    let mut options = Vec::new();
    // Every model has a current, so all of them are entered from the same end.
    for (k, (_, a, b)) in table.iter().enumerate() {
        options.push(if g.reverse_flow { (k, *b, *a) } else { (k, *a, *b) });
    }
    let mut run = vec![0.0f32];
    for w in line.windows(2) {
        run.push(run.last().unwrap() + (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]));
    }
    let total = *run.last().unwrap();
    let scale = (g.width / native).max(0.05);
    let fit = RiverFit { line, run, options, scale, overlap: g.join_offset };
    let (mut at, mut s) = (line[0], 0.0f32);
    let first = fit.near(at, 0.0).2;
    let mut heading = first;
    let mut pieces = Vec::new();
    let mut center = vec![at];
    while s < total - 3.0 * scale && pieces.len() < 40_000 {
        let mut best: Option<(f32, usize, [f32; 2], f32, [f32; 2], [f32; 2], f32)> = None;
        for (k, a, b) in &fit.options {
            let (origin, yaw, exit, out) = fit.place(at, heading, a, b);
            let (d, reached, _) = fit.near(exit, s);
            let chord = (exit[0] - at[0]).hypot(exit[1] - at[1]);
            if !fit.advances(reached, s, chord) {
                continue;
            }
            let cost = fit.cost_ahead(fit.next_start(exit, out), out, reached, 2, d * d * chord, chord, 1.0);
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, *k, origin, yaw, exit, out, reached));
            }
        }
        let Some((_, k, origin, yaw, exit, out, reached)) = best else { break };
        // Look-alike models take turns, picked by a hash of the place so the bed does not
        // repeat itself and stays the same when built again.
        let names = &table[k].0;
        let pick = ((origin[0].to_bits() ^ origin[1].to_bits().rotate_left(11)).wrapping_mul(2_654_435_761) >> 7) as usize % names.len();
        let stem = &names[pick];
        pieces.push(RiverPiece { model: if folder.is_empty() { format!("{stem}.p3d") } else { format!("{folder}\\{stem}.p3d") }, x: origin[0], z: origin[1], yaw: yaw.to_degrees().rem_euclid(360.0), from: at, to: exit });
        let chord = (exit[0] - at[0]).hypot(exit[1] - at[1]);
        for q in 1..4 {
            // Along the curve of the piece, which a straight chord would cut.
            let t = q as f32 / 4.0;
            let (h00, h10, h01, h11) = (2.0 * t * t * t - 3.0 * t * t + 1.0, t * t * t - 2.0 * t * t + t, -2.0 * t * t * t + 3.0 * t * t, t * t * t - t * t);
            let point = [0, 1].map(|i| h00 * at[i] + h10 * chord * heading[i] + h01 * exit[i] + h11 * chord * out[i]);
            let last = *center.last().unwrap();
            // The part reaching back over the model before must not fold the line.
            if (point[0] - last[0]) * (exit[0] - at[0]) + (point[1] - last[1]) * (exit[1] - at[1]) > 0.25 * chord {
                center.push(point);
            }
        }
        center.push(exit);
        at = fit.next_start(exit, out);
        heading = out;
        s = reached;
    }
    (!pieces.is_empty()).then_some(RiverChain { pieces, center, scale })
}

/// The height of a river's surface line at the point of it nearest to `p`, interpolated
/// between the samples.
pub fn river_level(points: &[[f32; 2]], surface: &[f32], p: [f32; 2]) -> f32 {
    if points.len() < 2 {
        return surface.first().copied().unwrap_or(0.0);
    }
    let mut best = (f32::MAX, surface[0]);
    for k in 0..points.len() - 1 {
        let (a, b) = (points[k], points[k + 1]);
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
        let d = (a[0] + dx * t - p[0]).hypot(a[1] + dz * t - p[1]);
        if d < best.0 {
            best = (d, surface[k] + (surface[k + 1] - surface[k]) * t);
        }
    }
    best.1
}

/// The water models of a fitted river, at the level of its bed.
pub fn river_chain_objects(w: &mut World, modifier: &TerrainModifier, surface: &[f32], g: &crate::library::RiverGen, chain: &RiverChain) -> Vec<Obj> {
    let ModShape::Line { points, .. } = &modifier.shape else { return Vec::new() };
    // The height of the water where the bed line passes nearest, between its samples, so
    // that two pieces meeting at a point stand at the same height there.
    let level = |p: [f32; 2]| river_level(points, surface, p);
    chain.pieces.iter().map(|p| {
        let (a, b) = (level(p.from), level(p.to));
        let (s, c) = p.yaw.to_radians().sin_cos();
        // How far along the model's own length its two ends are from its origin.
        let along = |q: [f32; 2]| s * (q[0] - p.x) + c * (q[1] - p.z);
        let (from, to) = (along(p.from), along(p.to));
        // Only tipped along the current, so that its ends meet those of its neighbours.
        let slope = if (to - from).abs() > 1.0 { ((b - a) / (to - from)).clamp(-0.5, 0.5) } else { 0.0 };
        let elevation = a - slope * from - g.depth * 0.4 + g.water_offset;
        Obj { x: p.x, z: p.z, elevation, yaw: p.yaw, pitch: -slope.asin().to_degrees(), roll: 0.0, scale: chain.scale, model: w.objects.intern(&p.model), flags: crate::objects::FLAG_ABSOLUTE }
    }).collect()
}

/// Which objects a removing generator takes: `items` are (x, z, model).
pub fn remove_hits(items: &[(f32, f32, u32)], models: &[String], g: &crate::library::RemoveGen, area: Option<&crate::shapes::PolygonIndex>, lines: &[Vec<[f32; 2]>]) -> Vec<bool> {
    let list = |s: &str| s.split(',').map(|n| n.trim().to_ascii_lowercase()).filter(|n| !n.is_empty()).collect::<Vec<_>>();
    let (names, keep) = (list(&g.names), list(&g.keep));
    let wanted: Vec<bool> = models.iter().map(|m| {
        let p = m.to_ascii_lowercase();
        let file = p.rsplit('\\').next().unwrap_or(&p);
        if keep.iter().any(|n| p.contains(n.as_str())) {
            return false;
        }
        if !names.is_empty() {
            return names.iter().any(|n| p.contains(n.as_str()));
        }
        if p.contains("\\tree\\") || file.starts_with("t_") {
            g.trees
        } else if p.contains("\\bush\\") || file.starts_with("b_") {
            g.bushes
        } else if p.contains("\\rock") || file.starts_with("rock") || file.starts_with("stone") {
            g.rocks
        } else if p.contains("\\structures") {
            g.buildings
        } else {
            g.other
        }
    }).collect();
    // A line has no inside, so something has to count as being on it.
    let reach = if area.is_some() { g.margin } else { g.margin.max(1.0) };
    let boxes: Vec<[f32; 4]> = lines.iter().map(|l| l.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0] - reach), b[1].min(p[1] - reach), b[2].max(p[0] + reach), b[3].max(p[1] + reach)])).collect();
    let near = |x: f32, z: f32| lines.iter().zip(&boxes).any(|(l, b)| {
        x >= b[0] && z >= b[1] && x <= b[2] && z <= b[3] && l.windows(2).any(|w| {
            let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let t = (((x - w[0][0]) * dx + (z - w[0][1]) * dz) / (dx * dx + dz * dz).max(1e-4)).clamp(0.0, 1.0);
            (w[0][0] + dx * t - x).hypot(w[0][1] + dz * t - z) <= reach
        })
    });
    let everywhere = area.is_none() && lines.is_empty();
    items.par_iter().map(|(x, z, model)| {
        if !wanted.get(*model as usize).copied().unwrap_or(false) {
            return false;
        }
        let dice = (x.to_bits() ^ z.to_bits().rotate_left(13) ^ g.seed).wrapping_mul(2_654_435_761) as f32 / u32::MAX as f32;
        dice <= g.share && (everywhere || area.is_some_and(|a| a.contains(*x, *z)) || (reach > 0.0 && near(*x, *z)))
    }).collect()
}

/// Applies the user's changes to a road catalog read from a project.
pub fn apply_catalog_edits(catalog: &mut Vec<dayz_road_tool::roads::CatalogPart>, removed: &std::collections::BTreeSet<String>, added: &[crate::world::RoadPart], folder: &Path) {
    let file = |p: &str| p.rsplit(['\\', '/']).next().unwrap_or(p).to_ascii_lowercase();
    catalog.retain(|c| !removed.contains(&file(&c.path)));
    let mut lib = dayz_road_tool::geometry::Library::new(folder.to_path_buf());
    for a in added {
        if catalog.iter().any(|c| file(&c.path) == file(&a.path)) {
            continue;
        }
        let Ok(model) = lib.model(&a.path) else { continue };
        let road_type_index = catalog.iter().find(|c| c.family == a.family).map(|c| c.road_type_index).unwrap_or(0);
        catalog.push(dayz_road_tool::roads::CatalogPart { path: a.path.clone(), family: a.family.clone(), category: a.category, index: catalog.len() as u32, road_type_index, model });
    }
}

/// Height of the water of a pond: it finds the level of the lowest place on its shore.
fn pond_level(base: &Heightmap, shape: &crate::shapes::MapShape, g: &crate::library::PondGen) -> f32 {
    let ring: Vec<[f32; 2]> = shape.points.iter().chain(shape.points.first()).copied().collect();
    let shore = ring.windows(2).flat_map(|s| {
        let steps = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / base.cell).ceil().max(1.0) as usize;
        (0..steps).map(move |k| { let t = k as f32 / steps as f32; [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t] })
    }).map(|p| base.sample(p[0], p[1])).fold(f32::MAX, f32::min);
    (if g.fixed { g.level } else { shore }) + g.offset
}

/// The basins of the polygons, for a generator that shapes the terrain under its ponds.
pub fn pond_modifier(base: &Heightmap, id: u64, name: &str, polygons: &[crate::shapes::MapShape], g: &crate::library::PondGen) -> Option<TerrainModifier> {
    let areas: Vec<crate::world::PondArea> = polygons.iter().filter(|s| s.points.len() >= 3).map(|s| crate::world::PondArea { points: s.points.clone(), level: pond_level(base, s, g), depth: None, blend: None, bank: None }).collect();
    let b = areas.iter().flat_map(|a| &a.points).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let falloff = (g.bank * 0.75).max(g.blend).max(6.0);
    (!areas.is_empty()).then(|| TerrainModifier { id, name: name.to_string(), enabled: true, x: (b[0] + b[2]) * 0.5, z: (b[1] + b[3]) * 0.5, yaw: 0.0, shape: ModShape::Pond { areas, depth: g.depth, blend: g.blend, bank: g.bank }, mode: ModMode::Flatten, target: None, amount: 0.0, falloff, attached: None, follow: false })
}

/// Generates one custom water mesh `.p3d` per polygon and places it at the pond's water level.
pub fn pond_objects(w: &mut World, root: Option<&std::path::Path>, polygons: &[crate::shapes::MapShape], g: &crate::library::PondGen) -> anyhow::Result<Vec<Obj>> {
    let levels: Vec<f32> = polygons.iter().map(|s| pond_level(&w.base, s, g)).collect();
    let placed = crate::ponds::generate(&w.meta.map_id, root, polygons, &levels, g.style)?;
    let mut out = Vec::with_capacity(placed.len());
    for (rel, mut obj) in placed {
        let path = crate::objects::ObjectStore::normalize_path(&rel);
        obj.model = w.objects.intern(&path);
        out.push(obj);
    }
    Ok(out)
}

/// Blocks of a level crossing laid over the track `piece` where a road crosses at `at`. Track
/// geometry runs through the middle of a model; objects are placed by their own origin.
fn deck_objects(piece: &Obj, piece_center: [f32; 3], origin_y: f32, at: [f32; 2], blocks: &[(String, f64, f64)], block_center: impl Fn(&str) -> [f32; 3]) -> Vec<(String, Obj)> {
    let m = crate::objects::rotation(piece.yaw, piece.pitch, piece.roll, 1.0);
    let off = |c: [f32; 3], k: usize| m[0][k] * c[0] + m[2][k] * c[2];
    let middle = [piece.x + off(piece_center, 0), origin_y + off(piece_center, 1), piece.z + off(piece_center, 2)];
    let flat = m[2][0].hypot(m[2][2]).max(1e-4);
    let (fx, fz) = (m[2][0] / flat, m[2][2] / flat);
    let total: f32 = blocks.iter().map(|b| b.1 as f32).sum();
    let mut from = -total * 0.5;
    let mut out = Vec::with_capacity(blocks.len());
    for (path, length, offset) in blocks {
        let shift = from + *length as f32 * 0.5 - *offset as f32;
        let (x, z) = (at[0] + fx * shift, at[1] + fz * shift);
        let y = middle[1] + m[2][1] / flat * ((x - middle[0]) * fx + (z - middle[2]) * fz);
        let model = road_model_path(path, "");
        let c = block_center(&model);
        out.push((model, Obj { x: x - off(c, 0), z: z - off(c, 2), elevation: y - off(c, 1), yaw: piece.yaw, pitch: piece.pitch, roll: piece.roll, scale: 1.0, model: 0, flags: crate::objects::FLAG_ABSOLUTE }));
        from += *length as f32;
    }
    out
}

/// Level crossings for a new road over the tracks already on the map, and how many crossings
/// could not get one because the track bends there or the road is too oblique.
pub fn decks_over_tracks(w: &World, db: &crate::model_info::ModelDb, center: &[[f32; 2]], road_decks: &[crate::world::BridgeDeck]) -> (Vec<(String, Obj)>, usize) {
    use dayz_road_tool::rails;
    const HALF_WIDTH: f32 = 4.0;
    const MARGIN: f32 = 0.5;
    let (mut out, mut skipped) = (Vec::new(), 0);
    for track in w.routes.iter().filter(|r| rails::is_track_family(&r.family)) {
        let line: Vec<[f32; 3]> = track.centerline.iter().map(|p| [p[0], p[1], 0.0]).collect();
        let spans: Vec<_> = road_decks.iter().chain(&track.decks).cloned().collect();
        for hit in crossing_decks(center, &line, &[], 0.0, &spans) {
            let at = hit.from;
            let mid = |o: &Obj| {
                let c = db.get(w.objects.model_path(o)).center;
                let m = crate::objects::rotation(o.yaw, o.pitch, o.roll, 1.0);
                [o.x + m[0][0] * c[0] + m[2][0] * c[2], o.z + m[0][2] * c[0] + m[2][2] * c[2]]
            };
            let nearest = track.objects.iter().filter_map(|i| w.objects.get(*i)).min_by(|a, b| {
                let d = |o: &Obj| { let p = mid(o); (p[0] - at[0]).hypot(p[1] - at[1]) };
                d(a).total_cmp(&d(b))
            });
            let Some(piece) = nearest else { continue };
            let path = w.objects.model_path(piece);
            let stem = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d");
            if stem.contains("passing") {
                continue; // The track was built with a crossing here.
            }
            let road = center.windows(2).min_by(|a, b| {
                let d = |s: &[[f32; 2]]| ((s[0][0] + s[1][0]) * 0.5 - at[0]).hypot((s[0][1] + s[1][1]) * 0.5 - at[1]);
                d(a).total_cmp(&d(b))
            });
            let m = crate::objects::rotation(piece.yaw, piece.pitch, piece.roll, 1.0);
            let sin = road.map_or(0.0, |s| {
                let (rx, rz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                ((m[2][0] * rz - m[2][2] * rx) / (rx.hypot(rz) * m[2][0].hypot(m[2][2])).max(1e-4)).abs()
            });
            let blocks = (rails::is_straight_piece(stem) && sin >= (rails::MIN_CROSSING_ANGLE as f32).to_radians().sin() - 1e-3)
                .then(|| rails::deck_blocks(&track.family, dayz_road_tool::drive::rails_folder().as_path(), f64::from(2.0 * HALF_WIDTH / sin + 2.0 * MARGIN)))
                .flatten();
            let Some(blocks) = blocks else { skipped += 1; continue };
            let (center_of, ground) = (db.get(path).center, crate::objects::ObjectStore::origin_y(piece, &w.height));
            out.extend(deck_objects(piece, center_of, ground, at, &blocks, |p| db.get(p).center));
        }
    }
    (out, skipped)
}

/// Where `other`, given as (x, z, height), crosses `line`, as points the road has to meet.
/// Segments in `gaps` are spans in the air, and spans of the road itself pass over anything.
pub fn crossing_decks(line: &[[f32; 2]], other: &[[f32; 3]], gaps: &[u32], lift: f32, own: &[crate::world::BridgeDeck]) -> Vec<crate::world::BridgeDeck> {
    let mut out = Vec::new();
    for w in line.windows(2) {
        for (_, s) in other.windows(2).enumerate().filter(|(k, _)| !gaps.contains(&(*k as u32))) {
            let (rx, rz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
            let (sx, sz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let cross = rx * sz - rz * sx;
            if cross.abs() < 1e-6 {
                continue;
            }
            let (qx, qz) = (s[0][0] - w[0][0], s[0][1] - w[0][1]);
            let (t, u) = ((qx * sz - qz * sx) / cross, (qx * rz - qz * rx) / cross);
            if !(0.0..1.0).contains(&t) || !(0.0..1.0).contains(&u) {
                continue;
            }
            let at = [w[0][0] + rx * t, w[0][1] + rz * t];
            let on_own_span = own.iter().any(|d| {
                let (dx, dz) = (d.to[0] - d.from[0], d.to[1] - d.from[1]);
                let v = ((at[0] - d.from[0]) * dx + (at[1] - d.from[1]) * dz) / (dx * dx + dz * dz).max(1e-3);
                (0.0..=1.0).contains(&v) && (d.from[0] + dx * v - at[0]).hypot(d.from[1] + dz * v - at[1]) < 2.0
            });
            if !on_own_span {
                out.push(crate::world::BridgeDeck { from: at, to: at, height: s[0][2] + (s[1][2] - s[0][2]) * u + lift, free: false });
            }
        }
    }
    out
}

/// A modifier that levels a strip along a road to a smooth profile of the sculpted terrain.
pub fn road_modifier(base: &Heightmap, id: u64, name: &str, center: &[[f32; 2]], width: f32, falloff: f32, decks: &[crate::world::BridgeDeck], grading: &crate::world::RoadGrading, profile: &[[f32; 3]]) -> Option<TerrainModifier> {
    if center.len() < 2 {
        return None;
    }
    // Long straight parts give few points, which would bridge over the terrain between them.
    // Near a bridge they lie closer, so the road eases onto the deck instead of meeting it at
    // a kink.
    let near_deck = |p: [f32; 2]| decks.iter().filter(|d| !d.free).any(|d| [d.from, d.to].iter().any(|e| (e[0] - p[0]).hypot(e[1] - p[1]) < 40.0));
    let mut points: Vec<[f32; 2]> = Vec::with_capacity(center.len() * 2);
    for w in center.windows(2) {
        let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let spacing = if near_deck(w[0]) || near_deck(w[1]) { 1.0 } else { 8.0 };
        let steps = ((dx * dx + dz * dz).sqrt() / spacing).ceil().max(1.0) as usize;
        for k in 0..steps {
            let t = k as f32 / steps as f32;
            points.push([w[0][0] + dx * t, w[0][1] + dz * t]);
        }
    }
    points.push(*center.last().unwrap());
    let mut heights: Vec<f32> = points.iter().map(|p| base.sample(p[0], p[1])).collect();
    // A pass spreads a height over about 8 m; the spread grows with the root of the passes.
    let passes = (2.0 * (grading.smooth / 8.0).powi(2)).round().clamp(0.0, 600.0) as usize;
    for _ in 0..passes {
        let prev = heights.clone();
        for k in 1..prev.len() - 1 {
            heights[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) / 4.0;
        }
    }
    if grading.max_grade > 0.0 {
        let rise = grading.max_grade / 100.0;
        let run = |a: [f32; 2], b: [f32; 2]| ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() * rise;
        for k in 1..heights.len() {
            let d = run(points[k - 1], points[k]);
            heights[k] = heights[k].clamp(heights[k - 1] - d, heights[k - 1] + d);
        }
        for k in (0..heights.len() - 1).rev() {
            let d = run(points[k + 1], points[k]);
            heights[k] = heights[k].clamp(heights[k + 1] - d, heights[k + 1] + d);
        }
    }
    // A designed line replaces all of that.
    if profile.len() >= 2 {
        points = profile.iter().map(|p| [p[0], p[1]]).collect();
        heights = profile.iter().map(|p| p[2]).collect();
    }
    // The road rises to meet each bridge and the ground under the span stays as it is.
    let mut gaps = Vec::new();
    for d in decks {
        let on_span = |p: [f32; 2]| {
            let (dx, dz) = (d.to[0] - d.from[0], d.to[1] - d.from[1]);
            let t = ((p[0] - d.from[0]) * dx + (p[1] - d.from[1]) * dz) / (dx * dx + dz * dz).max(1e-3);
            t > 0.0 && t < 1.0 && ((d.from[0] + dx * t - p[0]).powi(2) + (d.from[1] + dz * t - p[1]).powi(2)).sqrt() < 2.0
        };
        for (k, s) in points.windows(2).enumerate() {
            if on_span([(s[0][0] + s[1][0]) * 0.5, (s[0][1] + s[1][1]) * 0.5]) {
                gaps.push(k as u32);
            }
        }
        if d.free {
            continue;
        }
        let ground = (base.sample(d.from[0], d.from[1]) - d.height).abs().max((base.sample(d.to[0], d.to[1]) - d.height).abs());
        let ramp = (ground / 0.07).clamp(25.0, 150.0);
        for (p, h) in points.iter().zip(&mut heights) {
            let near = ((p[0] - d.from[0]).powi(2) + (p[1] - d.from[1]).powi(2)).sqrt().min(((p[0] - d.to[0]).powi(2) + (p[1] - d.to[1]).powi(2)).sqrt());
            if near < ramp {
                let t = 1.0 - near / ramp;
                *h += (d.height - *h) * (t * t * (3.0 - 2.0 * t));
            }
        }
    }
    let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &points {
        (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
    }
    // With banks the sides are measured by slope, and the blend only covers how far they may go.
    let bank = grading.embankment.then(|| crate::world::LineBank::of(grading));
    let half_width = width * 0.5 + if grading.embankment { 0.0 } else { grading.shoulder };
    let ditch = if grading.ditch_depth > 0.0 { grading.ditch_width } else { 0.0 };
    let outside = if grading.embankment { grading.shoulder + ditch + grading.max_bank } else { falloff };
    Some(TerrainModifier { id, name: name.to_string(), enabled: true, x: (x0 + x1) * 0.5, z: (z0 + z1) * 0.5, yaw: 0.0, shape: ModShape::Line { points, heights, half_width, gaps, bank, channel: None }, mode: ModMode::Flatten, target: None, amount: grading.raise, falloff: outside, attached: None, follow: false })
}

/// Smooths heights along a line so a road sits on an even bed.
pub fn grade_along(base: &mut Heightmap, line: &[[f32; 2]], width: f32, blend: f32) -> Option<crate::terrain::Rect> {
    if line.len() < 2 {
        return None;
    }
    // Height profile sampled along the line, then low-passed.
    let raw: Vec<f32> = line.iter().map(|p| base.sample(p[0], p[1])).collect();
    let mut smoothed = raw.clone();
    for _ in 0..12 {
        let prev = smoothed.clone();
        for k in 1..prev.len() - 1 {
            smoothed[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) / 4.0;
        }
    }
    let reach = width * 0.5 + blend;
    let mut area: Option<crate::terrain::Rect> = None;
    let snapshot = base.clone();
    let cell = base.cell;
    for (seg, profile) in line.windows(2).zip(smoothed.windows(2)) {
        let (x0, z0) = (seg[0][0].min(seg[1][0]) - reach, seg[0][1].min(seg[1][1]) - reach);
        let (x1, z1) = (seg[0][0].max(seg[1][0]) + reach, seg[0][1].max(seg[1][1]) + reach);
        let Some(r) = base.rect_of(x0, z0, x1, z1) else { continue };
        area = Some(area.map_or(r, |a| a.union(r)));
        let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
        let l2 = (dx * dx + dz * dz).max(1e-4);
        for j in r.y0..=r.y1 {
            for i in r.x0..=r.x1 {
                let (px, pz) = (i as f32 * cell, j as f32 * cell);
                let t = (((px - seg[0][0]) * dx + (pz - seg[0][1]) * dz) / l2).clamp(0.0, 1.0);
                let d = ((px - seg[0][0] - dx * t).powi(2) + (pz - seg[0][1] - dz * t).powi(2)).sqrt();
                if d > reach {
                    continue;
                }
                let weight = 1.0 - smooth(width * 0.5, reach, d);
                let goal = profile[0] + (profile[1] - profile[0]) * t;
                let orig = snapshot.at(i, j);
                let target = orig + (goal - orig) * weight;
                // Where segments overlap, the strongest correction wins.
                let cur = base.at(i, j);
                if (target - orig).abs() > (cur - orig).abs() {
                    base.set(i, j, target);
                }
            }
        }
    }
    area
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rivers_and_lakes_of_generators_are_water_for_new_roads() {
        let mut w = World::new(crate::world::WorldMeta::new("A", 256, 4.0), 10.0);
        let db = crate::model_info::ModelDb::new("Z:/nothing");
        let mut g = crate::library::GeneratorInstance::new(1, "Water".into(), crate::library::GeneratorKind::Biomes(Box::default()), crate::library::GenTarget::Map);
        // A river that winds from south to north, 12 m wide, and a round lake beside it.
        let points: Vec<[f32; 2]> = (0..=100).map(|k| [500.0 + 80.0 * (k as f32 / 8.0).sin(), k as f32 * 10.0]).collect();
        g.courses = vec![crate::rivers::Course { half: vec![6.0; points.len()], level: vec![9.0; points.len()], points: points.clone(), ..Default::default() }];
        w.generators.push(g);
        let water = InlandWater::of(&w, &db);
        // All of it is wet from one bank to the other, and nothing beside it.
        for s in points.windows(2) {
            let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let l = dx.hypot(dz);
            let at = |side: f32| [(s[0][0] + s[1][0]) * 0.5 + dz / l * side, (s[0][1] + s[1][1]) * 0.5 - dx / l * side];
            for side in [-5.0, 0.0, 5.0] {
                assert!(water.contains(at(side)[0], at(side)[1]), "dry at {:?}", at(side));
            }
            for side in [-9.0, 9.0] {
                assert!(!water.contains(at(side)[0], at(side)[1]), "wet at {:?}", at(side));
            }
        }
        // A copy without generators is told of it in the request.
        let lite = w.lite_land();
        let none = InlandWater::of(&World::new(w.meta.clone(), 10.0), &db);
        assert!(none.is_empty() && !none.join(water).is_empty());
        let req = RouteRequest { water: InlandWater::of(&w, &db), points: vec![[200.0, 500.0], [800.0, 500.0]], terrain_route: true, ..Default::default() };
        let path = crate::road_net::route::find(&lite, &RouteRequest { settings: dayz_road_tool::document::RoutingSettings { bridge_over_forbidden: true, ..Default::default() }, ..req.clone() }, &req.water, &Job::default()).unwrap();
        assert_eq!(path.bridges.len(), 1, "over the river on a bridge");
    }

    #[test]
    fn fence_pieces_meet_the_corners_exactly() {
        use crate::library::FenceGen;
        let mut w = World::new(crate::world::WorldMeta::new("A", 256, 8.0), 10.0);
        let db = crate::model_info::ModelDb::new("Z:/nothing");
        let g = FenceGen { model: "dz\\wall.p3d".into(), follow_slope: false, ..Default::default() };
        let out = fence_objects(&mut w, &db, &[[100.0, 100.0], [100.0, 111.0], [110.0, 111.0]], &g);
        assert_eq!(out.len(), 3 + 3);
        // First piece starts on the first corner, last of the stretch ends on the second.
        assert!((out[0].z - 102.0).abs() < 0.01 && (out[2].z - 109.0).abs() < 0.01, "{} {}", out[0].z, out[2].z);
    }

    #[test]
    fn corners_can_be_closed_and_get_their_own_object() {
        use crate::library::FenceGen;
        let db = crate::model_info::ModelDb::new("Z:/none");
        let line = [[0.0, 0.0], [0.0, 20.0], [20.0, 20.0]];
        let run = |g: FenceGen| {
            let mut w = World::new(crate::world::WorldMeta::new("C", 64, 4.0), 10.0);
            let objects = fence_objects(&mut w, &db, &line, &FenceGen { model: "wall.p3d".into(), follow_slope: false, ..g });
            objects.iter().map(|o| (w.objects.models[o.model as usize].path.clone(), o.x, o.z)).collect::<Vec<_>>()
        };
        let last_on_first_side = |objects: &[(String, f32, f32)]| objects.iter().filter(|o| o.0 == "wall.p3d" && o.1.abs() < 0.01).map(|o| o.2).fold(f32::MIN, f32::max);
        // An unknown model is 4 m long and 0.05 m thick: at a right angle the pieces reach
        // 0.025 m past the corner, so the last one ends at 20.025 instead of 20.
        let plain = last_on_first_side(&run(FenceGen::default()));
        let closed = last_on_first_side(&run(FenceGen { close_corners: true, ..Default::default() }));
        assert!((plain - 18.0).abs() < 0.01 && (closed - 18.025).abs() < 0.01, "{plain} {closed}");
        // A 4 m corner object stands on the corner and the walls stop at its sides.
        let posted = run(FenceGen { corner_model: "post.p3d".into(), ..Default::default() });
        let posts: Vec<_> = posted.iter().filter(|o| o.0 == "post.p3d").collect();
        assert_eq!(posts.len(), 1);
        assert!(posts[0].1.abs() < 0.01 && (posts[0].2 - 20.0).abs() < 0.01, "{posts:?}");
        assert!((last_on_first_side(&posted) - 16.0).abs() < 0.01, "{}", last_on_first_side(&posted));
        // By hand: the piece before the corner reaches 1 m past it, the one after stops 0.5 m short.
        let by_hand = run(FenceGen { close_corners: true, corner_by_hand: true, corner_reach: [1.0, -0.5], ..Default::default() });
        assert!((last_on_first_side(&by_hand) - 19.0).abs() < 0.01, "{}", last_on_first_side(&by_hand));
        assert!(by_hand.iter().any(|o| o.0 == "wall.p3d" && (o.1 - 2.5).abs() < 0.01 && (o.2 - 20.0).abs() < 0.01), "{by_hand:?}");
        // A pillar at the end coming in stands centred; the plain start going out ends in it.
        assert_eq!(corner_reach([0.3, 0.7], 1.0), [0.35, 0.0]);
        assert_eq!(corner_reach([0.7, 0.3], 1.0), [0.0, 0.35]);
        // The line's ends are not corners: the fence still starts on the first point.
        assert!(posted.iter().any(|o| o.0 == "wall.p3d" && o.1.abs() < 0.01 && (o.2 - 2.0).abs() < 0.01));
        // A closed line turns a corner where it starts and ends as well: four posts on a square,
        // and the walls keep off each of them.
        let square = [[0.0, 0.0], [0.0, 20.0], [20.0, 20.0], [20.0, 0.0], [0.0, 0.0]];
        let mut w = World::new(crate::world::WorldMeta::new("C", 64, 4.0), 10.0);
        let objects = fence_objects(&mut w, &db, &square, &FenceGen { model: "wall.p3d".into(), corner_model: "post.p3d".into(), follow_slope: false, ..Default::default() });
        let path = |o: &Obj| w.objects.models[o.model as usize].path.clone();
        let posts: Vec<_> = objects.iter().filter(|o| path(o) == "post.p3d").map(|o| (o.x, o.z)).collect();
        assert_eq!(posts.len(), 4, "{posts:?}");
        assert!(posts.iter().any(|p| p.0.abs() < 0.01 && p.1.abs() < 0.01), "{posts:?}");
        let first = objects.iter().filter(|o| path(o) == "wall.p3d" && o.x.abs() < 0.01).map(|o| o.z).fold(f32::MAX, f32::min);
        assert!((first - 4.0).abs() < 0.01, "{first}");
    }

    #[test]
    fn offset_moves_a_line_to_its_right_side() {
        use crate::library::{LineMode, LineOptions};
        let l = prepare_line(&[[0.0, 0.0], [0.0, 100.0]], &LineOptions { mode: LineMode::Polyline, offset: 5.0 });
        assert!((l[0][0] - 5.0).abs() < 1e-3 && (l[1][0] - 5.0).abs() < 1e-3);
    }

    #[test]
    fn bezier_passes_through_the_points() {
        use crate::library::{LineMode, LineOptions};
        let pts = [[0.0, 0.0], [40.0, 10.0], [80.0, 0.0]];
        let l = prepare_line(&pts, &LineOptions { mode: LineMode::Bezier, offset: 0.0 });
        assert!(l.len() > 20);
        assert!(l.iter().any(|p| (p[0] - 40.0).abs() < 0.01 && (p[1] - 10.0).abs() < 0.01));
        assert_eq!(*l.last().unwrap(), [80.0, 0.0]);
    }

    #[test]
    fn the_river_level_runs_smoothly_between_samples() {
        let points = [[0.0, 0.0], [10.0, 0.0], [20.0, 0.0]];
        let surface = [10.0, 8.0, 7.0];
        assert!((river_level(&points, &surface, [5.0, 3.0]) - 9.0).abs() < 1e-4);
        assert!((river_level(&points, &surface, [15.0, -2.0]) - 7.5).abs() < 1e-4);
        assert!((river_level(&points, &surface, [9.99, 0.0]) - river_level(&points, &surface, [10.01, 0.0])).abs() < 0.01);
    }

    #[test]
    fn a_river_follows_a_bend_with_bend_models() {
        use crate::library::RiverGen;
        let line: Vec<[f32; 2]> = (0..=60).map(|k| { let a = k as f32 / 60.0 * 1.57; [300.0 - 150.0 * a.cos(), 300.0 + 150.0 * a.sin()] }).collect();
        let g = RiverGen { join_offset: 0.0, ..Default::default() };
        let chain = fit_river(&line, &g).unwrap();
        assert!(chain.pieces.iter().any(|p| p.model.contains("_L") || p.model.contains("_R")));
        assert!(chain.pieces.iter().all(|p| p.model.starts_with("dz\\water\\streams\\river_24")));
        for w in chain.pieces.windows(2) {
            assert!((w[0].to[0] - w[1].from[0]).abs() < 1e-3 && (w[0].to[1] - w[1].from[1]).abs() < 1e-3);
        }
        let worst = chain.pieces.iter().map(|p| line.iter().map(|q| (q[0] - p.to[0]).hypot(q[1] - p.to[1])).fold(f32::MAX, f32::min)).fold(0.0, f32::max);
        assert!(worst < 9.0, "{worst}");
        let end = chain.pieces.last().unwrap().to;
        assert!((end[0] - line[60][0]).hypot(end[1] - line[60][1]) < 30.0);
    }

    #[test]
    fn a_stream_bed_follows_bends_both_ways_with_its_own_models() {
        use crate::library::RiverGen;
        for (ground, side) in [("moss", 1.0f32), ("sand", -1.0)] {
            let line: Vec<[f32; 2]> = (0..=60).map(|k| { let a = k as f32 / 60.0 * 1.57; [300.0 + side * (150.0 - 150.0 * a.cos()), 300.0 + 150.0 * a.sin()] }).collect();
            let g = RiverGen { width: 14.0, join_offset: 0.0, model: format!(r"dz\water\streambed\streambed_{ground}_long_straight.p3d"), ..Default::default() };
            let chain = fit_river(&line, &g).unwrap();
            assert!(chain.pieces.iter().all(|p| p.model.starts_with(&format!(r"dz\water\streambed\streambed_{ground}_"))), "{:?}", chain.pieces.iter().map(|p| &p.model).collect::<Vec<_>>());
            assert!(chain.pieces.iter().any(|p| p.model.contains("_curve_")));
            // Sand has no second versions of its pieces.
            assert!(ground != "sand" || chain.pieces.iter().all(|p| !p.model.ends_with("_2.p3d")));
            for w in chain.pieces.windows(2) {
                assert!((w[0].to[0] - w[1].from[0]).abs() < 1e-3 && (w[0].to[1] - w[1].from[1]).abs() < 1e-3);
            }
            let worst = chain.pieces.iter().map(|p| line.iter().map(|q| (q[0] - p.to[0]).hypot(q[1] - p.to[1])).fold(f32::MAX, f32::min)).fold(0.0, f32::max);
            // Only straights and 45° bends: a gentle bend is followed in steps, as rivers are.
            assert!(worst < 9.0, "{ground}: {worst}");
            let end = chain.pieces.last().unwrap().to;
            assert!((end[0] - line[60][0]).hypot(end[1] - line[60][1]) < 20.0);
        }
    }

    #[test]
    fn each_water_model_reaches_back_over_the_one_before() {
        use crate::library::RiverGen;
        let line = [[100.0, 100.0], [100.0, 500.0]];
        let chain = fit_river(&line, &RiverGen { join_offset: 3.0, ..Default::default() }).unwrap();
        for w in chain.pieces.windows(2) {
            assert!(((w[0].to[0] - w[1].from[0]).hypot(w[0].to[1] - w[1].from[1]) - 3.0).abs() < 0.01);
        }
        assert!(chain.center.windows(2).all(|w| w[1][1] > w[0][1]));
    }

    #[test]
    fn a_forest_keeps_to_its_ground_at_the_same_density() {
        // Ground rising to the east, from 4 m under the sea.
        let mut w = World::new(crate::world::WorldMeta::new("A", 256, 4.0), 10.0);
        let cols = w.height.cols;
        for (i, v) in w.height.data.iter_mut().enumerate() {
            *v = (i % cols) as f32 * 0.4 - 4.0;
        }
        let gen = crate::library::ForestGen::default();
        let preset = find_forest_preset(&gen.preset, &[]).unwrap();
        let assets = crate::assets::from_paths(preset.weights.iter().map(|(m, _)| format!("dz\\plants\\tree\\{}.p3d", m.to_lowercase())).collect());
        let ring = vec![[200.0, 200.0], [800.0, 200.0], [800.0, 800.0], [200.0, 800.0]];
        let shapes = crate::shapes::ShapeLayer { name: "S".into(), visible: true, shapes: vec![crate::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: ring, attributes: Vec::new() }] };
        let mut run = |low: Option<f64>, conditions: crate::analysis::Conditions| {
            let mut project = gen.project.clone();
            project.min_altitude = low;
            let req = ForestRequest { project, zones: Vec::new(), areas: vec![(shapes.clone(), gen.preset.clone())], area_density: None, satellite: None, color_filter: None, edge_presets: Vec::new(), rings: Vec::new(), conditions, marks: Default::default(), user_presets: Vec::new(), skip_surfaces: Vec::new(), keep_out: None };
            generate_forest_layers(&mut w, &assets, req, None, &[], &Job::default()).unwrap().0
        };
        let all = run(None, Default::default());
        let east = all.iter().filter(|o| o.x >= 500.0).count();
        let high = run(Some(46.0), Default::default());
        assert!(east > 100 && high.iter().all(|o| o.x >= 499.0));
        assert!((high.len() as f32 / east as f32 - 1.0).abs() < 0.02, "{} {east}", high.len());
        // The sea is the western edge of the map, where the ground lies below 0.
        let mut none = crate::analysis::Conditions { water_dist: Some([0.0, 30.0]), ..Default::default() };
        assert!(run(None, none.clone()).is_empty());
        none.water_dist = Some([30.0, 5000.0]);
        assert_eq!(run(None, none).len(), all.len());
    }

    #[test]
    fn forests_of_older_versions_open() {
        let mut v = serde_json::to_value(crate::library::ForestGen::default()).unwrap();
        for new in ["rings", "conditions"] {
            assert!(v.as_object_mut().unwrap().remove(new).is_some());
        }
        // Older versions know nothing of the rings of the engine.
        assert!(v["project"]["edges"].get("rings").is_none());
        let g: crate::library::ForestGen = serde_json::from_value(v).unwrap();
        assert!(g.rings.is_empty() && g.conditions.is_empty());
    }

    #[test]
    fn a_later_forest_layer_keeps_its_distance() {
        let at = |x: f32| Obj { x, z: 0.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let kept = keep_apart([at(10.0)].iter().map(|o| [o.x, o.z]), vec![at(10.5), at(11.5), at(30.0)], 1.0);
        assert_eq!(kept.iter().map(|o| o.x).collect::<Vec<_>>(), [11.5, 30.0]);
    }

    #[test]
    fn a_river_bed_stays_within_its_water_model() {
        use crate::library::RiverGen;
        let h = Heightmap::new(64, 64, 8.0, 50.0);
        for g in [RiverGen::default(), RiverGen { width: 14.0, falloff: 14.0, ..Default::default() }] {
            let (m, _) = river_modifier(&h, 1, "r", &[[10.0, 160.0], [400.0, 160.0]], &g).unwrap();
            let ModShape::Line { half_width, .. } = m.shape else { panic!() };
            assert!(half_width > 0.0 && half_width + m.falloff <= g.width * 0.5 + 1e-3);
        }
    }

    #[test]
    fn removing_takes_only_what_was_asked() {
        use crate::library::RemoveGen;
        let models = ["dz\\plants\\tree\\t_a.p3d", "dz\\plants\\bush\\b_a.p3d", "dz\\rocks\\stone.p3d", "dz\\structures\\house.p3d"].map(String::from);
        let items = [(10.0, 0.0, 0), (10.0, 1.0, 1), (10.0, 2.0, 2), (10.0, 3.0, 3), (50.0, 0.0, 0)];
        let line = vec![vec![[0.0, 0.0], [20.0, 0.0]]];
        let g = RemoveGen { margin: 5.0, ..Default::default() };
        assert_eq!(remove_hits(&items, &models, &g, None, &line), [true, true, false, false, false]);
        let names = RemoveGen { margin: 5.0, names: "house".into(), ..Default::default() };
        assert_eq!(remove_hits(&items, &models, &names, None, &line), [false, false, false, true, false]);
        let kept = RemoveGen { margin: 5.0, keep: "b_a".into(), ..Default::default() };
        assert_eq!(remove_hits(&items, &models, &kept, None, &line), [true, false, false, false, false]);
        assert_eq!(remove_hits(&items, &models, &RemoveGen::default(), None, &[]), [true, true, false, false, true]);
    }

    #[test]
    fn only_the_closing_cap_of_a_road_is_turned() {
        use dayz_road_tool::roads::PlacedPart;
        let part = |m: &str, z: f64| PlacedPart { model: m.into(), reverse: false, position: [10.0, z], rotation: 0.0 };
        let road = [part("asf2_6konec.p3d", 0.0), part("asf2_25.p3d", 6.25), part("asf2_6konec.p3d", 31.25)];
        assert_eq!(road_part_pose(&road, 0), ([10.0, 0.0], 0.0));
        assert_eq!(road_part_pose(&road, 1), ([10.0, 6.25], 0.0));
        // Its outer end is the end of the road and it looks back along it.
        assert_eq!(road_part_pose(&road, 2), ([10.0, 37.5], 180.0));
    }

    #[test]
    fn every_water_model_runs_the_same_way_and_follows_the_slope() {
        use crate::library::RiverGen;
        let line: Vec<[f32; 2]> = (0..=60).map(|k| { let a = k as f32 / 60.0 * 3.0; [300.0 - 150.0 * a.cos(), 300.0 + 150.0 * a.sin()] }).collect();
        let g = RiverGen::default();
        let chain = fit_river(&line, &g).unwrap();
        // The way from the entry to the exit of a model is always towards its own +Z.
        for p in &chain.pieces {
            let (s, c) = p.yaw.to_radians().sin_cos();
            assert!(s * (p.to[0] - p.from[0]) + c * (p.to[1] - p.from[1]) > 0.0, "{p:?}");
        }
        let flipped = fit_river(&line, &RiverGen { reverse_flow: true, ..Default::default() }).unwrap();
        for p in &flipped.pieces {
            let (s, c) = p.yaw.to_radians().sin_cos();
            assert!(s * (p.to[0] - p.from[0]) + c * (p.to[1] - p.from[1]) < 0.0, "{p:?}");
        }
        let mut h = Heightmap::new(128, 128, 8.0, 50.0);
        for j in 0..128 { for i in 0..128 { h.set(i, j, 150.0 - i as f32 * 0.5); } }
        let (m, surface) = river_modifier(&h, 1, "r", &chain.center, &g).unwrap();
        let mut w = World::new(crate::world::WorldMeta::new("t", 128, 8.0), 50.0);
        let objects = river_chain_objects(&mut w, &m, &surface, &g, &chain);
        assert!(objects.iter().all(|o| o.roll == 0.0));
        assert!(objects.iter().any(|o| o.pitch.abs() > 0.05), "no model follows the slope");
        // Where one model ends the next one starts, at the same height.
        let height = |o: &Obj, q: [f32; 2]| {
            let (s, c) = o.yaw.to_radians().sin_cos();
            o.elevation - o.pitch.to_radians().sin() * (s * (q[0] - o.x) + c * (q[1] - o.z))
        };
        for k in 0..objects.len() - 1 {
            let (end, start) = (height(&objects[k], chain.pieces[k].to), height(&objects[k + 1], chain.pieces[k].to));
            assert!((end - start).abs() < 0.1, "{k}: {end} {start}");
        }
    }

    #[test]
    fn ponds_generate_custom_geometry_fitted_to_the_shape() {
        use crate::shapes::{MapShape, ShapeKind};
        let dir = tempfile::tempdir().unwrap();
        let mut w = World::new(crate::world::WorldMeta::new("t", 128, 8.0), 30.0);
        for j in 0..128 { for i in 0..128 { w.base.set(i, j, 30.0 + i as f32 * 0.1); } }
        let shape = MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[100.0, 100.0], [220.0, 100.0], [220.0, 190.0], [100.0, 190.0]], attributes: Vec::new() };
        let g = crate::library::PondGen { style: crate::ponds::PondStyle::LivoniaPond, ..Default::default() };
        let objects = pond_objects(&mut w, Some(dir.path()), &[shape.clone()], &g).unwrap();
        assert_eq!(objects.len(), 1, "one custom mesh per polygon");
        assert!((objects[0].x - 160.0).abs() < 0.05 && (objects[0].z - 145.0).abs() < 0.05);
        let shore = w.base.sample(100.0, 100.0);
        assert!((objects[0].elevation - shore).abs() < 0.02 && objects[0].flags == crate::objects::FLAG_ABSOLUTE);
        let p = w.objects.model_path(&objects[0]);
        assert!(crate::objects::is_water_model(p), "generated pond is recognised as water: {p}");
        assert!(dir.path().join(p).is_file(), "custom .p3d written on disk");
        assert!(dir.path().join("t").join(crate::ponds::FOLDER).join("config.cpp").is_file());
        let fixed = pond_objects(&mut w, Some(dir.path()), &[shape], &crate::library::PondGen { fixed: true, level: 12.0, offset: 1.0, ..Default::default() }).unwrap();
        assert!(fixed.iter().all(|o| o.elevation == 13.0));
    }

    #[test]
    fn a_deck_lies_on_the_track_under_the_road() {
        // A track running north and climbing 1 in 10, with its middle 10 m ahead of its origin.
        let pitch = -(0.1f32).asin().to_degrees();
        let piece = Obj { x: 50.0, z: 100.0, elevation: 20.0, yaw: 0.0, pitch, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        let blocks = [(r"P:\dz\misc\block.p3d".to_string(), 10.0, 1.0)];
        let decks = deck_objects(&piece, [0.0, 0.0, 10.0], 20.0, [50.0, 112.0], &blocks, |_| [0.0, 0.0, 2.0]);
        let (path, o) = &decks[0];
        assert_eq!(path, r"dz\misc\block.p3d");
        // Block origin: the road's point, minus the offset of the block, minus its own centre.
        assert!((o.x - 50.0).abs() < 1e-3 && (o.z - (112.0 - 1.0 - 2.0 * pitch.to_radians().cos())).abs() < 0.01, "{o:?}");
        let track_there = 20.0 + 0.1 * (112.0 - 1.0 - 100.0);
        assert!((o.elevation + 0.1 * 2.0 - track_there).abs() < 0.03, "{o:?}");
        assert_eq!((o.yaw, o.pitch, o.flags), (0.0, pitch, crate::objects::FLAG_ABSOLUTE));
    }

    #[test]
    fn a_road_meets_what_it_crosses_except_under_a_span() {
        let road = [[0.0, 50.0], [100.0, 50.0]];
        let other = [[40.0, 0.0, 10.0], [40.0, 100.0, 20.0]];
        let d = crossing_decks(&road, &other, &[], 0.5, &[]);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].from, [40.0, 50.0]);
        assert!((d[0].height - 15.5).abs() < 1e-3);
        assert!(crossing_decks(&road, &other, &[0], 0.5, &[]).is_empty());
        let span = crate::world::BridgeDeck { from: [30.0, 50.0], to: [50.0, 50.0], height: 30.0, free: false };
        assert!(crossing_decks(&road, &other, &[], 0.5, &[span]).is_empty());
    }

    #[test]
    fn river_only_runs_downhill() {
        use crate::library::RiverGen;
        let mut h = Heightmap::new(64, 64, 8.0, 50.0);
        h.set(20, 20, 90.0);
        let g = RiverGen::default();
        let (m, surface) = river_modifier(&h, 1, "r", &[[10.0, 160.0], [400.0, 160.0]], &g).unwrap();
        assert!(surface.windows(2).all(|s| s[1] <= s[0]));
        let ModShape::Line { heights, .. } = m.shape else { panic!() };
        assert!((heights[0] - (surface[0] - g.depth)).abs() < 1e-3);
    }

    #[test]
    fn a_designed_line_decides_the_heights_of_the_modifier() {
        let base = Heightmap::new(64, 64, 4.0, 10.0);
        let line = [[20.0, 100.0], [200.0, 100.0]];
        let profile = [[20.0, 100.0, 14.0], [110.0, 100.0, 16.0], [200.0, 100.0, 18.0]];
        let m = road_modifier(&base, 1, "r", &line, 6.0, 8.0, &[], &Default::default(), &profile).unwrap();
        let ModShape::Line { heights, .. } = m.shape else { panic!() };
        assert_eq!(heights, vec![14.0, 16.0, 18.0]);
        assert!((height_along(&profile, [65.0, 120.0]) - 15.0).abs() < 1e-3);
    }

    #[test]
    fn embankments_and_cuttings_follow_their_slopes() {
        use crate::world::{RoadGrading, WorldMeta};
        // The ground falls towards the north, across a road running east.
        let mut base = Heightmap::new(128, 128, 4.0, 0.0);
        for j in 0..128 {
            for i in 0..128 {
                base.set(i, j, 200.0 - j as f32 * 4.0 * 0.5);
            }
        }
        let level = base.sample(200.0, 256.0);
        let line = [[40.0, 256.0], [460.0, 256.0]];
        let shaped = |g: RoadGrading| {
            let m = road_modifier(&base, 1, "r", &line, 9.0, 8.0, &[], &g, &[]).unwrap();
            World::from_parts(WorldMeta::new("t", 128, 4.0), base.clone(), crate::terrain::MaskMap::new(64, 64, 0), Vec::new(), None, Default::default(), vec![m])
        };
        let g = RoadGrading::default();
        let w = shaped(g);
        assert!((w.height.sample(200.0, 256.0) - level).abs() < 0.01);
        assert!((w.height.sample(200.0, 260.0) - level).abs() < 0.01, "bed");
        let run = 8.0 - 4.5 - g.shoulder;
        assert!((w.height.sample(200.0, 264.0) - (level - g.fill_slope.to_radians().tan() * run)).abs() < 0.02, "embankment");
        assert!((w.height.sample(200.0, 248.0) - (level + g.cut_slope.to_radians().tan() * run)).abs() < 0.02, "cutting");
        // Far enough away the ground is left as it was.
        assert_eq!(w.height.sample(200.0, 320.0), base.sample(200.0, 320.0));
        let raised = shaped(RoadGrading { raise: 2.0, ..g });
        assert!((raised.height.sample(200.0, 256.0) - level - 2.0).abs() < 0.01);
        // On the uphill side a ditch runs beside the road.
        let ditch = shaped(RoadGrading { ditch_depth: 1.0, ditch_width: 4.0, shoulder: 1.5, ..g });
        assert!((ditch.height.sample(200.0, 248.0) - (level - 1.0)).abs() < 0.02, "ditch");
    }

    #[test]
    fn fences_overlap_and_get_end_objects() {
        use crate::library::FenceGen;
        let mut w = world(10.0);
        let db = crate::model_info::ModelDb::new(std::path::PathBuf::from("."));
        let line = [[100.0, 100.0], [100.0, 140.0]];
        let plain = fence_objects(&mut w, &db, &line, &FenceGen::default()).len();
        let close = fence_objects(&mut w, &db, &line, &FenceGen { spacing: -2.0, ..Default::default() }).len();
        assert!(close > plain, "{close} {plain}");
        let capped = fence_objects(&mut w, &db, &line, &FenceGen { start_model: "a.p3d".into(), end_model: "b.p3d".into(), flip_end: true, ..Default::default() });
        assert_eq!(capped.len(), plain + 2);
        let (first, last) = (capped[capped.len() - 2], capped[capped.len() - 1]);
        assert_eq!([first.x, first.z], line[0]);
        assert_eq!([last.x, last.z], line[1]);
        assert!(((last.yaw - first.yaw).rem_euclid(360.0) - 180.0).abs() < 0.01);
    }

    #[test]
    fn spaced_pieces_go_all_round_a_curve() {
        use crate::library::{FenceGen, LineMode, LineOptions};
        let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
        let db = crate::model_info::ModelDb::new("Z:/none");
        // A circle of radius 50 m, about 314 m round; unknown models are 4 m long.
        let circle: Vec<[f32; 2]> = (0..=48).map(|i| { let a = i as f32 / 48.0 * std::f32::consts::TAU; [128.0 + 50.0 * a.cos(), 128.0 + 50.0 * a.sin()] }).collect();
        for mode in [LineMode::Polyline, LineMode::Bezier] {
            let g = FenceGen { model: "stone.p3d".into(), spacing: 25.0, join_corners: false, line: LineOptions { mode, offset: 0.0 }, ..Default::default() };
            let n = fence_objects(&mut w, &db, &circle, &g).len();
            assert!((10..=12).contains(&n), "{mode:?}: {n}");
        }
    }

    #[test]
    fn a_fence_leaves_room_for_its_wicket_and_gates() {
        use crate::library::FenceGen;
        let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
        let db = crate::model_info::ModelDb::new("Z:/none");
        // Unknown models are 4 m long.
        let line = [[0.0, 50.0], [100.0, 50.0]];
        let plain = fence_objects(&mut w, &db, &line, &FenceGen { model: "wall.p3d".into(), ..Default::default() });
        let wicket = crate::library::FenceOpening { at: 30.0, model: "wicket.p3d".into(), ..Default::default() };
        let gate = crate::library::FenceOpening { at: 70.0, two_leaves: true, left: "gate_l.p3d".into(), right: "gate_r.p3d".into(), ..Default::default() };
        let g = FenceGen { model: "wall.p3d".into(), openings: vec![wicket, gate], ..Default::default() };
        let objects = fence_objects(&mut w, &db, &line, &g);
        let named = |o: &Obj| w.objects.models[o.model as usize].path.clone();
        let (walls, others): (Vec<&Obj>, Vec<&Obj>) = objects.iter().partition(|o| named(o) == "wall.p3d");
        assert_eq!(others.len(), 3, "a wicket and two leaves");
        assert!(walls.len() < plain.len());
        // No wall stands in a gap: the wicket spans 28..32 and the gate 66..74.
        assert!(walls.iter().all(|o| !(28.5..31.5).contains(&o.x) && !(66.5..73.5).contains(&o.x)), "{:?}", walls.iter().map(|o| o.x).collect::<Vec<_>>());
        let at = |name: &str| others.iter().find(|o| named(o) == name).unwrap().x;
        assert!((at("wicket.p3d") - 30.0).abs() < 0.01);
        assert!((at("gate_l.p3d") - 68.0).abs() < 0.01 && (at("gate_r.p3d") - 72.0).abs() < 0.01);
        // A gate one object wide where a road crosses.
        // Leaves as wide as the whole gap still each take their half of it.
        let g = FenceGen { model: "wall.p3d".into(), openings: vec![crate::library::FenceOpening { at: 50.0, two_leaves: true, left: "l.p3d".into(), right: "r.p3d".into(), width: 10.0, ..Default::default() }], ..Default::default() };
        let mut w2 = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
        let objects = fence_objects(&mut w2, &db, &line, &g);
        let leaf = |n: &str| objects.iter().find(|o| w2.objects.models[o.model as usize].path == n).unwrap().x;
        assert!((leaf("l.p3d") - 47.5).abs() < 0.01 && (leaf("r.p3d") - 52.5).abs() < 0.01, "{} {}", leaf("l.p3d"), leaf("r.p3d"));
        let g = FenceGen { model: "wall.p3d".into(), road_gate: Some(crate::library::FenceOpening { model: "gate.p3d".into(), width: 8.0, ..Default::default() }), roads: vec![vec![[40.0, 0.0], [40.0, 100.0]]], ..Default::default() };
        let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
        let objects = fence_objects(&mut w, &db, &line, &g);
        let gates: Vec<&Obj> = objects.iter().filter(|o| w.objects.models[o.model as usize].path == "gate.p3d").collect();
        assert_eq!(gates.len(), 1);
        assert!((gates[0].x - 40.0).abs() < 0.01);
        assert_eq!(line_crossings(&line, &[vec![[40.0, 0.0], [40.0, 100.0]], vec![[90.0, 0.0], [90.0, 10.0]]]), vec![40.0]);
        // On a slope the fence leans with the ground and an upright gate does not.
        let mut hill = World::new(crate::world::WorldMeta::new("S", 64, 4.0), 10.0);
        for (k, v) in hill.base.data.iter_mut().enumerate() { *v = 10.0 + (k % 64) as f32 * 0.8; }
        hill.recompose(None);
        let g = FenceGen { model: "wall.p3d".into(), openings: vec![crate::library::FenceOpening { at: 50.0, model: "gate.p3d".into(), ..Default::default() }], ..Default::default() };
        let objects = fence_objects(&mut hill, &db, &line, &g);
        let tilt = |n: &str| objects.iter().find(|o| hill.objects.models[o.model as usize].path == n).map(|o| o.pitch.abs() + o.roll.abs()).unwrap();
        assert!(tilt("wall.p3d") > 1.0 && tilt("gate.p3d") < 1e-3, "{} {}", tilt("wall.p3d"), tilt("gate.p3d"));
        let g = FenceGen { openings: vec![crate::library::FenceOpening { upright: false, ..g.openings[0].clone() }], ..g };
        let objects = fence_objects(&mut hill, &db, &line, &g);
        assert!(objects.iter().filter(|o| hill.objects.models[o.model as usize].path == "gate.p3d").all(|o| o.pitch.abs() + o.roll.abs() > 1.0));
    }

    #[test]
    fn postboxes_stand_outside_beside_the_gate_and_face_away() {
        use crate::library::{FenceGen, FenceOpening, ObjectSet};
        let db = crate::model_info::ModelDb::new("Z:/none");
        // A 20 m square round (110, 110) with a wicket in the middle of its first side, y = 100.
        let anticlockwise = vec![[100.0, 100.0], [120.0, 100.0], [120.0, 120.0], [100.0, 120.0], [100.0, 100.0]];
        let clockwise: Vec<[f32; 2]> = vec![[120.0, 100.0], [100.0, 100.0], [100.0, 120.0], [120.0, 120.0], [120.0, 100.0]];
        let props = ObjectSet { models: vec![("box.p3d".into(), 1.0)], ..crate::library::gate_objects() };
        let g = FenceGen { model: "wall.p3d".into(), follow_slope: false, gate_objects: props, gate_object_share: 1.0, openings: vec![FenceOpening { at: 10.0, model: "wicket.p3d".into(), ..Default::default() }], ..Default::default() };
        let boxes = |g: &FenceGen, line: &[[f32; 2]]| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let objects = fence_objects(&mut w, &db, line, g);
            objects.into_iter().filter(|o| w.objects.models[o.model as usize].path == "box.p3d").collect::<Vec<_>>()
        };
        for line in [&anticlockwise, &clockwise] {
            let found = boxes(&g, line);
            assert_eq!(found.len(), 1);
            let b = found[0];
            // Outside, below the side, beside the 4 m wicket, its +z turned to the south.
            assert!(b.z < 100.0 && (b.x - 110.0).abs() > 2.0 && (b.x - 110.0).abs() < 4.0, "{b:?}");
            assert!((b.yaw.rem_euclid(360.0) - 180.0).abs() < 0.01, "{}", b.yaw);
        }
        assert!(boxes(&FenceGen { gate_objects_inside: true, ..g.clone() }, &anticlockwise)[0].z > 100.0);
        assert!((boxes(&FenceGen { gate_object_turn: 30.0, ..g.clone() }, &anticlockwise)[0].yaw - 210.0).abs() < 0.01);
        assert!(boxes(&FenceGen { gate_object_share: 0.0, ..g }, &anticlockwise).is_empty());
        // The game's postbox has its door on -x. Facing south it is turned clockwise by 270°,
        // which takes its -x, (-cos, sin) of the turn, to the south.
        let yaw = (180.0 + gate_object_front(r"dz\structures\residential\misc\Misc_PostBox1.p3d")).to_radians();
        let door = [-yaw.cos(), yaw.sin()];
        assert!(door[0].abs() < 1e-5 && (door[1] + 1.0).abs() < 1e-5, "{door:?}");
        // Projects from 0.7.0 get none, with the game's models ready to choose.
        let old: FenceGen = serde_json::from_str(r#"{"model":"wall.p3d"}"#).unwrap();
        assert_eq!((old.gate_object_share, old.gate_objects.models.len()), (0.0, 3));
    }

    #[test]
    fn shorter_pieces_end_a_stretch_instead_of_overlapping() {
        use crate::library::{FenceGen, LineMode, LineOptions};
        use crate::model_info::ModelInfo;
        let db = crate::model_info::ModelDb::new("Z:/none");
        let piece = |l: f32| ModelInfo { known: true, min: [-l * 0.5, 0.0, -0.1], max: [l * 0.5, 2.0, 0.1], ..Default::default() };
        db.put("wall5.p3d", piece(5.0));
        db.put("wall2.p3d", piece(2.0));
        let line = [[0.0, 50.0], [21.0, 50.0]];
        let lay = |g: &FenceGen| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let objects = fence_objects(&mut w, &db, &line, g);
            let mut got: Vec<(String, f32)> = objects.iter().map(|o| (w.objects.models[o.model as usize].path.clone(), o.x)).collect();
            got.sort_by(|a, b| a.1.total_cmp(&b.1));
            got
        };
        // 21 m of 5 m pieces: five squeezed together, or three whole ones and three of 2 m.
        let g = FenceGen { model: "wall5.p3d".into(), follow_slope: false, ..Default::default() };
        assert_eq!(lay(&g).len(), 5);
        let g = FenceGen { fill_with_shorter: true, short_piece: "wall2.p3d".into(), ..g };
        let got = lay(&g);
        let names: Vec<&str> = got.iter().map(|m| m.0.as_str()).collect();
        assert_eq!(names, ["wall5.p3d", "wall5.p3d", "wall5.p3d", "wall2.p3d", "wall2.p3d", "wall2.p3d"]);
        // End to end, without overlapping: middles at 2.5, 7.5, 12.5, 16, 18 and 20.
        let middles: Vec<f32> = got.iter().map(|m| (m.1 * 10.0).round() / 10.0).collect();
        assert_eq!(middles, [2.5, 7.5, 12.5, 16.0, 18.0, 20.0]);
        // Along a curve the last stretch takes the shorter pieces too.
        let g = FenceGen { join_corners: false, line: LineOptions { mode: LineMode::Polyline, offset: 0.0 }, ..g };
        let got = lay(&g);
        assert_eq!(got.iter().filter(|m| m.0 == "wall2.p3d").count(), 3, "{got:?}");
        // Without a piece that fits, the stretch is laid as before.
        let g = FenceGen { short_piece: String::new(), ..g };
        assert!(lay(&g).iter().all(|m| m.0 == "wall5.p3d"));
    }

    #[test]
    fn neighbouring_plots_share_one_fence() {
        use crate::library::FenceGen;
        let db = crate::model_info::ModelDb::new("Z:/none");
        // Two 20 m plots side by side, both drawn the same way round, so the border they share
        // runs one way in the first and the other way in the second; and a fence that only
        // crosses one of them.
        let left = vec![[100.0, 100.0], [120.0, 100.0], [120.0, 120.0], [100.0, 120.0], [100.0, 100.0]];
        let right = vec![[120.0, 100.0], [140.0, 100.0], [140.0, 120.0], [120.0, 120.0], [120.0, 100.0]];
        assert_eq!(shared_ranges(&right, &[left.clone()], 1.5).iter().map(|r| (r.0.round(), r.1.round())).collect::<Vec<_>>(), vec![(60.0, 80.0)]);
        let across = vec![[110.0, 90.0], [110.0, 130.0]];
        assert!(shared_ranges(&across, &[left.clone()], 1.5).is_empty());
        // Pieces whose middle lies on the shared border at x = 120.
        let lay = |g: &FenceGen| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let objects = fences_along(&mut w, &db, &[left.clone(), right.clone()], g);
            (objects.len(), objects.iter().filter(|o| (o.x - 120.0).abs() < 0.5).count())
        };
        let g = FenceGen { model: "wall.p3d".into(), follow_slope: false, ..Default::default() };
        let (one, on_border) = lay(&g);
        assert_eq!(on_border, 5, "the first plot's pieces only");
        let (two, on_border) = lay(&FenceGen { one_fence_on_shared_borders: false, ..g });
        assert_eq!((two - one, on_border), (5, 10));
        // Projects from 0.7.0 lay one fence on shared borders when run again.
        let old: FenceGen = serde_json::from_str(r#"{"model":"wall.p3d"}"#).unwrap();
        assert!(old.one_fence_on_shared_borders);
    }

    #[test]
    fn gaps_stay_empty_and_damaged_stretches_take_the_damaged_pieces() {
        use crate::library::{FenceGen, FenceOpening, OpeningKind};
        let db = crate::model_info::ModelDb::new("Z:/none");
        // Unknown models are 4 m long, so 25 pieces fill the line, their middles at 2, 6, 10...
        let line = [[0.0, 50.0], [100.0, 50.0]];
        let opening = |kind, at, width| FenceOpening { kind, at, width, ..Default::default() };
        let lay = |db: &crate::model_info::ModelDb, g: &FenceGen| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let objects = fence_objects(&mut w, db, &line, g);
            objects.iter().map(|o| (w.objects.models[o.model as usize].path.clone(), o.x)).collect::<Vec<_>>()
        };
        // An 8 m gap at 30 m and a gap one piece wide at 70 m stay empty.
        let g = FenceGen { model: "wall.p3d".into(), openings: vec![opening(OpeningKind::Gap, 30.0, 8.0), opening(OpeningKind::Gap, 70.0, 0.0)], ..Default::default() };
        let laid = lay(&db, &g);
        assert!(laid.iter().all(|(m, x)| m == "wall.p3d" && !(26.5..33.5).contains(x) && !(68.5..71.5).contains(x)), "{laid:?}");
        // The preset's damaged piece, which it never lays by chance, fills a 12 m stretch at 50 m
        // (the pieces at 46, 50 and 54 m) and the one piece nearest to 10 m.
        let preset = vec![(r"dz\walls\Wall_Fen3_4.p3d".to_string(), 1.0), (r"dz\walls\Wall_Fen3_D.p3d".to_string(), 0.0)];
        let plain = FenceGen { resolved: preset.clone(), ..Default::default() };
        let broken = |m: &(String, f32)| m.0.ends_with("_d.p3d");
        assert!(!lay(&db, &plain).iter().any(broken));
        let g = FenceGen { openings: vec![opening(OpeningKind::Damaged, 50.0, 12.0), opening(OpeningKind::Damaged, 10.0, 0.0)], ..plain.clone() };
        let laid = lay(&db, &g);
        assert_eq!(laid.len(), 25);
        let mut at: Vec<f32> = laid.iter().filter(|m| broken(m)).map(|m| m.1.round()).collect();
        at.sort_by(f32::total_cmp);
        assert_eq!(at, vec![10.0, 46.0, 50.0, 54.0]);
        // A model chosen by hand comes first.
        let g = FenceGen { openings: vec![FenceOpening { damaged_model: "broken.p3d".into(), ..opening(OpeningKind::Damaged, 50.0, 12.0) }], ..plain };
        assert_eq!(lay(&db, &g).iter().filter(|m| m.0 == "broken.p3d").count(), 3);
        // Without damaged pieces in the preset, the damaged copy on the work drive.
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(root.path().join("dz/w")).unwrap();
        for f in ["Wall_X_5.p3d", "Wall_X_5_D.p3d"] {
            std::fs::write(root.path().join("dz/w").join(f), b"").unwrap();
        }
        let drive = crate::model_info::ModelDb::new(root.path());
        let g = FenceGen { model: r"dz\w\wall_x_5.p3d".into(), openings: vec![opening(OpeningKind::Damaged, 50.0, 0.0)], ..Default::default() };
        let laid = lay(&drive, &g);
        assert_eq!(laid.iter().filter(|m| broken(m)).count(), 1, "{laid:?}");
    }

    #[test]
    fn a_turned_gate_leaves_no_hole_and_each_leaf_turns_on_its_own() {
        use crate::library::{FenceGen, FenceOpening};
        let db = crate::model_info::ModelDb::new("Z:/none");
        let line = [[0.0, 50.0], [100.0, 50.0]];
        let run = |o: FenceOpening| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let objects = fence_objects(&mut w, &db, &line, &FenceGen { model: "wall.p3d".into(), openings: vec![o], ..Default::default() });
            let paths: Vec<String> = objects.iter().map(|o| w.objects.models[o.model as usize].path.clone()).collect();
            (objects, paths)
        };
        let gate = |turn: f32, turn_right: f32| FenceOpening { at: 50.0, two_leaves: true, left: "l.p3d".into(), right: "r.p3d".into(), turn, turn_right, ..Default::default() };
        // Shut, the leaves fill 46..54; the wall stops there.
        let (shut, shut_names) = run(gate(0.0, 0.0));
        let walls = |objects: &[Obj], names: &[String]| objects.iter().zip(names).filter(|(_, n)| *n == "wall.p3d").map(|(o, _)| o.x).collect::<Vec<f32>>();
        assert!(walls(&shut, &shut_names).iter().all(|x| !(46.5..53.5).contains(x)));
        // Turned a quarter, they take hardly any of the line and the wall closes up to them.
        let (open, names) = run(gate(90.0, 90.0));
        let near_middle = walls(&open, &names).iter().filter(|x| (46.0..54.0).contains(*x)).count();
        assert!(near_middle >= 1, "the fence closes the gap");
        let gap = |objects: &[Obj], names: &[String]| {
            let mut xs = walls(objects, names);
            xs.sort_by(f32::total_cmp);
            xs.windows(2).map(|p| p[1] - p[0]).fold(0.0f32, f32::max)
        };
        assert!(gap(&open, &names) < gap(&shut, &shut_names) - 3.0, "{} {}", gap(&open, &names), gap(&shut, &shut_names));
        // One leaf turned, the other not: only that one changes its yaw.
        let (one, names) = run(gate(0.0, 180.0));
        let yaw = |n: &str| one.iter().zip(&names).find(|(_, p)| *p == n).unwrap().0.yaw;
        let (shut_one, names2) = run(gate(0.0, 0.0));
        let yaw0 = |n: &str| shut_one.iter().zip(&names2).find(|(_, p)| *p == n).unwrap().0.yaw;
        assert!((yaw("l.p3d") - yaw0("l.p3d")).abs() < 1e-3);
        assert!((yaw("r.p3d") - yaw0("r.p3d") - 180.0).abs() < 1e-3);
        // A turn of 180° keeps the leaf where it stood: it swings about its own middle.
        let x = |objects: &[Obj], names: &[String], n: &str| objects.iter().zip(names).find(|(_, p)| *p == n).unwrap().0.x;
        assert!((x(&one, &names, "r.p3d") - x(&shut_one, &names2, "r.p3d")).abs() < 0.01);
        // The old yes or no of "turn by 180°" still does that.
        let (old, names3) = run(FenceOpening { flip: true, ..gate(0.0, 0.0) });
        assert!((old.iter().zip(&names3).find(|(_, p)| *p == "l.p3d").unwrap().0.yaw - yaw0("l.p3d") - 180.0).abs() < 1e-3);
    }

    #[test]
    fn end_objects_can_stand_inside_the_line() {
        use crate::library::FenceGen;
        let db = crate::model_info::ModelDb::new("Z:/none");
        let line = [[0.0, 50.0], [100.0, 50.0]];
        let make = |inside: bool| {
            let mut w = World::new(crate::world::WorldMeta::new("F", 64, 4.0), 10.0);
            let g = FenceGen { model: "wall.p3d".into(), start_model: "post.p3d".into(), end_model: "post.p3d".into(), ends_inside: inside, ..Default::default() };
            let objects = fence_objects(&mut w, &db, &line, &g);
            let posts: Vec<f32> = objects.iter().filter(|o| w.objects.models[o.model as usize].path == "post.p3d").map(|o| o.x).collect();
            let walls = objects.iter().filter(|o| w.objects.models[o.model as usize].path == "wall.p3d").count();
            (posts, walls)
        };
        // On the end, the post stands in the line's end point, half of it beyond.
        let (on, walls_on) = make(false);
        assert!(on.contains(&0.0) && on.contains(&100.0), "{on:?}");
        // Inside, a 4 m post covers 0..4 and 96..100, and the wall runs between them.
        let (inside, walls_in) = make(true);
        assert!(inside.iter().any(|x| (x - 2.0).abs() < 0.01) && inside.iter().any(|x| (x - 98.0).abs() < 0.01), "{inside:?}");
        assert!(walls_in < walls_on, "{walls_in} {walls_on}");
    }

    #[test]
    fn a_bridge_keeps_the_ground_under_it_and_ramps_the_road() {
        let h = Heightmap::new(64, 64, 8.0, 20.0);
        let line = [[0.0, 100.0], [100.0, 100.0], [200.0, 100.0], [300.0, 100.0]];
        let deck = crate::world::BridgeDeck { from: [100.0, 100.0], to: [200.0, 100.0], height: 26.0, free: false };
        let m = road_modifier(&h, 1, "r", &line, 9.0, 8.0, &[deck], &crate::world::RoadGrading::default(), &[]).unwrap();
        let ModShape::Line { points, heights, gaps, .. } = m.shape else { panic!() };
        assert!(!gaps.is_empty());
        let at = |x: f32| heights[points.iter().position(|p| (p[0] - x).abs() < 0.1).unwrap()];
        assert!((at(100.0) - 26.0).abs() < 0.2 && (at(200.0) - 26.0).abs() < 0.2);
        assert!(at(300.0) < 24.0);
    }

    #[test]
    fn simplified_lines_keep_ends_and_corners() {
        let line = [[0.0, 0.0], [10.0, 0.05], [20.0, 0.0], [20.0, 10.0], [20.05, 20.0]];
        assert_eq!(simplify_line(&line, 1.0), vec![[0.0, 0.0], [20.0, 0.0], [20.05, 20.0]]);
    }

    /// Road types are written back to a copy of a real project.
    #[test]
    fn real_road_types_are_written_to_a_project() {
        use dayz_road_tool::{geometry::Library, tv4p};
        let base = Path::new("P:/BalticrusSource/TerrainBuilder/balticrus.tv4p");
        if !base.exists() || std::env::var("DZ_SLOW_TESTS").is_err() { return; }
        let d = tempfile::tempdir().unwrap();
        let out = d.path().join("edited.tv4p");
        let parts = Path::new("P:/dz/structures/roads/parts");
        let (catalog, _) = tv4p::catalog(base, &mut Library::new(parts.to_path_buf())).unwrap();
        let first = catalog.iter().find(|c| c.family == "asf2" && c.category == 3).unwrap();
        let mut paths: Vec<String> = catalog.iter().filter(|c| c.road_type_index == first.road_type_index && c.category == 3).map(|c| c.path.clone()).collect();
        let dropped = paths.remove(0);
        tv4p::write_definitions(base, &out, &[tv4p::DefinitionEdit { road_type_index: first.road_type_index, category: 3, paths: paths.clone() }]).unwrap();
        let (edited, _) = tv4p::catalog(&out, &mut Library::new(parts.to_path_buf())).unwrap();
        assert_eq!(edited.len(), catalog.len() - 1);
        assert!(!edited.iter().any(|c| c.path == dropped));
        // Road records stay readable.
        let project = tv4p::load(&out, &mut Library::new(parts.to_path_buf())).unwrap();
        assert!(!project.roads.is_empty());
    }


    /// A road runs onto a bridge and off it with no end pieces at the deck, and the ground
    /// graded under it meets the deck at its height on both banks, when P: is mounted.
    #[test]
    fn a_bridged_road_runs_onto_its_deck() {
        let parts = Path::new("P:/dz/structures/roads/parts");
        if !parts.exists() { return; }
        let catalog = road_catalog(parts).unwrap();
        let mut w = World::new(crate::world::WorldMeta::new("B", 512, 2.0), 100.0);
        // A gorge, with the far bank 3 m higher than the near one.
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                let (x, c) = (i as f32 * w.base.cell, w.base.cols);
                if (480.0..540.0).contains(&x) { w.base.data[j * c + i] = 88.0; } else if x > 540.0 { w.base.data[j * c + i] = 103.0; }
            }
        }
        w.recompose(None);
        let db = crate::model_info::ModelDb::new("P:/");
        let base = w.clone();
        // As chosen: by the road's width between the banks, or a metal bridge raised 4 m, or one at a fixed height.
        let metal = r"dz\structures\roads\Bridges\Bridge_Metal_25.p3d".to_string();
        for (model, fixed, height, raise) in [(String::new(), false, 0.0, 0.0), (metal.clone(), false, 0.0, 4.0), (metal, true, 106.0, 0.0)] {
        let mut w = base.clone();
        let settings = dayz_road_tool::document::RoutingSettings { bridge_model: model.clone(), deck_fixed: fixed, deck_height: height, deck_raise: raise, ..Default::default() };
        let req = RouteRequest { family: "asf2".into(), points: vec![[200.0, 500.0], [800.0, 500.0]], terrain_route: false, settings, forbidden: vec![], roads: vec![], start: None, laid: vec![], decks: Vec::new(), ..Default::default() };
        let r = build_route(&mut w, &db, &req, &catalog, &Job::default()).unwrap();
        let d = r.decks[0];
        let bridges: Vec<&str> = r.objects.iter().map(|o| w.objects.models[o.model as usize].path.as_str()).filter(|p| p.contains("bridges")).collect();
        let want = if model.is_empty() { "bridge_stone_25" } else { "bridge_metal_25" };
        assert!(!bridges.is_empty() && bridges.iter().all(|p| p.to_ascii_lowercase().contains(want)), "{bridges:?}");
        if fixed { assert_eq!(d.height, 106.0); } else if raise > 0.0 { assert!((d.height - 105.5).abs() < 0.01, "{d:?}"); }
        // The deck of the first span starts where the road ends, and that of the last ends
        // where it goes on, at the deck's height: the objects stand at the models' own origins.
        let kit = dayz_road_tool::rails::BridgeKit::for_road_model(parts, "asf2", &catalog, &model).unwrap();
        let spans: Vec<&Obj> = r.objects.iter().filter(|o| w.objects.models[o.model as usize].path.contains("bridges")).collect();
        let at = |o: &Obj, q: [f64; 2]| {
            let c = db.get(&w.objects.models[o.model as usize].path).center;
            let m = crate::objects::rotation(o.yaw, 0.0, 0.0, 1.0);
            let (x, z) = (q[0] as f32 + c[0], q[1] as f32 + c[2]);
            ([o.x + m[0][0] * x + m[2][0] * z, o.z + m[0][2] * x + m[2][2] * z], o.elevation + c[1] + kit.deck as f32)
        };
        for (o, q, end) in [(spans[0], kit.start, d.from), (*spans.last().unwrap(), kit.end, d.to)] {
            let (p, h) = at(o, q);
            assert!((p[0] - end[0]).hypot(p[1] - end[1]) < 0.05 && (h - d.height - BRIDGE_LIFT).abs() < 0.02, "deck end {p:?} at {h}, road at {end:?} and {}", d.height);
        }
        let caps: Vec<f32> = r.objects.iter().filter(|o| w.objects.models[o.model as usize].path.contains("konec")).map(|o| o.x).collect();
        assert!(caps.iter().all(|x| (x - d.from[0]).abs() > 20.0 && (x - d.to[0]).abs() > 20.0), "end pieces at the bridge: {caps:?} {d:?}");
        w.modifiers.push(road_modifier(&w.base, 1, "r", &r.centerline, 8.0, 6.0, &r.decks, &Default::default(), &r.profile).unwrap());
        w.recompose(None);
        for (end, out) in [(d.from, -1.0f32), (d.to, 1.0)] {
            for k in [0.0f32, 1.0, 2.0] {
                let h = w.height.sample(end[0] + out * k, end[1]);
                assert!((h - d.height).abs() < 0.15, "{k} m off the deck end {end:?}: {h} for a deck at {}", d.height);
            }
        }
        }
    }

    /// A road drawn straight across a gorge gets a bridge, with or without earthworks, when P: is mounted.
    #[test]
    fn a_straight_road_bridges_a_gorge() {
        let parts = Path::new("P:/dz/structures/roads/parts");
        if !parts.exists() { return; }
        let catalog = road_catalog(parts).unwrap();
        let Some(family) = dayz_road_tool::rails::BridgeKit::for_road(parts, "asf2", &catalog).map(|_| "asf2".to_string()).or_else(|| road_families(&catalog).into_iter().find(|f| dayz_road_tool::rails::BridgeKit::for_road(parts, f, &catalog).is_some())) else { return };
        let mut w = World::new(crate::world::WorldMeta::new("B", 128, 8.0), 100.0);
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                let x = i as f32 * w.base.cell;
                if (480.0..540.0).contains(&x) { let c = w.base.cols; w.base.data[j * c + i] = 88.0; }
            }
        }
        w.recompose(None);
        for (cut, fill) in [(0.0, 0.0), (5.0, 6.0)] {
            let settings = dayz_road_tool::document::RoutingSettings { max_cut: cut, max_fill: fill, ..Default::default() };
            let req = RouteRequest { family: family.clone(), points: vec![[200.0, 500.0], [800.0, 500.0]], terrain_route: false, settings, forbidden: vec![], roads: vec![], start: None, laid: vec![], decks: Vec::new(), ..Default::default() };
            let r = build_route(&mut w, &crate::model_info::ModelDb::new("Z:/none"), &req, &catalog, &Job::default()).unwrap();
            assert!(!r.decks.is_empty(), "no bridge with cut {cut} and fill {fill}");
            let d = r.decks[0];
            assert!(d.from[0] < 482.0 && d.to[0] > 538.0 && d.height > 95.0, "{d:?}");
        }
    }

    /// A shallow river laid as water models gets a bridge, not an embankment through it,
    /// when P: is mounted.
    #[test]
    fn models_on_the_work_drive_are_named_from_its_root() {
        let bridge = r"dz\structures\roads\bridges\bridge_stone_25.p3d";
        assert_eq!(under_folder(&format!(r"c:\my games\work\{bridge}"), "C:/My Games/Work/"), Some(bridge));
        assert_eq!(under_folder(&format!(r"p:\{bridge}"), r"P:\"), Some(bridge));
        assert_eq!(under_folder(&format!(r"c:\my games\workshop\{bridge}"), r"C:\My Games\Work"), None);
        assert_eq!(road_model_path(&format!(r"P:\{bridge}"), "parts"), bridge);
    }

    #[test]
    fn a_straight_road_bridges_a_river() {
        let parts = Path::new("P:/dz/structures/roads/parts");
        if !parts.exists() || !Path::new("P:/dz/water/streams/river_24_24.p3d").exists() { return; }
        let catalog = road_catalog(parts).unwrap();
        let Some(family) = dayz_road_tool::rails::BridgeKit::for_road(parts, "asf2", &catalog).map(|_| "asf2".to_string()).or_else(|| road_families(&catalog).into_iter().find(|f| dayz_road_tool::rails::BridgeKit::for_road(parts, f, &catalog).is_some())) else { return };
        let mut w = World::new(crate::world::WorldMeta::new("R", 128, 8.0), 100.0);
        // A bed a metre and a half deep and 24 m wide, running north to south at x = 500.
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                let x = i as f32 * w.base.cell;
                if (488.0..512.0).contains(&x) { let c = w.base.cols; w.base.data[j * c + i] = 98.5; }
            }
        }
        w.recompose(None);
        let db = crate::model_info::ModelDb::new("P:/");
        let m = w.objects.intern(r"dz\water\streams\river_24_24.p3d");
        for z in [476.0, 500.0, 524.0] {
            w.objects.insert(Obj { x: 500.0, z, elevation: 99.4, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: crate::objects::FLAG_ABSOLUTE });
        }
        let inland = InlandWater::of(&w, &db);
        assert!(inland.contains(500.0, 500.0) && !inland.contains(530.0, 500.0));
        // The polygon is the same rectangle.
        let poly = &inland.polygons()[1];
        assert!(poly.iter().all(|p| (p[0] - 500.0).abs() <= 12.01 && (p[1] - 500.0).abs() <= 12.01), "{poly:?}");
        let req = RouteRequest { family, points: vec![[200.0, 500.0], [800.0, 500.0]], terrain_route: false, settings: Default::default(), forbidden: vec![], roads: vec![], start: None, laid: vec![], decks: Vec::new(), ..Default::default() };
        let r = build_route(&mut w, &db, &req, &catalog, &Job::default()).unwrap();
        assert!(!r.decks.is_empty(), "no bridge over the river");
        // The deck runs between the road on either bank, which meets it to within the fitting
        // tolerance of where the bridge sets off and lands.
        let d = r.decks[0];
        assert!(d.from[0] < 489.0 && d.to[0] > 509.0 && d.to[0] - d.from[0] >= 24.0, "{d:?}");
    }

    /// A road goes on from either open end: the new pieces join the old ones in one chain,
    /// with an end piece only at the new end, when P: is mounted.
    #[test]
    fn a_road_goes_on_from_either_end_without_refitting() {
        use dayz_road_tool::roads::{endpoint, flip, is_cap, startpoint};
        let parts = Path::new("P:/dz/structures/roads/parts");
        if !parts.exists() { return; }
        let catalog = road_catalog(parts).unwrap();
        let family = if road_families(&catalog).iter().any(|f| f == "asf2") { "asf2".to_string() } else { road_families(&catalog)[0].clone() };
        let mut w = World::new(crate::world::WorldMeta::new("E", 128, 8.0), 100.0);
        let db = crate::model_info::ModelDb::new("Z:/none");
        let req = |points: Vec<[f32; 2]>, start| RouteRequest { family: family.clone(), points, terrain_route: false, settings: Default::default(), forbidden: vec![], roads: vec![], start, laid: vec![], decks: Vec::new(), ..Default::default() };
        let first = build_route(&mut w, &db, &req(vec![[300.0, 500.0], [500.0, 500.0]], None), &catalog, &Job::default()).unwrap();
        assert!(is_cap(first.parts.last().unwrap(), &catalog) && is_cap(&first.parts[0], &catalog));
        let joined = |chain: &[dayz_road_tool::roads::PlacedPart]| {
            for k in 0..chain.len() - 1 {
                let (out, next) = (endpoint(&chain[..=k], &catalog).unwrap(), startpoint(&chain[k + 1..], &catalog).unwrap());
                let gap = (out.p[0] - next.p[0]).hypot(out.p[1] - next.p[1]);
                let facing = out.outward[0] * next.outward[0] + out.outward[1] * next.outward[1];
                assert!(gap < 0.05 && facing < -0.999, "joint {k}: gap {gap} facing {facing}");
            }
        };
        // On from the end.
        let mut kept = first.parts.clone();
        kept.pop();
        let port = endpoint(&kept, &catalog).unwrap();
        let more = build_route(&mut w, &db, &req(vec![[port.p[0] as f32, port.p[1] as f32], [700.0, 540.0]], Some(port)), &catalog, &Job::default()).unwrap();
        assert!(!is_cap(&more.parts[0], &catalog) && is_cap(more.parts.last().unwrap(), &catalog));
        let chain: Vec<_> = kept.iter().cloned().chain(more.parts.iter().cloned()).collect();
        joined(&chain);
        // On from the start.
        let kept: Vec<_> = chain[1..].to_vec();
        let port = startpoint(&kept, &catalog).unwrap();
        let before = build_route(&mut w, &db, &req(vec![[port.p[0] as f32, port.p[1] as f32], [100.0, 460.0]], Some(port)), &catalog, &Job::default()).unwrap();
        let chain: Vec<_> = flip(&before.parts).into_iter().chain(kept).collect();
        joined(&chain);
        assert!(is_cap(&chain[0], &catalog) && is_cap(chain.last().unwrap(), &catalog));
        assert_eq!(chain.iter().filter(|p| is_cap(p, &catalog)).count(), 2, "end pieces only at the two ends");
    }

    /// A road searched across a real terrain, when P: is mounted.
    #[test]
    fn real_road_is_routed_on_terrain() {
        let parts = Path::new("P:/dz/structures/roads/parts");
        let asc = Path::new("P:/BalticrusSource/heightmaps/mapa_wysokosci_mahauu.asc");
        if !parts.exists() || !asc.exists() || std::env::var("DZ_SLOW_TESTS").is_err() { return; }
        let catalog = road_catalog_from_project(Path::new("P:/BalticrusSource/TerrainBuilder/balticrus.tv4p"), parts).unwrap();
        let g = crate::import::read_asc(asc).unwrap();
        let meta = crate::world::WorldMeta::new("R", g.map.cols as u32, g.map.cell);
        let mut w = World::new(meta, 0.0);
        w.base = g.map;
        w.recompose(None);
        let t0 = std::time::Instant::now();
        let mut req = RouteRequest { family: "asf2".into(), points: vec![[2200.0, 6500.0], [2500.0, 6300.0]], terrain_route: true, settings: Default::default(), forbidden: vec![], roads: vec![], start: None, laid: vec![], decks: Vec::new(), ..Default::default() };
        let r = build_route(&mut w, &crate::model_info::ModelDb::new("Z:/none"), &req, &catalog, &Job::default()).unwrap();
        println!("catalog {} parts {} in {:?}, line {}", catalog.len(), r.objects.len(), t0.elapsed(), r.centerline.len());
        assert!(!r.objects.is_empty());
        // A track over the same ground is laid on it piece by piece.
        let rails = rail_catalog();
        assert!(!rails.is_empty());
        req.family = "Rail_TrackE".into();
        req.settings = dayz_road_tool::document::RoutingSettings::rail();
        let t = build_route(&mut w, &crate::model_info::ModelDb::new("Z:/none"), &req, &rails, &Job::default()).unwrap();
        println!("track pieces {} max elevation {:?}", t.objects.len(), t.objects.iter().map(|o| o.elevation.abs()).fold(0.0f32, f32::max));
        assert!(!t.objects.is_empty());
        assert!(t.objects.iter().any(|o| w.objects.models[o.model as usize].path.contains("\\rail\\tracks\\")), "{:?}", w.objects.models[t.objects[0].model as usize].path);
    }
    use crate::world::WorldMeta;

    fn world(h: f32) -> World {
        World::new(WorldMeta::new("Gen", 256, 8.0), h)
    }

    #[test]
    fn every_terrain_kind_is_finite_and_varied() {
        for kind in TerrainKind::ALL {
            let mut h = Heightmap::new(128, 128, 16.0, 0.0);
            generate_terrain(&mut h, &TerrainParams { kind, ..Default::default() }, &Job::default());
            assert!(h.data.iter().all(|v| v.is_finite()), "{kind:?}");
            let (a, b) = h.min_max();
            assert!(b - a > 1.0, "{kind:?} is flat");
        }
    }
    #[test]
    fn a_shape_keeps_the_generator_inside_and_fades_at_its_edge() {
        use crate::shapes::{MapShape, PolygonIndex, ShapeKind, ShapeLayer};
        let original = Heightmap::new(128, 128, 10.0, 50.0);
        let mut result = original.clone();
        let frame = [300.0, 300.0, 900.0, 900.0];
        generate_terrain_in(&mut result, &TerrainParams { kind: TerrainKind::Mountains, base: 400.0, ..Default::default() }, Some(frame), &Job::default());
        assert_eq!(result.at(5, 5), 50.0, "nothing is generated outside the frame");
        let square = MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[300.0, 300.0], [900.0, 300.0], [900.0, 900.0], [300.0, 900.0]], attributes: Vec::new() };
        let area = PolygonIndex::new(&ShapeLayer { name: String::new(), visible: true, shapes: vec![square] });
        blend_in_area(&original, &mut result, &area, 100.0);
        assert_eq!(result.at(20, 20), 50.0, "outside the shape the terrain stays");
        assert!(result.at(60, 60) > 200.0, "in the middle the mountains stand: {}", result.at(60, 60));
        // Just inside the edge the result is still close to what was there.
        assert!((result.at(31, 60) - 50.0).abs() < (result.at(60, 60) - 50.0) * 0.2, "{}", result.at(31, 60));
    }

    #[test]
    fn island_is_surrounded_by_sea() {
        let mut h = Heightmap::new(256, 256, 16.0, 0.0);
        generate_terrain(&mut h, &TerrainParams { kind: TerrainKind::Island, ..Default::default() }, &Job::default());
        assert!(h.at(0, 0) < 0.0 && h.at(255, 255) < 0.0);
        assert!(h.at(128, 128) > 10.0);
    }
    #[test]
    fn many_droplets_do_not_dig_a_pit_at_the_edge() {
        // A coarse grid with far more droplets than cells, the ground falling to the south edge.
        let n = Perlin::new(5);
        let mut h = Heightmap::new(128, 128, 32.0, 0.0);
        for j in 0..128 {
            for i in 0..128 {
                h.set(i, j, 30.0 + j as f32 * 2.0 + n.fbm(i as f32 / 20.0, j as f32 / 20.0, 4, 0.5, 2.0) * 40.0);
            }
        }
        let low = h.min_max().0;
        hydraulic_erosion(&mut h, &ErosionParams { droplets: 400_000, ..Default::default() }, &Job::default());
        assert!(h.min_max().0 > low - 5.0, "from {low} to {}", h.min_max().0);
    }

    #[test]
    fn erosion_changes_terrain_without_nans() {
        let mut h = Heightmap::new(128, 128, 8.0, 0.0);
        generate_terrain(&mut h, &TerrainParams::default(), &Job::default());
        let before = h.data.clone();
        hydraulic_erosion(&mut h, &ErosionParams { droplets: 4000, ..Default::default() }, &Job::default());
        thermal_erosion(&mut h, 3, 35.0, &Job::default());
        assert!(h.data.iter().all(|v| v.is_finite()));
        assert_ne!(before, h.data);
    }
    #[test]
    fn rivers_lower_the_ground_along_their_line() {
        let mut h = Heightmap::new(256, 256, 8.0, 0.0);
        generate_terrain(&mut h, &TerrainParams { kind: TerrainKind::Mountains, ..Default::default() }, &Job::default());
        let before = h.clone();
        let lines = carve_rivers(&mut h, 2, 8.0, 3.0, 5);
        assert!(!lines.is_empty());
        let p = lines[0].points[lines[0].points.len() / 2];
        assert!(h.sample(p[0], p[1]) < before.sample(p[0], p[1]));
    }
    #[test]
    fn auto_paint_follows_slope_and_height_rules() {
        let mut w = world(100.0);
        for j in 0..256 { for i in 128..256 { w.base.set(i, j, 100.0 + (i - 128) as f32 * 8.0); } }
        w.recompose(None);
        let rules = vec![
            PaintRule { layer: 1, min_height: -100.0, ..Default::default() },
            PaintRule { layer: 6, min_height: -100.0, min_slope: 30.0, ..Default::default() },
        ];
        let out = auto_paint(&w, &rules, 1, None, &Default::default(), &Job::default());
        let px = w.mask.width;
        assert_eq!(out[px * px / 2 + px / 4], 1);
        assert_eq!(out[px * px / 2 + px * 3 / 4], 6);
    }
    #[test]
    fn line_objects_are_spaced_and_follow_heading() {
        let mut w = world(10.0);
        let rule = LineRule { model: "dz\\fence.p3d".into(), spacing: 5.0, offset: 0.0, jitter: 0.0, yaw_offset: 0.0, follow_slope: false };
        let o = along_line(&mut w, &[[100.0, 100.0], [100.0, 150.0], [150.0, 150.0]], &rule, 1);
        assert_eq!(o.len(), 21);
        assert!(o[0].yaw.abs() < 1e-3);
        assert!((o[20].yaw - 90.0).abs() < 1e-3);
    }
    #[test]
    fn settlement_avoids_overlap() {
        let mut w = world(10.0);
        let db = crate::model_info::ModelDb::new("Z:/none");
        let rule = SettlementRule { buildings: vec!["dz\\h.p3d".into()], radius: 300.0, fence_share: 0.0, ..Default::default() };
        let s = settlement(&mut w, &db, 1000.0, 1000.0, &rule).unwrap();
        assert!(s.objects.len() >= 8);
        for (i, a) in s.objects.iter().enumerate() {
            for b in &s.objects[i + 1..] {
                assert!((a.x - b.x).hypot(a.z - b.z) > 8.0);
            }
        }
        assert_eq!(s.yards.len(), s.objects.len());
    }
    #[test]
    fn settlement_fences_its_plots() {
        let mut w = world(10.0);
        let db = crate::model_info::ModelDb::new("Z:/none");
        let rule = SettlementRule { buildings: vec!["dz\\h.p3d".into()], radius: 300.0, fence_share: 1.0, ..Default::default() };
        let s = settlement(&mut w, &db, 1000.0, 1000.0, &rule).unwrap();
        let houses = s.yards.len();
        assert!(houses >= 8);
        // Three sides of every plot, in pieces.
        assert!(s.objects.len() > houses * 3, "{} objects for {houses} houses", s.objects.len());
    }
    #[test]
    fn grading_evens_out_a_bump_under_the_line() {
        let mut h = Heightmap::new(128, 128, 8.0, 50.0);
        h.set(50, 50, 80.0);
        let line: Vec<[f32; 2]> = (0..40).map(|k| [300.0 + k as f32 * 5.0, 400.0]).collect();
        grade_along(&mut h, &line, 12.0, 8.0).unwrap();
        assert!(h.at(50, 50) < 62.0, "{}", h.at(50, 50));
    }
    #[test]
    fn slope_angles_are_zero_on_flat_ground() {
        let h = Heightmap::new(16, 16, 8.0, 5.0);
        assert_eq!(slope_angles(&h, 40.0, 40.0, 30.0), (0.0, 0.0));
    }
    #[test]
    fn slope_angles_match_steep_normal_for_any_yaw() {
        let mut h = Heightmap::new(16, 16, 4.0, 0.0);
        for z in 0..16 {
            for x in 0..16 {
                h.set(x, z, x as f32 * 4.0); // 45-degree slope
            }
        }
        let n = h.normal(32.0, 32.0);
        for yaw in [0.0, 35.0, 45.0, 90.0, 137.0, 210.0, 315.0] {
            let (pitch, roll) = slope_angles(&h, 32.0, 32.0, yaw);
            let up = crate::objects::rotation(yaw, pitch, roll, 1.0)[1];
            let err = (up[0] - n[0]).hypot(up[1] - n[1]).hypot(up[2] - n[2]);
            assert!(err < 1e-4, "yaw={yaw} up={up:?} n={n:?} err={err}");
        }
    }
    /// Real road parts when P: is mounted.
    #[test]
    fn road_catalog_fits_a_real_family() {
        let folder = Path::new("P:/dz/structures/roads/parts");
        if !folder.exists() { return; }
        let cat = road_catalog(folder).unwrap();
        let fam = road_families(&cat);
        assert!(fam.iter().any(|f| f == "asf2"), "{fam:?}");
        let mut w = world(10.0);
        let r = build_road(&mut w, &[[100.0, 100.0], [100.0, 300.0], [260.0, 460.0]], "asf2", &cat, "dz\\structures\\roads\\parts", 25.0).unwrap();
        assert!(r.objects.len() >= 8);
        assert!(r.centerline.len() > 8);
    }
}

#[cfg(test)]
mod vanilla_roads {
    use super::*;

    /// The end pieces of every vanilla map are read for where their road meets the rest:
    /// vanilla ones at their end port, those of Takistan's asphalt at their start. Needs the
    /// work drive; skipped without it.
    #[test]
    fn end_pieces_meet_the_road_at_their_hard_edge() {
        let drive = Path::new("P:\\");
        if !drive.join(VANILLA_ROAD_FOLDERS[0]).exists() { return; }
        let catalog = vanilla_road_catalog(drive);
        let db = crate::model_info::ModelDb::new(drive);
        const PARTS: &str = r"dz\structures\roads\parts";
        let layout = |name: &str| {
            let c = catalog.iter().find(|c| c.category == 6 && c.path.to_ascii_lowercase().ends_with(name)).unwrap();
            let l = cap_layout(&db, &catalog, &c.path, PARTS).unwrap().0;
            println!("{name}: {l:?}");
            l
        };
        for name in ["asf1_6konec.p3d", "asf2_6konec.p3d", "asf3_6konec.p3d", "city_6konec.p3d", "dirt1takistan_6konec.p3d"] {
            let l = layout(name);
            assert!(l.joint_at_end && l.inset < 0.5, "{name} {l:?}");
        }
        for name in ["asf2takistan_6konec.p3d", "asf3takistan_6konec.p3d"] {
            let l = layout(name);
            assert!(!l.joint_at_end && l.inset < 0.5, "{name} {l:?}");
        }
        for c in catalog.iter().filter(|c| c.category == 6) {
            println!("CAP {} {:?}", c.path, cap_layout(&db, &catalog, &c.path, PARTS));
        }
    }

    /// Every road family of the four vanilla maps loads with straights, curves and an end,
    /// and every crossroad with its side arms. Needs the work drive; skipped without it.
    #[test]
    fn every_vanilla_family_and_crossroad_loads() {
        let drive = Path::new("P:\\");
        if !drive.join(VANILLA_ROAD_FOLDERS[0]).exists() { return; }
        let catalog = vanilla_road_catalog(drive);
        let families = road_families(&catalog);
        for f in &families {
            let n = |c: u32| catalog.iter().filter(|p| &p.family == f && p.category == c).count();
            println!("{f}: {} straight, {} curves, {} ends", n(3), n(4), n(6));
            assert!(n(3) > 0 && n(4) > 0, "{f}");
        }
        for f in ["asf1", "asf2", "asf3", "city", "grav", "mud", "asf2enoch", "quarryenoch", "snowroad", "asf2sakhal", "asf1sakhal_dashedline", "asf2takistan", "dirt3takistan"] {
            assert!(families.iter().any(|x| x == f), "{f} missing from {families:?}");
        }
        let cross: Vec<_> = catalog.iter().filter(|c| c.category == dayz_road_tool::roads::CROSSROAD).collect();
        assert_eq!(cross.len(), 16);
        for c in cross {
            let arms = dayz_road_tool::roads::crossroad_arms(&c.path).unwrap();
            for (k, arm) in arms.iter().enumerate() {
                assert_eq!(arm.is_some(), c.model.ports[k].is_some(), "{} arm {k}", c.path);
            }
        }
        // A road is fitted from a piece of another map's folder and placed with that folder.
        let line = [[0.0, 0.0], [0.0, 120.0], [60.0, 220.0]];
        let parts = dayz_road_tool::roads::fit(&line, "asf2takistan", &catalog, &Default::default(), |_, _| true).unwrap();
        assert!(road_model_path(&parts[1].model, r"dz\structures\roads\parts").starts_with(r"dz\structures_takistan\roads\parts\"));
    }

    /// A crossroad put along a road has its main arms on the road, and roads fitted from its
    /// arms start exactly there, with no end piece at the crossroad.
    #[test]
    fn roads_start_from_the_arms_of_a_crossroad() {
        use dayz_road_tool::roads::{self, CROSSROAD};
        let drive = Path::new("P:\\");
        if !drive.join(VANILLA_ROAD_FOLDERS[0]).exists() { return; }
        let catalog = vanilla_road_catalog(drive);
        let item = catalog.iter().find(|c| c.category == CROSSROAD && c.path.eq_ignore_ascii_case("kr_t_asf2_asf2.p3d")).unwrap();
        let heading = [0.6, 0.8];
        let part = roads::crossroad_at(item, [500.0, 500.0], heading).unwrap();
        let ports = roads::placed_ports(&part, &item.model);
        let (b, e, side) = (ports[0].unwrap(), ports[1].unwrap(), ports[2].unwrap());
        // Begin and end lie 6.25 m either way along the heading, the side arm across it.
        assert!((b.p[0] - (500.0 - 0.6 * 6.25)).abs() < 1e-6 && (b.p[1] - (500.0 - 0.8 * 6.25)).abs() < 1e-6, "{b:?}");
        assert!((e.outward[0] - 0.6).abs() < 1e-6 && (e.outward[1] - 0.8).abs() < 1e-6, "{e:?}");
        assert!((side.outward[0] * 0.6 + side.outward[1] * 0.8).abs() < 1e-6);
        for arm in [b, e, side] {
            let line = [arm.p, [arm.p[0] + arm.outward[0] * 40.0, arm.p[1] + arm.outward[1] * 40.0], [arm.p[0] + arm.outward[0] * 90.0 + 30.0, arm.p[1] + arm.outward[1] * 90.0]];
            let parts = roads::fit_from(arm, &line, "asf2", &catalog, &Default::default(), |_, _| true).unwrap();
            let start = roads::startpoint(&parts, &catalog).unwrap();
            assert!((start.p[0] - arm.p[0]).hypot(start.p[1] - arm.p[1]) < 1e-6);
            assert!(!roads::is_cap(&parts[0], &catalog) && roads::is_cap(parts.last().unwrap(), &catalog));
        }
    }

    /// The roads of balticrus that start at a crossroad come in as roads of their own type
    /// on its arms, and the crossroad stays an object of no route.
    #[test]
    fn terrain_builder_roads_at_crossroads_import() {
        use dayz_road_tool::roads;
        let project = Path::new("P:/BalticrusSource/TerrainBuilder/balticrus.tv4p");
        if !project.exists() { return; }
        let mut w = World::new(crate::world::WorldMeta::new("B", 2048, 7.5), 0.0);
        crate::import::import_tv4p(project, &mut w, Some(0)).unwrap();
        let crossroads: Vec<u32> = w.objects.iter().filter(|(_, o)| roads::is_crossroad_name(w.objects.model_path(o))).map(|(id, _)| id).collect();
        assert_eq!(crossroads.len(), 5);
        assert!(w.routes.iter().all(|r| r.family != "kr"), "{:?}", w.routes.iter().map(|r| &r.family).collect::<Vec<_>>());
        assert!(w.routes.iter().all(|r| r.objects.iter().all(|id| !crossroads.contains(id))));
        // The roads leave the crossroads at their arms.
        let catalog = road_catalog_from_project(project, Path::new(r"P:\dz\structures\roads\parts")).unwrap();
        let item = catalog.iter().find(|c| c.category == roads::CROSSROAD).expect("crossroad defined in the project");
        let mut joined = 0;
        for id in &crossroads {
            let o = w.objects.get(*id).unwrap();
            let part = roads::PlacedPart { model: item.path.clone(), reverse: false, position: [o.x as f64, o.z as f64], rotation: o.yaw as f64 };
            for port in roads::placed_ports(&part, &item.model).into_iter().flatten() {
                let at_end = |p: &[f32; 2]| (p[0] as f64 - port.p[0]).hypot(p[1] as f64 - port.p[1]) < 0.05;
                if w.routes.iter().any(|r| r.centerline.first().is_some_and(at_end) || r.centerline.last().is_some_and(at_end)) { joined += 1; }
            }
        }
        // 5 T crossroads with 15 arms: 11 lead their own roads, and other roads end at some.
        assert!(joined >= 11, "{joined}");
    }

    /// The road types of balticrus keep their own definitions and gain every vanilla road
    /// family they lack, with all its pieces, and the crossroads.
    #[test]
    fn a_project_gains_the_vanilla_roads_it_lacks() {
        let project = Path::new("P:/BalticrusSource/TerrainBuilder/balticrus.tv4p");
        let drive = Path::new("P:\\");
        if !project.exists() { return; }
        let mut catalog = road_catalog_from_project(project, &drive.join(VANILLA_ROAD_FOLDERS[0])).unwrap();
        let own = catalog.len();
        let own_families = road_families(&catalog);
        add_vanilla_roads(&mut catalog, drive);
        assert!(catalog[..own].iter().all(|c| c.road_type_index != u32::MAX));
        let families = road_families(&catalog);
        for f in ["asf1", "city", "snowroad", "quarryenoch", "asf2takistan", "taxiway"] {
            assert!(families.iter().any(|x| x == f), "{f} missing from {families:?}");
        }
        // Families the project defines are not added a second time.
        assert_eq!(catalog.iter().filter(|c| c.path.to_ascii_lowercase().ends_with("asf2_25.p3d")).count(), 1);
        assert!(own_families.iter().all(|f| families.contains(f)));
        assert_eq!(catalog.iter().filter(|c| c.category == dayz_road_tool::roads::CROSSROAD).count(), 16);
        assert!(!families.iter().any(|f| f == "kr"));
    }

    /// Roundabouts of any size are round: their joints lie on one circle near the size asked
    /// for, the pieces follow it, and they meet with small kinks.
    #[test]
    fn roundabouts_are_round_at_any_diameter() {
        let drive = Path::new("P:\\");
        if !drive.join(VANILLA_ROAD_FOLDERS[0]).exists() { return; }
        let catalog = vanilla_road_catalog(drive);
        for family in ["asf2", "asf3", "city", "mud", "asf2sakhal", "asf2takistan"] {
            for d in [24.0, 33.0, 50.0, 64.0, 80.0, 98.0, 117.0, 160.0, 300.0] {
                let ring = dayz_road_tool::roundabout::roundabout(&catalog, family, [1000.0, 1000.0], d).unwrap_or_else(|e| panic!("{family} {d}: {e:#}"));
                println!("{family} ⌀{d}: ⌀{:.1} from {} × {}, kink {:.1}°, stray {:.2} m", ring.radius * 2.0, ring.parts.len(), ring.parts[0].model, ring.kink, ring.stray);
                let line = dayz_road_tool::roads::centerline(&ring.parts, &catalog);
                let (a, b) = (line[0], *line.last().unwrap());
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6, "{family} {d}: open");
                // Takistan has no gentle curves for small rings, so they come out at the nearest round size.
                let slack = if family.contains("takistan") { 16.0 } else { 4.5 };
                assert!((ring.radius * 2.0 - d).abs() < slack, "{family} {d}: {}", ring.radius * 2.0);
                assert!(ring.kink < 6.0 && ring.stray < 0.5, "{family} {d}: kink {} stray {}", ring.kink, ring.stray);
            }
        }
    }

    /// Binarised (ODOL) road parts must align port-to-port after `object_matrix` / renderer
    /// adds `bounding_center`, just like MLOD parts do.
    #[test]
    fn odol_road_parts_align_in_world_space() {
        let drive = Path::new("P:\\");
        if !drive.join(VANILLA_ROAD_FOLDERS[0]).exists() { return; }
        let catalog = vanilla_road_catalog(drive);
        let db = crate::model_info::ModelDb::new(drive);
        let odol_families: Vec<String> = road_families(&catalog)
            .into_iter()
            .filter(|f| catalog.iter().any(|c| &c.family == f && c.category == 4 && c.model.source == "ODOL"))
            .take(4)
            .collect();
        if odol_families.is_empty() { return; }
        for family in odol_families {
            let mut w = World::new(crate::world::WorldMeta::new("OdolRoad", 512, 2.0), 20.0);
            let req = RouteRequest {
                family: family.clone(),
                points: vec![[300.0, 300.0], [420.0, 340.0], [500.0, 460.0]],
                terrain_route: false,
                settings: Default::default(),
                forbidden: Vec::new(),
                roads: Vec::new(),
                start: None,
                decks: Vec::new(),
                laid: Vec::new(),
                ..Default::default()
            };
            let res = build_route(&mut w, &db, &req, &catalog, &Job::default()).unwrap();
            assert!(res.parts.len() >= 4, "{family}: too few parts");
            // Skip opening and closing end caps (index 0 and last); check every interior joint.
            let world_port = |idx: usize, exit: bool| -> [f64; 2] {
                let obj = &res.objects[idx];
                let part = &res.parts[idx];
                let path = w.objects.model_path(obj);
                let bytes = std::fs::read(db.file(path)).unwrap();
                let lods = forest_core::odol::read(&bytes, |_, r| r == forest_core::odol::MEMORY).unwrap();
                let mem = &lods[0];
                let pick = |a: &str, b: &str| {
                    let pa = mem.point(a).unwrap();
                    let pb = mem.point(b).unwrap();
                    [(pa[0] + pb[0]) * 0.5, (pa[2] + pb[2]) * 0.5]
                };
                let use_end = exit ^ part.reverse;
                let local_odol = if use_end { pick("LE", "PE") } else { pick("LB", "PB") };
                let c = db.get(path).center;
                // Renderer and WRP add `center` to ODOL vertices, then rotate by `obj.yaw` and translate by `(obj.x, obj.z)`.
                let p = [(local_odol[0] + c[0]) as f64, (local_odol[1] + c[2]) as f64];
                let angle = -(obj.yaw as f64).to_radians();
                let r = dayz_road_tool::geometry::rotate(p, angle);
                [obj.x as f64 + r[0], obj.z as f64 + r[1]]
            };
            for k in 1..res.parts.len().saturating_sub(2) {
                let a = world_port(k, true);
                let b = world_port(k + 1, false);
                let gap = (a[0] - b[0]).hypot(a[1] - b[1]);
                assert!(gap < 0.05, "{family} joint {k}->{}: gap {gap:.3} m ({a:?} vs {b:?})", k + 1);
            }
        }
    }
}
