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
//!   See-through faces (`_ca` textures: nets, grates, ivy) are left out; glass is not, as snow
//!   lies on a windscreen or a sunroof as on the roof round it.
//! * Gaps and grooves narrower than 0.3 m (between logs, boards or the parts of a car's body)
//!   are filled up to the surfaces on both sides, as the snow bridges them.
//! * A cell of the grid holds snow when its four corners lie on one surface no steeper than the
//!   slope limit. Where that surface ends in a drop (an eave, the end of a sill) the snow comes
//!   down to nothing over `edge` metres, so it has a soft rounded edge: wherever the surface
//!   next to it goes down, gets too steep or is covered. Only where it meets a surface that
//!   rises (a chimney, a wall over a lower roof) it stays deep and runs into it, as snow lies
//!   against a wall; it goes on one cell under that thing, with points shared by those cells, so
//!   it has no cracks there. Something that rises there but only hangs over the surface (the
//!   frame of a window in a roof, seen from the floor under it) is no wall: the snow that fell
//!   through the window comes down to nothing at its edge.
//! * Snow thinner than 1.5 cm all over a cell is left out, so it does not flicker with the
//!   surface under it on steep faces.
//! * Things narrower than 0.3 m on a surface (wires, masts, brackets) are left out of that
//!   view, so the snow goes on under them.
//! * On slopes it gets thinner from 70% of the slope limit and is gone at the limit.
//! * The depth is measured straight up. Open sides of the cover are closed by small walls, so it
//!   cannot be seen through from the side.
//! * Glass (a texture with `glass` in its name) holds snow only when nearly flat, up to
//!   [`GLASS_SLOPE`] (a sunroof, a glass roof): on a windscreen the snow would be a stiff white
//!   band with a straight edge, and from inside an opaque sheet however thin it is. Snow on glass
//!   has an underside 1 cm over it, facing down, so from inside it is seen through the glass. Steep
//!   glass still keeps snow off what is under it, so none falls on the seats.
//! * The parts that doors move hold no snow, and none lies under them: the snow is a model of its
//!   own and does not move with them, so it would be left in the air when a bonnet or a boot lid
//!   opens (doors of wrecks may even be open from the start, `initOpened`). Which parts move is in
//!   the config of the thing's class: `class Doors` in `CfgVehicles` (as `Land_Wreck_Lada_Green`
//!   in `DZ\structures\wrecks\config.cpp`) names for each door the `component` it turns, a named
//!   selection of the model (`Doors1`). A binarised model holds such a selection by its sections
//!   (ranges of faces), not by its points. Twin doors (`DoorsTwin1`) turn the selections `doors1`
//!   and `doors2`, so with doors in the config every selection `doors<n>` counts too
//!   ([`door_part`]). The configs read are the `config.cpp` files in the folders over the model.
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
//! snow. Such a thing gets a model of its own, named after what is over it too. Things can be left
//! out by hand: a layer with snow turned off, or a model on the map's list `snow_skip` (as the
//! satellite bake has `bake_skip`). They get no snow but still keep it off what is under them.
//!
//! The model has a roadway LOD of the snow facing up. The game finds the surface of a roadway by
//! the name of its texture (`files` of `CfgSurfaces`); the snowy rocks of Sakhal (`stone6_snow.p3d`)
//! use `dz\surfaces_sakhal\data\terrain\sakhal_snow_ca.paa`, so the class `sakhal_snow`. That class
//! lets a stash be dug, which must not be on a roof, so the snow has a class of its own in the
//! config of its folder (`dzwe_<map id>_snow`, [`surface_config`]): the values of `sakhal_snow`
//! with `isDigable=0`, and a texture named for it (`data\dzwe_<map id>_snow_ext.paa`). Steps on
//! the snow sound and leave particles as on the snow of Sakhal. The Frostline DLC is an
//! entitlement, not content: Steam installs `sakhal\Addons` for everyone in the one depot of the
//! game, and the game checks the DLC only for the world of a server (`ContentDLC`). Even so the
//! class names only things of the base game.
pub mod icicles;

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

/// Gaps narrower than this many metres are bridged by the snow.
const GAP: f32 = 0.3;

/// Metres over a surface within which something must begin to stand on it; what begins higher
/// (a roof over a floor) hangs over it.
const STANDS: f32 = 0.3;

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

/// Metres a wall may be off the line between two cells and still count in both.
const ON_LINE: f32 = 1e-3;

/// The corners of the part of `t` that lies over the rectangle from `lo` to `hi` (x and z).
fn clipped(t: &Tri, lo: [f32; 2], hi: [f32; 2]) -> Vec<[f32; 3]> {
    let mut part = t.to_vec();
    for (axis, limit, sign) in [(0, lo[0], 1.0), (0, hi[0], -1.0), (2, lo[1], 1.0), (2, hi[1], -1.0)] {
        let inside = |p: &[f32; 3]| (p[axis] - limit) * sign;
        let mut out = Vec::with_capacity(part.len() + 1);
        for (n, a) in part.iter().enumerate() {
            let b = &part[(n + 1) % part.len()];
            let (da, db) = (inside(a), inside(b));
            if da >= 0.0 {
                out.push(*a);
            }
            if (da >= 0.0) != (db >= 0.0) {
                let f = da / (da - db);
                out.push([0, 1, 2].map(|c| a[c] + (b[c] - a[c]) * f));
            }
        }
        part = out;
    }
    part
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
    /// Height of the highest surface in the middle of each cell (between four points).
    middle: Vec<f32>,
}

/// The height of the highest of `triangles` at each point of a grid, `NEG_INFINITY` where there
/// is none, and how much it faces up there (the cosine of its slope).
fn raster(triangles: &[Tri], lo: [f32; 2], step: f32, cols: usize, rows: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut height, mut ups) = (vec![f32::NEG_INFINITY; cols * rows], vec![0.0; cols * rows]);
    each_point(triangles, lo, step, cols, rows, |k, y, up| {
        if y > height[k] {
            height[k] = y;
            ups[k] = up;
        }
    });
    (height, ups)
}

/// Calls `f(point, height, up)` for each point of a grid of `step` metres that each of
/// `triangles` lies over or under, but walls, which are seen edge on from above.
fn each_point(triangles: &[Tri], lo: [f32; 2], step: f32, cols: usize, rows: usize, mut f: impl FnMut(usize, f32, f32)) {
    for t in triangles {
        let n = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let len = dot(n, n).sqrt();
        if len < 1e-9 || n[1].abs() < len * 0.02 {
            continue;
        }
        let up = n[1].abs() / len;
        let (x0, x1) = (t.iter().map(|p| p[0]).fold(f32::MAX, f32::min), t.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
        let (z0, z1) = (t.iter().map(|p| p[2]).fold(f32::MAX, f32::min), t.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
        if x1 < lo[0] || z1 < lo[1] {
            continue;
        }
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
                f(j * cols + i, t[0][1] + b * (t[1][1] - t[0][1]) + c * (t[2][1] - t[0][1]), up);
            }
        }
    }
}

impl Top {
    /// What snow can lie on: [`Top::new`] without thin things and with narrow gaps filled.
    fn surface(triangles: &[Tri], step: f32) -> Option<Top> {
        let mut top = Top::new(triangles, step)?;
        top.without_thin(THIN);
        top.close_gaps(GAP);
        Some(top)
    }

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
        let (height, up) = raster(triangles, lo, step, cols, rows);
        let middle = raster(triangles, [lo[0] + step * 0.5, lo[1] + step * 0.5], step, cols - 1, rows - 1).0;
        let top = Top { lo, step, cols, rows, height, up, middle };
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
                        let along = self.step * if di != 0 && dj != 0 { std::f32::consts::SQRT_2 } else { 1.0 };
                        // The surface on each side, carried on to this point as it slopes there.
                        let carried = |h: f32, (x, y): (i64, i64)| {
                            let next = if x < 0 || y < 0 || x >= cols || y >= rows { f32::NEG_INFINITY } else { before[(y * cols + x) as usize] };
                            if next == f32::NEG_INFINITY || (h - next).abs() > along * 1.2 { h } else { h + (h - next) * m as f32 }
                        };
                        let (ea, eb) = (carried(ha, (a.0 - di, a.1 - dj)), carried(hb, (b.0 + di, b.1 + dj)));
                        let mid = (ea + eb) * 0.5;
                        // Both sides on one surface, and this point well over it on both: a bend
                        // or a ridge of the surface itself is not over it.
                        let span = m as f32 * along * 2.0;
                        if before[k] > ea.max(eb) + 0.03 && (ha - hb).abs() < span * 1.2 && best.is_none_or(|b| mid < b.0) {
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

    /// Fills gaps and grooves narrower than `width` metres (between logs, boards, the parts of a
    /// car's body) up to the surfaces on both sides, as snow bridges them. Steps, edges and
    /// wider holes keep their shape.
    fn close_gaps(&mut self, width: f32) {
        let r = (width * 0.5 / self.step + 1e-3).floor() as usize;
        if r == 0 {
            return;
        }
        let (cols, rows) = (self.cols, self.rows);
        // The highest (or lowest) value within `r` points along and across; off the grid counts
        // as nothing there.
        let pass = |src: &[f32], along_x: bool, most: bool| -> Vec<f32> {
            let mut out = src.to_vec();
            let (n, m) = if along_x { (rows, cols) } else { (cols, rows) };
            for a in 0..n {
                let k = |b: usize| if along_x { a * cols + b } else { b * cols + a };
                for b in 0..m {
                    let (from, to) = (b as i64 - r as i64, b + r);
                    let mut v = if most { f32::NEG_INFINITY } else { f32::INFINITY };
                    if !most && (from < 0 || to >= m) {
                        v = f32::NEG_INFINITY;
                    }
                    for c in from.max(0) as usize..=to.min(m - 1) {
                        v = if most { v.max(src[k(c)]) } else { v.min(src[k(c)]) };
                    }
                    out[k(b)] = v;
                }
            }
            out
        };
        let grown = pass(&pass(&self.height, true, true), false, true);
        let closed = pass(&pass(&grown, true, false), false, false);
        let before = self.height.clone();
        let mut changed = Vec::new();
        for (k, c) in closed.iter().enumerate() {
            if *c > before[k] + 1e-4 {
                self.height[k] = *c;
                changed.push(k);
            }
        }
        // The filled points face up as the surface they make.
        let h = &self.height;
        let step = self.step;
        for k in changed {
            let (i, j) = (k % cols, k / cols);
            let slope = |a: Option<usize>, b: Option<usize>| match (a.map(|a| h[a]), b.map(|b| h[b])) {
                (Some(x), Some(y)) if x > f32::NEG_INFINITY && y > f32::NEG_INFINITY => (y - x) / (2.0 * step),
                _ => 0.0,
            };
            let gx = slope(i.checked_sub(1).map(|i| j * cols + i), (i + 1 < cols).then_some(k + 1));
            let gz = slope(j.checked_sub(1).map(|j| j * cols + i), (j + 1 < rows).then_some(k + cols));
            self.up[k] = 1.0 / (1.0 + gx * gx + gz * gz).sqrt();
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
    let over = raster(cover, lo, step, cols, rows).0;
    for (k, o) in out.iter_mut().enumerate() {
        *o = top.height[k] != f32::NEG_INFINITY && over[k] > top.height[k] + OVER;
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

/// Room under a thing over the snow, above the snow itself, for the snow under it to be seen.
const ROOM: f32 = 0.3;
/// The top of a thing a model's snow is inside is at most this high over that snow; higher up
/// it is rather a roof over a room.
const REACH: f32 = 2.0;
/// A model gets snow of its own, not the one its kind shares, when at least this much of its
/// snow (square metres) would be seen under things over it...
const OWN_AREA: f32 = 1.0;
/// ...or this share of it.
const OWN_SHARE: f32 = 0.1;

/// A thing over a model: its surfaces in the model's coordinates, and whether it is solid
/// through ([`is_solid`]).
pub type Cover = (Vec<Tri>, bool);

/// Whether things over a model (`cover`) keep off enough of its snow to give it a model of its
/// own; otherwise it takes the one its kind shares, so that things of a kind standing in a row
/// (stones of a wall, barriers, blocks) do not each get a model.
///
/// What a thing keeps off counts only where the snow would be seen. Snow inside a thing is not:
/// the thing comes down to the snow or lower there, and above the snow is only its top, near it
/// (one surface, as when the next block goes into this one). Rocks, stones and stone walls are
/// solid all through. Snow is seen where there is room under the thing (a shelter, an overhang)
/// and in a room of a building, which has a ceiling over it (two surfaces, under and over it).
pub fn cover_matters(triangles: &[Tri], cover: &[Cover], s: &SnowSettings) -> bool {
    if cover.iter().all(|c| c.0.is_empty()) {
        return false;
    }
    let Some(top) = Top::surface(triangles, LODS[0].1) else { return false };
    let min_up = s.max_slope.clamp(1.0, 89.0).to_radians().cos() * 0.98;
    let all: Vec<Tri> = cover.iter().flat_map(|c| c.0.iter()).copied().collect();
    let hidden = covered(&top, &all);
    let (lo, step, cols, rows) = (top.lo, top.step, top.cols, top.rows);
    let holds = |k: usize| top.height[k] != f32::NEG_INFINITY && top.up[k] >= min_up;
    // Each thing by the heights of its surfaces at the points it may keep snow off.
    let things: Vec<(Vec<Vec<f32>>, bool)> = cover
        .iter()
        .filter(|c| !c.0.is_empty())
        .map(|(c, solid)| {
            let mut at: Vec<Vec<f32>> = vec![Vec::new(); cols * rows];
            each_point(c, lo, step, cols, rows, |k, y, _| {
                if hidden[k] && holds(k) {
                    at[k].push(y);
                }
            });
            (at, *solid)
        })
        .collect();
    let seen_under = |k: usize, ys: &[f32], solid: bool| -> bool {
        let h = top.height[k];
        let (low, high) = ys.iter().fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), y| (a.min(*y), b.max(*y)));
        if high <= h + OVER {
            return false;
        }
        if low > h + s.depth + ROOM {
            return true;
        }
        if solid {
            return false;
        }
        // The surfaces over the snow, each once (two triangles meet at a point of their edge).
        let mut over: Vec<f32> = ys.iter().copied().filter(|y| *y > h + OVER * 0.5).collect();
        over.sort_by(f32::total_cmp);
        over.dedup_by(|a, b| (*a - *b).abs() < 0.005);
        !(over.len() % 2 == 1 && over[0] <= h + REACH)
    };
    let cell = step * step;
    let (mut held, mut seen) = (0.0f32, 0.0f32);
    for k in (0..top.height.len()).filter(|k| holds(*k)) {
        held += cell;
        if hidden[k] && things.iter().any(|(at, solid)| seen_under(k, &at[k], *solid)) {
            seen += cell;
        }
    }
    seen > 0.0 && (seen >= OWN_AREA || seen >= held * OWN_SHARE)
}

/// The snow on `triangles` (a building's surfaces in its model's coordinates), on a grid of
/// `step` metres: smaller steps follow the roof more closely and make more triangles.
pub fn snow_mesh(triangles: &[[[f32; 3]; 3]], s: &SnowSettings, step: f32) -> SnowMesh {
    snow_mesh_under(&Surfaces::fixed(triangles), &[], s, step)
}

/// [`snow_mesh`] of a model's `surfaces`, where other things (`cover`, in the same coordinates)
/// are over parts of it: no snow lies under them, nor on or under the parts that move. Snow on
/// glass has an underside, seen through the glass.
pub fn snow_mesh_under(surfaces: &Surfaces, cover: &[Tri], s: &SnowSettings, step: f32) -> SnowMesh {
    let Some(top) = Top::surface(&surfaces.fixed, step.max(0.02)) else { return SnowMesh::default() };
    let mut hidden = covered(&top, cover);
    // A part that moves (a bonnet, a boot lid) holds no snow, and none lies under it: what is
    // under it is seen when it opens. It counts where it is over the surface or on it.
    if !surfaces.moving.is_empty() {
        let over = raster(&surfaces.moving, top.lo, top.step, top.cols, top.rows).0;
        for (k, hide) in hidden.iter_mut().enumerate() {
            *hide |= top.height[k] != f32::NEG_INFINITY && over[k] >= top.height[k] - MOVING_ON;
        }
    }
    // Points where glass is the surface the snow lies on.
    let on_glass: Vec<bool> = if surfaces.glass.is_empty() {
        Vec::new()
    } else {
        let glass = raster(&surfaces.glass, top.lo, top.step, top.cols, top.rows).0;
        glass.iter().zip(&top.height).map(|(g, h)| *h != f32::NEG_INFINITY && *g >= *h - 0.005).collect()
    };
    let (cols, rows, step) = (top.cols, top.rows, top.step);
    let h = &top.height;
    let at = |i: usize, j: usize| j * cols + i;
    let corners = |i: usize, j: usize| [at(i, j), at(i + 1, j), at(i, j + 1), at(i + 1, j + 1)];
    let tan = s.max_slope.clamp(1.0, 89.0).to_radians().tan();
    let min_up = s.max_slope.clamp(1.0, 89.0).to_radians().cos();
    // Glass holds snow only when nearly flat (a sunroof, a glass roof): on a windscreen it would
    // be a stiff white band, opaque from inside however thin it is.
    let glass_limit = GLASS_SLOPE.min(s.max_slope.clamp(1.0, 89.0));
    let glass_up = glass_limit.to_radians().cos();
    let glass_at = |k: usize| on_glass.get(k).copied().unwrap_or(false);
    // A cell holds snow when its corners lie on one surface that is not too steep.
    let (ccols, crows) = (cols - 1, rows - 1);
    let mut cell = vec![false; ccols * crows];
    for j in 0..crows {
        for i in 0..ccols {
            let c = corners(i, j);
            if c.iter().any(|&k| h[k] == f32::NEG_INFINITY || hidden[k] || top.up[k] < min_up * 0.98 || (glass_at(k) && top.up[k] < glass_up * 0.98)) {
                continue;
            }
            let gx = (h[c[1]] - h[c[0]] + h[c[3]] - h[c[2]]) * 0.5 / step;
            let gz = (h[c[2]] - h[c[0]] + h[c[3]] - h[c[1]]) * 0.5 / step;
            // A ridge may run through a cell; a step may not.
            let bend = (h[c[0]] + h[c[3]] - h[c[1]] - h[c[2]]).abs();
            cell[j * ccols + i] = (gx * gx + gz * gz).sqrt() <= tan * 1.02 && bend < step * tan;
        }
    }
    // A cell between cells with snow, whose corners are all theirs and not far apart (a ridge, a
    // small dent), holds snow too: no hole is left there.
    let mut snow_point = vec![false; cols * rows];
    for j in 0..crows {
        for i in 0..ccols {
            if cell[j * ccols + i] {
                corners(i, j).iter().for_each(|&k| snow_point[k] = true);
            }
        }
    }
    for j in 0..crows {
        for i in 0..ccols {
            let c = corners(i, j);
            if !cell[j * ccols + i] && c.iter().all(|&k| snow_point[k]) {
                let (lo, hi) = c.iter().fold((f32::MAX, f32::MIN), |(l, u), &k| (l.min(h[k]), u.max(h[k])));
                cell[j * ccols + i] = hi - lo <= 2.0 * step * tan;
            }
        }
    }
    let has = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < ccols && (j as usize) < crows && cell[j as usize * ccols + i as usize];
    // How the surface of each cell with snow goes up along x and z.
    let grad = |i: usize, j: usize| {
        let c = corners(i, j);
        ((h[c[1]] - h[c[0]] + h[c[3]] - h[c[2]]) * 0.5 / step, (h[c[2]] - h[c[0]] + h[c[3]] - h[c[1]]) * 0.5 / step)
    };
    // Metres a surface must go up from the snow's to be something it lies against, or down to be
    // a drop it ends at.
    let wall = 0.02 + step * 0.1;
    // How far the corners of cell (i, j) are over the plane through point `k` going up by `g`;
    // `None` when there is nothing under one, or it is under cover.
    let over_plane = |i: usize, j: usize, k: usize, g: (f32, f32)| -> Option<[f32; 4]> {
        let (pi, pj) = ((k % cols) as f32, (k / cols) as f32);
        let mut out = [0.0; 4];
        for (n, (ci, cj)) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].into_iter().enumerate() {
            let c = at(ci, cj);
            if h[c] == f32::NEG_INFINITY || hidden[c] {
                return None;
            }
            out[n] = h[c] - (h[k] + g.0 * (ci as f32 - pi) * step + g.1 * (cj as f32 - pj) * step);
        }
        Some(out)
    };
    // Whether a cell without snow next to the snow rises from it (a chimney, a wall over a lower
    // roof), so the snow runs into it, and does not go down anywhere.
    let rises = |over: Option<[f32; 4]>| over.is_some_and(|o| o.iter().all(|&d| d >= -wall) && o.iter().any(|&d| d > wall));
    // Taking out thin things and filling gaps moves the edge of a thing by up to this much, so
    // what it stands on is looked for this far round the cell.
    let round = ((THIN.max(GAP) * 0.5 / step).round().max(1.0)) * step + ON_LINE;
    // The triangles over each cell without snow that is next to one with snow, walls too.
    let mut beside: HashMap<usize, Vec<u32>> = HashMap::new();
    for j in 0..crows {
        for i in 0..ccols {
            if !cell[j * ccols + i] && (-1..=1).any(|b| (-1..=1).any(|a| has(i as i64 + a, j as i64 + b))) {
                beside.insert(j * ccols + i, Vec::new());
            }
        }
    }
    let cell_of = |v: f32, lo: f32, n: usize| (((v - lo) / step).floor().max(0.0) as usize).min(n - 1);
    for (n, t) in surfaces.fixed.iter().enumerate() {
        let span = |a: usize| t.iter().fold((f32::MAX, f32::MIN), |(l, u), p| (l.min(p[a]), u.max(p[a])));
        let ((x0, x1), (z0, z1)) = (span(0), span(2));
        for j in cell_of(z0 - round, top.lo[1], crows)..=cell_of(z1 + round, top.lo[1], crows) {
            for i in cell_of(x0 - round, top.lo[0], ccols)..=cell_of(x1 + round, top.lo[0], ccols) {
                if let Some(list) = beside.get_mut(&(j * ccols + i)) {
                    list.push(n as u32);
                }
            }
        }
    }
    // Whether what rises in cell (i, j) stands on the plane through point `k` going up by `g`,
    // and does not only hang high over it as a roof over a floor.
    let stands = |i: usize, j: usize, k: usize, g: (f32, f32)| -> bool {
        let lo = [top.lo[0] + i as f32 * step - round, top.lo[1] + j as f32 * step - round];
        let hi = [lo[0] + step + 2.0 * round, lo[1] + step + 2.0 * round];
        let (kx, kz) = (top.lo[0] + (k % cols) as f32 * step, top.lo[1] + (k / cols) as f32 * step);
        beside.get(&(j * ccols + i)).into_iter().flatten().any(|&n| {
            let (mut least, mut most) = (f32::MAX, f32::MIN);
            for p in clipped(&surfaces.fixed[n as usize], lo, hi) {
                let over = p[1] - (h[k] + g.0 * (p[0] - kx) + g.1 * (p[2] - kz));
                (least, most) = (least.min(over), most.max(over));
            }
            most > wall && least < STANDS.max(s.depth)
        })
    };
    // Points where the snow ends: on the edge of the grid, with nothing under them or under cover,
    // and next to a cell without snow that does not rise from it (an eave, a roof that gets too
    // steep, a dent). There the snow comes down to nothing.
    let mut edge_point = vec![false; cols * rows];
    for j in 0..rows {
        for i in 0..cols {
            let k = at(i, j);
            let around = [(i as i64 - 1, j as i64 - 1), (i as i64, j as i64 - 1), (i as i64 - 1, j as i64), (i as i64, j as i64)];
            let snowy: Vec<(usize, usize)> = around.iter().filter(|c| has(c.0, c.1)).map(|c| (c.0 as usize, c.1 as usize)).collect();
            if h[k] == f32::NEG_INFINITY || hidden[k] || snowy.is_empty() {
                edge_point[k] = true;
                continue;
            }
            let g = snowy.iter().map(|&(a, b)| grad(a, b)).fold((0.0, 0.0), |s, g| (s.0 + g.0, s.1 + g.1));
            let g = (g.0 / snowy.len() as f32, g.1 / snowy.len() as f32);
            for (ci, cj) in around {
                if has(ci, cj) {
                    continue;
                }
                if ci < 0 || cj < 0 || ci as usize >= ccols || cj as usize >= crows || !rises(over_plane(ci as usize, cj as usize, k, g)) || !stands(ci as usize, cj as usize, k, g) {
                    edge_point[k] = true;
                    break;
                }
            }
        }
    }
    // Distance to the nearest of those points over the same surface, in two passes over the
    // grid: the edge of a chimney's top is no edge for the roof beside it.
    let drop_by = step * tan + 0.05;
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
    let held: Vec<f32> = (0..cols * rows)
        .map(|k| {
            let slope = top.up[k].clamp(0.0, 1.0).acos().to_degrees();
            if glass_at(k) { 1.0 - smoothstep(glass_limit * 0.7, glass_limit, slope) } else { 1.0 - smoothstep(slope_start, s.max_slope, slope) }
        })
        .collect();
    // How much a slope holds, evened out over half a metre: a narrow flat strip on a steep roof
    // holds no more than the roof round it.
    let held = blur(&held, h, cols, rows, (SLOPE_SPREAD / step).round() as usize);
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
    // Snow thinner than this all over a cell is left out: it would flicker with the surface.
    const THINNEST: f32 = 0.015;
    let mut lit_cells: Vec<bool> = (0..ccols * crows).map(|c| cell[c] && corners(c % ccols, c / ccols).iter().any(|&k| depth[k] > THINNEST)).collect();
    // Bits of snow smaller than this many square metres are left out: a speck on a steep
    // windscreen, a block in a groove between logs.
    const SMALLEST: f32 = 0.1;
    let fewest = (SMALLEST / (step * step)).ceil() as usize;
    if fewest > 1 {
        let mut seen = vec![false; ccols * crows];
        for start in 0..ccols * crows {
            if !lit_cells[start] || seen[start] {
                continue;
            }
            seen[start] = true;
            let mut part = vec![start];
            let mut n = 0;
            while n < part.len() {
                let c = part[n];
                n += 1;
                let (i, j) = (c % ccols, c / ccols);
                for (a, b) in [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)] {
                    if a < ccols && b < crows && lit_cells[b * ccols + a] && !seen[b * ccols + a] {
                        seen[b * ccols + a] = true;
                        part.push(b * ccols + a);
                    }
                }
            }
            if part.len() < fewest {
                part.iter().for_each(|&c| lit_cells[c] = false);
            }
        }
    }
    let lit = |i: usize, j: usize| lit_cells[j * ccols + i];
    // Cells next to the snow where something rises out of the surface (a chimney, a mast, the
    // wall of a dormer) take the surface on under it, one cell far: the snow then meets the
    // thing where it really stands, not at the edge of a cell. Each keeps the heights of the
    // surface it goes on at its corners, and of the snow: no higher than the thing, so it does
    // not stick out of something lower than the snow. Their points are shared, each at the mean
    // of what the cells on the same surface give it.
    let mut under: Vec<Option<([f32; 4], [f32; 4])>> = vec![None; ccols * crows];
    // Per point: the sums of the heights of the surface and of the snow over it, and how many.
    let mut ext: Vec<(f32, f32, f32)> = vec![(0.0, 0.0, 0.0); cols * rows];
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
                let base = at(li, lj);
                let over = over_plane(i, j, base, grad(li, lj));
                if !rises(over) || !stands(i, j, base, grad(li, lj)) {
                    continue;
                }
                let over = over.unwrap();
                let full = corners(li, lj).iter().map(|&k| depth[k]).fold(0.0f32, f32::max);
                let (mut plane, mut snow) = ([0.0; 4], [0.0; 4]);
                for (n, &k) in corners(i, j).iter().enumerate() {
                    plane[n] = h[k] - over[n];
                    snow[n] = if over[n] > wall { (plane[n] + full).min(h[k]) } else { plane[n] + full };
                    ext[k].0 += plane[n];
                    ext[k].1 += snow[n];
                    ext[k].2 += 1.0;
                }
                under[j * ccols + i] = Some((plane, snow));
                break;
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
            // Split along the diagonal that runs closer to the surface in the middle of the
            // cell, so a ridge or a valley across the grid stays one straight line.
            let c = corners(i, j);
            let mid = top.middle[j * ccols + i];
            let off = |a: usize, b: usize| ((h[c[a]] + h[c[b]]) * 0.5 - mid).abs();
            if mid > f32::NEG_INFINITY && off(0, 3) + 1e-4 < off(1, 2) {
                face(&mut out, [p00, p10, p11], [0.0, 1.0, 0.0]);
                face(&mut out, [p00, p11, p01], [0.0, 1.0, 0.0]);
            } else {
                face(&mut out, [p00, p10, p01], [0.0, 1.0, 0.0]);
                face(&mut out, [p11, p01, p10], [0.0, 1.0, 0.0]);
            }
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
    // The underside of the snow on glass, a little over it so it does not flicker with it, facing
    // down: from inside, through the glass, the snow is seen as from above.
    if !on_glass.is_empty() {
        let mut below = vec![u32::MAX; cols * rows];
        for j in 0..crows {
            for i in 0..ccols {
                if !lit(i, j) || !corners(i, j).iter().any(|&k| on_glass[k]) {
                    continue;
                }
                let p = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].map(|(a, b)| {
                    let k = at(a, b);
                    if below[k] == u32::MAX {
                        out.points.push([top.lo[0] + a as f32 * step, h[k] + UNDERSIDE.min(depth[k] * 0.5), top.lo[1] + b as f32 * step]);
                        below[k] = out.points.len() as u32 - 1;
                    }
                    below[k]
                });
                face(&mut out, [p[0], p[1], p[2]], [0.0, -1.0, 0.0]);
                face(&mut out, [p[3], p[2], p[1]], [0.0, -1.0, 0.0]);
            }
        }
    }
    let mut shared = vec![u32::MAX; cols * rows];
    for j in 0..crows {
        for i in 0..ccols {
            let Some((plane, snow)) = under[j * ccols + i] else { continue };
            let mut p = [0u32; 4];
            for (n, (ci, cj)) in [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].into_iter().enumerate() {
                let k = at(ci, cj);
                let mean = (ext[k].0 / ext[k].2, ext[k].1 / ext[k].2);
                let xz = (top.lo[0] + ci as f32 * step, top.lo[1] + cj as f32 * step);
                // Corners the snow shares with cells of snow on that surface are their points;
                // the snow on top of the thing is not.
                p[n] = if index[k] != u32::MAX && (h[k] - plane[n]).abs() <= wall {
                    index[k]
                } else if (mean.0 - plane[n]).abs() <= wall {
                    if shared[k] == u32::MAX {
                        out.points.push([xz.0, mean.1, xz.1]);
                        shared[k] = out.points.len() as u32 - 1;
                    }
                    shared[k]
                } else {
                    // Cells on other surfaces meet here too: this one keeps its own point.
                    out.points.push([xz.0, snow[n], xz.1]);
                    out.points.len() as u32 - 1
                };
            }
            face(&mut out, [p[0], p[1], p[2]], [0.0, 1.0, 0.0]);
            face(&mut out, [p[3], p[2], p[1]], [0.0, 1.0, 0.0]);
        }
    }
    out
}

/// Metres a part that moves may be under the surface snow would lie on and still keep snow off it
/// (its edge on a wing, a lid lying in its frame).
const MOVING_ON: f32 = 0.05;

/// Degrees; steeper glass (a windscreen, a side window) holds no snow, flatter glass (a sunroof,
/// a glass roof) does, up to the generator's own slope limit.
const GLASS_SLOPE: f32 = 20.0;

/// Metres the underside of the snow on glass is over the glass.
const UNDERSIDE: f32 = 0.01;

/// The LODs of a snow model, finest first: resolution, step of the grid in metres, and how many
/// metres the surface may move when it is made of fewer triangles.
const LODS: [(f32, f32, f32); 4] = [(1.0, 0.15, 0.006), (2.0, 0.3, 0.02), (4.0, 0.7, 0.05), (8.0, 1.5, 0.12)];

/// The snow on `triangles` for each LOD of the model: its resolution and the cover, made of as
/// few triangles as keep its shape. Empty when no snow lies on them.
pub fn snow_lods(triangles: &[[[f32; 3]; 3]], s: &SnowSettings) -> Vec<(f32, SnowMesh)> {
    snow_lods_under(&Surfaces::fixed(triangles), &[], s)
}

/// [`snow_lods`] of a model's `surfaces` with things over parts of it (see [`snow_mesh_under`]).
pub fn snow_lods_under(surfaces: &Surfaces, cover: &[Tri], s: &SnowSettings) -> Vec<(f32, SnowMesh)> {
    let mut out = Vec::new();
    for (resolution, step, tolerance) in LODS {
        let m = snow_mesh_under(surfaces, cover, s, step);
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
    /// Texture of the roadway LOD: its name sets what walking on the snow is like.
    pub roadway: String,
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
    // What is walked on: the snow facing up, of the finest LOD, so it is where the snow is seen.
    if let Some((_, m)) = lods.first() {
        let up: Vec<[u32; 3]> = m
            .triangles
            .iter()
            .copied()
            .filter(|t| {
                let [a, b, c] = t.map(|k| m.points[k as usize]);
                let n = cross(sub(b, a), sub(c, a));
                // Stored the other way round (see above): a face looking up has its y below 0.
                -n[1] > ROADWAY_UP * dot(n, n).sqrt()
            })
            .collect();
        if !up.is_empty() {
            let mut road = Lod::new(forest_core::mlod::LOD_ROADWAY);
            let uv: Vec<[f32; 2]> = m.points.iter().map(|p| [p[0], -p[2]]).collect();
            road.add_triangles(&m.points, &uv, &up, 0, &look.roadway, "");
            model.lods.push(road);
        }
    }
    model
}

/// Faces of the snow less steep than this (the cosine of their slope) are walked on.
const ROADWAY_UP: f32 = 0.3;

/// The class of `CfgSurfaces` of the snow of a map, which is also the start of the name of its
/// roadway texture (`files`). Both are the map's own, so they meet no other map's.
fn surface_of(map_id: &str) -> String {
    let id: String = map_id.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    format!("dzwe_{id}_snow")
}

/// The roadway texture of the snow of a map: `<surface>_ext.paa` in the data of the snow folder.
fn roadway_of(map_id: &str) -> String {
    format!("{}\\{FOLDER}\\data\\{}_ext.paa", map_id.to_ascii_lowercase(), surface_of(map_id))
}

/// The class of the snow in `CfgSurfaces`: walked on as the snow of Sakhal (`sakhal_snow` in
/// `DZ\surfaces_sakhal\config.cpp`) with its steps, sound, particles and grip, but no stash can be
/// dug in it (`isDigable=0`), as it lies on roofs. What it names is of the base game (`DZ\surfaces`,
/// `DZ\sounds`, `DZ\gear`, the particles of the scripts), so it needs nothing of Sakhal.
fn surface_config(map_id: &str) -> String {
    let class = surface_of(map_id);
    let values = [
        ("files", format!("\"{class}_ext*\"")),
        ("deflection", "0.1".into()),
        ("friction", "0.98".into()),
        ("restitution", "0.55".into()),
        ("isLiquid", "0".into()),
        ("liquidType", "131072".into()),
        ("wheelParticle", "\"vehicle_wheel_snow\"".into()),
        ("stepParticle", "\"step_snow\"".into()),
        ("soundEnviron", "\"snow\"".into()),
        ("soundHit", "\"snow\"".into()),
        ("character", "\"empty\"".into()),
        ("footDamage", "0.117".into()),
        ("audibility", "0.8".into()),
        ("impact", "\"Hit_Snow\"".into()),
        ("isDigable", "0".into()),
        ("isFertile", "0".into()),
        ("vpSurface", "\"Snow\"".into()),
        ("underObjectDecal", "\"StaticObj_fireplace_spot_snow\"".into()),
    ];
    let mut out = format!("class CfgSurfaces\n{{\n\tclass DZ_SurfacesExt;\n\tclass {class}: DZ_SurfacesExt\n\t{{\n");
    for (key, value) in values {
        out.push_str(&format!("\t\t{key}={value};\n"));
    }
    out.push_str("\t};\n};\n");
    out
}
/// The surfaces of a model that bear on its snow, in its model's coordinates.
#[derive(Clone, Debug, Default)]
pub struct Surfaces {
    /// What snow can lie on: the triangles of its most detailed visual LOD without the
    /// see-through ones (nets, grates, leaves) and the parts its doors move, but with glass, as
    /// snow lies on a windscreen or a glass roof.
    pub fixed: Vec<Tri>,
    /// The glass among `fixed`: the snow on it gets an underside, so it is seen from inside too.
    pub glass: Vec<Tri>,
    /// The parts its doors move (a door, a bonnet, a boot lid; see [`door_part`]): they hold no
    /// snow and keep it off what is under them, so no snow is left in the air when one opens.
    pub moving: Vec<Tri>,
    /// Windows and doors by the names of their textures, see-through or not: glass, and the
    /// frames and painted panes of windows without it. Snow does not use them, ivy keeps off them.
    pub openings: Vec<Tri>,
}

impl Surfaces {
    /// Surfaces that all hold snow: no glass, nothing that moves.
    pub fn fixed(triangles: &[Tri]) -> Surfaces {
        Surfaces { fixed: triangles.to_vec(), ..Default::default() }
    }
}

/// Whether the named selection `name` of a model is a part its doors move, `doors` being the
/// `component`s of its doors in the config (lower case, [`ClassIndex::door_parts`]). A door's
/// component is the selection it turns (`Doors1`); twin doors name one component for two wings,
/// held by the selections `doors1` and `doors2` of the model, so with doors in the config every
/// selection `doors<n>` or `doorstwin<n>` moves too.
///
/// [`ClassIndex::door_parts`]: crate::mission::classes::ClassIndex::door_parts
pub fn door_part(doors: &[String], name: &str) -> bool {
    if doors.is_empty() {
        return false;
    }
    let n = name.to_ascii_lowercase();
    let numbered = |rest: &str| !rest.is_empty() && rest.bytes().all(|c| c.is_ascii_digit());
    doors.iter().any(|d| *d == n) || n.strip_prefix("doorstwin").is_some_and(numbered) || n.strip_prefix("doors").is_some_and(numbered)
}

/// The surfaces of model `model` that bear on its snow; `doors` are the components of its doors
/// in the config. `None` when it cannot be read.
pub fn model_surfaces(db: &ModelDb, model: &str, doors: &[String]) -> Option<Surfaces> {
    let file = db.file(model);
    let bytes = std::fs::read(&file).ok()?;
    let (rest, moved) = dayz_road_tool::mesh3d::parse_parts(&bytes, &|n| door_part(doors, n)).ok()?;
    // A binarised model is stored round its centre; a source model round its origin.
    let c = if bytes.starts_with(b"ODOL") { db.get(model).center } else { [0.0; 3] };
    let see_through = |t: &str| {
        let t = t.to_ascii_lowercase();
        (t.contains("_ca.") || t.ends_with("_ca") || t.contains("ca)")) && !t.contains("glass")
    };
    let is_glass = |t: &str| t.to_ascii_lowercase().contains("glass");
    // The game names them in English and Czech (`tb_windows_ca`, `okna_co`, `oknadvere_co`).
    let is_opening = |t: &str| {
        let t = t.to_ascii_lowercase();
        let name = t.rsplit(['\\', '/']).next().unwrap_or(&t);
        ["glass", "window", "okna", "okno", "door", "dvere"].iter().any(|n| name.contains(n))
    };
    let tris = |s: &dayz_road_tool::mesh3d::Surface| -> Vec<Tri> {
        s.positions.chunks_exact(3).map(|t| [0, 1, 2].map(|k| [t[k][0] + c[0], t[k][1] + c[1], t[k][2] + c[2]])).collect()
    };
    let mut out = Surfaces::default();
    for s in rest.surfaces.iter().filter(|s| is_opening(&s.texture)) {
        out.openings.extend(tris(s));
    }
    for s in rest.surfaces.iter().filter(|s| !see_through(&s.texture)) {
        let t = tris(s);
        if is_glass(&s.texture) {
            out.glass.extend_from_slice(&t);
        }
        out.fixed.extend(t);
    }
    // A moving part keeps snow off even where it is see-through: under it the snow would show
    // when it opens.
    for s in &moved.surfaces {
        out.moving.extend(tris(s));
    }
    (!out.fixed.is_empty()).then_some(out)
}

/// The surfaces of a model that snow can lie on, for a model with no doors (see
/// [`model_surfaces`]).
pub fn model_triangles(db: &ModelDb, model: &str) -> Option<Vec<Tri>> {
    model_surfaces(db, model, &[]).map(|s| s.fixed)
}

/// The parts the doors of each model move, from the classes of the `config.cpp` files in the
/// folders over the model (`class Doors` of `CfgVehicles`, [`door_part`]), each file read once.
#[derive(Default)]
pub(crate) struct DoorParts {
    configs: std::sync::Mutex<HashMap<std::path::PathBuf, Option<std::sync::Arc<crate::mission::classes::ClassIndex>>>>,
}

impl DoorParts {
    pub(crate) fn of(&self, db: &ModelDb, model: &str) -> Vec<String> {
        let file = db.file(model);
        let root = db.root();
        for dir in file.ancestors().skip(1) {
            if !dir.starts_with(root) {
                break;
            }
            let cfg = dir.join("config.cpp");
            let index = {
                let cached = self.configs.lock().unwrap().get(&cfg).cloned();
                match cached {
                    Some(i) => i,
                    None => {
                        let i = std::fs::read(&cfg).ok().map(|b| {
                            let mut i = crate::mission::classes::ClassIndex::default();
                            i.add_config(&String::from_utf8_lossy(&b));
                            i.finish();
                            std::sync::Arc::new(i)
                        });
                        self.configs.lock().unwrap().insert(cfg, i.clone());
                        i
                    }
                }
            };
            let parts = index.map(|i| i.door_parts(model)).unwrap_or_default();
            if !parts.is_empty() {
                return parts;
            }
        }
        Vec::new()
    }
}

/// The folder of the map (`P:\<map id>\generated_snow`) the snow models are written to. It is
/// packed into a PBO of its own at Build (`build::MAP_PARTS`).
pub const FOLDER: &str = "generated_snow";

/// Metres one repeat of the snow's texture covers, unless the generator says otherwise.
const REPEAT: f32 = 4.0;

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
    /// A texture of one's own in place of those: a path on the work drive or a picture kept in
    /// the project (`project:<name>`). Not used with `sakhal`. See `snow_look`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub texture: String,
    /// A material (`.rvmat`) of one's own; without one, it is made from `finish`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub material: String,
    pub finish: crate::snow_look::Finish,
    /// Metres one repeat of the texture covers.
    pub repeat: f32,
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
    /// Icicles at the eaves of roofs (`icicles`), the longest of this many metres, few (0) to
    /// many (1).
    pub icicles: bool,
    pub icicle_length: f32,
    pub icicle_amount: f32,
}

impl Default for SnowGen {
    fn default() -> SnowGen {
        let s = SnowSettings::default();
        SnowGen { depth: s.depth, max_slope: s.max_slope, edge: s.edge, sakhal: false, texture: String::new(), material: String::new(), finish: Default::default(), repeat: REPEAT, smooth: true, buildings: true, props: true, wrecks: true, walls: false, rocks: false, icicles: false, icicle_length: 0.5, icicle_amount: 0.5 }
    }
}

impl SnowGen {
    pub fn settings(&self) -> SnowSettings {
        SnowSettings { depth: self.depth.clamp(0.01, 2.0), max_slope: self.max_slope.clamp(1.0, 85.0), edge: self.edge.clamp(0.0, 5.0) }
    }
    /// How icicles hang on `building`, when it gets any. Each kind of building has its own.
    fn icicles_on(&self, building: &str) -> Option<icicles::IcicleSettings> {
        (self.icicles && icicles::has_roof(building)).then(|| icicles::IcicleSettings {
            length: self.icicle_length.clamp(0.05, 2.0),
            amount: self.icicle_amount.clamp(0.0, 1.0),
            max_slope: self.settings().max_slope,
            seed: fnv(crate::objects::ObjectStore::normalize_path(building).as_bytes()),
        })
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
pub(crate) fn shelters(path: &str) -> bool {
    !is_snow(path) && !crate::check::is_plant(path)
}

/// Whether a model is solid through, as rocks, stones and stone walls are: what of another
/// model is inside it cannot be seen. Buildings are not: they have rooms.
fn is_solid(path: &str) -> bool {
    let p = crate::objects::ObjectStore::normalize_path(path);
    let name = p.rsplit('\\').next().unwrap_or(&p);
    p.split('\\').any(|f| f.starts_with("rocks")) || (p.contains("\\walls\\") && name.starts_with("wall_stone"))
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
    let mut key = format!("{building}|{}|{}|{}|{}|{}|{}", s.depth, s.max_slope, s.edge, g.sakhal, g.smooth, VERSION);
    // Left out when not used, so models of earlier versions keep their names.
    let own = (crate::snow_look::texture(map_id, g), crate::snow_look::material(map_id, g));
    if own != (None, None) || g.repeat != REPEAT {
        key += &format!("|{}|{}|{}", own.0.unwrap_or_default(), own.1.unwrap_or_default(), g.repeat);
    }
    if let Some(i) = g.icicles_on(&building) {
        key += &format!("|ice{}|{}|{}", icicles::VERSION, i.length, i.amount);
    }
    format!("{}\\{FOLDER}\\{stem}_{:08x}.p3d", map_id.to_ascii_lowercase(), fnv(key.as_bytes()) as u32)
}

/// Bumped when the way the cover is made changes, so models of earlier versions are made again.
const VERSION: u32 = 7;

/// The class of a snow model in the config of its folder: `DZWE_Snow_<name of the model>`.
/// A class name holds only letters, digits and `_`; some models of the game have a dot or a
/// space in their name (`trailsign_08_nov.petrovka`), which become `_`.
pub fn class_of(model: &str) -> Option<String> {
    let m = crate::objects::ObjectStore::normalize_path(model);
    let stem = m.rsplit('\\').next().unwrap_or(&m).trim_end_matches(".p3d");
    let stem: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect();
    is_snow(&m).then(|| format!("DZWE_Snow_{stem}"))
}

/// Whether `model` is a snow model made by this generator.
pub fn is_snow(model: &str) -> bool {
    let m = crate::objects::ObjectStore::normalize_path(model);
    m.contains(&format!("\\{FOLDER}\\"))
}

/// The things of a world that get snow with `g`, inside `area`: their ids, the objects and their
/// models. Things of layers that take no snow and models on the map's list of those left out
/// (`WorldMeta::snow_skip`) get none, but still keep it off what is under them.
pub fn buildings(w: &World, db: &ModelDb, g: &SnowGen, area: Option<&PolygonIndex>) -> Vec<(u32, Obj, String)> {
    w.objects
        .iter()
        .filter(|(_, o)| w.object_in_world(o) && w.object_takes_snow(o) && area.is_none_or(|a| a.contains(o.x, o.z)))
        .filter_map(|(id, o)| {
            let path = w.objects.model_path(o);
            let info = db.get(path);
            (info.known && group_of(path, &info).is_some_and(|k| g.takes(k))).then(|| (id, *o, path.to_string()))
        })
        .collect()
}

/// The box of `o` in the world, from the box of its model `info` (lowest and highest corner).
pub(crate) fn world_box(w: &World, o: &Obj, info: &crate::model_info::ModelInfo) -> ([f32; 3], [f32; 3]) {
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
    surfaces: std::sync::Mutex<HashMap<String, Option<std::sync::Arc<Surfaces>>>>,
    doors: DoorParts,
}

/// Metres of a square of [`Scene::grid`].
const CELL: f32 = 32.0;

impl<'a> Scene<'a> {
    fn new(w: &'a World, db: &'a ModelDb) -> Scene<'a> {
        let mut things = Vec::new();
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (id, o) in w.objects.iter().filter(|(_, o)| w.object_in_world(o)) {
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
        Scene { w, db, things, grid, surfaces: Default::default(), doors: DoorParts::default() }
    }

    fn surfaces(&self, model: &str) -> Option<std::sync::Arc<Surfaces>> {
        if let Some(s) = self.surfaces.lock().unwrap().get(model) {
            return s.clone();
        }
        let doors = self.doors.of(self.db, model);
        let s = model_surfaces(self.db, model, &doors).map(std::sync::Arc::new);
        self.surfaces.lock().unwrap().insert(model.to_string(), s.clone());
        s
    }

    /// The surfaces of other things over object `id` (`o`, of model `path`), in its model's
    /// coordinates, for each thing that reaches over it: all its surfaces over the model in plan,
    /// so that how low it comes down there is known too.
    fn over(&self, id: u32, o: &Obj, path: &str) -> Vec<Cover> {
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
                    let mut thing = Vec::new();
                    let mut reaches = false;
                    for tri in tris.fixed.iter().chain(&tris.moving) {
                        let q = tri.map(|p| local(world(p)));
                        let (x0, x1) = (q.iter().map(|p| p[0]).fold(f32::MAX, f32::min), q.iter().map(|p| p[0]).fold(f32::MIN, f32::max));
                        let (z0, z1) = (q.iter().map(|p| p[2]).fold(f32::MAX, f32::min), q.iter().map(|p| p[2]).fold(f32::MIN, f32::max));
                        let y1 = q.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
                        if x1 < info.min[0] || x0 > info.max[0] || z1 < info.min[2] || z0 > info.max[2] {
                            continue;
                        }
                        reaches |= y1 >= info.min[1] + OVER;
                        thing.push(q);
                    }
                    if reaches {
                        out.push((thing, is_solid(opath)));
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
        let things = self.over(id, o, path);
        if things.is_empty() {
            return (shared, Vec::new());
        }
        let Some(tris) = self.surfaces(path) else { return (shared, Vec::new()) };
        if !cover_matters(&tris.fixed, &things, &g.settings()) {
            return (shared, Vec::new());
        }
        let over: Vec<Tri> = things.into_iter().flat_map(|c| c.0).collect();
        let bytes: Vec<u8> = over.iter().flatten().flatten().flat_map(|v| ((v * 100.0).round() as i32).to_le_bytes()).collect();
        (format!("{}_{:08x}.p3d", shared.trim_end_matches(".p3d"), fnv(&bytes) as u32), over)
    }
}

/// The look of the snow of a map: its own texture and material, those of Sakhal, or those chosen
/// in the generator.
fn look(map_id: &str, g: &SnowGen) -> SnowLook {
    let data = format!("{}\\{FOLDER}\\data", map_id.to_ascii_lowercase());
    let (texture, material) = if g.sakhal {
        (SAKHAL_SNOW.to_string(), format!("{data}\\snow_sakhal.rvmat"))
    } else {
        (format!("{data}\\snow_co.paa"), format!("{data}\\snow.rvmat"))
    };
    SnowLook {
        texture: crate::snow_look::texture(map_id, g).unwrap_or(texture),
        material: crate::snow_look::material(map_id, g).unwrap_or(material),
        tile: g.repeat.clamp(0.25, 100.0),
        smooth: g.smooth,
        roadway: roadway_of(map_id),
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
    let roadway = format!("{}_ext.paa", surface_of(map_id));
    let files: [(&str, Box<dyn Fn() -> Vec<u8>>); 6] = [
        ("snow_co.paa", Box::new(|| crate::paa_write::encode(&snow_picture(256), 256, 256, crate::paa_write::Format::Dxt1))),
        ("snow.rvmat", Box::new(move || crate::road_net::structure::snow_material(flat).into_bytes())),
        ("snow_sakhal.rvmat", Box::new(|| crate::road_net::structure::snow_material(SAKHAL_SNOW_NORMAL).into_bytes())),
        ("ice_co.paa", Box::new(|| crate::paa_write::encode(&icicles::picture(64, 128), 64, 128, crate::paa_write::Format::Dxt1))),
        ("ice.rvmat", Box::new(move || crate::road_net::structure::snow_material_with(flat, "#(argb,8,8,3)color(1,0.8,0.9,1,SMDI)", 0.9, 150, (1.3, 0.7)).into_bytes())),
        // Never drawn, only its name counts: a small white picture.
        (&roadway, Box::new(|| crate::paa_write::encode(&[255u8; 8 * 8 * 4], 8, 8, crate::paa_write::Format::Dxt1))),
    ];
    for (name, make) in files {
        let file = data.join(name);
        let bytes = make();
        if std::fs::read(&file).ok().as_ref() != Some(&bytes) {
            crate::fsutil::atomic_write(&file, &bytes)?;
        }
    }
    let mut config = format!(
        "class CfgPatches\n{{\n\tclass {}_{FOLDER}\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\",\"DZ_Surfaces\"}};\n\t}};\n}};\n",
        map_id
    );
    config.push_str(&surface_config(map_id));
    // A class for each model in the folder, as the game's own static objects have, so that what
    // places objects by class (the Object Spawner on a map of the game) can place them too.
    let mut models: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).filter(|n| n.ends_with(".p3d")).collect();
    models.sort();
    if !models.is_empty() {
        config.push_str("class CfgVehicles\n{\n\tclass HouseNoDestruct;\n");
        for m in &models {
            let path = format!("{}\\{FOLDER}\\{m}", map_id.to_ascii_lowercase());
            let class = class_of(&path).unwrap_or_default();
            config.push_str(&format!("\tclass {class}: HouseNoDestruct\n\t{{\n\t\tscope=1;\n\t\tmodel=\"{path}\";\n\t}};\n"));
        }
        config.push_str("};\n");
    }
    let file = dir.join("config.cpp");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(config.as_str()) {
        crate::fsutil::atomic_write(&file, config.as_bytes())?;
    }
    Ok(())
}

/// Makes the snow model `name` of `building` from its `surfaces` (with `over` keeping snow off parts of it) on the
/// work drive `root`, unless it is there. Returns whether there is one: a thing no snow can lie
/// on gets none.
fn make_model(db: &ModelDb, root: &Path, map_id: &str, name: &str, building: &str, surfaces: &Surfaces, over: &[Tri], g: &SnowGen) -> Result<bool> {
    let file = root.join(name.replace('\\', "/"));
    if file.is_file() {
        return Ok(true);
    }
    let lods = snow_lods_under(surfaces, over, &g.settings());
    if lods.is_empty() {
        return Ok(false);
    }
    let mut model = snow_model(&lods, &look(map_id, g));
    if let Some(i) = g.icicles_on(building) {
        let list = icicles::icicles(surfaces, over, &i);
        let data = format!("{}\\{FOLDER}\\data", map_id.to_ascii_lowercase());
        for (level, lod) in model.lods.iter_mut().take(lods.len()).enumerate() {
            icicles::add_to(lod, &list, level, &format!("{data}\\ice_co.paa"), &format!("{data}\\ice.rvmat"));
        }
    }
    let bytes = model.write();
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
    crate::snow_look::write_files(&dir.join("data"), root, &map_id, &w.pictures, g)?;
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
                    Some(tris) => make_model(db, root, &map_id, name, path, &tris, over, g)?,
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
    for gen in w.generators.iter().filter(|g| g.objects.iter().any(|&i| w.objects.get(i).is_some_and(|o| w.object_exported(o)))) {
        if let crate::library::GeneratorKind::Snow(g) = &gen.kind {
            crate::snow_look::write_files(&dir.join("data"), root, map_id, &w.pictures, g)?;
        }
    }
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
        write_look(&dir, map_id)?;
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
                    return make_model(db, root, map_id, name, path, &tris, &over, g);
                }
            }
            Ok(false)
        })
        .collect::<Result<Vec<bool>>>()?;
    remove_unused(&dir, map_id, &used);
    write_look(&dir, map_id)?;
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
    let models: Vec<std::path::PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("p3d"))).collect();
    crate::snow_look::remove_unused(&dir.join("data"), &models);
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
        // The snow that goes on under the chimney is one piece with the rest: no point of it
        // stands apart from the others at the same place.
        for (a, p) in m.points.iter().enumerate() {
            let twins = m.points.iter().enumerate().filter(|(b, q)| *b != a && (q[0] - p[0]).abs() < 1e-4 && (q[2] - p[2]).abs() < 1e-4);
            assert!(twins.into_iter().all(|(_, q)| (q[1] - p[1]).abs() > 0.05 || (q[1] - p[1]).abs() < 1e-5), "{p:?}");
        }
    }

    /// Triangles of the cover that stand up (the small walls on its open sides), as how tall.
    fn walls(m: &SnowMesh) -> impl Iterator<Item = f32> + '_ {
        m.triangles.iter().filter_map(|t| {
            let [a, b, c] = t.map(|k| m.points[k as usize]);
            let n = cross(sub(b, a), sub(c, a));
            (n[1].abs() < 0.1 * dot(n, n).sqrt()).then(|| a[1].max(b[1]).max(c[1]) - a[1].min(b[1]).min(c[1]))
        })
    }

    #[test]
    fn snow_comes_down_to_nothing_where_a_surface_rounds_off_and_sticks_out_nowhere() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.4 };
        // A car's bonnet: a flat top that bends down at 55° on one side, just steeper than the
        // limit, over a body.
        let mut car = cuboid([-0.5, 0.0, 0.0], [2.35, 0.5, 2.0]);
        car.extend(cuboid([-0.5, 0.5, 0.0], [2.0, 1.0, 2.0]));
        car.push([[2.0, 1.0, 0.0], [2.35, 0.5, 2.0], [2.35, 0.5, 0.0]]);
        car.push([[2.0, 1.0, 0.0], [2.0, 1.0, 2.0], [2.35, 0.5, 2.0]]);
        let m = snow_mesh(&car, &s, 0.1);
        assert!((snow_at(&m, 0.8, 1.0).unwrap() - 1.2).abs() < 1e-3);
        // Down to nothing at the bend, and nothing beyond it.
        assert!(m.points.iter().all(|p| p[0] < 2.0 + 1e-3), "a flap over the bend");
        assert!(m.points.iter().filter(|p| p[0] > 1.99).all(|p| p[1] < 1.0 + 1e-3));
        // No wall of snow where it ends.
        assert!(walls(&m).all(|h| h < 0.01));
    }

    #[test]
    fn snow_that_falls_through_a_roof_window_lies_down_on_the_floor() {
        let s = SnowSettings { depth: 0.12, max_slope: 50.0, edge: 0.4 };
        // A floor and a flat roof 4 m over it with a window of 1.5 m, open all round.
        let mut shed = cuboid([0.0, -0.2, 0.0], [8.0, 0.0, 8.0]);
        for (lo, hi) in [([0.0, 0.0], [8.0, 3.0]), ([0.0, 4.5], [8.0, 8.0]), ([0.0, 3.0], [3.0, 4.5]), ([4.5, 3.0], [8.0, 4.5])] {
            shed.extend(cuboid([lo[0], 4.0, lo[1]], [hi[0], 4.1, hi[1]]));
        }
        let m = snow_mesh(&shed, &s, 0.1);
        // Snow in the middle of the patch, coming down to the floor at its edges.
        assert!(snow_at(&m, 3.75, 3.75).unwrap_or(snow_at(&m, 3.7, 3.7).unwrap_or(0.0)) > 0.1);
        let floor: Vec<[f32; 3]> = m.points.iter().copied().filter(|p| p[1] < 1.0).collect();
        for p in &floor {
            let from_edge = (p[0] - 3.0).min(4.5 - p[0]).min(p[2] - 3.0).min(4.5 - p[2]);
            assert!(from_edge > -1e-3, "snow under the roof: {p:?}");
            assert!(from_edge > 0.11 || p[1] < 0.06, "snow in the air at the edge: {p:?}");
        }
        assert!(floor.iter().any(|p| p[1].abs() < 1e-3), "it reaches the floor");
        // The snow on the roof still ends at the window, and a wall that stands on the floor
        // under the window still has deep snow against it.
        shed.extend(cuboid([3.6, 0.0, 3.0], [4.0, 2.0, 4.5]));
        let m = snow_mesh(&shed, &s, 0.1);
        let beside = m.points.iter().filter(|p| p[1] < 1.0 && (p[2] - 3.75).abs() < 0.3 && (4.0..4.2).contains(&p[0])).map(|p| p[1]).fold(0.0, f32::max);
        assert!(beside > 0.1, "{beside}");
    }

    #[test]
    fn snow_under_the_roof_windows_of_a_shed_of_the_game_ends_on_its_floor() {
        // On the work drive only.
        let root = Path::new("P:/");
        let model = r"dz\structures\industrial\sheds\shed_closed.p3d";
        if !root.join(model.replace('\\', "/")).is_file() {
            return;
        }
        let surfaces = model_surfaces(&ModelDb::new(root), model, &[]).unwrap();
        let m = snow_mesh_under(&surfaces, &[], &SnowSettings::default(), 0.15);
        // The snow on the floor, away from the walls: its free edges, sides of only one triangle.
        let inside = |k: u32| { let p = m.points[k as usize]; p[1] < 1.0 && p[0].abs() < 4.5 && p[2].abs() < 8.5 };
        let key = |k: u32| m.points[k as usize].map(|v| (v * 1000.0).round() as i32);
        let mut sides: HashMap<_, (u32, [u32; 2])> = HashMap::new();
        for t in m.triangles.iter().filter(|t| t.iter().all(|&k| inside(k))) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                sides.entry((key(a).min(key(b)), key(a).max(key(b)))).or_insert((0, [a, b])).0 += 1;
            }
        }
        let ends: Vec<[f32; 3]> = sides.values().filter(|s| s.0 == 1).flat_map(|s| s.1).map(|k| m.points[k as usize]).collect();
        assert!(!ends.is_empty(), "snow falls through the windows");
        for p in ends {
            let below: Vec<Tri> = surfaces.fixed.iter().copied().filter(|t| t.iter().all(|q| q[1] < p[1] + 0.02)).collect();
            let floor = raster(&below, [p[0], p[2]], 1.0, 1, 1).0[0];
            assert!(p[1] - floor < 0.03, "the snow ends {} m over the floor at {p:?}", p[1] - floor);
        }
    }

    #[test]
    fn snow_bridges_narrow_gaps_but_not_wide_ones() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.4 };
        let two = |gap: f32| {
            let mut t = cuboid([0.0, 0.0, 0.0], [2.0, 1.0, 2.0]);
            t.extend(cuboid([2.0 + gap, 0.0, 0.0], [4.0 + gap, 1.0, 2.0]));
            snow_mesh(&t, &s, 0.1)
        };
        // Over a gap of 20 cm the snow goes on at its full depth.
        let narrow = two(0.2);
        assert!((snow_at(&narrow, 2.1, 1.0).unwrap() - 1.2).abs() < 1e-3);
        // Over one of 60 cm there is none, and it comes down to nothing on both sides.
        let wide = two(0.6);
        assert!(snow_at(&wide, 2.3, 1.0).is_none());
        let last = wide.points.iter().filter(|p| p[0] < 2.3).fold([f32::MIN; 3], |a, p| if p[0] > a[0] { *p } else { a });
        let first = wide.points.iter().filter(|p| p[0] > 2.3).fold([f32::MAX; 3], |a, p| if p[0] < a[0] { *p } else { a });
        assert!(last[0] > 1.85 && last[1] < 1.0 + 1e-3, "{last:?}");
        assert!(first[0] < 2.8 && first[1] < 1.0 + 1e-3, "{first:?}");
    }

    #[test]
    fn each_snow_model_has_a_class_the_server_can_place() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("chernarusplus").join(FOLDER);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("land_house_1w01_0a1b2c3d.p3d"), b"x").unwrap();
        write_look(&dir, "ChernarusPlus").unwrap();
        let config = std::fs::read_to_string(dir.join("config.cpp")).unwrap();
        let model = format!(r"chernarusplus\{FOLDER}\land_house_1w01_0a1b2c3d.p3d");
        let class = class_of(&model).unwrap();
        assert_eq!(class, "DZWE_Snow_land_house_1w01_0a1b2c3d");
        assert!(config.contains(&format!("class {class}: HouseNoDestruct")), "{config}");
        assert!(config.contains(&format!("model=\"{model}\";")), "{config}");
        assert_eq!(crate::dayz_editor::export_name(&model, crate::dayz_editor::DayzObjectFormat::Dze, None), class);
        assert!(class_of(r"dz\structures\house.p3d").is_none());
        // The snow's own surface: walked on as snow, but no stash can be dug in it; its texture
        // is in the folder, named so that the class takes it.
        assert!(config.contains("requiredAddons[]={\"DZ_Data\",\"DZ_Surfaces\"};"), "{config}");
        assert!(config.contains("class dzwe_chernarusplus_snow: DZ_SurfacesExt"), "{config}");
        assert!(config.contains("files=\"dzwe_chernarusplus_snow_ext*\";"), "{config}");
        assert!(config.contains("isDigable=0;") && config.contains("soundEnviron=\"snow\";"), "{config}");
        assert!(!config.contains("digPile"), "{config}");
        assert!(dir.join("data").join("dzwe_chernarusplus_snow_ext.paa").is_file());
        assert_eq!(roadway_of("ChernarusPlus"), format!(r"chernarusplus\{FOLDER}\data\dzwe_chernarusplus_snow_ext.paa"));
        // Some models of the game have a dot or a space in their name, which a class cannot.
        std::fs::write(dir.join("trailsign_08_nov.petrovka_b11d9a30.p3d"), b"x").unwrap();
        std::fs::write(dir.join("trailsign_41_pod altarem_415ace19.p3d"), b"x").unwrap();
        write_look(&dir, "ChernarusPlus").unwrap();
        let config = std::fs::read_to_string(dir.join("config.cpp")).unwrap();
        assert!(config.contains("class DZWE_Snow_trailsign_08_nov_petrovka_b11d9a30: HouseNoDestruct"), "{config}");
        assert!(config.contains("class DZWE_Snow_trailsign_41_pod_altarem_415ace19: HouseNoDestruct"), "{config}");
        assert!(config.contains(&format!("model=\"chernarusplus\\{FOLDER}\\trailsign_41_pod altarem_415ace19.p3d\";")), "{config}");
        for line in config.lines().filter_map(|l| l.trim().strip_prefix("class ")) {
            let name = line.split([':', ';']).next().unwrap().trim();
            assert!(name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "{name}");
        }
    }

    #[test]
    fn glass_holds_snow_but_nets_and_leaves_do_not() {
        let root = tempfile::tempdir().unwrap();
        let mut lod = forest_core::mlod::Lod::new(1.0);
        let quad = |y: f32| [[0.0, y, 0.0], [1.0, y, 0.0], [1.0, y, 1.0], [0.0, y, 1.0]];
        let faces = [[0, 1, 2], [0, 2, 3]];
        lod.add_triangles(&quad(1.0), &[[0.0; 2]; 4], &faces, 0, r"dz\data\roof_co.paa", "");
        lod.add_triangles(&quad(2.0), &[[0.0; 2]; 4], &faces, 0, r"dz\data\car_glass_ca.paa", "");
        lod.add_triangles(&quad(3.0), &[[0.0; 2]; 4], &faces, 0, r"dz\data\camonet_ca.paa", "");
        let mut model = forest_core::mlod::Model::default();
        model.lods.push(lod);
        let path = r"dz\structures\test_glass.p3d";
        let file = root.path().join("dz/structures/test_glass.p3d");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, model.write()).unwrap();
        let t = model_triangles(&ModelDb::new(root.path()), path).unwrap();
        let mut heights: Vec<f32> = t.iter().map(|t| t[0][1]).collect();
        heights.dedup();
        assert_eq!(heights, [1.0, 2.0]);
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
        let look = SnowLook { texture: SAKHAL_SNOW.into(), material: r"map\snow\snow.rvmat".into(), tile: 4.0, smooth: true, roadway: roadway_of("Map") };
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
        assert_eq!(back.lods.len(), 5);
        assert_eq!(back.lods[0].faces.len(), lods[0].1.triangles.len());
        // A roadway of snow, so walking on it sounds like snow: the top of the finest LOD, on
        // the roof (3 m) and the chimney (4 m), without the small walls round the edges.
        let road = back.lod(forest_core::mlod::LOD_ROADWAY).expect("a roadway LOD");
        assert!(!road.faces.is_empty() && road.faces.len() <= lods[0].1.triangles.len());
        assert!(road.faces.iter().all(|f| f.texture == r"map\generated_snow\data\dzwe_map_snow_ext.paa" && f.material.is_empty()));
        assert!(road.faces.iter().all(|f| face_normal(road, f)[1] < -ROADWAY_UP));
        let tops: Vec<f32> = road.faces.iter().flat_map(|f| (0..3).map(|k| road.points[f.vertices[k].point as usize].0[1])).collect();
        assert!(tops.iter().any(|&y| y < 3.5) && tops.iter().any(|&y| y > 4.0), "{tops:?}");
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
        assert!(cover_matters(&crate_top, &[(roof.clone(), false), (wire.clone(), false)], &s));
        assert!(!cover_matters(&crate_top, &[(wire.clone(), false)], &s), "a wire keeps no snow off");
        let m = snow_mesh_under(&Surfaces::fixed(&crate_top), &cover, &s, 0.1);
        let deep = |p: &[f32; 3]| p[1] > 1.1;
        assert!(m.points.iter().filter(|p| deep(p)).all(|p| p[0] > 2.0), "none under the roof");
        assert!(m.points.iter().any(|p| deep(p) && (p[0] - 3.0).abs() < 0.2), "under the wire too");
        // Something lower than the top keeps nothing off.
        let low = vec![[[-1.0, 0.5, -1.0], [5.0, 0.5, -1.0], [5.0, 0.5, 3.0]]];
        assert!(!cover_matters(&crate_top, &[(low, false)], &s));
    }

    #[test]
    fn no_snow_lies_on_or_under_a_part_that_opens() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.2 };
        // A car: the body behind, the floor of the engine bay in front, and a bonnet over it.
        let mut fixed = cuboid([1.5, 0.0, 0.0], [4.0, 1.0, 2.0]);
        fixed.extend(cuboid([0.0, 0.0, 0.0], [1.5, 0.6, 2.0]));
        let bonnet = vec![[[0.0, 1.0, 0.0], [1.5, 1.0, 0.0], [1.5, 1.0, 2.0]], [[0.0, 1.0, 0.0], [1.5, 1.0, 2.0], [0.0, 1.0, 2.0]]];
        // As one block that does not open, the bay holds snow.
        let still = snow_mesh_under(&Surfaces::fixed(&fixed), &[], &s, 0.1);
        assert!(still.points.iter().any(|p| p[0] < 1.3 && p[1] > 0.65));
        let opens = Surfaces { fixed: fixed.clone(), glass: Vec::new(), moving: bonnet, ..Default::default() };
        let m = snow_mesh_under(&opens, &[], &s, 0.1);
        assert!(m.points.iter().all(|p| p[0] > 1.35), "nothing on the bonnet nor in the bay");
        assert!(m.points.iter().any(|p| p[0] > 2.0 && p[1] > 1.15), "the roof keeps its snow");
    }

    #[test]
    fn snow_on_glass_has_an_underside_seen_from_inside() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.2 };
        let car = cuboid([0.0, 0.0, 0.0], [4.0, 1.0, 2.0]);
        let down = |m: &SnowMesh| -> Vec<[u32; 3]> {
            m.triangles.iter().copied().filter(|t| {
                let [a, b, c] = t.map(|k| m.points[k as usize]);
                // Stored the other way round: a face that shows downwards has its y over 0.
                cross(sub(b, a), sub(c, a))[1] > 1e-6
            }).collect()
        };
        assert!(down(&snow_mesh(&car, &s, 0.1)).is_empty(), "no underside on a roof of metal");
        // The top of the box is glass.
        let glass: Vec<Tri> = car[..2].to_vec();
        let m = snow_mesh_under(&Surfaces { fixed: car.clone(), glass, moving: Vec::new(), ..Default::default() }, &[], &s, 0.1);
        let under = down(&m);
        assert!(!under.is_empty());
        for t in &under {
            for k in t {
                let y = m.points[*k as usize][1];
                // At the edge, where the snow comes down to nothing, it meets the glass.
                assert!(y >= 1.0 && y <= 1.0 + UNDERSIDE + 1e-4, "{y}");
            }
        }
        assert!(m.points.iter().any(|p| (p[1] - 1.0 - UNDERSIDE).abs() < 1e-4), "over the glass where the snow is deep");
        // Steep glass (a windscreen at 45°) holds none, a steep roof of metal does.
        let roof = vec![[[0.0, 0.0, 0.0], [3.0, 0.0, 0.0], [3.0, 1.5, 1.5]], [[0.0, 0.0, 0.0], [3.0, 1.5, 1.5], [0.0, 1.5, 1.5]]];
        assert!(!snow_mesh(&roof, &s, 0.1).triangles.is_empty());
        let screen = snow_mesh_under(&Surfaces { fixed: roof.clone(), glass: roof.clone(), moving: Vec::new(), ..Default::default() }, &[], &s, 0.1);
        assert!(screen.triangles.is_empty(), "no band of snow on a windscreen");
        // The walked-on snow stays the top.
        let model = snow_model(&snow_lods_under(&Surfaces { fixed: car.clone(), glass: car[..2].to_vec(), moving: Vec::new(), ..Default::default() }, &[], &s), &look("Test", &SnowGen::default()));
        let road = model.lods.iter().find(|l| l.resolution == forest_core::mlod::LOD_ROADWAY).unwrap();
        assert!(road.points.iter().zip(0..).all(|(p, _)| p.0[1] >= 1.0));
    }

    #[test]
    fn the_parts_doors_move_are_their_selections() {
        let doors = vec!["doors1".to_string(), "doorstwin1".to_string()];
        assert!(door_part(&doors, "Doors1"));
        assert!(door_part(&doors, "doors2"), "a wing of the twin doors");
        assert!(door_part(&doors, "doorstwin3"));
        assert!(!door_part(&doors, "doors_frame"));
        assert!(!door_part(&doors, "wheel_1_1"));
        assert!(!door_part(&[], "doors1"), "no doors in the config, nothing moves");
    }

    #[test]
    fn a_wreck_of_the_game_has_its_bonnet_and_boot_left_out() {
        // On the work drive only.
        let root = Path::new("P:/");
        let model = r"dz\structures\wrecks\vehicles\wreck_lada_green.p3d";
        if !root.join(model.replace('\\', "/")).is_file() {
            return;
        }
        let db = ModelDb::new(root);
        let doors = DoorParts::default().of(&db, model);
        assert_eq!(doors, ["doors1", "doors2", "doors3", "doors4", "doors5"]);
        let s = model_surfaces(&db, model, &doors).unwrap();
        assert!(!s.moving.is_empty() && !s.glass.is_empty());
        let all = model_surfaces(&db, model, &[]).unwrap();
        assert!(all.moving.is_empty() && s.fixed.len() < all.fixed.len(), "the doors are taken out of what holds snow");
    }

    #[test]
    fn things_of_a_kind_share_their_snow_unless_it_would_be_seen_under_something() {
        let s = SnowSettings { depth: 0.2, max_slope: 50.0, edge: 0.2 };
        let stone = cuboid([0.0, 0.0, 0.0], [4.0, 1.0, 2.0]);
        // The next stone of a wall goes into this one: its snow there is inside that stone.
        let next = cuboid([3.0, 0.4, -0.5], [6.0, 1.6, 2.5]);
        assert!(!cover_matters(&stone, &[(next.clone(), true)], &s));
        // So does a block of concrete, which is not known to be solid: only its top is over the
        // snow, near it.
        assert!(!cover_matters(&stone, &[(next.clone(), false)], &s));
        // The room of a building, with its floor under the stone and a ceiling over it, shows
        // the snow.
        let mut room = cuboid([3.0, -0.5, -0.5], [6.0, 0.0, 2.5]);
        room.extend(cuboid([3.0, 2.6, -0.5], [6.0, 2.8, 2.5]));
        assert!(cover_matters(&stone, &[(room.clone(), false)], &s));
        // A thing high over the snow is a roof more likely than the top of a block.
        assert!(cover_matters(&stone, &[(cuboid([3.0, 0.4, -0.5], [6.0, 3.5, 2.5]), false)], &s));
        // Even when it goes into the ground deeper than this one.
        let deeper = cuboid([3.0, -0.6, -0.5], [6.0, 1.6, 2.5]);
        assert!(!cover_matters(&stone, &[(deeper, true)], &s));
        // A shelter roof 1.5 m over the west half shows the snow under it, also with a slab
        // under the thing and the stone beside it.
        let roof = vec![[[-1.0, 2.5, -1.0], [2.0, 2.5, -1.0], [2.0, 2.5, 3.0]], [[-1.0, 2.5, -1.0], [2.0, 2.5, 3.0], [-1.0, 2.5, 3.0]]];
        let slab = cuboid([-2.0, -0.3, -2.0], [8.0, 0.0, 4.0]);
        assert!(cover_matters(&stone, &[(slab, true), (next.clone(), true), (roof.clone(), false)], &s));
        // So does an overhang of rock with room under it.
        assert!(cover_matters(&stone, &[(cuboid([-1.0, 2.5, -1.0], [2.0, 4.0, 3.0]), true)], &s));
        // A small canopy over a corner of a big roof is not worth a model of its own...
        let canopy = vec![[[-0.5, 2.5, -0.5], [0.5, 2.5, -0.5], [0.5, 2.5, 0.5]], [[-0.5, 2.5, -0.5], [0.5, 2.5, 0.5], [-0.5, 2.5, 0.5]]];
        assert!(!cover_matters(&stone, &[(canopy.clone(), false)], &s));
        // ...but it is over a small thing, where it hides much of its snow.
        let small = cuboid([0.0, 0.0, 0.0], [1.0, 1.0, 1.0]);
        assert!(cover_matters(&small, &[(canopy, false)], &s));
        assert!(is_solid(r"DZ\rocks\stone4.p3d") && is_solid(r"dz\rocks_bliss\rock_wallh1.p3d") && is_solid(r"dz\structures\walls\Wall_StoneD.p3d"));
        assert!(!is_solid(r"dz\structures\residential\houses\house_1w01.p3d") && !is_solid(r"dz\structures\walls\wall_indcnc_4.p3d"));
    }

    #[test]
    fn icicles_are_a_part_of_the_snow_model_and_off_in_older_projects() {
        let old: SnowGen = serde_json::from_str(r#"{"depth":0.2,"props":false}"#).unwrap();
        assert!(!old.icicles && old.icicle_length == 0.5);
        let (house, tank) = (r"dz\structures\residential\houses\shelter_house.p3d", r"dz\structures\industrial\tanks\tank_small.p3d");
        let on = SnowGen { icicles: true, ..old.clone() };
        // The models there are keep their names while icicles are off, and those with no roof always.
        assert_eq!(model_name("Test", house, &old), model_name("Test", house, &SnowGen { icicle_length: 1.0, ..old.clone() }));
        assert_ne!(model_name("Test", house, &old), model_name("Test", house, &on));
        assert_ne!(model_name("Test", house, &on), model_name("Test", house, &SnowGen { icicle_length: 1.0, ..on.clone() }));
        assert_eq!(model_name("Test", tank, &old), model_name("Test", tank, &on));

        // A flat roof over a smaller house.
        let root = tempfile::tempdir().unwrap();
        let tris = [cuboid([-3.0, 0.0, -3.0], [3.0, 3.0, 3.0]), cuboid([-3.5, 3.0, -3.5], [3.5, 3.2, 3.5])].concat();
        let db = ModelDb::new(root.path());
        let read = |g: &SnowGen| {
            let name = model_name("Test", house, g);
            assert!(make_model(&db, root.path(), "Test", &name, house, &Surfaces::fixed(&tris), &[], g).unwrap());
            forest_core::mlod::Model::read(&std::fs::read(root.path().join(name.replace('\\', "/"))).unwrap()).unwrap()
        };
        let (plain, iced) = (read(&old), read(&on));
        let ice = |m: &forest_core::mlod::Model, n: usize| m.lods[n].faces.iter().filter(|f| f.material == r"test\generated_snow\data\ice.rvmat").count();
        assert_eq!(plain.lods.len(), iced.lods.len());
        assert_eq!(ice(&plain, 0), 0);
        // Fewer further away, none in the last LOD to see nor to walk on.
        assert!(ice(&iced, 0) > 500 && ice(&iced, 1) < ice(&iced, 0) && ice(&iced, 2) < ice(&iced, 1), "{} {} {}", ice(&iced, 0), ice(&iced, 1), ice(&iced, 2));
        assert!((3..iced.lods.len()).all(|n| ice(&iced, n) == 0));
        write_look(&root.path().join("Test").join(FOLDER), "Test").unwrap();
        for f in ["ice_co.paa", "ice.rvmat"] {
            assert!(root.path().join("Test").join(FOLDER).join("data").join(f).is_file(), "{f}");
        }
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
        // Left out by hand: models whose path holds a part on the map's list, or the objects of
        // a layer that takes no snow.
        w.meta.snow_skip.push(r"\MISC\".into());
        assert_eq!(buildings(&w, &db, &g, None).len(), 1, "the crates are on the list");
        w.meta.snow_skip.clear();
        w.object_layers[0].snow = false;
        assert!(buildings(&w, &db, &g, None).is_empty());
        w.object_layers[0].snow = true;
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
            sat_modifier: None,
            holes: Vec::new(),
            courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
        });
        std::fs::remove_file(&p3d).unwrap();
        std::fs::write(dir.join("old_snow.p3d"), b"x").unwrap();
        assert_eq!(write_models(&w, &db, root.path()).unwrap(), 1);
        assert!(p3d.is_file());
        assert!(!dir.join("old_snow.p3d").exists(), "models no object uses go");
        // A texture of one's own, with a relief next to it, and then a material of one's own too.
        let own = root.path().join("mymod");
        std::fs::create_dir_all(&own).unwrap();
        let paa = |shade: u8| crate::paa_write::encode(&[shade; 8 * 8 * 4], 8, 8, crate::paa_write::Format::Dxt1);
        std::fs::write(own.join("Ash_co.paa"), paa(90)).unwrap();
        let mut run = |g: &SnowGen| {
            let o = snow_objects(&mut w, &db, g, &only, root.path(), &Job::default()).unwrap()[0];
            let name = w.objects.model_path(&o).to_string();
            w.objects.remove(w.generators[0].objects[0]);
            w.generators[0].objects = vec![w.objects.insert(o)];
            w.generators[0].kind = crate::library::GeneratorKind::Snow(g.clone());
            // What another computer makes at Build is the same.
            std::fs::remove_dir_all(&dir).unwrap();
            assert_eq!(write_models(&w, &db, root.path()).unwrap(), 1);
            let model = forest_core::mlod::Model::read(&std::fs::read(root.path().join(name.replace('\\', "/"))).unwrap()).unwrap();
            let face = model.lods[0].faces[0].clone();
            let read = |p: &str| std::fs::read(root.path().join(p.replace("test\\", "Test\\").replace('\\', "/")));
            let text = read(&face.material).map(|b| String::from_utf8(b).unwrap()).unwrap_or_default();
            (name, face.texture.clone(), read(&face.texture).ok(), face.material, text)
        };
        let ash = SnowGen { texture: r"mymod\Ash_co.paa".into(), ..g.clone() };
        let (first, texture, bytes, _, text) = run(&ash);
        assert_ne!(first, name);
        assert!(texture.starts_with(r"test\generated_snow\data\s") && texture.ends_with("_ash_co.paa"), "{texture}");
        assert_eq!(bytes.unwrap(), paa(90), "the texture goes with the map");
        assert!(text.contains(SAKHAL_SNOW_NORMAL) && text.contains("\"Super\""), "a material like Sakhal's: {text}");
        std::fs::write(own.join("ash_nohq.paa"), paa(128)).unwrap();
        std::fs::write(own.join("ash_smdi.paa"), paa(60)).unwrap();
        assert_eq!(crate::snow_look::beside(&own.join("Ash_co.paa"), "nohq"), Some(own.join("Ash_nohq.paa")));
        let finish = crate::snow_look::Finish { normal: r"mymod\ash_nohq.paa".into(), shine: r"mymod\ash_smdi.paa".into(), specular: 0.5, power: 80.0, fresnel: [1.5, 0.7] };
        let (other, .., text) = run(&SnowGen { finish: finish.clone(), ..ash.clone() });
        assert_ne!(other, first, "another material is another model");
        assert!(text.contains("_ash_nohq.paa") && text.contains("_ash_smdi.paa") && !text.contains("sakhal"), "{text}");
        assert!(text.contains("specular[] = {0.5, 0.5, 0.5, 1}") && text.contains("specularPower = 80;") && text.contains("fresnel(1.50,0.70)"), "{text}");
        // The settings alone, on the editor's own picture of snow.
        let (_, texture, _, _, text) = run(&SnowGen { finish, ..g.clone() });
        assert!(texture.ends_with("snow_co.paa") && text.contains("_ash_smdi.paa"), "{texture} {text}");
        // With the textures of Sakhal nothing of one's own counts.
        let (_, texture, _, material, _) = run(&SnowGen { sakhal: true, ..ash.clone() });
        assert!(texture == SAKHAL_SNOW && material.ends_with("snow_sakhal.rvmat"), "{texture} {material}");
        std::fs::write(own.join("ice.rvmat"), "PixelShaderID = \"Super\";\nclass Stage1 { texture = \"mymod\\ash_nohq.paa\"; };\nclass Stage2 { texture = \"dz\\data\\a_dt.paa\"; };\n").unwrap();
        let (ice, _, _, material, text) = run(&SnowGen { material: r"mymod\ice.rvmat".into(), repeat: 2.0, ..ash.clone() });
        assert_ne!(ice, first);
        assert!(material.starts_with(r"test\generated_snow\data\s") && material.ends_with("_ice.rvmat"), "{material}");
        assert!(text.contains(r"test\generated_snow\data\s") && !text.contains("\"mymod") && text.contains(r"dz\data\a_dt.paa"), "{text}");
        // Back to the plain snow: the copies go from the map.
        run(&g);
        assert_eq!(std::fs::read_dir(dir.join("data")).unwrap().count(), 6);
        // A texture kept in the project, and one that is nowhere.
        std::fs::write(own.join("red.png"), { let mut b = std::io::Cursor::new(Vec::new()); image::RgbaImage::from_pixel(10, 10, image::Rgba([200, 0, 0, 255])).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() }).unwrap();
        let kind = crate::pictures::import(&mut w.pictures, &own.join("red.png")).unwrap();
        w.generators[0].kind = crate::library::GeneratorKind::Snow(SnowGen { texture: kind.clone(), ..g.clone() });
        assert!(crate::pictures::used_in_world(&w).contains(crate::pictures::name_in(&kind).unwrap()));
        snow_objects(&mut w, &db, &SnowGen { texture: kind, ..g.clone() }, &only, root.path(), &Job::default()).unwrap();
        assert!(snow_objects(&mut w, &db, &SnowGen { texture: r"mymod\none_co.paa".into(), ..g.clone() }, &only, root.path(), &Job::default()).is_err());
        let id = w.generators[0].objects[0];
        // With no snow left on the map, the folder goes, so Build leaves its PBO out.
        w.objects.remove(id);
        assert_eq!(write_models(&w, &db, root.path()).unwrap(), 0);
        assert!(!dir.exists());
    }
}

