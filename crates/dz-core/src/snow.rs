//! Snow on buildings: a thin cover made from a building's own model, as a model of its own that
//! stands on the building with the same place, turn and scale.
//!
//! What the game does: on Sakhal the snow on a few houses and bridges is part of separate models
//! (`House_1W13_Dam_Snow.p3d`, `Bridge_Wood2_Snow.p3d`) with snowy textures; nothing in the game
//! puts snow on any other building. The snowy textures of Sakhal are in
//! `DZ\surfaces_sakhal\data\objects\sakhal_snow_co.paa` (and `_nohq`).
//!
//! How the cover is made:
//! * Snow falls from above, so it lies on what can be seen from above: the building's most
//!   detailed visual LOD is looked at from the top on a grid, and each point of the grid keeps the
//!   highest surface there. Roofs, sills and ledges are found; nothing under an eave or inside.
//!   See-through faces (`_ca` textures: glass, nets, ivy) are left out.
//! * A cell of the grid holds snow when its four corners lie on one surface no steeper than the
//!   slope limit. Where that surface ends in a drop (an eave, the end of a sill) the snow comes
//!   down to nothing over `edge` metres, so it has a soft rounded edge. Where it meets a surface
//!   that rises (a chimney, a wall over a lower roof) it stays deep and runs into it, as snow
//!   lies against a wall.
//! * Things narrower than 0.3 m on a surface (wires, masts, brackets) are left out of that
//!   view, so the snow goes on under them.
//! * On slopes it gets thinner from 70% of the slope limit and is gone at the limit.
//! * The depth is measured straight up. Open sides of the cover are closed by small walls, so it
//!   cannot be seen through from the side.
//! * The model is counted from the origin of the building's model: a binarised model is stored
//!   round its centre, which `ModelInfo::center` gives, so its points are moved by it.
//!
//! The generator "Snow on buildings" writes one snow model per kind of building into
//! `P:\<map id>\generated_snow` (with its texture and materials in `data`) and places it with
//! each building. Build packs that folder; the export makes models that are missing again.
//! It takes buildings and, as chosen, other structures and props, wrecks, walls and rocks
//! ([`group_of`]); never trees and bushes. Where something else is over a thing (a roof, a
//! shelter, another thing, but not a tree), no snow lies under it: the surfaces of the other
//! things are brought into the thing's coordinates, and the points of its grid under them hold no
//! snow. Such a thing gets a model of its own, named after what is over it too.
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::shapes::PolygonIndex;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};

/// How the snow lies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnowSettings {
    /// Metres of snow on flat ground.
    pub depth: f32,
    /// Degrees; steeper surfaces hold no snow.
    pub max_slope: f32,
    /// Metres from an edge to where the snow is at its full depth.
    pub edge: f32,
}

impl Default for SnowSettings {
    fn default() -> SnowSettings {
        SnowSettings { depth: 0.12, max_slope: 50.0, edge: 0.4 }
    }
}

/// A cover of snow: points in the model's coordinates (x east, y up, z north) and triangles,
/// counter-clockwise seen from the side that shows.
#[derive(Clone, Debug, Default)]
pub struct SnowMesh {
    pub points: Vec<[f32; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// Things narrower than this many metres do not stop the snow.
const THIN: f32 = 0.3;

/// A triangle, its three corners.
pub type Tri = [[f32; 3]; 3];

/// Metres over which how much a slope holds is evened out.
const SLOPE_SPREAD: f32 = 0.45;

/// Most points of the grid along one side.
const MOST_ALONG: usize = 1500;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// What can be seen of `triangles` from above, on a grid of `step` metres.
struct Top {
    lo: [f32; 2],
    step: f32,
    cols: usize,
    rows: usize,
    /// Height of the highest surface at each point, `NEG_INFINITY` where there is none.
    height: Vec<f32>,
    /// How much that surface faces up: the cosine of its slope.
    up: Vec<f32>,
}

impl Top {
    fn new(triangles: &[[[f32; 3]; 3]], step: f32) -> Option<Top> {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in triangles.iter().flatten() {
            lo = [lo[0].min(p[0]), lo[1].min(p[2])];
            hi = [hi[0].max(p[0]), hi[1].max(p[2])];
        }
        if lo[0] > hi[0] {
            return None;
        }
        let step = step.max((hi[0] - lo[0]).max(hi[1] - lo[1]) / (MOST_ALONG - 3) as f32);
        // One point of the grid beyond the model on every side, so every edge is found.
        let lo = [lo[0] - step, lo[1] - step];
        let cols = ((hi[0] - lo[0]) / step).ceil() as usize + 2;
        let rows = ((hi[1] - lo[1]) / step).ceil() as usize + 2;
        let mut top = Top { lo, step, cols, rows, height: vec![f32::NEG_INFINITY; cols * rows], up: vec![0.0; cols * rows] };
        for t in triangles {
            let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
            let len = dot(n, n).sqrt();
            // Walls are seen edge on from above.
            if len < 1e-9 || n[1].abs() < len * 0.02 {
                continue;
            }
            let up = n[1].abs() / len;
            let (x0, x1) = (t.iter().map(|p| p[0]).fold(f32::MAX, f32::min), t.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
            let (z0, z1) = (t.iter().map(|p| p[2]).fold(f32::MAX, f32::min), t.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
            let i0 = ((x0 - lo[0]) / step).ceil().max(0.0) as usize;
            let i1 = (((x1 - lo[0]) / step).floor() as usize).min(cols - 1);
            let j0 = ((z0 - lo[1]) / step).ceil().max(0.0) as usize;
            let j1 = (((z1 - lo[1]) / step).floor() as usize).min(rows - 1);
            // Barycentric weights in plan.
            let d = (t[1][0] - t[0][0]) * (t[2][2] - t[0][2]) - (t[2][0] - t[0][0]) * (t[1][2] - t[0][2]);
            for j in j0..=j1.max(j0) {
                for i in i0..=i1.max(i0) {
                    if i > i1 || j > j1 {
                        continue;
                    }
                    let (x, z) = (lo[0] + i as f32 * step, lo[1] + j as f32 * step);
                    let b = ((x - t[0][0]) * (t[2][2] - t[0][2]) - (t[2][0] - t[0][0]) * (z - t[0][2])) / d;
                    let c = ((t[1][0] - t[0][0]) * (z - t[0][2]) - (x - t[0][0]) * (t[1][2] - t[0][2])) / d;
                    const IN: f32 = -1e-4;
                    if b < IN || c < IN || b + c > 1.0 - IN {
                        continue;
                    }
                    let y = t[0][1] + b * (t[1][1] - t[0][1]) + c * (t[2][1] - t[0][1]);
                    let k = j * cols + i;
                    if y > top.height[k] {
                        top.height[k] = y;
                        top.up[k] = up;
                    }
                }
            }
        }
        Some(top)
    }

    /// Takes out things narrower than `width` metres that stand on a surface, such as wires,
    /// masts and brackets: the surface goes on under them, so snow covers or passes them.
    fn without_thin(&mut self, width: f32) {
        let reach = ((width * 0.5 / self.step).round() as i64).max(1);
        let (cols, rows) = (self.cols as i64, self.rows as i64);
        let before = self.height.clone();
        let up = self.up.clone();
        for j in 0..rows {
            for i in 0..cols {
                let k = (j * cols + i) as usize;
                if before[k] == f32::NEG_INFINITY {
                    continue;
                }
                let mut best: Option<(f32, f32)> = None;
                for (di, dj) in [(1i64, 0i64), (0, 1), (1, 1), (1, -1)] {
                    for m in 1..=reach {
                        let (a, b) = ((i - di * m, j - dj * m), (i + di * m, j + dj * m));
                        if a.0 < 0 || a.1 < 0 || b.0 < 0 || b.1 < 0 || a.0 >= cols || b.0 >= cols || a.1 >= rows || b.1 >= rows {
                            break;
                        }
                        let (ka, kb) = ((a.1 * cols + a.0) as usize, (b.1 * cols + b.0) as usize);
                        let (ha, hb) = (before[ka], before[kb]);
                        if ha == f32::NEG_INFINITY || hb == f32::NEG_INFINITY {
                            continue;
                        }
                        let mid = (ha + hb) * 0.5;
                        // Both sides on one surface, and this point well over it.
                        let span = (m as f32 * self.step * 2.0).hypot(0.0) * if di != 0 && dj != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
                        if before[k] > mid + 0.03 && (ha - hb).abs() < span * 1.2 && best.is_none_or(|b| mid < b.0) {
                            best = Some((mid, (up[ka] + up[kb]) * 0.5));
                        }
                    }
                }
                if let Some((h, u)) = best {
                    self.height[k] = h;
                    self.up[k] = u;
                }
            }
        }
    }
}

/// The mean of `v` over the points up to `r` along and across, of those with a surface.
fn blur(v: &[f32], h: &[f32], cols: usize, rows: usize, r: usize) -> Vec<f32> {
    if r == 0 {
        return v.to_vec();
    }
    let pass = |src: &[f32], along_x: bool| -> Vec<f32> {
        let mut out = src.to_vec();
        let (n, m) = if along_x { (rows, cols) } else { (cols, rows) };
        for a in 0..n {
            let k = |b: usize| if along_x { a * cols + b } else { b * cols + a };
            for b in 0..m {
                if h[k(b)] == f32::NEG_INFINITY {
                    continue;
                }
                let (mut sum, mut count) = (0.0, 0.0);
                for c in b.saturating_sub(r)..=(b + r).min(m - 1) {
                    if h[k(c)] != f32::NEG_INFINITY {
                        sum += src[k(c)];
                        count += 1.0;
                    }
                }
                out[k(b)] = sum / count;
            }
        }
        out
    };
    let once = pass(v, true);
    pass(&once, false)
}

/// Metres something must be over a surface to keep the snow off it.
const OVER: f32 = 0.1;

/// The points of `top` that something of `cover` is over (a roof, a shelter, another thing),
/// leaving out things narrower than [`THIN`], as wires and poles do not keep the snow off.
fn covered(top: &Top, cover: &[Tri]) -> Vec<bool> {
    let (cols, rows, step, lo) = (top.cols, top.rows, top.step, top.lo);
    let mut out = vec![false; cols * rows];
    if cover.is_empty() {
        return out;
    }
    for t in cover {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = dot(n, n).sqrt();
        if len < 1e-9 || n[1].abs() < len * 0.02 {
            continue;
        }
        let (x0, x1) = (t.iter().map(|p| p[0]).fold(f32::MAX, f32::min), t.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
        let (z0, z1) = (t.iter().map(|p| p[2]).fold(f32::MAX, f32::min), t.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
        if x1 < lo[0] || z1 < lo[1] {
            continue;
        }
        let i0 = ((x0 - lo[0]) / step).ceil().max(0.0) as usize;
        let i1 = (((x1 - lo[0]) / step).floor().max(-1.0) as i64).min(cols as i64 - 1);
        let j0 = ((z0 - lo[1]) / step).ceil().max(0.0) as usize;
        let j1 = (((z1 - lo[1]) / step).floor().max(-1.0) as i64).min(rows as i64 - 1);
        if i1 < i0 as i64 || j1 < j0 as i64 {
            continue;
        }
        let d = (t[1][0] - t[0][0]) * (t[2][2] - t[0][2]) - (t[2][0] - t[0][0]) * (t[1][2] - t[0][2]);
        for j in j0..=j1 as usize {
            for i in i0..=i1 as usize {
                let (x, z) = (lo[0] + i as f32 * step, lo[1] + j as f32 * step);
                let b = ((x - t[0][0]) * (t[2][2] - t[0][2]) - (t[2][0] - t[0][0]) * (z - t[0][2])) / d;
                let c = ((t[1][0] - t[0][0]) * (z - t[0][2]) - (x - t[0][0]) * (t[1][2] - t[0][2])) / d;
                if b < -1e-4 || c < -1e-4 || b + c > 1.0 + 1e-4 {
                    continue;
                }
                let y = t[0][1] + b * (t[1][1] - t[0][1]) + c * (t[2][1] - t[0][1]);
                let k = j * cols + i;
                if top.height[k] != f32::NEG_INFINITY && y > top.height[k] + OVER {
                    out[k] = true;
                }
            }
        }
    }
    // Opening: what is narrower than THIN goes, the rest keeps its outline.
    // On coarse grids a point is wider than the things to leave out.
    let r = (THIN * 0.5 / step + 1e-3).floor() as i64;
    if r == 0 {
        return out;
    }
    let near = |src: &[bool], all: bool| -> Vec<bool> {
        let mut o = vec![false; cols * rows];
        for j in 0..rows as i64 {
            for i in 0..cols as i64 {
                let mut v = all;
                'n: for dj in -r..=r {
                    for di in -r..=r {
                        let (a, b) = (i + di, j + dj);
                        let inside = a >= 0 && b >= 0 && a < cols as i64 && b < rows as i64;
                        let x = inside && src[b as usize * cols + a as usize];
                        // Off the grid counts as covered for the shrinking, so a cover at the
                        // border is kept.
                        let x = x || (!inside && all);
                        if all && !x {
                            v = false;
                            break 'n;
                        }
                        if !all && x {
                            v = true;
                            break 'n;
                        }
                    }
                }
                o[j as usize * cols + i as usize] = v;
            }
        }
        o
    };
    let shrunk = near(&out, true);
    let grown = near(&shrunk, false);
    // Grown back only where it was.
    grown.iter().zip(&out).map(|(g, o)| *g && *o).collect()
}

/// Whether things over a model (`cover`, in its coordinates) keep snow off any of it.
pub fn cover_matters(triangles: &[Tri], cover: &[Tri], s: &SnowSettings) -> bool {
    if cover.is_empty() {
        return false;
    }
    let Some(mut top) = Top::new(triangles, LODS[0].1) else { return false };
    top.without_thin(THIN);
    let min_up = s.max_slope.clamp(1.0, 89.0).to_radians().cos() * 0.98;
    covered(&top, cover).iter().enumerate().any(|(k, c)| *c && top.up[k] >= min_up)
}

/// The snow on `triangles` (a building's surfaces in its model's coordinates), on a grid of
/// `step` metres: smaller steps follow the roof more closely and make more triangles.
pub fn snow_mesh(triangles: &[[[f32; 3]; 3]], s: &SnowSettings, step: f32) -> SnowMesh {
    snow_mesh_under(triangles, &[], s, step)
}

/// [`snow_mesh`] where other things (`cover`, in the same coordinates) are over parts of it:
/// no snow lies under them.
pub fn snow_mesh_under(triangles: &[Tri], cover: &[Tri], s: &SnowSettings, step: f32) -> SnowMesh {
    let Some(mut top) = Top::new(triangles, step.max(0.02)) else { return SnowMesh::default() };
    top.without_thin(THIN);
    let hidden = covered(&top, cover);
    let (cols, rows, step) = (top.cols, top.rows, top.step);
    let h = &top.height;
    let at = |i: usize, j: usize| j * cols + i;
    let tan = s.max_slope.clamp(1.0, 89.0).to_radians().tan();
    let min_up = s.max_slope.clamp(1.0, 89.0).to_radians().cos();
    // A cell holds snow when its corners lie on one surface that is not too steep.
    let (ccols, crows) = (cols - 1, rows - 1);
    let mut cell = vec![false; ccols * crows];
    for j in 0..crows {
        for i in 0..ccols {
            let c = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
            if c.iter().any(|&k| h[k] == f32::NEG_INFINITY || hidden[k] || top.up[k] < min_up * 0.98) {
                continue;
            }
            let gx = (h[c[1]] - h[c[0]] + h[c[3]] - h[c[2]]) * 0.5 / step;
            let gz = (h[c[2]] - h[c[0]] + h[c[3]] - h[c[1]]) * 0.5 / step;
            // A ridge may run through a cell; a step may not.
            let bend = (h[c[0]] + h[c[3]] - h[c[1]] - h[c[2]]).abs();
            cell[j * ccols + i] = (gx * gx + gz * gz).sqrt() <= tan * 1.02 && bend < step * tan;
        }
    }
    let has = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < ccols && (j as usize) < crows && cell[j as usize * ccols + i as usize];
    // Points where the snow ends at a drop: next to a cell without snow that goes down from
    // there, or that has nothing under it.
    let drop_by = step * tan + 0.05;
    let mut edge_point = vec![false; cols * rows];
    for j in 0..rows {
        for i in 0..cols {
            let k = at(i, j);
            if h[k] == f32::NEG_INFINITY || hidden[k] {
                edge_point[k] = true;
                continue;
            }
            for (ci, cj) in [(i as i64 - 1, j as i64 - 1), (i as i64, j as i64 - 1), (i as i64 - 1, j as i64), (i as i64, j as i64)] {
                if has(ci, cj) {
                    continue;
                }
                if ci < 0 || cj < 0 || ci as usize >= ccols || cj as usize >= crows {
                    edge_point[k] = true;
                    break;
                }
                let (ci, cj) = (ci as usize, cj as usize);
                if [at(ci, cj), at(ci + 1, cj), at(ci, cj + 1), at(ci + 1, cj + 1)].iter().any(|&c| h[c] < h[k] - drop_by) {
                    edge_point[k] = true;
                    break;
                }
            }
        }
    }
    // Distance to the nearest of those points over the same surface, in two passes over the
    // grid: the edge of a chimney's top is no edge for the roof beside it.
    let joined = |k: usize, n: usize| (h[k] - h[n]).abs() <= drop_by * 1.5;
    let mut dist: Vec<f32> = edge_point.iter().map(|e| if *e { 0.0 } else { f32::MAX }).collect();
    let diag = step * std::f32::consts::SQRT_2;
    for j in 0..rows {
        for i in 0..cols {
            let k = at(i, j);
            let mut d = dist[k];
            let mut from = |n: usize, by: f32| {
                if joined(k, n) {
                    d = d.min(dist[n] + by);
                }
            };
            if i > 0 {
                from(k - 1, step);
            }
            if j > 0 {
                from(k - cols, step);
                if i > 0 {
                    from(k - cols - 1, diag);
                }
                if i + 1 < cols {
                    from(k - cols + 1, diag);
                }
            }
            dist[k] = d;
        }
    }
    for j in (0..rows).rev() {
        for i in (0..cols).rev() {
            let k = at(i, j);
            let mut d = dist[k];
            let mut from = |n: usize, by: f32| {
                if joined(k, n) {
                    d = d.min(dist[n] + by);
                }
            };
            if i + 1 < cols {
                from(k + 1, step);
            }
            if j + 1 < rows {
                from(k + cols, step);
                if i + 1 < cols {
                    from(k + cols + 1, diag);
                }
                if i > 0 {
                    from(k + cols - 1, diag);
                }
            }
            dist[k] = d;
        }
    }
    let slope_start = s.max_slope * 0.7;
    let held: Vec<f32> = (0..cols * rows).map(|k| 1.0 - smoothstep(slope_start, s.max_slope, top.up[k].clamp(0.0, 1.0).acos().to_degrees())).collect();
    // How much a slope holds, evened out over half a metre: a narrow flat strip on a steep roof
    // holds no more than the roof round it.
    let held = blur(&held, &h, cols, rows, (SLOPE_SPREAD / step).round() as usize);
    let depth: Vec<f32> = (0..cols * rows)
        .map(|k| {
            if h[k] == f32::NEG_INFINITY {
                return 0.0;
            }
            let t = (dist[k] / s.edge.max(step)).min(1.0);
            let rounded = 1.0 - (1.0 - t) * (1.0 - t);
            s.depth.max(0.0) * rounded * held[k]
        })
        .collect();
    let lit = |i: usize, j: usize| {
        let c = [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
        cell[j * ccols + i] && c.iter().any(|&k| depth[k] > 0.002)
    };
    // Cells next to the snow where something rises out of the surface (a chimney, a mast, the
    // wall of a dormer) take the surface on under it, one cell far: the snow then meets the
    // thing where it really stands, not at the edge of a cell. Each keeps the cell it goes on
    // from, and the heights of its corners on that surface.
    let mut under: Vec<Option<(usize, [f32; 4])>> = vec![None; ccols * crows];
    for j in 0..crows {
        for i in 0..ccols {
            if cell[j * ccols + i] || [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)].iter().any(|&k| hidden[k]) {
                continue;
            }
            for (di, dj) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1)] {
                let (li, lj) = (i as i64 + di, j as i64 + dj);
                if li < 0 || lj < 0 || li as usize >= ccols || lj as usize >= crows || !lit(li as usize, lj as usize) {
                    continue;
                }
                let (li, lj) = (li as usize, lj as usize);
                let base = h[at(li, lj)];
                let gx = (h[at(li + 1, lj)] - base + h[at(li + 1, lj + 1)] - h[at(li, lj + 1)]) * 0.5 / step;
                let gz = (h[at(li, lj + 1)] - base + h[at(li + 1, lj + 1)] - h[at(li + 1, lj)]) * 0.5 / step;
                let mut corners = [0.0f32; 4];
                let mut rises = true;
                for (n, (ci, cj)) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].into_iter().enumerate() {
                    let plane = base + gx * (ci as f32 - li as f32) * step + gz * (cj as f32 - lj as f32) * step;
                    let real = h[at(ci, cj)];
                    // Going down there is an edge, not something rising.
                    if real < plane - drop_by * 0.5 {
                        rises = false;
                        break;
                    }
                    corners[n] = real.min(plane);
                }
                if rises {
                    under[j * ccols + i] = Some((lj * ccols + li, corners));
                    break;
                }
            }
        }
    }
    let mut out = SnowMesh::default();
    let mut index = vec![u32::MAX; cols * rows];
    let mut point = |out: &mut SnowMesh, i: usize, j: usize, under: bool| -> u32 {
        let k = at(i, j);
        let p = [top.lo[0] + i as f32 * step, h[k] + if under { 0.0 } else { depth[k] }, top.lo[1] + j as f32 * step];
        if under {
            out.points.push(p);
            return out.points.len() as u32 - 1;
        }
        if index[k] == u32::MAX {
            out.points.push(p);
            index[k] = out.points.len() as u32 - 1;
        }
        index[k]
    };
    let face = |out: &mut SnowMesh, t: [u32; 3], facing: [f32; 3]| {
        let [a, b, c] = t.map(|k| out.points[k as usize]);
        // Counter-clockwise from the side that shows: the cross product points away from it.
        let n = cross(sub(b, a), sub(c, a));
        out.triangles.push(if dot(n, facing) > 0.0 { [t[0], t[2], t[1]] } else { t });
    };
    for j in 0..crows {
        for i in 0..ccols {
            if !lit(i, j) {
                continue;
            }
            let [p00, p10, p01, p11] = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].map(|(a, b)| point(&mut out, a, b, false));
            face(&mut out, [p00, p10, p01], [0.0, 1.0, 0.0]);
            face(&mut out, [p11, p01, p10], [0.0, 1.0, 0.0]);
            // Sides next to cells without snow, where the cover is not down to nothing.
            for (di, dj, a, b, out_dir) in [(0i64, -1i64, (i, j), (i + 1, j), [0.0, 0.0, -1.0]), (1, 0, (i + 1, j), (i + 1, j + 1), [1.0, 0.0, 0.0]), (0, 1, (i + 1, j + 1), (i, j + 1), [0.0, 0.0, 1.0]), (-1, 0, (i, j + 1), (i, j), [-1.0, 0.0, 0.0])] {
                let (ni, nj) = (i as i64 + di, j as i64 + dj);
                if ni >= 0 && nj >= 0 && (ni as usize) < ccols && (nj as usize) < crows && (lit(ni as usize, nj as usize) || under[nj as usize * ccols + ni as usize].is_some()) {
                    continue;
                }
                if depth[at(a.0, a.1)].max(depth[at(b.0, b.1)]) <= 0.002 {
                    continue;
                }
                let (ta, tb) = (point(&mut out, a.0, a.1, false), point(&mut out, b.0, b.1, false));
                let (ua, ub) = (point(&mut out, a.0, a.1, true), point(&mut out, b.0, b.1, true));
                face(&mut out, [ta, tb, ub], out_dir);
                face(&mut out, [ta, ub, ua], out_dir);
            }
        }
    }
    for j in 0..crows {
        for i in 0..ccols {
            let Some((from, corners)) = under[j * ccols + i] else { continue };
            let (fi, fj) = (from % ccols, from / ccols);
            let full = [(fi, fj), (fi + 1, fj), (fi, fj + 1), (fi + 1, fj + 1)].iter().map(|&(a, b)| depth[at(a, b)]).fold(0.0f32, f32::max);
            let mut p = [0u32; 4];
            for (n, (ci, cj)) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].into_iter().enumerate() {
                let k = at(ci, cj);
                // Corners the snow shares with the cell it goes on from are its own points.
                p[n] = if index[k] != u32::MAX && (h[k] - corners[n]).abs() < 1e-4 {
                    index[k]
                } else {
                    out.points.push([top.lo[0] + ci as f32 * step, corners[n] + full, top.lo[1] + cj as f32 * step]);
                    out.points.len() as u32 - 1
                };
            }
            face(&mut out, [p[0], p[1], p[2]], [0.0, 1.0, 0.0]);
            face(&mut out, [p[3], p[2], p[1]], [0.0, 1.0, 0.0]);
        }
    }
    out
}

/// The LODs of a snow model, finest first: resolution, step of the grid in metres, and how many
/// metres the surface may move when it is made of fewer triangles.
const LODS: [(f32, f32, f32); 4] = [(1.0, 0.15, 0.006), (2.0, 0.3, 0.02), (4.0, 0.7, 0.05), (8.0, 1.5, 0.12)];

/// The snow on `triangles` for each LOD of the model: its resolution and the cover, made of as
/// few triangles as keep its shape. Empty when no snow lies on them.
pub fn snow_lods(triangles: &[[[f32; 3]; 3]], s: &SnowSettings) -> Vec<(f32, SnowMesh)> {
    snow_lods_under(triangles, &[], s)
}

/// [`snow_lods`] with things over parts of the model (see [`snow_mesh_under`]).
pub fn snow_lods_under(triangles: &[Tri], cover: &[Tri], s: &SnowSettings) -> Vec<(f32, SnowMesh)> {
    let mut out = Vec::new();
    for (resolution, step, tolerance) in LODS {
        let m = snow_mesh_under(triangles, cover, s, step);
        if m.triangles.is_empty() {
            break;
        }
        let (points, triangles) = crate::mesh_simplify::simplify(&m.points, &m.triangles, tolerance);
        out.push((resolution, SnowMesh { points, triangles }));
    }
    out
}

/// What the snow looks like: its texture and material (paths on the work drive) and the metres
/// one repeat of the texture covers.
#[derive(Clone, Debug, PartialEq)]
pub struct SnowLook {
    pub texture: String,
    pub material: String,
    pub tile: f32,
    /// Smooth shading over gentle bends; flat faces without.
    pub smooth: bool,
}

/// Degrees between two faces beyond which their edge stays sharp when the shading is smooth.
const SMOOTH_ANGLE: f32 = 40.0;

/// The snow textures of Sakhal.
pub const SAKHAL_SNOW: &str = r"dz\surfaces_sakhal\data\objects\sakhal_snow_co.paa";
pub const SAKHAL_SNOW_NORMAL: &str = r"dz\surfaces_sakhal\data\objects\sakhal_snow_nohq.paa";

/// The P3D model of the snow `lods`. Its points are counted from the building's origin; the
/// texture is laid from above, so neighbouring roofs match.
pub fn snow_model(lods: &[(f32, SnowMesh)], look: &SnowLook) -> forest_core::mlod::Model {
    use forest_core::mlod::{Face, Lod, Model, Vertex};
    let mut model = Model::default();
    for (resolution, m) in lods {
        let mut lod = Lod::new(*resolution);
        // The normal of each corner of each triangle; stored the other way round, as the game's
        // own models have them (see `Lod::add_triangles`). Smooth: the mean of the triangles
        // round the point that face nearly the same way, so sharp edges stay sharp. Flat: the
        // triangle's own.
        let unit = |n: [f32; 3]| {
            let l = dot(n, n).sqrt();
            if l > 1e-12 { n.map(|v| v / l) } else { [0.0, -1.0, 0.0] }
        };
        let faces: Vec<[f32; 3]> = m.triangles.iter().map(|t| {
            let [a, b, c] = t.map(|k| m.points[k as usize]);
            unit(cross(sub(b, a), sub(c, a)))
        }).collect();
        let mut round: Vec<Vec<usize>> = vec![Vec::new(); m.points.len()];
        for (f, t) in m.triangles.iter().enumerate() {
            for &k in t {
                round[k as usize].push(f);
            }
        }
        let same = SMOOTH_ANGLE.to_radians().cos();
        let mut index: HashMap<(u32, [i32; 3]), u32> = HashMap::new();
        let mut corner = |lod: &mut Lod, f: usize, k: u32| -> u32 {
            let n = if look.smooth {
                let mut sum = [0.0f32; 3];
                for &g in round[k as usize].iter().filter(|&&g| dot(faces[g], faces[f]) >= same) {
                    for (x, v) in sum.iter_mut().zip(faces[g]) {
                        *x += v;
                    }
                }
                unit(sum)
            } else {
                faces[f]
            };
            let key = (k, n.map(|v| (v * 1e4).round() as i32));
            *index.entry(key).or_insert_with(|| {
                lod.normals.push(n);
                lod.normals.len() as u32 - 1
            })
        };
        lod.points = m.points.iter().map(|p| (*p, 0)).collect();
        let tile = look.tile.max(0.1);
        for (f, t) in m.triangles.iter().enumerate() {
            let mut vertices = [Vertex::default(); 4];
            for (k, &i) in t.iter().enumerate() {
                let p = m.points[i as usize];
                vertices[k] = Vertex { point: i, normal: corner(&mut lod, f, i), uv: [p[0] / tile, -p[2] / tile] };
            }
            lod.faces.push(Face { count: 3, vertices, flags: 0, texture: look.texture.clone(), material: look.material.clone() });
        }
        model.lods.push(lod);
    }
    model
}
/// The surfaces of a building that snow can lie on, in its model's coordinates: the triangles of
/// its most detailed visual LOD without the see-through ones. `None` when it cannot be read.
pub fn model_triangles(db: &ModelDb, model: &str) -> Option<Vec<[[f32; 3]; 3]>> {
    let file = db.file(model);
    let bytes = std::fs::read(&file).ok()?;
    let mesh = dayz_road_tool::mesh3d::parse(&bytes).ok()?;
    // A binarised model is stored round its centre; a source model round its origin.
    let c = if bytes.starts_with(b"ODOL") { db.get(model).center } else { [0.0; 3] };
    let see_through = |t: &str| {
        let t = t.to_ascii_lowercase();
        t.contains("_ca.") || t.ends_with("_ca") || t.contains("glass") || t.contains("ca)")
    };
    let mut out = Vec::new();
    for s in mesh.surfaces.iter().filter(|s| !see_through(&s.texture)) {
        for t in s.positions.chunks_exact(3) {
            out.push([0, 1, 2].map(|k| [t[k][0] + c[0], t[k][1] + c[1], t[k][2] + c[2]]));
        }
    }
    (!out.is_empty()).then_some(out)
}

/// The folder of the map (`P:\<map id>\generated_snow`) the snow models are written to. It is
/// packed into a PBO of its own at Build (`build::MAP_PARTS`).
pub const FOLDER: &str = "generated_snow";

/// The generator "Snow on buildings": a cover of snow on the buildings and other things in its
/// area, of the groups chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnowGen {
    /// Metres of snow on flat roofs.
    pub depth: f32,
    /// Degrees; steeper roofs hold no snow.
    pub max_slope: f32,
    /// Metres from an edge to where the snow is at its full depth.
    pub edge: f32,
    /// The snow textures of Sakhal instead of the map's own (Sakhal is part of the Frostline DLC).
    pub sakhal: bool,
    /// Smooth shading of the snow over gentle bends (sharp edges stay sharp); flat faces without.
    pub smooth: bool,
    /// Houses, halls and towers.
    pub buildings: bool,
    /// Other structures and props: sheds, shelters, containers, tanks, tents, piles, crates.
    pub props: bool,
    /// Wrecks of cars and other vehicles.
    pub wrecks: bool,
    /// Walls and fences.
    pub walls: bool,
    /// Rocks and stones.
    pub rocks: bool,
}

impl Default for SnowGen {
    fn default() -> SnowGen {
        let s = SnowSettings::default();
        SnowGen { depth: s.depth, max_slope: s.max_slope, edge: s.edge, sakhal: false, smooth: true, buildings: true, props: true, wrecks: true, walls: false, rocks: false }
    }
}

impl SnowGen {
    pub fn settings(&self) -> SnowSettings {
        SnowSettings { depth: self.depth.clamp(0.01, 2.0), max_slope: self.max_slope.clamp(1.0, 85.0), edge: self.edge.clamp(0.0, 5.0) }
    }
    /// Whether things of `group` get snow.
    pub fn takes(&self, group: Group) -> bool {
        match group {
            Group::Buildings => self.buildings,
            Group::Props => self.props,
            Group::Wrecks => self.wrecks,
            Group::Walls => self.walls,
            Group::Rocks => self.rocks,
        }
    }
}

/// The groups of things snow can be put on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Buildings,
    Props,
    Wrecks,
    Walls,
    Rocks,
}

/// The group of the model `path`; `None` for what never gets snow nor keeps it off: trees and
/// bushes, and the snow itself. Roads, rails, water and decals lie flat or under the snow
/// (`Group` is `None` for them too, but they still keep snow off what is under them, as a bridge
/// does).
pub fn group_of(path: &str, info: &crate::model_info::ModelInfo) -> Option<Group> {
    let p = crate::objects::ObjectStore::normalize_path(path);
    if is_snow(&p) || crate::check::is_plant(&p) || p.contains("decal") {
        return None;
    }
    // The parts of generated roads, bridges and tunnels.
    if p.split('\\').nth(1).is_some_and(crate::road_net::packing::is_folder) {
        return None;
    }
    Some(match crate::world::object_group(&p) {
        Some(0) | Some(3) | Some(6) => return None,
        Some(2) => Group::Walls,
        Some(4) => Group::Rocks,
        Some(5) => Group::Wrecks,
        Some(1) if crate::check::is_house(&p, info) => Group::Buildings,
        _ => Group::Props,
    })
}

/// Whether a model keeps snow off what is under it: anything but trees, bushes and snow.
fn shelters(path: &str) -> bool {
    !is_snow(path) && !crate::check::is_plant(path)
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The model of the snow on `building` (a path on the work drive) made with `g`: named after the
/// building and the settings, so another depth makes another model and the same one is made once.
pub fn model_name(map_id: &str, building: &str, g: &SnowGen) -> String {
    let building = crate::objects::ObjectStore::normalize_path(building);
    let stem = building.rsplit('\\').next().unwrap_or(&building).trim_end_matches(".p3d");
    let s = g.settings();
    let key = format!("{building}|{}|{}|{}|{}|{}|{}", s.depth, s.max_slope, s.edge, g.sakhal, g.smooth, VERSION);
    format!("{}\\{FOLDER}\\{stem}_{:08x}.p3d", map_id.to_ascii_lowercase(), fnv(key.as_bytes()) as u32)
}

/// Bumped when the way the cover is made changes, so models of earlier versions are made again.
const VERSION: u32 = 1;

/// Whether `model` is a snow model made by this generator.
pub fn is_snow(model: &str) -> bool {
    let m = crate::objects::ObjectStore::normalize_path(model);
    m.contains(&format!("\\{FOLDER}\\"))
}

/// The things of a world that get snow with `g`, inside `area`: their ids, the objects and their
/// models.
pub fn buildings(w: &World, db: &ModelDb, g: &SnowGen, area: Option<&PolygonIndex>) -> Vec<(u32, Obj, String)> {
    w.objects
        .iter()
        .filter(|(_, o)| w.object_exported(o) && area.is_none_or(|a| a.contains(o.x, o.z)))
        .filter_map(|(id, o)| {
            let path = w.objects.model_path(o);
            let info = db.get(path);
            (info.known && group_of(path, &info).is_some_and(|k| g.takes(k))).then(|| (id, *o, path.to_string()))
        })
        .collect()
}

/// The box of `o` in the world, from the box of its model `info` (lowest and highest corner).
fn world_box(w: &World, o: &Obj, info: &crate::model_info::ModelInfo) -> ([f32; 3], [f32; 3]) {
    let m = crate::objects::rotation(o.yaw, o.pitch, o.roll, o.scale);
    let y = crate::objects::ObjectStore::origin_y(o, &w.height);
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for c in 0..8 {
        let p = [if c & 1 == 0 { info.min[0] } else { info.max[0] }, if c & 2 == 0 { info.min[1] } else { info.max[1] }, if c & 4 == 0 { info.min[2] } else { info.max[2] }];
        let q = [o.x, y, o.z];
        for k in 0..3 {
            let v = q[k] + m[0][k] * p[0] + m[1][k] * p[1] + m[2][k] * p[2];
            lo[k] = lo[k].min(v);
            hi[k] = hi[k].max(v);
        }
    }
    (lo, hi)
}

/// The things of a world that keep snow off what is under them, found by place, with the
/// surfaces of their models read once.
struct Scene<'a> {
    w: &'a World,
    db: &'a ModelDb,
    things: Vec<(u32, Obj, &'a str, [f32; 3], [f32; 3])>,
    grid: HashMap<(i32, i32), Vec<usize>>,
    surfaces: std::sync::Mutex<HashMap<String, Option<std::sync::Arc<Vec<Tri>>>>>,
}

/// Metres of a square of [`Scene::grid`].
const CELL: f32 = 32.0;

impl<'a> Scene<'a> {
    fn new(w: &'a World, db: &'a ModelDb) -> Scene<'a> {
        let mut things = Vec::new();
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (id, o) in w.objects.iter().filter(|(_, o)| w.object_exported(o)) {
            let path = w.objects.model_path(o);
            let info = db.get(path);
            if !info.known || !shelters(path) {
                continue;
            }
            let (lo, hi) = world_box(w, o, &info);
            for j in (lo[2] / CELL).floor() as i32..=(hi[2] / CELL).floor() as i32 {
                for i in (lo[0] / CELL).floor() as i32..=(hi[0] / CELL).floor() as i32 {
                    grid.entry((i, j)).or_default().push(things.len());
                }
            }
            things.push((id, *o, path, lo, hi));
        }
        Scene { w, db, things, grid, surfaces: Default::default() }
    }

    fn surfaces(&self, model: &str) -> Option<std::sync::Arc<Vec<Tri>>> {
        if let Some(s) = self.surfaces.lock().unwrap().get(model) {
            return s.clone();
        }
        let s = model_triangles(self.db, model).map(std::sync::Arc::new);
        self.surfaces.lock().unwrap().insert(model.to_string(), s.clone());
        s
    }

    /// The surfaces of other things over object `id` (`o`, of model `path`), in its model's
    /// coordinates: those of things that reach over it.
    fn over(&self, id: u32, o: &Obj, path: &str) -> Vec<Tri> {
        let info = self.db.get(path);
        let (lo, hi) = world_box(self.w, o, &info);
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let m = crate::objects::rotation(o.yaw, o.pitch, o.roll, o.scale);
        let origin = [o.x, crate::objects::ObjectStore::origin_y(o, &self.w.height), o.z];
        let s2 = (o.scale * o.scale).max(1e-6);
        // World to the model's coordinates: the columns of `m` are its axes, `scale` long.
        let local = |q: [f32; 3]| {
            let d = sub(q, origin);
            [dot(m[0], d) / s2, dot(m[1], d) / s2, dot(m[2], d) / s2]
        };
        for j in (lo[2] / CELL).floor() as i32..=(hi[2] / CELL).floor() as i32 {
            for i in (lo[0] / CELL).floor() as i32..=(hi[0] / CELL).floor() as i32 {
                for &t in self.grid.get(&(i, j)).into_iter().flatten() {
                    let (oid, other, opath, olo, ohi) = &self.things[t];
                    if *oid == id || !seen.insert(t) {
                        continue;
                    }
                    // Over it in plan, and reaching higher than its bottom.
                    if olo[0] > hi[0] || ohi[0] < lo[0] || olo[2] > hi[2] || ohi[2] < lo[2] || ohi[1] < lo[1] + OVER {
                        continue;
                    }
                    let Some(tris) = self.surfaces(opath) else { continue };
                    let om = crate::objects::rotation(other.yaw, other.pitch, other.roll, other.scale);
                    let oo = [other.x, crate::objects::ObjectStore::origin_y(other, &self.w.height), other.z];
                    let world = |p: [f32; 3]| [0, 1, 2].map(|k| oo[k] + om[0][k] * p[0] + om[1][k] * p[1] + om[2][k] * p[2]);
                    for tri in tris.iter() {
                        let q = tri.map(|p| local(world(p)));
                        let (x0, x1) = (q.iter().map(|p| p[0]).fold(f32::MAX, f32::min), q.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
                        let (z0, z1) = (q.iter().map(|p| p[2]).fold(f32::MAX, f32::min), q.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
                        let y1 = q.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                        if x1 < info.min[0] || x0 > info.max[0] || z1 < info.min[2] || z0 > info.max[2] || y1 < info.min[1] + OVER {
                            continue;
                        }
                        out.push(q);
                    }
                }
            }
        }
        out
    }

    /// The snow model of object `id`, and the surfaces over it when they keep some snow off it
    /// (then the model is its own, named after them too).
    fn plan(&self, g: &SnowGen, id: u32, o: &Obj, path: &str) -> (String, Vec<Tri>) {
        let shared = model_name(&self.w.meta.map_id, path, g);
        let over = self.over(id, o, path);
        if over.is_empty() {
            return (shared, over);
        }
        let Some(tris) = self.surfaces(path) else { return (shared, Vec::new()) };
        if !cover_matters(&tris, &over, &g.settings()) {
            return (shared, Vec::new());
        }
        let bytes: Vec<u8> = over.iter().flatten().flatten().flat_map(|v| ((v * 100.0).round() as i32).to_le_bytes()).collect();
        (format!("{}_{:08x}.p3d", shared.trim_end_matches(".p3d"), fnv(&bytes) as u32), over)
    }
}

/// The look of the snow of a map: its own texture and material, or those of Sakhal.
fn look(map_id: &str, sakhal: bool, smooth: bool) -> SnowLook {
    let data = format!("{}\\{FOLDER}\\data", map_id.to_ascii_lowercase());
    if sakhal {
        SnowLook { texture: SAKHAL_SNOW.into(), material: format!("{data}\\snow_sakhal.rvmat"), tile: 4.0, smooth }
    } else {
        SnowLook { texture: format!("{data}\\snow_co.paa"), material: format!("{data}\\snow.rvmat"), tile: 4.0, smooth }
    }
}

/// A picture of snow that repeats without seams: white with a blue tint, a few soft dents and
/// fine grain.
fn snow_picture(size: usize) -> Vec<u8> {
    // Value noise on a grid that wraps round, `cells` across.
    let noise = |x: f32, y: f32, cells: usize, seed: u64| -> f32 {
        let value = |i: usize, j: usize| {
            let h = fnv(&[(i % cells) as u64, (j % cells) as u64, seed].map(|v| v.to_le_bytes()).concat());
            (h >> 40) as f32 / (1u64 << 24) as f32
        };
        let (fx, fy) = (x * cells as f32, y * cells as f32);
        let (i, j) = (fx.floor() as usize, fy.floor() as usize);
        let (tx, ty) = (fx - i as f32, fy - j as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let top = value(i, j) * (1.0 - sx) + value(i + 1, j) * sx;
        let bottom = value(i, j + 1) * (1.0 - sx) + value(i + 1, j + 1) * sx;
        top * (1.0 - sy) + bottom * sy
    };
    let mut out = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (u, v) = (x as f32 / size as f32, y as f32 / size as f32);
            let soft = noise(u, v, 4, 1) * 0.5 + noise(u, v, 8, 2) * 0.3 + noise(u, v, 16, 3) * 0.2;
            let grain = noise(u, v, 128, 4);
            let shade = 0.84 + (soft - 0.5) * 0.06 + (grain - 0.5) * 0.03;
            let c = |base: f32| (base * shade * 255.0).clamp(0.0, 255.0) as u8;
            out.extend([c(0.95), c(0.97), c(1.0), 255]);
        }
    }
    out
}

/// Writes the textures and materials of the snow and the folder's config into `dir`
/// (`P:\<map id>\generated_snow`), where they are not there as they should be already.
fn write_look(dir: &Path, map_id: &str) -> Result<()> {
    let data = dir.join("data");
    std::fs::create_dir_all(&data)?;
    let flat = "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)";
    let files: [(&str, Box<dyn Fn() -> Vec<u8>>); 3] = [
        ("snow_co.paa", Box::new(|| crate::paa_write::encode(&snow_picture(256), 256, 256, crate::paa_write::Format::Dxt1))),
        ("snow.rvmat", Box::new(move || crate::road_net::structure::snow_material(flat).into_bytes())),
        ("snow_sakhal.rvmat", Box::new(|| crate::road_net::structure::snow_material(SAKHAL_SNOW_NORMAL).into_bytes())),
    ];
    for (name, make) in files {
        let file = data.join(name);
        let bytes = make();
        if std::fs::read(&file).ok().as_ref() != Some(&bytes) {
            crate::fsutil::atomic_write(&file, &bytes)?;
        }
    }
    let config = format!(
        "class CfgPatches\n{{\n\tclass {}_{FOLDER}\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\"}};\n\t}};\n}};\n",
        map_id
    );
    let file = dir.join("config.cpp");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(config.as_str()) {
        crate::fsutil::atomic_write(&file, config.as_bytes())?;
    }
    Ok(())
}

/// Makes the snow model `name` from `triangles` (with `over` keeping snow off parts of it) on the
/// work drive `root`, unless it is there. Returns whether there is one: a thing no snow can lie
/// on gets none.
fn make_model(db: &ModelDb, root: &Path, map_id: &str, name: &str, triangles: &[Tri], over: &[Tri], g: &SnowGen) -> Result<bool> {
    let file = root.join(name.replace('\\', "/"));
    if file.is_file() {
        return Ok(true);
    }
    let lods = snow_lods_under(triangles, over, &g.settings());
    if lods.is_empty() {
        return Ok(false);
    }
    let bytes = snow_model(&lods, &look(map_id, g.sakhal, g.smooth)).write();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::fsutil::atomic_write(&file, &bytes)?;
    db.forget(name);
    Ok(true)
}

/// Puts snow on `things` (from [`buildings`]): writes a snow model for each kind of thing into
/// the map's folder on the work drive `root` (those made before with the same settings are kept),
/// and returns an object of it for each thing, standing just as the thing does. A thing that
/// something else is over (a roof, a shelter) gets no snow there, in a model of its own.
pub fn snow_objects(w: &mut World, db: &ModelDb, g: &SnowGen, things: &[(u32, Obj, String)], root: &Path, job: &Job) -> Result<Vec<Obj>> {
    let map_id = w.meta.map_id.clone();
    anyhow::ensure!(!map_id.is_empty(), "The map has no id yet");
    anyhow::ensure!(root.is_dir(), "Work drive {} is not available", root.display());
    let dir = root.join(&map_id).join(FOLDER);
    write_look(&dir, &map_id)?;
    let (names, made) = {
        let scene = Scene::new(w, db);
        job.stage("Finding what is under roofs");
        let plans: Vec<(String, Vec<Tri>)> = things.par_iter().map(|(id, o, path)| scene.plan(g, *id, o, path)).collect();
        // One model per name, made from the first thing that has it.
        let mut todo: Vec<(&str, &str, &[Tri])> = Vec::new();
        let mut seen = HashSet::new();
        for ((_, _, path), (name, over)) in things.iter().zip(&plans) {
            if seen.insert(name.as_str()) {
                todo.push((name, path, over));
            }
        }
        job.stage(format!("Making {} snow models", todo.len()));
        let done = AtomicUsize::new(0);
        let made = todo
            .par_iter()
            .map(|&(name, path, over)| -> Result<(String, bool)> {
                job.check()?;
                let has = match scene.surfaces(path) {
                    Some(tris) => make_model(db, root, &map_id, name, &tris, over, g)?,
                    None => false,
                };
                let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                job.set_progress(n as f32 / todo.len() as f32);
                Ok((name.to_string(), has))
            })
            .collect::<Result<HashMap<_, _>>>()?;
        (plans.into_iter().map(|p| p.0).collect::<Vec<_>>(), made)
    };
    let mut out = Vec::new();
    for ((_, o, _), name) in things.iter().zip(names) {
        if made.get(&name).copied().unwrap_or(false) {
            out.push(Obj { model: w.objects.intern(&name), ..*o });
        }
    }
    Ok(out)
}

/// Before the map is written: makes the snow models the map's objects use that are not on the work
/// drive `root` (made on another computer, or deleted), from the building each stands on and the
/// settings of its generator, and takes away the snow models no object uses any more. With no
/// snow left, the folder goes, so Build leaves its PBO out. Returns the models made.
pub fn write_models(w: &World, db: &ModelDb, root: &Path) -> Result<usize> {
    let map_id = &w.meta.map_id;
    let dir = root.join(map_id).join(FOLDER);
    let used: HashSet<String> = w.objects.iter().filter(|(_, o)| w.object_exported(o)).map(|(_, o)| w.objects.model_path(o)).filter(|m| is_snow(m)).map(str::to_string).collect();
    if used.is_empty() {
        if dir.is_dir() {
            std::fs::remove_dir_all(&dir)?;
        }
        return Ok(0);
    }
    write_look(&dir, map_id)?;
    // The things by where they stand, to find the one under each snow model.
    let key = |o: &Obj| ((o.x * 100.0).round() as i64, (o.z * 100.0).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<(u32, &Obj, &str)>> = HashMap::new();
    for (id, o) in w.objects.iter() {
        let path = w.objects.model_path(o);
        if !is_snow(path) {
            at.entry(key(o)).or_default().push((id, o, path));
        }
    }
    let mut missing: Vec<(&str, &Obj, &SnowGen)> = Vec::new();
    let mut seen = HashSet::new();
    for gen in &w.generators {
        let crate::library::GeneratorKind::Snow(g) = &gen.kind else { continue };
        for o in gen.objects.iter().filter_map(|&i| w.objects.get(i)) {
            let name = w.objects.model_path(o);
            if is_snow(name) && !root.join(name.replace('\\', "/")).is_file() && seen.insert(name) {
                missing.push((name, o, g));
            }
        }
    }
    if missing.is_empty() {
        remove_unused(&dir, map_id, &used);
        return Ok(0);
    }
    let scene = Scene::new(w, db);
    let made = missing
        .par_iter()
        .map(|&(name, o, g)| -> Result<bool> {
            for &(id, thing, path) in at.get(&key(o)).into_iter().flatten() {
                if !name.starts_with(model_name(map_id, path, g).trim_end_matches(".p3d")) {
                    continue;
                }
                let (plan, over) = scene.plan(g, id, thing, path);
                if plan == name {
                    let Some(tris) = scene.surfaces(path) else { return Ok(false) };
                    return make_model(db, root, map_id, name, &tris, &over, g);
                }
            }
            Ok(false)
        })
        .collect::<Result<Vec<bool>>>()?;
    remove_unused(&dir, map_id, &used);
    Ok(made.into_iter().filter(|m| *m).count())
}

/// Takes away the snow models in `dir` no object uses (`used`): models of earlier settings.
fn remove_unused(dir: &Path, map_id: &str, used: &HashSet<String>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(".p3d") && !used.contains(&format!("{}\\{FOLDER}\\{name}", map_id.to_ascii_lowercase())) {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box from `lo` to `hi`, as twelve triangles.
    fn cuboid(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let p = |x: usize, y: usize, z: usize| [if x == 0 { lo[0] } else { hi[0] }, if y == 0 { lo[1] } else { hi[1] }, if z == 0 { lo[2] } else { hi[2] }];
        let quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| [[a, b, c], [a, c, d]];
        let mut out = Vec::new();
        out.extend(quad(p(0, 1, 0), p(1, 1, 0), p(1, 1, 1), p(0, 1, 1)));
        out.extend(quad(p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)));
        out.extend(quad(p(0, 0, 0), p(1, 0, 0), p(1, 1, 0), p(0, 1, 0)));
        out.extend(quad(p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)));
        out.extend(quad(p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)));
        out.extend(quad(p(1, 0, 0), p(1, 0, 1), p(1, 1, 1), p(1, 1, 0)));
        out
    }

    /// A gable roof over x from -w to w, z from 0 to `long`, its ridge `rise` over its eaves at 3 m.
    fn gable(w: f32, long: f32, rise: f32) -> Vec<[[f32; 3]; 3]> {
        let (e, r) = (3.0, 3.0 + rise);
        vec![[[-w, e, 0.0], [0.0, r, 0.0], [0.0, r, long]], [[-w, e, 0.0], [0.0, r, long], [-w, e, long]], [[w, e, 0.0], [0.0, r, long], [0.0, r, 0.0]], [[w, e, 0.0], [w, e, long], [0.0, r, long]]]
    }

    /// The height of the snow over the point (x, z): the highest of the cover there.
    fn snow_at(m: &SnowMesh, x: f32, z: f32) -> Option<f32> {
        m.points.iter().filter(|p| (p[0] - x).abs() < 0.051 && (p[2] - z).abs() < 0.051).map(|p| p[1]).fold(None, |a, y| Some(a.map_or(y, |a: f32| a.max(y))))
    }

    #[test]
    fn a_flat_roof_gets_an_even_cover_that_comes_down_to_nothing_at_its_edges() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.5 };
        let m = snow_mesh(&cuboid([0.0, 0.0, 0.0], [4.0, 3.0, 4.0]), &s, 0.1);
        assert!(!m.triangles.is_empty());
        // Full depth in the middle, nothing at the edge, all on the roof.
        assert!((snow_at(&m, 2.0, 2.0).unwrap() - 3.2).abs() < 1e-3);
        let edge = m.points.iter().filter(|p| p[0] < 0.01 || p[0] > 3.99).map(|p| p[1]).fold(0.0f32, f32::max);
        assert!((edge - 3.0).abs() < 1e-3, "{edge}");
        assert!(m.points.iter().all(|p| p[1] >= 3.0 - 1e-4 && p[1] <= 3.2 + 1e-4 && (-0.01..=4.01).contains(&p[0]) && (-0.01..=4.01).contains(&p[2])));
        // The cover faces up: seen from above its triangles are counter-clockwise, which puts
        // their cross product down.
        let down = m.triangles.iter().filter(|t| {
            let [a, b, c] = t.map(|k| m.points[k as usize]);
            cross(sub(b, a), sub(c, a))[1] < -1e-6
        });
        assert!(down.count() > m.triangles.len() / 2);
    }

    #[test]
    fn roofs_steeper_than_the_limit_hold_no_snow_and_gentler_ones_less() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.3 };
        // Roofs 4 m from eave to ridge: up to 70% of the limit the snow is as deep as on flat
        // ground, then thinner, and on a roof steeper than the limit there is none.
        let depth = |deg: f32| {
            let m = snow_mesh(&gable(4.0, 6.0, 4.0 * deg.to_radians().tan()), &s, 0.1);
            snow_at(&m, -2.0, 3.0).map(|y| y - (3.0 + 2.0 * deg.to_radians().tan()))
        };
        assert!((depth(30.0).unwrap() - 0.2).abs() < 1e-3);
        let d = depth(40.0).unwrap();
        assert!(d > 0.1 && d < 0.19, "{d}");
        assert!(snow_mesh(&gable(4.0, 6.0, 4.0 * 60f32.to_radians().tan()), &s, 0.1).triangles.is_empty());
    }

    #[test]
    fn snow_lies_deep_against_a_chimney_and_not_under_the_eaves() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.6 };
        let mut house = cuboid([0.0, 0.0, 0.0], [6.0, 3.0, 6.0]);
        // A chimney in the middle, and a sill under the overhang of the roof.
        house.extend(cuboid([2.5, 3.0, 2.5], [3.5, 4.0, 3.5]));
        house.extend(cuboid([6.0, 1.0, 1.0], [6.5, 1.1, 2.0]));
        house.extend(cuboid([6.0, 3.0, 0.0], [7.0, 3.05, 6.0]));
        let m = snow_mesh(&house, &s, 0.1);
        // Right beside the chimney the snow is as deep as anywhere.
        assert!((snow_at(&m, 2.4, 3.0).unwrap() - 3.2).abs() < 1e-3);
        // On the chimney's own top it is thin, being small.
        assert!(snow_at(&m, 3.0, 3.0).unwrap() < 4.2);
        // Nothing reaches the sill under the overhang.
        assert!(m.points.iter().all(|p| p[1] > 2.9));
    }

    #[test]
    fn the_snow_model_has_fewer_triangles_in_each_lod_and_reads_back() {
        let mut house = cuboid([0.0, 0.0, 0.0], [6.0, 3.0, 8.0]);
        house.extend(cuboid([2.5, 3.0, 2.5], [3.5, 4.0, 3.5]));
        let lods = snow_lods(&house, &SnowSettings::default());
        assert_eq!(lods.iter().map(|l| l.0).collect::<Vec<_>>(), [1.0, 2.0, 4.0, 8.0]);
        assert!(lods.windows(2).all(|w| w[1].1.triangles.len() <= w[0].1.triangles.len()));
        // Made of far fewer triangles than the grid, still on the roof.
        assert!(lods[0].1.triangles.len() < snow_mesh(&house, &SnowSettings::default(), 0.15).triangles.len() / 3);
        assert!(lods[0].1.points.iter().all(|p| p[1] >= 3.0 - 1e-4 && p[1] <= 4.0 + 0.12 + 1e-3));
        let look = SnowLook { texture: SAKHAL_SNOW.into(), material: r"map\snow\snow.rvmat".into(), tile: 4.0, smooth: true };
        let bytes = snow_model(&lods, &look).write();
        // Shading: flat gives each face its own normal; smooth shares them over gentle bends but
        // keeps the edge between the top and the sides sharp.
        let flat = snow_model(&lods, &SnowLook { smooth: false, ..look.clone() });
        let smooth = forest_core::mlod::Model::read(&bytes).unwrap();
        let normal_of = |l: &forest_core::mlod::Lod, f: &forest_core::mlod::Face, k: usize| l.normals[f.vertices[k].normal as usize];
        let face_normal = |l: &forest_core::mlod::Lod, f: &forest_core::mlod::Face| {
            let [a, b, c] = [0, 1, 2].map(|k| l.points[f.vertices[k].point as usize].0);
            let n = cross(sub(b, a), sub(c, a));
            n.map(|v| v / dot(n, n).sqrt())
        };
        let (fl, sl) = (&flat.lods[0], &smooth.lods[0]);
        assert!(fl.faces.iter().all(|f| (0..3).all(|k| dot(normal_of(fl, f, k), face_normal(fl, f)) > 0.9999)));
        assert!(sl.normals.len() < fl.normals.len());
        // Sides (upright faces) keep normals across, never bent up by the top next to them.
        for f in sl.faces.iter().filter(|f| face_normal(sl, f)[1].abs() < 0.1) {
            assert!((0..3).all(|k| normal_of(sl, f, k)[1].abs() < 0.5), "{:?}", (0..3).map(|k| normal_of(sl, f, k)).collect::<Vec<_>>());
        }
        let back = forest_core::mlod::Model::read(&bytes).unwrap();
        assert_eq!(back.lods.len(), 4);
        assert_eq!(back.lods[0].faces.len(), lods[0].1.triangles.len());
        assert!(back.lods[0].faces.iter().all(|f| f.texture == SAKHAL_SNOW && f.material == look.material));
        // The editor reads it as any model, with its points where they were made.
        let mesh = dayz_road_tool::mesh3d::parse(&bytes).unwrap();
        let top = mesh.surfaces.iter().flat_map(|s| s.positions.iter()).map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((top - lods[0].1.points.iter().map(|p| p[1]).fold(f32::MIN, f32::max)).abs() < 1e-4);
    }

    #[test]
    fn nothing_to_lie_on_makes_no_snow() {
        assert!(snow_mesh(&[], &SnowSettings::default(), 0.1).triangles.is_empty());
        // Walls only.
        let wall = vec![[[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 3.0, 0.0]]];
        assert!(snow_mesh(&wall, &SnowSettings::default(), 0.1).triangles.is_empty());
    }

    #[test]
    fn no_snow_lies_under_a_roof_over_part_of_a_thing_but_wires_keep_none_off() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.2 };
        let crate_top = cuboid([0.0, 0.0, 0.0], [4.0, 1.0, 2.0]);
        // A roof 1.5 m over the west half, and a wire over the east half.
        let roof = vec![[[-1.0, 2.5, -1.0], [2.0, 2.5, -1.0], [2.0, 2.5, 3.0]], [[-1.0, 2.5, -1.0], [2.0, 2.5, 3.0], [-1.0, 2.5, 3.0]]];
        let wire = vec![[[3.0, 2.0, -1.0], [3.05, 2.0, -1.0], [3.05, 2.0, 3.0]], [[3.0, 2.0, -1.0], [3.05, 2.0, 3.0], [3.0, 2.0, 3.0]]];
        let cover: Vec<Tri> = roof.iter().chain(&wire).copied().collect();
        assert!(cover_matters(&crate_top, &cover, &s));
        assert!(!cover_matters(&crate_top, &wire, &s), "a wire keeps no snow off");
        let m = snow_mesh_under(&crate_top, &cover, &s, 0.1);
        let deep = |p: &[f32; 3]| p[1] > 1.1;
        assert!(m.points.iter().filter(|p| deep(p)).all(|p| p[0] > 2.0), "none under the roof");
        assert!(m.points.iter().any(|p| deep(p) && (p[0] - 3.0).abs() < 0.2), "under the wire too");
        // Something lower than the top keeps nothing off.
        let low = vec![[[-1.0, 0.5, -1.0], [5.0, 0.5, -1.0], [5.0, 0.5, 3.0]]];
        assert!(!cover_matters(&crate_top, &low, &s));
    }

    #[test]
    fn the_generator_writes_snow_into_the_map_and_the_export_keeps_it_as_the_objects_need() {
        let root = tempfile::tempdir().unwrap();
        // A house of 6 by 8 m with a flat roof, as a source model on the work drive.
        let write = |path: &str, lo: [f32; 3], hi: [f32; 3]| {
            let mut lod = forest_core::mlod::Lod::new(1.0);
            for t in cuboid(lo, hi) {
                lod.add_triangles(&t, &[[0.0; 2]; 3], &[[0, 1, 2]], 0, "", "");
            }
            let mut m = forest_core::mlod::Model::default();
            m.lods.push(lod);
            let file = root.path().join(path.replace('\\', "/"));
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, m.write()).unwrap();
        };
        let building = r"dz\structures\residential\test_house.p3d";
        let crate_model = r"dz\structures\residential\misc\misc_test_crate.p3d";
        let tree = r"dz\plants\tree\t_test.p3d";
        write(building, [-3.0, 0.0, -4.0], [3.0, 4.0, 4.0]);
        write(crate_model, [-0.5, 0.0, -0.5], [0.5, 1.0, 0.5]);
        write(tree, [-2.0, 0.0, -2.0], [2.0, 8.0, 2.0]);
        let db = ModelDb::new(root.path());
        let mut w = World::new(crate::world::WorldMeta::new("Test", 64, 2.0), 0.0);
        let model = w.objects.intern(building);
        let at = Obj { x: 30.0, z: 40.0, elevation: 0.5, yaw: 30.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 };
        w.objects.insert(at);
        // A crate inside the house, one in the open and one under a tree.
        let c = w.objects.intern(crate_model);
        let t = w.objects.intern(tree);
        w.objects.insert(Obj { model: c, x: 30.5, z: 40.5, elevation: 0.5, ..at });
        w.objects.insert(Obj { model: c, x: 10.0, z: 10.0, yaw: 0.0, elevation: 0.0, ..at });
        w.objects.insert(Obj { model: c, x: 50.0, z: 10.0, yaw: 0.0, elevation: 0.0, ..at });
        w.objects.insert(Obj { model: t, x: 50.0, z: 10.0, yaw: 0.0, elevation: 0.0, ..at });

        let g = SnowGen { depth: 0.3, ..Default::default() };
        let found = buildings(&w, &db, &g, None);
        assert_eq!(found.len(), 4, "the house and the crates, not the tree");
        // The house alone, when props are left out.
        let only = buildings(&w, &db, &SnowGen { props: false, ..g.clone() }, None);
        assert_eq!(only.len(), 1);
        let snow = snow_objects(&mut w, &db, &g, &only, root.path(), &Job::default()).unwrap();
        assert_eq!(snow.len(), 1);
        // It stands just as the house does.
        assert_eq!(Obj { model, ..snow[0] }, at);
        let name = w.objects.models[snow[0].model as usize].path.clone();
        assert_eq!(name, model_name("Test", building, &g));
        assert!(is_snow(&name) && name.starts_with(r"test\generated_snow\test_house_"), "{name}");
        let dir = root.path().join("Test").join(FOLDER);
        for f in ["config.cpp", "data/snow_co.paa", "data/snow.rvmat", "data/snow_sakhal.rvmat"] {
            assert!(dir.join(f).is_file(), "{f}");
        }
        let p3d = root.path().join(name.replace('\\', "/"));
        let read = dayz_road_tool::mesh3d::parse(&std::fs::read(&p3d).unwrap()).unwrap();
        let top = read.surfaces.iter().flat_map(|s| s.positions.iter()).map(|p| p[1]).fold(0.0f32, f32::max);
        assert!((top - 4.3).abs() < 0.01, "{top}");
        // The snow is not a building to cover again, and another depth is another model.
        let id = w.objects.insert(snow[0]);
        assert_eq!(buildings(&w, &db, &g, None).len(), 4);
        // The crate inside the house gets none, the others the same model: the tree keeps no
        // snow off.
        let crates: Vec<(u32, Obj, String)> = found.iter().filter(|f| f.2 == crate_model).cloned().collect();
        let crate_snow = snow_objects(&mut w, &db, &g, &crates, root.path(), &Job::default()).unwrap();
        let places: Vec<[f32; 2]> = crate_snow.iter().map(|o| [o.x, o.z]).collect();
        assert_eq!(places, [[10.0, 10.0], [50.0, 10.0]]);
        assert_eq!(crate_snow[0].model, crate_snow[1].model);
        assert_ne!(model_name("Test", building, &SnowGen { depth: 0.2, ..g.clone() }), name);

        // The export makes a model that is missing again from the house under it.
        w.generators.push(crate::library::GeneratorInstance {
            id: 1,
            name: "Snow".into(),
            kind: crate::library::GeneratorKind::Snow(g.clone()),
            target: crate::library::GenTarget::Map,
            objects: vec![id],
            modifier: None,
            removed: Vec::new(),
            mask_modifier: None,
        });
        std::fs::remove_file(&p3d).unwrap();
        std::fs::write(dir.join("old_snow.p3d"), b"x").unwrap();
        assert_eq!(write_models(&w, &db, root.path()).unwrap(), 1);
        assert!(p3d.is_file());
        assert!(!dir.join("old_snow.p3d").exists(), "models no object uses go");
        // With no snow left on the map, the folder goes, so Build leaves its PBO out.
        w.objects.remove(id);
        assert_eq!(write_models(&w, &db, root.path()).unwrap(), 0);
        assert!(!dir.exists());
    }
}

