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
use crate::model_info::ModelDb;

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

/// The snow on `triangles` (a building's surfaces in its model's coordinates), on a grid of
/// `step` metres: smaller steps follow the roof more closely and make more triangles.
pub fn snow_mesh(triangles: &[[[f32; 3]; 3]], s: &SnowSettings, step: f32) -> SnowMesh {
    let Some(mut top) = Top::new(triangles, step.max(0.02)) else { return SnowMesh::default() };
    top.without_thin(THIN);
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
            if c.iter().any(|&k| h[k] == f32::NEG_INFINITY || top.up[k] < min_up * 0.98) {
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
            if h[k] == f32::NEG_INFINITY {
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
            if cell[j * ccols + i] {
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
    let mut out = Vec::new();
    for (resolution, step, tolerance) in LODS {
        let m = snow_mesh(triangles, s, step);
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
}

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
        // Each point's normal, from the triangles round it; stored the other way round, as the
        // game's own models have them (see `Lod::add_triangles`).
        let mut normals = vec![[0.0f32; 3]; m.points.len()];
        for t in &m.triangles {
            let [a, b, c] = t.map(|k| m.points[k as usize]);
            let n = cross(sub(b, a), sub(c, a));
            for &k in t {
                for (x, v) in normals[k as usize].iter_mut().zip(n) {
                    *x += v;
                }
            }
        }
        lod.points = m.points.iter().map(|p| (*p, 0)).collect();
        lod.normals = normals
            .into_iter()
            .map(|n| {
                let l = dot(n, n).sqrt();
                if l > 1e-12 { n.map(|v| v / l) } else { [0.0, -1.0, 0.0] }
            })
            .collect();
        let tile = look.tile.max(0.1);
        for t in &m.triangles {
            let mut vertices = [Vertex::default(); 4];
            for (k, &i) in t.iter().enumerate() {
                let p = m.points[i as usize];
                vertices[k] = Vertex { point: i, normal: i, uv: [p[0] / tile, -p[2] / tile] };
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
        let look = SnowLook { texture: SAKHAL_SNOW.into(), material: r"map\snow\snow.rvmat".into(), tile: 4.0 };
        let bytes = snow_model(&lods, &look).write();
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
}

