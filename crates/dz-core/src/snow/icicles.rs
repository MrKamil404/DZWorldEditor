//! Icicles at the eaves of the roofs that hold snow, as a part of the building's snow model. The
//! game has no icicles, not on Sakhal either, so they are made here.
//!
//! Where they hang. The roof is seen from above on a grid, as the snow is. An eave is a point of a
//! roof next to a drop of [`DROP`] metres or more, from where the water of the melting snow falls:
//! * the roof goes [`DEEP`] metres in from there and has [`AREA`] square metres or more, so sills,
//!   copings of walls, beams and pipes are none;
//! * a roof with a slope sheds its water at its low side: none hang at a gable or a ridge;
//! * the wall stands back from the edge by [`BACK`] metres. A box whose sides go straight down (a
//!   container, a crate, a tank with a flat top, a block with a parapet) has no eave;
//! * things that are no buildings by their names ([`has_roof`]) get none, whatever their shape.
//!
//! An icicle hangs from the lowest part of the edge (the board under the tiles, a gutter), in
//! groups with gaps between them, many short ones and few long ones. It ends well over the head of
//! who walks under it, and before anything it would run into.
use super::{covered, cross, dot, sub, Surfaces, Top, Tri};
use crate::noise::Perlin;
use forest_core::mlod::{Lod, Triangle};
use std::collections::HashMap;

/// Bumped when icicles are made in another way, so models with earlier ones are made again.
pub const VERSION: u32 = 1;

/// Metres of free fall under an eave.
const DROP: f32 = 2.0;
/// Metres a roof goes in from its eave.
const DEEP: f32 = 0.6;
/// Square metres of a roof seen from above.
const AREA: f32 = 3.0;
/// Metres the wall stands back from the eave.
const BACK: f32 = 0.035;
/// Metres the board at the edge of a roof may be high: a longer one is a wall.
const THICK: f32 = 1.2;
/// Metres under the top of a roof its edge is looked for.
const SHEET: f32 = 0.45;
/// Metres kept free over the ground under an icicle.
const HEAD: f32 = 1.85;
/// Metres of the grid the roof is looked at on.
const STEP: f32 = 0.06;
/// Least metres between two icicles.
const APART: f32 = 0.05;
/// Degrees from which a roof sheds its water to one side.
const FLAT: f32 = 3.0;
/// The most icicles of a model: a long building has them further apart.
const MOST: usize = 700;
/// Fewer than this are no eave but some odd edge.
const FEWEST: usize = 5;
/// The shortest icicle, m.
const SHORTEST: f32 = 0.04;

/// How the icicles hang.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IcicleSettings {
    /// The longest, m.
    pub length: f32,
    /// How many, 0 to 1.
    pub amount: f32,
    /// Degrees; steeper roofs hold no snow, so they have none.
    pub max_slope: f32,
    pub seed: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Icicle {
    pub root: [f32; 3],
    pub length: f32,
    /// Its radius at the root.
    pub radius: f32,
    /// A number of its own, 0 to 1.
    pub own: f32,
}

/// Parts of the names of things that have no roof though they are among the buildings and props
/// of the game, and of those that are cloth.
const NO_ROOF: [&str; 65] = [
    "tank", "cistern", "cister", "barrel", "container", "pallet", "palette", "crate", "box", "boat_", "ship", "vessel", "crane", "silo", "bridge", "pier", "pipe", "platform", "stair", "ladder", "scaffold", "convey", "lamp", "bench",
    "furniture", "wreck", "wagon", "sign_", "billboard", "pole", "mast", "antenna", "chimney", "cooling", "cooler", "woodpile", "haystack", "ruin", "rubble", "monument", "statue", "wall_", "barrier", "transformer", "radar", "radome",
    "mirror", "transmitter", "tower_tc", "tunnel", "_wall", "hopper", "target_", "drydock", "drilltower", "smokestack", "distillation", "furnace", "airshaft", "airplane", "watertower", "_tent", "tradtent", "camonet", "_nest",
];

/// Folders with nothing that has a roof: parts of the inside of buildings, what is under the
/// ground, walls and works.
const NO_ROOFS: [&str; 20] = [
    "proxy", "underground", "bunkers", "furniture", "wrecks", "signs", "ruins", "walls", "pipes", "power", "castles", "castle", "cableway", "smokestacks", "oilrefinery", "oilmine", "irrigation", "monuments", "dam", "dams",
];

/// Whether a model may have a roof, by its name: tanks, containers, pallets, boats and the like
/// have none though they are among the buildings and props of the game.
pub fn has_roof(path: &str) -> bool {
    let p = crate::objects::ObjectStore::normalize_path(path);
    let (folders, name) = p.rsplit_once('\\').unwrap_or(("", &p));
    // Structures of the game, and models of others that are no fence, rock or wreck.
    matches!(crate::world::object_group(&p), Some(1) | None) && !NO_ROOF.iter().any(|k| name.contains(k)) && !folders.split('\\').any(|f| NO_ROOFS.contains(&f) || f.starts_with("proxy"))
}

/// Triangles by where they stand, to find what a short line meets.
struct Near<'a> {
    triangles: &'a [Tri],
    squares: HashMap<(i32, i32), Vec<u32>>,
}

const SQUARE: f32 = 0.4;

impl<'a> Near<'a> {
    fn new(triangles: &'a [Tri]) -> Near<'a> {
        let mut squares: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        let at = |v: f32| (v / SQUARE).floor() as i32;
        for (n, t) in triangles.iter().enumerate() {
            let span = |a: usize| t.iter().fold((f32::MAX, f32::MIN), |(l, u), p| (l.min(p[a]), u.max(p[a])));
            let ((x0, x1), (z0, z1)) = (span(0), span(2));
            for j in at(z0 - 0.01)..=at(z1 + 0.01) {
                for i in at(x0 - 0.01)..=at(x1 + 0.01) {
                    squares.entry((i, j)).or_default().push(n as u32);
                }
            }
        }
        Near { triangles, squares }
    }

    /// Calls `f` with how far along the line from `a` to `b` (0 to 1) each triangle is met.
    fn along(&self, a: [f32; 3], b: [f32; 3], mut f: impl FnMut(f32)) {
        let d = sub(b, a);
        let at = |v: f32| (v / SQUARE).floor() as i32;
        for j in at(a[2].min(b[2]))..=at(a[2].max(b[2])) {
            for i in at(a[0].min(b[0]))..=at(a[0].max(b[0])) {
                for &n in self.squares.get(&(i, j)).into_iter().flatten() {
                    let t = &self.triangles[n as usize];
                    let (e1, e2) = (sub(t[1], t[0]), sub(t[2], t[0]));
                    let p = cross(d, e2);
                    let det = dot(e1, p);
                    if det.abs() < 1e-10 {
                        continue;
                    }
                    let s = sub(a, t[0]);
                    let u = dot(s, p) / det;
                    let q = cross(s, e1);
                    let v = dot(d, q) / det;
                    let k = dot(e2, q) / det;
                    if u >= -1e-4 && v >= -1e-4 && u + v <= 1.0001 && (0.0..=1.0).contains(&k) {
                        f(k);
                    }
                }
            }
        }
    }

    /// The first thing the line meets.
    fn first(&self, a: [f32; 3], b: [f32; 3]) -> Option<f32> {
        let mut out: Option<f32> = None;
        self.along(a, b, |k| out = Some(out.map_or(k, |o| o.min(k))));
        out
    }
}

/// The number of the roof each point of the grid is on (0 for none), those of roofs only: large
/// enough and holding snow.
fn roofs(top: &Top, holds: &[bool], tan: f32) -> Vec<u32> {
    let (cols, rows) = (top.cols, top.rows);
    let most = top.step * tan + 0.05;
    let fewest = (AREA / (top.step * top.step)) as usize;
    let mut of = vec![0u32; cols * rows];
    let mut seen = vec![false; cols * rows];
    let mut next = 1;
    for start in 0..cols * rows {
        if !holds[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut part = vec![start];
        let mut n = 0;
        while n < part.len() {
            let k = part[n];
            n += 1;
            let (i, j) = (k % cols, k / cols);
            for (a, b) in [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)] {
                if a < cols && b < rows {
                    let m = b * cols + a;
                    if holds[m] && !seen[m] && (top.height[m] - top.height[k]).abs() <= most {
                        seen[m] = true;
                        part.push(m);
                    }
                }
            }
        }
        if part.len() >= fewest {
            part.iter().for_each(|&k| of[k] = next);
            next += 1;
        }
    }
    of
}

/// A number from 0 to 1 that belongs to the point `k` of the grid.
fn own(seed: u64, k: usize, n: u64) -> f32 {
    let mut h = seed ^ (k as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ n.wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// The icicles of a model with these `surfaces`, where the things of `cover` keep snow off it.
pub fn icicles(surfaces: &Surfaces, cover: &[Tri], s: &IcicleSettings) -> Vec<Icicle> {
    let amount = s.amount.clamp(0.0, 1.0);
    if amount <= 0.0 || s.length < SHORTEST {
        return Vec::new();
    }
    let Some(mut top) = Top::new(&surfaces.fixed, STEP) else { return Vec::new() };
    top.without_thin(super::THIN);
    top.close_gaps(super::GAP);
    let (cols, rows, step) = (top.cols, top.rows, top.step);
    let slope = s.max_slope.clamp(1.0, 80.0).to_radians();
    let hidden = covered(&top, cover);
    let holds: Vec<bool> = (0..cols * rows).map(|k| top.height[k] != f32::NEG_INFINITY && !hidden[k] && top.up[k] >= slope.cos() * 0.98).collect();
    let roof = roofs(&top, &holds, slope.tan());
    let h = &top.height;
    let lowest = surfaces.fixed.iter().flatten().map(|p| p[1]).fold(f32::MAX, f32::min);
    // Models stand with their origin on the ground, with what is under it in the ground.
    let highest = surfaces.fixed.iter().flatten().map(|p| p[1]).fold(f32::MIN, f32::max);
    let ground = if highest > DROP { lowest.max(0.0) } else { lowest };
    let near = Near::new(&surfaces.fixed);
    let around = Near::new(cover);
    let groups = Perlin::new(s.seed);
    let label = |x: f32, z: f32| -> u32 {
        let (i, j) = (((x - top.lo[0]) / step).round(), ((z - top.lo[1]) / step).round());
        if i < 0.0 || j < 0.0 || i as usize >= cols || j as usize >= rows { 0 } else { roof[j as usize * cols + i as usize] }
    };

    // The points of the eaves, in an order of chance.
    let mut points: Vec<usize> = (0..cols * rows)
        .filter(|&k| {
            let (i, j) = (k % cols, k / cols);
            roof[k] != 0 && i > 0 && j > 0 && i + 1 < cols && j + 1 < rows && [k - 1, k + 1, k - cols, k + cols].iter().any(|&n| h[k] - h[n].max(ground) >= DROP)
        })
        .collect();
    points.sort_by_key(|&k| (own(s.seed, k, 1).to_bits(), k));

    let mut taken: HashMap<(i32, i32), Vec<([f32; 2], f32)>> = HashMap::new();
    let mut out = Vec::new();
    for k in points {
        let (i, j) = ((k % cols) as i64, (k / cols) as i64);
        let (x, z) = (top.lo[0] + i as f32 * step, top.lo[1] + j as f32 * step);
        // Groups with gaps between them.
        let group = (0.5 + 0.9 * groups.fbm(x * 0.8 + h[k] * 0.3, z * 0.8, 3, 0.6, 2.1)).clamp(0.0, 1.0);
        if own(s.seed, k, 2) > (amount * 1.6 * (0.15 + 1.1 * group)).min(1.0) {
            continue;
        }
        // Away from the roof, and how the roof slopes there.
        let (mut away, mut n) = ([0.0f32; 2], 0.0);
        let (mut xx, mut zz, mut xz, mut xh, mut zh) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        const ROUND: i64 = 5;
        for b in -ROUND..=ROUND {
            for a in -ROUND..=ROUND {
                let (ci, cj) = (i + a, j + b);
                if a * a + b * b > ROUND * ROUND || (a, b) == (0, 0) {
                    continue;
                }
                let inside = ci >= 0 && cj >= 0 && (ci as usize) < cols && (cj as usize) < rows && roof[cj as usize * cols + ci as usize] == roof[k];
                let (fa, fb) = (a as f32, b as f32);
                if inside {
                    let d = h[cj as usize * cols + ci as usize] - h[k];
                    (xx, zz, xz) = (xx + fa * fa, zz + fb * fb, xz + fa * fb);
                    (xh, zh) = (xh + fa * d, zh + fb * d);
                } else {
                    let l = fa.hypot(fb);
                    away = [away[0] + fa / l, away[1] + fb / l];
                    n += 1.0;
                }
            }
        }
        let l = away[0].hypot(away[1]);
        if n == 0.0 || l < n * 0.25 {
            continue;
        }
        let away = [away[0] / l, away[1] / l];
        let det = xx * zz - xz * xz;
        let g = if det > 1e-3 { [(xh * zz - zh * xz) / det / step, (zh * xx - xh * xz) / det / step] } else { [0.0; 2] };
        let steep = g[0].hypot(g[1]);
        if steep > FLAT.to_radians().tan() && -(away[0] * g[0] + away[1] * g[1]) < steep * 0.6 {
            continue;
        }
        if (1..=4).any(|m| label(x - away[0] * DEEP * m as f32 / 4.0, z - away[1] * DEEP * m as f32 / 4.0) != roof[k]) {
            continue;
        }
        // The very edge: as far out as there still is something at the height of the roof.
        let level = |out: f32| h[k] + (away[0] * g[0] + away[1] * g[1]) * out;
        let at = |out: f32| [x + away[0] * out, z + away[1] * out];
        let reaches = |out: f32| -> Option<f32> {
            let ([px, pz], y) = (at(out), level(out));
            // The lowest part of the edge at this place.
            let mut low: Option<f32> = None;
            near.along([px, y + 0.12, pz], [px, y - SHEET, pz], |k| {
                let v = y + 0.12 - k * (0.12 + SHEET);
                low = Some(low.map_or(v, |l| l.min(v)));
            });
            low
        };
        let mut edge = None;
        for m in -6..=16 {
            let d = m as f32 * 0.01;
            if reaches(d).is_some() { edge = Some(d) }
        }
        let Some(edge) = edge else { continue };
        let Some(mut low) = reaches(edge - 0.012).or_else(|| reaches(edge)) else { continue };
        // The board or gutter at the edge goes down further; one with no end is a wall.
        let (a, b) = (at(edge + 0.04), at(edge - BACK));
        let from = low;
        let mut free = 0;
        let mut y = from - 0.012;
        while free < 2 && from - y < THICK + 0.1 {
            if near.first([a[0], y, a[1]], [b[0], y, b[1]]).is_some() {
                (low, free) = (y, 0);
            } else {
                free += 1;
            }
            y -= 0.02;
        }
        if from - low > THICK {
            continue;
        }
        let [rx, rz] = at(edge - 0.012);
        // Free fall under it.
        let below = low - 0.02;
        let depth = below - ground;
        let clear = |n: &Near| n.first([rx, below, rz], [rx, ground, rz]).map_or(depth, |k| k * depth);
        let fall = clear(&near).min(clear(&around));
        if fall < HEAD + SHORTEST {
            continue;
        }
        let chance = own(s.seed, k, 3);
        let length = (s.length * (0.25 + 0.85 * group) * (0.12 + 0.88 * chance * chance)).min(s.length).min(fall - HEAD);
        if length < SHORTEST {
            continue;
        }
        let radius = (0.007 + 0.034 * length) * (0.8 + 0.5 * own(s.seed, k, 4));
        // Room for it among the others.
        let square = ((rx / 0.2).floor() as i32, (rz / 0.2).floor() as i32);
        let close = (-1..=1).any(|b| (-1..=1).any(|a| {
            taken.get(&(square.0 + a, square.1 + b)).into_iter().flatten().any(|(p, r)| (p[0] - rx).hypot(p[1] - rz) < APART.max((r + radius) * 1.3))
        }));
        if close {
            continue;
        }
        taken.entry(square).or_default().push(([rx, rz], radius));
        out.push(Icicle { root: [rx, low + 0.02, rz], length: length + 0.02, radius, own: own(s.seed, k, 5) });
        if out.len() >= MOST {
            break;
        }
    }
    if out.len() < FEWEST {
        out.clear();
    }
    out
}

/// Adds the icicles to the LOD `level` of a snow model (0 is the finest): rounder and all of them
/// close up, the larger ones only further away, none in the last.
pub fn add_to(lod: &mut Lod, list: &[Icicle], level: usize, texture: &str, material: &str) {
    // The shortest shown.
    let shortest = match level {
        0 => 0.0,
        1 => 0.09,
        2 => 0.18,
        _ => return,
    };
    let (mut points, mut triangles) = (Vec::new(), Vec::new());
    for c in list.iter().filter(|c| c.length >= shortest) {
        // Sides and the places of the rings.
        let (sides, rings): (usize, &[f32]) = match level {
            0 if c.length > 0.15 => (5, &[0.0, 0.12, 0.45, 0.78]),
            0 | 1 => (4, &[0.0, 0.4]),
            _ => (3, &[0.0]),
        };
        let base = points.len() as u32;
        let turn = c.own * std::f32::consts::TAU;
        // Hangs nearly straight, a little bent.
        let bend = c.length * 0.025;
        let axis = |t: f32| [c.root[0] + turn.cos() * bend * t * t, c.root[1] - c.length * t, c.root[2] + turn.sin() * bend * t * t];
        let mut normals = Vec::new();
        let mut uv = Vec::new();
        for (r, &t) in rings.iter().enumerate() {
            // Wide at the root, then a slim cone with thicker and thinner places.
            let bump = 1.0 + 0.16 * ((c.own * 37.0 + t * 9.0).sin());
            let wide = c.radius * if r == 0 { 1.5 } else { (1.0 - t).powf(0.8) * bump };
            let o = axis(t);
            for n in 0..=sides {
                let a = turn + n as f32 / sides as f32 * std::f32::consts::TAU;
                let d = [a.cos(), 0.12, a.sin()];
                if n < sides {
                    points.push([o[0] + d[0] * wide, o[1], o[2] + d[2] * wide]);
                }
                normals.push(d);
                uv.push([n as f32 / sides as f32 + c.own, t]);
            }
        }
        points.push(axis(1.0));
        let tip = points.len() as u32 - 1;
        let id = |r: usize, n: usize| base + (r * sides + n % sides) as u32;
        let flat = |r: usize, n: usize| r * (sides + 1) + n;
        let mut face = |p: [u32; 3], n: [[f32; 3]; 3], uv: [[f32; 2]; 3], points: &[[f32; 3]]| {
            let [a, b, c] = p.map(|k| points[k as usize]);
            let turned = dot(cross(sub(b, a), sub(c, a)), n[0]) > 0.0;
            let order = if turned { [0, 2, 1] } else { [0, 1, 2] };
            triangles.push(Triangle { points: order.map(|k| p[k]), normals: order.map(|k| n[k]), uv: order.map(|k| uv[k]) });
        };
        for n in 0..sides {
            for r in 0..rings.len() - 1 {
                let k = [flat(r, n), flat(r, n + 1), flat(r + 1, n + 1), flat(r + 1, n)];
                let q = [id(r, n), id(r, n + 1), id(r + 1, n + 1), id(r + 1, n)];
                for t in [[0, 1, 2], [0, 2, 3]] {
                    face(t.map(|v| q[v]), t.map(|v| normals[k[v]]), t.map(|v| uv[k[v]]), &points);
                }
            }
            let r = rings.len() - 1;
            let (a, b) = (flat(r, n), flat(r, n + 1));
            face([id(r, n), id(r, n + 1), tip], [normals[a], normals[b], normals[a]], [uv[a], uv[b], [(uv[a][0] + uv[b][0]) * 0.5, 1.0]], &points);
        }
    }
    lod.add_mesh(&points, &triangles, texture, material);
}

/// The picture of the ice, from the root at the top to the tip: white where the snow melts,
/// then clear blue-grey with light and dark streaks along it. It repeats from side to side.
pub fn picture(w: usize, h: usize) -> Vec<u8> {
    let p = Perlin::new(77);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32 * std::f32::consts::TAU, y as f32 / h as f32);
            let streak = p.fbm(u.cos() * 1.6 + 5.0, u.sin() * 1.6 + v * 0.7, 4, 0.6, 2.2);
            let rings = p.fbm(u.cos() * 0.6 + 20.0, u.sin() * 0.6 + v * 14.0, 3, 0.55, 2.1);
            let white = (1.0 - v / 0.3).clamp(0.0, 1.0);
            let light = 0.60 + 0.34 * streak + 0.14 * rings + 0.24 * white;
            for c in [0.84, 0.94, 1.0] {
                out.push((light * (c + (1.0 - c) * white) * 255.0).clamp(40.0, 245.0) as u8);
            }
            out.push(255);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [Tri; 2] {
        [[a, b, c], [a, c, d]]
    }

    /// A box from `lo` to `hi`.
    fn cuboid(lo: [f32; 3], hi: [f32; 3]) -> Vec<Tri> {
        let p = |x: usize, y: usize, z: usize| [[lo[0], hi[0]][x], [lo[1], hi[1]][y], [lo[2], hi[2]][z]];
        [
            quad(p(0, 1, 0), p(1, 1, 0), p(1, 1, 1), p(0, 1, 1)), quad(p(0, 0, 0), p(1, 0, 0), p(1, 0, 1), p(0, 0, 1)),
            quad(p(0, 0, 0), p(1, 0, 0), p(1, 1, 0), p(0, 1, 0)), quad(p(0, 0, 1), p(1, 0, 1), p(1, 1, 1), p(0, 1, 1)),
            quad(p(0, 0, 0), p(0, 0, 1), p(0, 1, 1), p(0, 1, 0)), quad(p(1, 0, 0), p(1, 0, 1), p(1, 1, 1), p(1, 1, 0)),
        ].concat()
    }

    /// A house 6 x 8 m: walls 3 m high, a gable roof 10 cm thick, its ridge along z, that comes
    /// 40 cm over the walls on all sides.
    fn house() -> Vec<Tri> {
        let mut t = cuboid([-3.0, -0.5, -4.0], [3.0, 3.0, 4.0]);
        for side in [-1.0f32, 1.0] {
            let (eave, z) = (side * 3.4, 4.4);
            for y in [0.0, -0.1] {
                t.extend(quad([0.0, 5.0 + y, -z], [eave, 2.9 + y, -z], [eave, 2.9 + y, z], [0.0, 5.0 + y, z]));
            }
            t.extend(quad([eave, 2.9, -z], [eave, 2.9, z], [eave, 2.8, z], [eave, 2.8, -z]));
        }
        t
    }

    fn settings() -> IcicleSettings {
        IcicleSettings { length: 0.5, amount: 0.6, max_slope: 50.0, seed: 3 }
    }

    #[test]
    fn icicles_hang_from_the_eaves_of_a_house_and_not_from_its_gables() {
        let list = icicles(&Surfaces::fixed(&house()), &[], &settings());
        assert!(list.len() > 30, "{}", list.len());
        for c in &list {
            assert!(c.root[0].abs() > 3.2 && c.root[0].abs() < 3.45, "at the eave: {c:?}");
            assert!(c.root[1] > 2.75 && c.root[1] < 2.9, "from the lower side of the edge: {c:?}");
            assert!(c.length <= 0.53 && c.root[1] - c.length > HEAD - 0.05, "over the heads: {c:?}");
        }
        assert!(list.iter().any(|c| c.length > 0.3) && list.iter().filter(|c| c.length < 0.2).count() > list.len() / 3, "long and short ones");
        // The same every time, more of them with a larger amount, none under another roof.
        assert_eq!(list, icicles(&Surfaces::fixed(&house()), &[], &settings()));
        assert!(icicles(&Surfaces::fixed(&house()), &[], &IcicleSettings { amount: 1.0, ..settings() }).len() > list.len());
        assert!(icicles(&Surfaces::fixed(&house()), &[], &IcicleSettings { max_slope: 20.0, ..settings() }).is_empty(), "too steep for snow");
        let hall = cuboid([-9.0, 7.0, -9.0], [9.0, 7.2, 9.0]);
        assert!(icicles(&Surfaces::fixed(&house()), &hall, &settings()).is_empty());
    }

    #[test]
    fn a_shelter_has_icicles_and_things_without_a_roof_have_none() {
        let mut shelter = cuboid([-2.0, 2.4, -2.0], [2.0, 2.5, 2.0]);
        for (x, z) in [(-1.8, -1.8), (1.8, -1.8), (-1.8, 1.8), (1.8, 1.8)] {
            shelter.extend(cuboid([x - 0.05, 0.0, z - 0.05], [x + 0.05, 2.4, z + 0.05]));
        }
        assert!(icicles(&Surfaces::fixed(&shelter), &[], &settings()).len() > 10);
        // A pallet, a container (its sides go straight down), a parapet round a flat roof.
        assert!(icicles(&Surfaces::fixed(&cuboid([-0.6, 0.0, -0.6], [0.6, 0.15, 0.6])), &[], &settings()).is_empty());
        assert!(icicles(&Surfaces::fixed(&cuboid([-3.0, 0.0, -1.2], [3.0, 2.6, 1.2])), &[], &settings()).is_empty());
        let sill = [cuboid([-3.0, 0.0, -3.0], [3.0, 6.0, 3.0]), cuboid([-1.0, 3.0, -3.25], [1.0, 3.05, -3.0])].concat();
        assert!(icicles(&Surfaces::fixed(&sill), &[], &settings()).is_empty());
        // A tank lying on its side, 3 m across.
        let mut tank = Vec::new();
        let at = |n: usize| { let a = n as f32 / 24.0 * std::f32::consts::TAU; [1.5 * a.cos(), 2.5 + 1.5 * a.sin()] };
        for n in 0..24 {
            let (a, b) = (at(n), at(n + 1));
            tank.extend(quad([a[0], a[1], -3.0], [b[0], b[1], -3.0], [b[0], b[1], 3.0], [a[0], a[1], 3.0]));
        }
        for z in [-3.0, 3.0] {
            tank.extend((0..24).map(|n| { let (a, b) = (at(n), at(n + 1)); [[0.0, 2.5, z], [a[0], a[1], z], [b[0], b[1], z]] }));
        }
        assert!(icicles(&Surfaces::fixed(&tank), &[], &settings()).is_empty());
        assert!(!has_roof(r"dz\structures\industrial\tanks\tank_small.p3d") && !has_roof(r"dz\structures\wrecks\cars\wreck_lada.p3d"));
        assert!(has_roof(r"dz\structures\residential\houses\house_1w13_dam.p3d") && !has_roof(r"dz\structures\industrial\dam\kirovdam_road.p3d"));
        assert!(!has_roof(r"dz\structures\industrial\misc\misc_containers_1bo.p3d") && has_roof(r"dz\structures\residential\houses\house_1w01.p3d"));
    }

    #[test]
    fn icicles_are_closed_cones_that_hang_down() {
        let list = [Icicle { root: [1.0, 3.0, 2.0], length: 0.4, radius: 0.02, own: 0.3 }];
        let mut count = Vec::new();
        for level in 0..4 {
            let mut lod = Lod::new(1.0);
            add_to(&mut lod, &list, level, "a.paa", "b.rvmat");
            count.push(lod.faces.len());
            for (p, _) in &lod.points {
                assert!(p[1] <= 3.0 && p[1] >= 2.6 - 1e-4 && (p[0] - 1.0).hypot(p[2] - 2.0) < 0.05, "{p:?}");
            }
            for f in &lod.faces {
                let [a, b, c] = [0, 1, 2].map(|k| lod.points[f.vertices[k].point as usize].0);
                let mid = [0, 1, 2].map(|k| (a[k] + b[k] + c[k]) / 3.0);
                // From its axis, which is a little bent.
                let (t, turn) = ((3.0 - mid[1]) / 0.4, 0.3 * std::f32::consts::TAU);
                let out = [mid[0] - 1.0 - turn.cos() * 0.01 * t * t, 0.0, mid[2] - 2.0 - turn.sin() * 0.01 * t * t];
                assert!(dot(cross(sub(b, a), sub(c, a)), out) < 0.0, "seen from outside");
            }
        }
        assert_eq!(count, [35, 12, 3, 0]);
    }
}
