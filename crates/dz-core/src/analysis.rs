//! What the shape of the terrain says about a place: where water runs and gathers, hollows
//! and ridges, and how far it is to water and to roads. Generators use it in their rules, and
//! the view shows where water flows.
//!
//! Everything is worked out on a grid no finer than the heightmap and at most `MAX_SIDE`
//! cells a side, which is plenty for rules that decide where forests or surfaces go.
//!
//! [`Conditions`] are tested by the generators and, through [`GroundMask`], by the brushes of
//! the surface mask and the satellite.
use crate::noise::Perlin;
use crate::terrain::{Heightmap, Rect};
use crate::world::{ModShape, World};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Most cells a side of the grid the maps are worked out on.
pub const MAX_SIDE: usize = 2048;

/// Water and roads of a map, gathered from the whole world (generators work on a copy that has
/// no objects or routes).
#[derive(Clone, Debug, Default)]
pub struct Landmarks {
    /// Centre lines of roads.
    pub roads: Vec<Vec<[f32; 2]>>,
    /// Points of river and pond models, and the outlines of ponds.
    pub water_points: Vec<[f32; 2]>,
    pub ponds: Vec<Vec<[f32; 2]>>,
}

impl Landmarks {
    pub fn of(w: &World) -> Self {
        let mut out = Landmarks { roads: w.road_lines().into_iter().map(|r| r.line).collect(), ..Default::default() };
        for (_, o) in w.objects.iter() {
            let path = w.objects.model_path(o);
            if crate::objects::is_water_model(path) {
                out.water_points.push([o.x, o.z]);
            }
        }
        for m in &w.modifiers {
            if let ModShape::Pond { areas, .. } = &m.shape {
                out.ponds.extend(areas.iter().map(|a| a.points.clone()));
            }
        }
        // Water kept on generators (Lakes, Dams, Biomes ponds) is water on the map too.
        for g in &w.generators {
            out.ponds.extend(g.ponds.iter().map(|p| p.points.clone()));
        }
        out
    }
}

/// Which maps a rule needs, so that only those are worked out.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Needs {
    pub hollow: bool,
    pub wetness: bool,
    pub water: bool,
    pub roads: bool,
}

impl Needs {
    pub fn any(&self) -> bool {
        self.hollow || self.wetness || self.water || self.roads
    }
    pub fn or(self, o: Needs) -> Needs {
        Needs { hollow: self.hollow || o.hollow, wetness: self.wetness || o.wetness, water: self.water || o.water, roads: self.roads || o.roads }
    }
}

/// Maps of the terrain on a grid over the whole map, row 0 on the south edge as the heightmap.
#[derive(Clone, Debug, Default)]
pub struct TerrainMaps {
    pub cols: usize,
    pub rows: usize,
    /// Metres a cell.
    pub cell: f32,
    /// How far the ground lies below the ground round it, in metres: above 0 in hollows and
    /// valleys, below 0 on ridges and crests.
    pub hollow: Vec<f32>,
    /// Where water gathers, 0 dry to 1 where the most water of the map flows.
    pub wetness: Vec<f32>,
    /// Metres to the nearest water and road.
    pub water_dist: Vec<f32>,
    pub road_dist: Vec<f32>,
}

impl TerrainMaps {
    /// The maps `needs` asks for. `hollow_radius` is how far round a place the ground is
    /// compared with, in metres.
    pub fn new(w: &World, marks: &Landmarks, needs: Needs, hollow_radius: f32) -> Self {
        Self::of(&w.height, w.meta.sea_level, marks, needs, hollow_radius)
    }

    /// [`Self::new`] for a heightmap on its own.
    pub fn of(height: &Heightmap, sea: f32, marks: &Landmarks, needs: Needs, hollow_radius: f32) -> Self {
        let h = downsample(height, MAX_SIDE);
        let (cols, rows, cell) = (h.cols, h.rows, h.cell);
        let mut m = TerrainMaps { cols, rows, cell, ..Default::default() };
        if needs.hollow {
            m.hollow = hollow(&h, hollow_radius);
        }
        if needs.wetness {
            m.wetness = wetness(&h, sea);
        }
        if needs.water {
            let mut seeds: Vec<bool> = h.data.iter().map(|v| *v < sea).collect();
            let mut mark = |x: f32, z: f32, r: f32| {
                let rc = (r / cell).ceil() as i64;
                let (ci, cj) = ((x / cell) as i64, (z / cell) as i64);
                for j in cj - rc..=cj + rc {
                    for i in ci - rc..=ci + rc {
                        if i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows {
                            seeds[j as usize * cols + i as usize] = true;
                        }
                    }
                }
            };
            for p in &marks.water_points {
                mark(p[0], p[1], 6.0);
            }
            for ring in &marks.ponds {
                let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for p in ring {
                    (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
                }
                let (i0, j0) = (((x0 / cell).floor().max(0.0)) as usize, ((z0 / cell).floor().max(0.0)) as usize);
                let (i1, j1) = (((x1 / cell).ceil() as usize).min(cols - 1), ((z1 / cell).ceil() as usize).min(rows - 1));
                for j in j0..=j1 {
                    for i in i0..=i1 {
                        if crate::shapes::point_in_polygon(ring, (i as f32 + 0.5) * cell, (j as f32 + 0.5) * cell) {
                            seeds[j * cols + i] = true;
                        }
                    }
                }
            }
            m.water_dist = distance_field(&seeds, cols, rows, cell);
        }
        if needs.roads {
            let mut seeds = vec![false; cols * rows];
            for line in &marks.roads {
                for s in line.windows(2) {
                    let len = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / (cell * 0.5)).ceil().max(1.0) as usize;
                    for k in 0..=len {
                        let t = k as f32 / len as f32;
                        let (x, z) = (s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t);
                        let (i, j) = ((x / cell) as i64, (z / cell) as i64);
                        if i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows {
                            seeds[j as usize * cols + i as usize] = true;
                        }
                    }
                }
            }
            m.road_dist = distance_field(&seeds, cols, rows, cell);
        }
        m
    }

    /// Only the distance to the sea, worked out from a heightmap.
    pub fn sea(h: &Heightmap, sea: f32) -> Self {
        let h = downsample(h, MAX_SIDE);
        let seeds: Vec<bool> = h.data.iter().map(|v| *v < sea).collect();
        TerrainMaps { cols: h.cols, rows: h.rows, cell: h.cell, water_dist: distance_field(&seeds, h.cols, h.rows, h.cell), ..Default::default() }
    }

    #[inline]
    fn sample(&self, v: &[f32], x: f32, z: f32, missing: f32) -> f32 {
        if v.is_empty() {
            return missing;
        }
        let i = ((x / self.cell) as i64).clamp(0, self.cols as i64 - 1) as usize;
        let j = ((z / self.cell) as i64).clamp(0, self.rows as i64 - 1) as usize;
        v[j * self.cols + i]
    }
    /// [`Self::sample`] blended between the cells, so that a limit on it is a smooth line on
    /// images finer than the grid. `middle` is where in its cell a value stands, 0 to 1.
    #[inline]
    fn blend(&self, v: &[f32], x: f32, z: f32, middle: f32, missing: f32) -> f32 {
        if v.is_empty() {
            return missing;
        }
        let (fx, fz) = ((x / self.cell - middle).clamp(0.0, self.cols as f32 - 1.0), (z / self.cell - middle).clamp(0.0, self.rows as f32 - 1.0));
        let (i, j) = (fx as usize, fz as usize);
        let (i1, j1) = ((i + 1).min(self.cols - 1), (j + 1).min(self.rows - 1));
        let (a, b) = (fx - i as f32, fz - j as f32);
        let at = |i: usize, j: usize| v[j * self.cols + i];
        let south = at(i, j) + (at(i1, j) - at(i, j)) * a;
        let north = at(i, j1) + (at(i1, j1) - at(i, j1)) * a;
        south + (north - south) * b
    }
    pub fn hollow_at(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.hollow, x, z, 0.0)
    }
    pub fn wetness_at(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.wetness, x, z, 0.0)
    }
    pub fn water_dist_at(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.water_dist, x, z, f32::MAX)
    }
    pub fn road_dist_at(&self, x: f32, z: f32) -> f32 {
        self.sample(&self.road_dist, x, z, f32::MAX)
    }
}

/// The heightmap with at most `max_side` vertices a side, each the average of those it covers.
pub fn downsample(h: &Heightmap, max_side: usize) -> Heightmap {
    let f = h.cols.max(h.rows).div_ceil(max_side.max(1)).max(1);
    if f == 1 {
        return h.clone();
    }
    let (cols, rows) = (h.cols / f, h.rows / f);
    let mut out = Heightmap::new(cols, rows, h.cell * f as f32, 0.0);
    out.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            let mut s = 0.0;
            for b in 0..f {
                for a in 0..f {
                    s += h.at(i * f + a, j * f + b);
                }
            }
            *v = s / (f * f) as f32;
        }
    });
    out
}

/// How far each vertex lies below the average of the ground within `radius` metres.
pub fn hollow(h: &Heightmap, radius: f32) -> Vec<f32> {
    let r = ((radius / h.cell).round() as i64).max(1);
    let (cols, rows) = (h.cols, h.rows);
    // Sums of a running window, along rows and then along columns.
    let mut rowsum = vec![0.0f32; cols * rows];
    rowsum.par_chunks_mut(cols).enumerate().for_each(|(j, out)| {
        for (i, o) in out.iter_mut().enumerate() {
            let (a, b) = ((i as i64 - r).max(0) as usize, ((i as i64 + r) as usize).min(cols - 1));
            *o = (a..=b).map(|k| h.at(k, j)).sum::<f32>() / (b - a + 1) as f32;
        }
    });
    let mut out = vec![0.0f32; cols * rows];
    out.par_chunks_mut(cols).enumerate().for_each(|(j, o)| {
        let (a, b) = ((j as i64 - r).max(0) as usize, ((j as i64 + r) as usize).min(rows - 1));
        for (i, v) in o.iter_mut().enumerate() {
            let mean = (a..=b).map(|k| rowsum[k * cols + i]).sum::<f32>() / (b - a + 1) as f32;
            *v = mean - h.at(i, j);
        }
    });
    out
}

/// The heightmap with every hollow filled to the lowest point of its rim and flats tilted a
/// little, so that water can run from every vertex down to the sea or the edge of the map.
/// Ground under the sea keeps its height.
pub fn drained(h: &Heightmap, sea: f32) -> Heightmap {
    drained_to(h, sea, None)
}

/// [`drained`], the water leaving the map under the sea and where `outlets` is true (such as
/// round the area a generator works in) instead of at the edge of the map; an edge cell lets
/// it out only when it is one of the `outlets`.
pub fn drained_to(h: &Heightmap, sea: f32, outlets: Option<&[bool]>) -> Heightmap {
    filled_up(h, sea, outlets, 0.001)
}

/// The ground filled up to where water standing in it would spill over, each step over flat
/// ground raised by `step` metres so water runs across it ([`drained_to`] uses a millimetre);
/// with a `step` of 0 the water in a hollow is flat, as a lake is.
pub fn filled_up(h: &Heightmap, sea: f32, outlets: Option<&[bool]>, step: f32) -> Heightmap {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let (cols, rows) = (h.cols, h.rows);
    let mut out = h.clone();
    let mut done = vec![false; cols * rows];
    // Heights as ordered integers, so the queue can hold them.
    let key = |v: f32| Reverse(ordered(v));
    let mut queue: BinaryHeap<(Reverse<i64>, u32)> = BinaryHeap::new();
    for j in 0..rows {
        for i in 0..cols {
            let c = j * cols + i;
            let edge = i == 0 || j == 0 || i + 1 == cols || j + 1 == rows;
            let out = match outlets {
                Some(o) => o[c],
                None => edge,
            };
            if out || h.data[c] < sea {
                done[c] = true;
                queue.push((key(h.data[c]), c as u32));
            }
        }
    }
    while let Some((_, c)) = queue.pop() {
        let c = c as usize;
        let (i, j) = ((c % cols) as i64, (c / cols) as i64);
        let here = out.data[c];
        for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= cols as i64 || b >= rows as i64 {
                continue;
            }
            let n = b as usize * cols + a as usize;
            if done[n] {
                continue;
            }
            done[n] = true;
            // A step up of a millimetre keeps the water running across what was flat.
            let v = out.data[n].max(here + step);
            out.data[n] = v;
            queue.push((key(v), n as u32));
        }
    }
    out
}

/// The heightmap with a way cut out of every hollow instead of the hollow filled: from its
/// lowest point over the lowest pass in its rim, a trench is lowered back to where the water
/// gets away (Lindsay's breaching). Water then runs from every vertex down to the sea or an
/// outlet, as with [`drained_to`], but through gorges instead of over lakes.
pub fn breached(h: &Heightmap, sea: f32, outlets: Option<&[bool]>) -> Heightmap {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    const STEP: f32 = 0.001;
    let (cols, rows) = (h.cols, h.rows);
    let mut out = h.clone();
    let mut done = vec![false; cols * rows];
    // The cell each one was reached from: the way to the outlet.
    let mut from = vec![u32::MAX; cols * rows];
    let key = |v: f32| Reverse(ordered(v));
    let mut queue: BinaryHeap<(Reverse<i64>, u32)> = BinaryHeap::new();
    for j in 0..rows {
        for i in 0..cols {
            let c = j * cols + i;
            let edge = i == 0 || j == 0 || i + 1 == cols || j + 1 == rows;
            let out_here = match outlets {
                Some(o) => o[c],
                None => edge,
            };
            if out_here || h.data[c] < sea {
                done[c] = true;
                queue.push((key(h.data[c]), c as u32));
            }
        }
    }
    while let Some((_, c)) = queue.pop() {
        let c = c as usize;
        let (i, j) = ((c % cols) as i64, (c / cols) as i64);
        for (di, dj) in EIGHT {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= cols as i64 || b >= rows as i64 {
                continue;
            }
            let n = b as usize * cols + a as usize;
            if done[n] {
                continue;
            }
            done[n] = true;
            from[n] = c as u32;
            // A hollow: lower the way back until it falls below it. The way may end in an
            // outlet or an edge of the map higher than the hollow, which is lowered too, but
            // never in the sea.
            let mut level = out.data[n];
            let mut p = c;
            while out.data[p] >= level {
                let outlet = from[p] == u32::MAX;
                if outlet && h.data[p] < sea {
                    break;
                }
                level -= STEP;
                out.data[p] = level;
                if outlet {
                    break;
                }
                p = from[p] as usize;
            }
            queue.push((key(out.data[n]), n as u32));
        }
    }
    out
}

/// A height as an integer of the same order, in tenths of a millimetre.
fn ordered(v: f32) -> i64 {
    (v as f64 * 10_000.0).round() as i64
}

/// A cell with no lower neighbour in [`Drainage::receiver`].
pub const NO_RECEIVER: u32 = u32::MAX;

/// The eight neighbours of a cell, as steps of column and row.
const EIGHT: [(i64, i64); 8] = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)];

/// How water runs over a heightmap: the ground with its hollows filled, the way down from each
/// cell, and an order of the cells in which every one comes before the cells below it.
///
/// The wetness of the generators, the streams the River and Biomes generators find, and the
/// river erosion of the Realistic terrain generator all work from this, so the streams of the
/// biomes run in the valleys the terrain generator cut.
pub struct Drainage {
    /// The heightmap with its hollows filled (see [`drained`]).
    pub filled: Heightmap,
    /// The steepest strictly lower of the eight neighbours of each cell on `filled`, or
    /// [`NO_RECEIVER`].
    pub receiver: Vec<u32>,
    /// Every cell, highest first.
    pub order: Vec<u32>,
}

impl Drainage {
    pub fn new(h: &Heightmap, sea: f32) -> Self {
        Self::with_outlets(h, sea, None)
    }

    /// [`Self::new`], the water leaving the map under the sea and where `outlets` is true
    /// instead of at the edge (see [`drained_to`]): those cells have no receiver.
    pub fn with_outlets(h: &Heightmap, sea: f32, outlets: Option<&[bool]>) -> Self {
        let filled = drained_to(h, sea, outlets);
        let (cols, rows) = (filled.cols, filled.rows);
        let receiver = (0..cols * rows)
            .into_par_iter()
            .map(|c| {
                if outlets.is_some_and(|o| o[c]) {
                    return NO_RECEIVER;
                }
                let (i, j) = ((c % cols) as i64, (c / cols) as i64);
                let mut best: Option<(f32, u32)> = None;
                for (di, dj) in EIGHT {
                    let (a, b) = (i + di, j + dj);
                    if a < 0 || b < 0 || a >= cols as i64 || b >= rows as i64 {
                        continue;
                    }
                    let n = b as usize * cols + a as usize;
                    let fall = (filled.data[c] - filled.data[n]) / ((di * di + dj * dj) as f32).sqrt();
                    if fall > 0.0 && best.is_none_or(|b| fall > b.0) {
                        best = Some((fall, n as u32));
                    }
                }
                best.map_or(NO_RECEIVER, |b| b.1)
            })
            .collect();
        let mut order: Vec<u32> = (0..(cols * rows) as u32).collect();
        order.par_sort_unstable_by(|a, b| filled.data[*b as usize].total_cmp(&filled.data[*a as usize]));
        Drainage { filled, receiver, order }
    }

    /// The rain that runs through each cell when all of it goes down the steepest way: 1 a
    /// cell, or `rain` of each cell.
    pub fn area(&self, rain: Option<&[f32]>) -> Vec<f32> {
        let mut water: Vec<f32> = match rain {
            Some(r) => r.to_vec(),
            None => vec![1.0; self.order.len()],
        };
        self.accumulate(&mut water);
        water
    }

    /// Passes the water of each cell on to its receiver, highest first.
    pub fn accumulate(&self, water: &mut [f32]) {
        for &c in &self.order {
            let r = self.receiver[c as usize];
            if r != NO_RECEIVER {
                water[r as usize] += water[c as usize];
            }
        }
    }
}

/// Where water gathers: each vertex passes the water that reaches it, its own rain included,
/// to the lower vertices round it in proportion to how steeply the ground falls to them. The
/// result is the logarithm of the water, scaled so that the wettest place is 1. Ground under
/// the sea is 1.
pub fn wetness(h: &Heightmap, sea: f32) -> Vec<f32> {
    wetness_of(&Drainage::new(h, sea), sea)
}

/// [`wetness`] over drainage worked out already.
pub fn wetness_of(d: &Drainage, sea: f32) -> Vec<f32> {
    let (h, order) = (&d.filled, &d.order);
    let (cols, rows) = (h.cols, h.rows);
    let n = cols * rows;
    let mut water = vec![1.0f32; n];
    const AROUND: [(i64, i64, f32); 8] = [(1, 0, 1.0), (-1, 0, 1.0), (0, 1, 1.0), (0, -1, 1.0), (1, 1, 1.4142), (-1, 1, 1.4142), (1, -1, 1.4142), (-1, -1, 1.4142)];
    for &c in order {
        let c = c as usize;
        let (i, j) = ((c % cols) as i64, (c / cols) as i64);
        let here = h.data[c];
        let mut falls = [0.0f32; 8];
        let mut total = 0.0;
        for (k, (di, dj, d)) in AROUND.iter().enumerate() {
            let (a, b) = (i + di, j + dj);
            if a < 0 || b < 0 || a >= cols as i64 || b >= rows as i64 {
                continue;
            }
            let drop = here - h.data[b as usize * cols + a as usize];
            if drop > 0.0 {
                // Steeper ways take more of the water.
                let f = (drop / d).powf(1.1);
                falls[k] = f;
                total += f;
            }
        }
        if total <= 0.0 {
            continue;
        }
        let give = water[c];
        for (k, (di, dj, _)) in AROUND.iter().enumerate() {
            if falls[k] > 0.0 {
                water[(j + dj) as usize * cols + (i + di) as usize] += give * falls[k] / total;
            }
        }
    }
    let max = water.iter().cloned().fold(1.0f32, f32::max).ln().max(1e-3);
    water.par_iter_mut().zip(&h.data).for_each(|(v, height)| {
        *v = if *height < sea { 1.0 } else { (v.ln() / max).clamp(0.0, 1.0) };
    });
    water
}

/// Lines along which water runs: from where at least `min_wetness` of it gathers, down the
/// steepest way to the sea, a hollow or the edge of the map; a line that meets another ends
/// where it joins. Lines shorter than `min_length` metres are left out. The heightmap is the
/// one the wetness was worked out on.
pub fn water_courses(h: &Heightmap, wet: &[f32], sea: f32, min_wetness: f32, min_length: f32) -> Vec<Vec<[f32; 2]>> {
    water_courses_to_sea(h, wet, sea, min_wetness, min_length, false)
}

/// [`water_courses`]; with `to_sea` only those that reach the sea themselves or run into
/// another that does, not those that end in a hollow or at the edge of the map.
pub fn water_courses_to_sea(h: &Heightmap, wet: &[f32], sea: f32, min_wetness: f32, min_length: f32, to_sea: bool) -> Vec<Vec<[f32; 2]>> {
    water_courses_of(&Drainage::new(h, sea), wet, sea, min_wetness, min_length, to_sea)
}

/// [`water_courses_to_sea`] over drainage worked out already.
pub fn water_courses_of(d: &Drainage, wet: &[f32], sea: f32, min_wetness: f32, min_length: f32, to_sea: bool) -> Vec<Vec<[f32; 2]>> {
    let h = &d.filled;
    let (cols, rows) = (h.cols, h.rows);
    let channel = |c: usize| wet[c] >= min_wetness && h.data[c] >= sea;
    // The steepest way down from each cell.
    let down: Vec<Option<u32>> = d.receiver.iter().map(|r| (*r != NO_RECEIVER).then_some(*r)).collect();
    let mut fed = vec![false; cols * rows];
    for c in 0..cols * rows {
        if channel(c) {
            if let Some(n) = down[c] {
                fed[n as usize] = true;
            }
        }
    }
    // The course each cell belongs to.
    let mut taken = vec![u32::MAX; cols * rows];
    // Where each course ends: in the sea, in another course, or nowhere.
    enum End {
        Sea,
        Joins(usize),
        Nowhere,
    }
    let mut all: Vec<(Vec<[f32; 2]>, End)> = Vec::new();
    // Heads first from the highest, so the longest course reaches a junction first.
    let mut heads: Vec<usize> = (0..cols * rows).filter(|c| channel(*c) && !fed[*c]).collect();
    heads.sort_by(|a, b| h.data[*b].total_cmp(&h.data[*a]));
    let at = |c: usize| [(c % cols) as f32 * h.cell, (c / cols) as f32 * h.cell];
    for head in heads {
        let me = all.len() as u32;
        let mut line = vec![at(head)];
        let mut c = head;
        taken[c] = me;
        let mut end = End::Nowhere;
        while let Some(n) = down[c].map(|n| n as usize) {
            line.push(at(n));
            if h.data[n] < sea {
                end = End::Sea;
                break;
            }
            if taken[n] != u32::MAX {
                end = End::Joins(taken[n] as usize);
                break;
            }
            taken[n] = me;
            c = n;
        }
        all.push((line, end));
    }
    // A course joins one found before it, so whether that one reaches the sea is known.
    let mut reaches = vec![false; all.len()];
    for (k, (_, end)) in all.iter().enumerate() {
        reaches[k] = match end {
            End::Sea => true,
            End::Joins(o) => reaches[*o],
            End::Nowhere => false,
        };
    }
    all.into_iter()
        .zip(reaches)
        .filter(|((line, _), reaches)| {
            let length: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
            line.len() > 1 && length >= min_length && (*reaches || !to_sea)
        })
        .map(|((line, _), _)| simplify(&line, h.cell * 0.75))
        .collect()
}

/// The line with the points left out that lie within `tolerance` of the line without them.
pub fn simplify(line: &[[f32; 2]], tolerance: f32) -> Vec<[f32; 2]> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (p, q) = (line[a], line[b]);
        let (dx, dz) = (q[0] - p[0], q[1] - p[1]);
        let len = dx.hypot(dz).max(1e-6);
        let mut far = (0.0, a);
        for (k, r) in line.iter().enumerate().take(b).skip(a + 1) {
            let d = ((r[0] - p[0]) * dz - (r[1] - p[1]) * dx).abs() / len;
            if d > far.0 {
                far = (d, k);
            }
        }
        if far.0 > tolerance {
            keep[far.1] = true;
            stack.push((a, far.1));
            stack.push((far.1, b));
        }
    }
    line.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// Metres from every cell to the nearest seed, with steps along rows, columns and diagonals.
pub fn distance_field(seeds: &[bool], cols: usize, rows: usize, cell: f32) -> Vec<f32> {
    let values: Vec<f32> = seeds.iter().map(|s| if *s { 0.0 } else { f32::NAN }).collect();
    nearest_seed(&values, cols, rows, cell).0
}

/// The mean of the square of `2 r + 1` cells round each cell, the square cut short at the
/// edges of the map. It takes the same time whatever `r` is.
pub fn box_blur(v: &[f32], cols: usize, rows: usize, r: usize) -> Vec<f32> {
    if r == 0 || cols == 0 || rows == 0 {
        return v.to_vec();
    }
    let across = blur_rows(v, cols, r);
    let down = blur_rows(&transpose(&across, cols, rows), rows, r);
    transpose(&down, rows, cols)
}

pub(crate) fn blur_rows(v: &[f32], cols: usize, r: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; v.len()];
    out.par_chunks_mut(cols).zip(v.par_chunks(cols)).for_each(|(o, row)| {
        let mut sum = Vec::with_capacity(cols + 1);
        sum.push(0.0f64);
        for x in row {
            sum.push(sum[sum.len() - 1] + *x as f64);
        }
        for (i, o) in o.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r).min(cols - 1));
            *o = ((sum[b + 1] - sum[a]) / (b - a + 1) as f64) as f32;
        }
    });
    out
}

pub(crate) fn transpose(v: &[f32], cols: usize, rows: usize) -> Vec<f32> {
    let mut out = vec![0.0f32; v.len()];
    out.par_chunks_mut(rows).enumerate().for_each(|(i, col)| {
        for (j, o) in col.iter_mut().enumerate() {
            *o = v[j * cols + i];
        }
    });
    out
}

/// [`distance_field`] from the cells whose value is not NaN, with the value of the seed
/// nearest to each cell (NaN where there is no seed at all).
pub fn nearest_seed(values: &[f32], cols: usize, rows: usize, cell: f32) -> (Vec<f32>, Vec<f32>) {
    let mut d: Vec<f32> = values.iter().map(|s| if s.is_nan() { f32::MAX } else { 0.0 }).collect();
    let mut v = values.to_vec();
    if !values.iter().any(|s| !s.is_nan()) {
        return (d, v);
    }
    let (a, b) = (cell, cell * std::f32::consts::SQRT_2);
    let take = |d: &mut [f32], v: &mut [f32], c: usize, n: usize, step: f32| {
        if d[n] + step < d[c] {
            d[c] = d[n] + step;
            v[c] = v[n];
        }
    };
    for j in 0..rows {
        for i in 0..cols {
            let c = j * cols + i;
            if i > 0 { take(&mut d, &mut v, c, c - 1, a); }
            if j > 0 {
                take(&mut d, &mut v, c, c - cols, a);
                if i > 0 { take(&mut d, &mut v, c, c - cols - 1, b); }
                if i + 1 < cols { take(&mut d, &mut v, c, c - cols + 1, b); }
            }
        }
    }
    for j in (0..rows).rev() {
        for i in (0..cols).rev() {
            let c = j * cols + i;
            if i + 1 < cols { take(&mut d, &mut v, c, c + 1, a); }
            if j + 1 < rows {
                take(&mut d, &mut v, c, c + cols, a);
                if i + 1 < cols { take(&mut d, &mut v, c, c + cols + 1, b); }
                if i > 0 { take(&mut d, &mut v, c, c + cols - 1, b); }
            }
        }
    }
    (d, v)
}

/// What a place must be for a rule to hold there or a brush to paint there. Each is a range,
/// and is left out when `None`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Conditions {
    /// Metres above 0. The rules of generators have a height and slope of their own; these
    /// are for the brushes.
    pub height: Option<[f32; 2]>,
    /// Degrees.
    pub slope: Option<[f32; 2]>,
    /// How far below the ground round it, in metres: above 0 hollows, below 0 ridges.
    pub hollow: Option<[f32; 2]>,
    /// Where water gathers, 0 dry to 1 wettest.
    pub wetness: Option<[f32; 2]>,
    /// Metres to the nearest water.
    pub water_dist: Option<[f32; 2]>,
    /// Metres to the nearest road.
    pub road_dist: Option<[f32; 2]>,
    /// Ragged edges: where each place is tested wanders by up to this many metres.
    pub edge_noise: f32,
}

/// How far round a place the ground is compared with to tell hollows from ridges, in metres.
pub const HOLLOW_RADIUS: f32 = 30.0;

impl Conditions {
    pub fn needs(&self) -> Needs {
        Needs { hollow: self.hollow.is_some(), wetness: self.wetness.is_some(), water: self.water_dist.is_some(), roads: self.road_dist.is_some() }
    }
    pub fn is_empty(&self) -> bool {
        self.height.is_none() && self.slope.is_none() && !self.needs().any()
    }
    /// Whether the place at `x`, `z` meets every condition; `noise` moves where it is tested.
    pub fn test(&self, h: &Heightmap, maps: &TerrainMaps, noise: &Perlin, x: f32, z: f32) -> bool {
        if self.is_empty() {
            return true;
        }
        let (x, z) = if self.edge_noise > 0.0 {
            let s = (self.edge_noise * 3.0).max(1.0);
            (x + noise.fbm(x / s, z / s, 3, 0.5, 2.0) * self.edge_noise, z + noise.fbm(z / s + 17.1, x / s - 5.3, 3, 0.5, 2.0) * self.edge_noise)
        } else {
            (x, z)
        };
        let within = |r: &Option<[f32; 2]>, v: f32| r.is_none_or(|r| v >= r[0] && v <= r[1]);
        self.height.is_none_or(|_| within(&self.height, h.sample(x, z)))
            && self.slope.is_none_or(|_| within(&self.slope, h.slope(x, z)))
            && within(&self.hollow, maps.blend(&maps.hollow, x, z, 0.0, 0.0))
            && within(&self.wetness, maps.blend(&maps.wetness, x, z, 0.0, 0.0))
            // Water and roads fill the cells they are in.
            && within(&self.water_dist, maps.blend(&maps.water_dist, x, z, 0.5, f32::MAX))
            && within(&self.road_dist, maps.blend(&maps.road_dist, x, z, 0.5, f32::MAX))
    }
}

/// Side of the squares of pixels a [`GroundMask`] works out at once.
const GROUND_TILE: usize = 64;

/// Which pixels of an image over the whole map (the surface mask, the satellite) meet some
/// conditions. A brush stroke has one: the pixels are worked out as the stroke reaches them, each
/// once, so going over a place again costs nothing.
pub struct GroundMask {
    conditions: Conditions,
    maps: Arc<TerrainMaps>,
    edge: Perlin,
    width: usize,
    height: usize,
    tiles: HashMap<(usize, usize), Vec<bool>>,
}

impl GroundMask {
    /// For an image of `width` by `height` pixels, row 0 on the north edge. `maps` hold what
    /// the conditions need.
    pub fn new(conditions: Conditions, maps: Arc<TerrainMaps>, width: usize, height: usize) -> Self {
        // Always the same noise, so ragged edges stay where they are from stroke to stroke.
        Self { conditions, maps, edge: Perlin::new(0xed6e), width, height, tiles: HashMap::new() }
    }

    fn work_out(&mut self, h: &Heightmap, size_m: f32, keys: impl IntoIterator<Item = (usize, usize)>) {
        let missing: Vec<(usize, usize)> = keys.into_iter().filter(|k| !self.tiles.contains_key(k)).collect();
        let (c, maps, edge, w, rows) = (&self.conditions, &*self.maps, &self.edge, self.width as f32, self.height as f32);
        let made: Vec<_> = missing.into_par_iter().map(|(tx, ty)| {
            let tile = (0..GROUND_TILE * GROUND_TILE).map(|p| {
                let (x, y) = (tx * GROUND_TILE + p % GROUND_TILE, ty * GROUND_TILE + p / GROUND_TILE);
                c.test(h, maps, edge, (x as f32 + 0.5) / w * size_m, (1.0 - (y as f32 + 0.5) / rows) * size_m)
            }).collect();
            ((tx, ty), tile)
        }).collect();
        self.tiles.extend(made);
    }

    /// Works out the pixels of `r`; [`Self::allows`] knows only those.
    pub fn prepare(&mut self, h: &Heightmap, size_m: f32, r: Rect) {
        let (x, y) = (r.x0 / GROUND_TILE..=r.x1 / GROUND_TILE, r.y0 / GROUND_TILE..=r.y1 / GROUND_TILE);
        self.work_out(h, size_m, y.flat_map(|ty| x.clone().map(move |tx| (tx, ty))));
    }

    /// Whether a pixel meets the conditions.
    #[inline]
    pub fn allows(&self, x: usize, y: usize) -> bool {
        self.tiles.get(&(x / GROUND_TILE, y / GROUND_TILE)).is_some_and(|t| t[(y % GROUND_TILE) * GROUND_TILE + x % GROUND_TILE])
    }

    /// Leaves out the pixels `(x, y, strength)` that do not meet the conditions.
    pub fn keep(&mut self, h: &Heightmap, size_m: f32, pixels: &mut Vec<(usize, usize, u32)>) {
        let keys: HashSet<(usize, usize)> = pixels.iter().map(|p| (p.0 / GROUND_TILE, p.1 / GROUND_TILE)).collect();
        self.work_out(h, size_m, keys);
        pixels.retain(|p| self.allows(p.0, p.1));
    }
}

/// Object count per square cell across the map, with row 0 on the south edge (z = 0).
#[derive(Clone, Debug, Default)]
pub struct DensityGrid {
    pub cols: usize,
    pub rows: usize,
    pub cell_m: f32,
    pub counts: Vec<u32>,
    pub max: u32,
}

impl DensityGrid {
    /// Counts visible or exported objects per `cell_m` × `cell_m` square over `w`.
    pub fn build(w: &World, cell_m: f32, exported_only: bool) -> Self {
        let cell_m = cell_m.max(10.0);
        let side = w.meta.size_m().max(cell_m);
        let n = (side / cell_m).ceil().max(1.0) as usize;
        let mut counts = vec![0u32; n * n];
        for (_, o) in w.objects.iter() {
            if exported_only && !w.object_exported(o) {
                continue;
            }
            if !exported_only && !w.object_visible(o) {
                continue;
            }
            if o.x < 0.0 || o.z < 0.0 || o.x >= side || o.z >= side {
                continue;
            }
            let cx = ((o.x / cell_m) as usize).min(n - 1);
            let cz = ((o.z / cell_m) as usize).min(n - 1);
            counts[cz * n + cx] += 1;
        }
        let max = counts.iter().copied().max().unwrap_or(0);
        Self { cols: n, rows: n, cell_m, counts, max }
    }

    /// 0..=255 heatmap image (row 0 on the south edge), gently smoothed so city centres read
    /// cleanly; `red_at` objects per cell map to 255.
    pub fn heatmap_u8(&self, red_at: f32) -> Vec<u8> {
        smooth_heatmap_u8(self.cols, self.rows, &self.counts, red_at)
    }
}

/// Converts a row-major `cols` × `rows` count grid (row 0 on the south edge) into a gently
/// smoothed 0..=255 heatmap (4:1 neighbour blend + sqrt compression), mapping `red_at` to 255.
pub fn smooth_heatmap_u8(cols: usize, rows: usize, counts: &[u32], red_at: f32) -> Vec<u8> {
    let red_at = red_at.max(1.0);
    let mut out = vec![0u8; cols * rows];
    for z in 0..rows {
        for x in 0..cols {
            let cur = counts[z * cols + x];
            // Keep exact cell dominant (weight 4) with slight neighbour smoothing (weight 1).
            let mut sum = cur as f32 * 4.0;
            let mut w = 4.0f32;
            for (dx, dz) in [(-1isize, 0), (1, 0), (0, -1), (0, 1)] {
                let (nx, nz) = (x as isize + dx, z as isize + dz);
                if nx >= 0 && nz >= 0 && (nx as usize) < cols && (nz as usize) < rows {
                    sum += counts[nz as usize * cols + nx as usize] as f32;
                    w += 1.0;
                }
            }
            let avg = sum / w;
            // Preserve exact zero so empty terrain stays clean.
            let t = if cur == 0 && avg < 1.0 {
                0.0
            } else {
                (avg / red_at).clamp(0.0, 1.0).sqrt()
            };
            out[z * cols + x] = (t * 255.0).round() as u8;
        }
    }
    out
}

impl DensityGrid {

    /// Centres and counts of cells holding at least `threshold` objects, densest first.
    pub fn hotspots(&self, threshold: u32, limit: usize) -> Vec<([f32; 2], usize)> {
        let mut found: Vec<([f32; 2], usize)> = Vec::new();
        for z in 0..self.rows {
            for x in 0..self.cols {
                let c = self.counts[z * self.cols + x];
                if c >= threshold {
                    found.push(([(x as f32 + 0.5) * self.cell_m, (z as f32 + 0.5) * self.cell_m], c as usize));
                }
            }
        }
        found.sort_by(|a, b| b.1.cmp(&a.1));
        found.truncate(limit);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    /// A valley running north, its floor at x = 32.
    fn valley() -> World {
        let mut w = World::new(WorldMeta::new("T", 64, 4.0), 0.0);
        for j in 0..64 {
            for i in 0..64 {
                let v = (i as f32 - 32.0).abs() * 2.0 + j as f32 * 0.5 + 10.0;
                w.base.set(i, j, v);
            }
        }
        w.recompose(None);
        w
    }

    #[test]
    fn water_gathers_on_the_valley_floor() {
        let w = valley();
        let m = TerrainMaps::new(&w, &Landmarks::default(), Needs { wetness: true, hollow: true, ..Default::default() }, 20.0);
        // The floor near the south end has the water of the whole valley.
        assert!(m.wetness_at(32.0 * 4.0, 4.0) > 0.8, "{}", m.wetness_at(128.0, 4.0));
        assert!(m.wetness_at(4.0, 200.0) < 0.3);
        assert!(m.hollow_at(128.0, 128.0) > 1.0);
        assert!(m.hollow_at(4.0 * 20.0, 128.0) < 1.0);
    }

    #[test]
    fn distances_to_roads_and_water() {
        let mut w = valley();
        w.meta.sea_level = -100.0;
        let marks = Landmarks { roads: vec![vec![[0.0, 100.0], [256.0, 100.0]]], water_points: vec![[200.0, 200.0]], ponds: Vec::new() };
        let m = TerrainMaps::new(&w, &marks, Needs { water: true, roads: true, ..Default::default() }, 20.0);
        assert!(m.road_dist_at(50.0, 100.0) < 4.0);
        assert!((m.road_dist_at(50.0, 140.0) - 40.0).abs() < 6.0);
        assert!(m.water_dist_at(200.0, 200.0) < 1.0);
        assert!(m.water_dist_at(100.0, 200.0) > 80.0);
    }

    #[test]
    fn landmarks_include_generator_ponds() {
        let mut w = valley();
        let ring = vec![[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]];
        let g = crate::library::GeneratorInstance {
            id: 1,
            name: "Lakes".into(),
            kind: crate::library::GeneratorKind::Lakes(Default::default()),
            target: crate::library::GenTarget::Map,
            objects: Vec::new(),
            modifier: None,
            removed: Vec::new(),
            mask_modifier: None,
            sat_modifier: None,
            holes: Vec::new(),
            courses: Vec::new(),
            river_modifier: None,
            ponds: vec![crate::ponds::KeptPond { points: ring.clone(), holes: Vec::new(), style: Default::default() }],
            routes: Vec::new(), net_roads: Vec::new(),
        };
        w.generators.push(g);
        let marks = Landmarks::of(&w);
        assert!(marks.ponds.contains(&ring));
    }

    /// Noisy hills with hollows, 300 cells a side.
    fn hills() -> Heightmap {
        let mut h = Heightmap::new(300, 300, 5.0, 0.0);
        let n = crate::noise::Perlin::new(7);
        for j in 0..300 {
            for i in 0..300 {
                h.set(i, j, 40.0 + n.fbm(i as f32 / 80.0, j as f32 / 80.0, 6, 0.5, 2.0) * 120.0);
            }
        }
        h
    }

    #[test]
    fn water_from_every_cell_leaves_the_map() {
        let h = hills();
        let d = Drainage::new(&h, 10.0);
        let n = h.data.len();
        // Every cell comes before the one below it, so following the way down always ends.
        let mut place = vec![0usize; n];
        for (k, c) in d.order.iter().enumerate() {
            place[*c as usize] = k;
        }
        for c in 0..n {
            let r = d.receiver[c];
            if r != NO_RECEIVER {
                assert!(place[c] < place[r as usize]);
                assert!(d.filled.data[r as usize] < d.filled.data[c]);
            }
        }
        // Without a way down a cell lies on the edge of the map or under the sea.
        let (cols, rows) = (h.cols, h.rows);
        for c in 0..n {
            let (i, j) = (c % cols, c / cols);
            if d.receiver[c] == NO_RECEIVER {
                assert!(i == 0 || j == 0 || i + 1 == cols || j + 1 == rows || h.data[c] < 10.0, "a hollow at {i} {j}");
            }
        }
        // The water of the whole map passes through the cells where it leaves.
        let area = d.area(None);
        let out: f32 = (0..n).filter(|c| d.receiver[*c] == NO_RECEIVER).map(|c| area[c]).sum();
        assert!((out - n as f32).abs() < 1.0, "{out}");
    }

    #[test]
    fn a_hollow_gets_a_way_out_instead_of_a_lake() {
        let h = hills();
        let cut = breached(&h, 10.0, None);
        // Nothing is raised, and the sea stays as it is.
        assert!(cut.data.iter().zip(&h.data).all(|(c, o)| c <= o));
        assert!(cut.data.iter().zip(&h.data).filter(|(_, o)| **o < 10.0).all(|(c, o)| c == o));
        // Filling finds nothing left to fill.
        let filled = drained(&cut, 10.0);
        let lakes = filled.data.iter().zip(&cut.data).filter(|(f, c)| **f - **c > 0.01).count();
        assert_eq!(lakes, 0);
        // The hills had hollows to begin with.
        assert!(drained(&h, 10.0).data.iter().zip(&h.data).any(|(f, c)| f - c > 1.0));
    }

    #[test]
    fn water_also_leaves_where_it_is_let_out() {
        let w = valley();
        // A ring round the middle lets the water out, so none comes down from the north.
        let (cols, rows) = (w.height.cols, w.height.rows);
        let outlets: Vec<bool> = (0..cols * rows).map(|c| c / cols == 40).collect();
        let cut = Drainage::with_outlets(&w.height, -100.0, Some(&outlets)).area(None);
        let whole = Drainage::new(&w.height, -100.0).area(None);
        let k = 10 * cols + 32;
        assert!(cut[k] <= 40.0 * cols as f32 && whole[k] > 50.0 * cols as f32, "{} {}", cut[k], whole[k]);
        assert!(rows > 40);
    }

    #[test]
    fn a_water_course_runs_down_the_valley() {
        let w = valley();
        let wet = wetness(&w.height, -100.0);
        let lines = water_courses(&w.height, &wet, -100.0, 0.7, 40.0);
        assert!(!lines.is_empty());
        let longest = lines.iter().max_by_key(|l| l.len()).unwrap();
        // It ends at the south edge, on the valley floor.
        let end = longest.last().unwrap();
        assert!(end[1] < 8.0 && (end[0] - 128.0).abs() < 12.0, "{end:?}");
    }

    #[test]
    fn conditions_hold_only_inside_their_ranges() {
        let w = valley();
        let m = TerrainMaps::new(&w, &Landmarks::default(), Needs { wetness: true, ..Default::default() }, 20.0);
        let c = Conditions { wetness: Some([0.6, 1.0]), ..Default::default() };
        let n = crate::noise::Perlin::new(1);
        assert!(c.test(&w.height, &m, &n, 128.0, 4.0));
        assert!(!c.test(&w.height, &m, &n, 4.0, 200.0));
        assert!(Conditions::default().test(&w.height, &m, &n, 4.0, 200.0));
    }

    #[test]
    fn height_and_slope_are_conditions_too() {
        let w = valley();
        let (m, n) = (TerrainMaps::default(), Perlin::new(1));
        // 10 m at the south end of the floor, 74 m on the west edge, with sides of 27 degrees.
        let high = Conditions { height: Some([50.0, 100.0]), ..Default::default() };
        assert!(!high.is_empty() && !high.needs().any());
        assert!(high.test(&w.height, &m, &n, 4.0, 4.0) && !high.test(&w.height, &m, &n, 128.0, 4.0));
        let steep = Conditions { slope: Some([20.0, 90.0]), ..Default::default() };
        assert!(steep.test(&w.height, &m, &n, 60.0, 100.0));
        assert!(!Conditions { slope: Some([0.0, 15.0]), ..Default::default() }.test(&w.height, &m, &n, 60.0, 100.0));
    }

    #[test]
    fn rules_of_older_projects_still_read() {
        let c: Conditions = serde_json::from_str(r#"{"hollow":null,"wetness":[0.5,1.0],"water_dist":null,"road_dist":null,"edge_noise":3.0}"#).unwrap();
        assert_eq!(c, Conditions { wetness: Some([0.5, 1.0]), edge_noise: 3.0, ..Default::default() });
    }

    #[test]
    fn a_limit_on_the_distance_is_finer_than_the_grid() {
        let w = valley();
        let marks = Landmarks { roads: vec![vec![[0.0, 102.0], [256.0, 102.0]]], ..Default::default() };
        let m = TerrainMaps::new(&w, &marks, Needs { roads: true, ..Default::default() }, 20.0);
        let c = Conditions { road_dist: Some([0.0, 10.0]), ..Default::default() };
        let n = Perlin::new(1);
        // The grid is 4 m; the limit is where it was asked for.
        assert!(c.test(&w.height, &m, &n, 50.0, 111.5) && !c.test(&w.height, &m, &n, 50.0, 112.5));
        assert!(c.test(&w.height, &m, &n, 50.0, 92.5) && !c.test(&w.height, &m, &n, 50.0, 91.5));
        // Without any road there is nothing near one.
        let none = TerrainMaps::new(&w, &Landmarks::default(), Needs { roads: true, ..Default::default() }, 20.0);
        assert!(!c.test(&w.height, &none, &n, 50.0, 102.0));
    }

    #[test]
    fn object_density_counts_and_finds_hotspots() {
        let mut w = World::new(WorldMeta::new("D", 64, 8.0), 10.0);
        let m = w.objects.intern("dz\\structures\\a.p3d");
        for i in 0..12 {
            w.objects.insert(crate::objects::Obj { x: 120.0 + i as f32 * 2.0, z: 130.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
        }
        let g = DensityGrid::build(&w, 100.0, false);
        assert_eq!(g.max, 12);
        let hot = g.hotspots(10, 5);
        assert_eq!(hot.len(), 1);
        assert_eq!(hot[0].1, 12);
        assert!((hot[0].0[0] - 150.0).abs() < 1.0 && (hot[0].0[1] - 150.0).abs() < 1.0);
        let map = g.heatmap_u8(12.0);
        assert_eq!(map.len(), g.cols * g.rows);
        assert!(map[g.cols + 1] > 150);
    }
}
