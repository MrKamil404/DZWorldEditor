//! Ivy on buildings: places vanilla Livonia ivy models (`dz\plants_bliss\building\ivy_*.p3d`)
//! onto the exterior walls and roofs of buildings and structures already on the map.
//!
//! What the game ships, measured on the models and on the 271 ivy objects of `enoch.wrp`:
//! * Green patches (`ivy_A`..`ivy_X`) lie in the X-Z plane of their model. The leaves bulge up to
//!   0.5 m to the side of `-Y`, so `+Y` goes into the wall: on Livonia the wall stands behind the
//!   origin, at about 0.13 m on `+Y` ([`LEAF_DEPTH`] with the default offset).
//! * Each patch has its own way up. `M`, `K`, `L`, `N` have a flat, leafy foot along `z = 0` and
//!   shoots along `+Z`, and stand on the ground. `N` and `A` on their side are climbers whose
//!   tail reaches 3 to 5 m up. The shoots of `I` and `D` go along `-Z`, so Livonia sets them
//!   upside down. `T`, `U`, `V`, `X` are single shoots. See [`WAYS`].
//! * Dry stems (`ivy_dry_*`) stand in the X-Y plane with the trunk at the origin, facing `+Z`
//!   (`ivy_dry_J`: `-Z`).
//!
//! How surfaces are found (cached once per unique building model):
//! * The building's visual LOD is read with [`crate::snow::model_surfaces`], which already skips
//!   see-through `_ca` faces and separates windows (`surfaces.glass`, `surfaces.openings`) and
//!   door parts (`surfaces.moving`).
//! * Coplanar vertical wall faces and upward-facing roof slopes are grouped into 2D grids
//!   (0.25 m cell). Glass and door parts close to a wall plane mark cells as blocked, so ivy never
//!   covers windows or doors, and the cells round them as near, where only single leaves may
//!   reach; unglazed openings stay empty in the grid.
//! * An outward ray test against the building's own triangles rejects interior room walls and
//!   floors under roofs, keeping only true exterior surfaces.
//!
//! How ivy grows ([`grow`]): a plant has its root where a wall meets the ground. Its outline is a
//! low, wide skirt with a few taller tongues. The outline is filled from the ground up with
//! patches chosen by the real shape of their leaves ([`crate::ivy_shapes`]): each patch must stand
//! on the ground or on leaves below it, keep to the wall and leave windows and doors free. Where
//! a plant reaches the top of its wall it can go on over the edge of the roof.

use crate::ivy_shapes::{SHAPES, SHAPE_CELL};
use crate::model_info::ModelDb;
use crate::objects::{angles, rotation, Obj, ObjectStore, FLAG_ABSOLUTE};
use crate::shapes::PolygonIndex;
use crate::snow::{group_of, model_surfaces, shelters, world_box, DoorParts, Group, Surfaces, Tri};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex};

/// The generator "Ivy on buildings": places vanilla ivy models onto buildings and other
/// structures in its area, of the groups chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IvyGen {
    /// Houses, halls and towers.
    pub buildings: bool,
    /// Other structures and props: sheds, shelters, containers, tanks, tents.
    pub props: bool,
    /// Wrecks of cars and other vehicles.
    pub wrecks: bool,
    /// Walls and fences.
    pub walls: bool,
    /// Rocks and stones.
    pub rocks: bool,
    /// Put green leafy ivy patches on vertical walls.
    pub walls_ivy: bool,
    /// Put dry climbing vines on vertical walls.
    pub dry_vines: bool,
    /// Let the ivy of the walls go on over the edge of the roof.
    pub roofs: bool,
    /// Share of eligible buildings that receive ivy (0.0..=1.0).
    pub building_chance: f32,
    /// How densely each covered building is overgrown (0.1..=2.0).
    pub coverage: f32,
    /// How strongly wall ivy prefers lower stories near the ground (0.0..=1.0).
    pub ground_bias: f32,
    /// Minimum scale of placed ivy models.
    pub scale_min: f32,
    /// Maximum scale of placed ivy models.
    pub scale_max: f32,
    /// Outward offset from the surface in metres to prevent z-fighting.
    pub offset: f32,
    /// Random seed.
    pub seed: u32,
}

impl Default for IvyGen {
    fn default() -> IvyGen {
        IvyGen {
            buildings: true,
            props: false,
            wrecks: false,
            walls: true,
            rocks: false,
            walls_ivy: true,
            dry_vines: true,
            roofs: false,
            building_chance: 1.0,
            coverage: 0.6,
            ground_bias: 0.65,
            scale_min: 0.85,
            scale_max: 1.15,
            offset: 0.05,
            seed: 1,
        }
    }
}

impl IvyGen {
    /// Whether things of `group` receive ivy.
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

/// How far the plane of a green patch stands off its wall, in metres, with an `offset` of 0. The
/// default offset adds up to the 0.13 m of Livonia.
const LEAF_DEPTH: f32 = 0.08;

/// Where the leaves (or stems) of a model are, in metres on its plane.
struct Piece {
    path: String,
    /// Middle of each cell and whether it is full.
    cells: Vec<([f32; 2], bool)>,
}

/// The pieces of [`SHAPES`], by the name of the shape.
static PIECES: LazyLock<HashMap<&'static str, Piece>> = LazyLock::new(|| {
    SHAPES
        .iter()
        .map(|s| {
            let mut cells = Vec::new();
            for (r, row) in s.rows.iter().rev().enumerate() {
                for (c, ch) in row.bytes().enumerate().filter(|(_, ch)| *ch != b'.') {
                    let at = |k: i32, i: usize| (k as f32 + i as f32 + 0.5) * SHAPE_CELL;
                    cells.push(([at(s.x, c), at(s.y, r)], ch == b'#'));
                }
            }
            (s.name, Piece { path: format!(r"dz\plants_bliss\building\ivy_{}.p3d", s.name), cells })
        })
        .collect()
});

/// What part of a plant a patch makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Part {
    /// The bushy foot, on the ground.
    Foot,
    /// The leafy body over it.
    Body,
    /// A single shoot at the edge of the plant.
    Shoot,
}

/// One way to set a green patch so that it grows upwards: the shape, the angle its `+Z` is turned
/// from straight up (degrees, from `v` towards `-u`), how far that may vary, the part of the
/// plant it makes and how often it is tried.
type Way = (&'static str, f32, f32, Part, f32);

#[rustfmt::skip]
const WAYS: &[Way] = &[
    ("m", 0.0, 3.0, Part::Foot, 3.0), ("k", 0.0, 6.0, Part::Foot, 2.0), ("l", 0.0, 5.0, Part::Foot, 2.0),
    ("n", 0.0, 3.0, Part::Foot, 1.5), ("i", 180.0, 6.0, Part::Foot, 1.5), ("a", 0.0, 4.0, Part::Foot, 1.0),
    ("j", 0.0, 6.0, Part::Foot, 1.0), ("b", 0.0, 8.0, Part::Foot, 0.8), ("c2", 0.0, 8.0, Part::Foot, 0.8),
    ("s", 0.0, 8.0, Part::Foot, 0.8), ("r", 0.0, 6.0, Part::Foot, 0.8),
    ("n", -90.0, 5.0, Part::Body, 2.0), ("a", 90.0, 6.0, Part::Body, 2.0), ("m", 90.0, 5.0, Part::Body, 1.0),
    ("m", -90.0, 5.0, Part::Body, 1.0), ("l", 90.0, 10.0, Part::Body, 1.2), ("l", -90.0, 10.0, Part::Body, 1.2),
    ("h", 0.0, 12.0, Part::Body, 1.5), ("h", 180.0, 12.0, Part::Body, 0.8), ("f", 0.0, 12.0, Part::Body, 1.0),
    ("f", 90.0, 12.0, Part::Body, 1.0), ("g", 0.0, 12.0, Part::Body, 1.5), ("r", 0.0, 10.0, Part::Body, 1.5),
    ("p", 0.0, 12.0, Part::Body, 1.5), ("s", 0.0, 12.0, Part::Body, 1.0), ("k", 0.0, 10.0, Part::Body, 1.0),
    ("j", 0.0, 10.0, Part::Body, 0.8), ("d", 180.0, 15.0, Part::Body, 1.0), ("i", 180.0, 12.0, Part::Body, 1.0),
    ("i", 80.0, 10.0, Part::Body, 1.0), ("c2", 0.0, 10.0, Part::Body, 1.0), ("b", 90.0, 15.0, Part::Body, 0.8),
    ("t", -45.0, 22.0, Part::Shoot, 1.5), ("u", 90.0, 25.0, Part::Shoot, 1.5), ("v", 45.0, 22.0, Part::Shoot, 1.5),
    ("x", 45.0, 18.0, Part::Shoot, 1.0), ("c2", 0.0, 10.0, Part::Shoot, 0.8), ("p", 0.0, 12.0, Part::Shoot, 0.8),
];

/// Dry stems with branches, for the foot of a plant.
const TRUNKS: &[&str] = &["dry_b", "dry_c", "dry_c", "dry_g", "dry_g"];
/// Thin dry stems, beside a trunk and on top of one.
const TWIGS: &[&str] = &["dry_d", "dry_f", "dry_h", "dry_i", "dry_j"];

/// Default preview model for the generator in the library browser.
pub const PREVIEW_MODEL: &str = r"dz\plants_bliss\building\ivy_g.p3d";

/// Grid resolution on each planar wall/roof surface, in metres.
const GRID_STEP: f32 = 0.25;
/// Maximum grid cells along one axis of a single wall/roof plane.
const MAX_GRID_SIDE: usize = 320;

const CELL_EMPTY: u8 = 0;
const CELL_SURFACE: u8 = 1;
/// A window or door.
const CELL_BLOCKED: u8 = 2;
/// Right beside a window or door.
const CELL_NEAR: u8 = 3;

#[inline]
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
#[inline]
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
#[inline]
fn mul(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
#[inline]
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
#[inline]
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
#[inline]
fn normalize(v: [f32; 3]) -> Option<[f32; 3]> {
    let l = dot(v, v).sqrt();
    (l > 1e-6).then(|| [v[0] / l, v[1] / l, v[2] / l])
}

/// Möller-Trumbore ray-triangle intersection returning distance `t > 0`.
fn ray_tri(orig: [f32; 3], dir: [f32; 3], tri: &Tri) -> Option<f32> {
    let e1 = sub(tri[1], tri[0]);
    let e2 = sub(tri[2], tri[0]);
    let h = cross(dir, e2);
    let a = dot(e1, h);
    if a.abs() < 1e-7 {
        return None;
    }
    let f = 1.0 / a;
    let s = sub(orig, tri[0]);
    let u = f * dot(s, h);
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(s, e1);
    let v = f * dot(dir, q);
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let t = f * dot(e2, q);
    (t > 1e-4).then_some(t)
}

/// Simple AABB-accelerated ray hit test against a building's own triangles.
struct TriAccel {
    tris: Vec<(Tri, [f32; 3], [f32; 3])>,
}

impl TriAccel {
    fn new(tris: &[Tri]) -> Self {
        let mut out = Vec::with_capacity(tris.len());
        for &t in tris {
            let mut mn = [f32::MAX; 3];
            let mut mx = [f32::MIN; 3];
            for p in &t {
                for k in 0..3 {
                    mn[k] = mn[k].min(p[k]);
                    mx[k] = mx[k].max(p[k]);
                }
            }
            out.push((t, mn, mx));
        }
        Self { tris: out }
    }

    /// True if a ray from `orig` along `dir` hits any triangle within `[t_min, t_max]`.
    fn hits(&self, orig: [f32; 3], dir: [f32; 3], t_min: f32, t_max: f32) -> bool {
        let inv = [
            if dir[0].abs() > 1e-8 { 1.0 / dir[0] } else { f32::INFINITY },
            if dir[1].abs() > 1e-8 { 1.0 / dir[1] } else { f32::INFINITY },
            if dir[2].abs() > 1e-8 { 1.0 / dir[2] } else { f32::INFINITY },
        ];
        for (tri, mn, mx) in &self.tris {
            let mut lo = t_min;
            let mut hi = t_max;
            let mut miss = false;
            for k in 0..3 {
                if inv[k].is_infinite() {
                    if orig[k] < mn[k] || orig[k] > mx[k] {
                        miss = true;
                        break;
                    }
                } else {
                    let t1 = (mn[k] - orig[k]) * inv[k];
                    let t2 = (mx[k] - orig[k]) * inv[k];
                    lo = lo.max(t1.min(t2));
                    hi = hi.min(t1.max(t2));
                    if lo > hi {
                        miss = true;
                        break;
                    }
                }
            }
            if !miss {
                if let Some(t) = ray_tri(orig, dir, tri) {
                    if t >= t_min && t <= t_max {
                        return true;
                    }
                }
            }
        }
        false
    }
}

/// One planar exterior wall or roof slope of a building model, in model-local coordinates.
#[derive(Clone, Debug)]
struct PlanarSurface {
    /// Outward unit normal in model space.
    normal: [f32; 3],
    /// Orthonormal tangent axes in the plane: `cross(u_axis, v_axis) == normal`.
    /// For walls, `v_axis` is `(0, 1, 0)` (straight up).
    u_axis: [f32; 3],
    v_axis: [f32; 3],
    /// Plane distance along `normal`: `dot(p, normal) == plane_d`.
    plane_d: f32,
    u0: f32,
    v0: f32,
    step: f32,
    cols: usize,
    rows: usize,
    cells: Vec<u8>,
    /// Valid cell indices `(i, j)` that are `CELL_SURFACE` and face the outside.
    valid_cells: Vec<(u16, u16)>,
    /// Maximum `v` among `valid_cells`, for climbing height.
    v_max: f32,
}

impl PlanarSurface {
    fn point_3d(&self, u: f32, v: f32) -> [f32; 3] {
        add(add(mul(self.normal, self.plane_d), mul(self.u_axis, u)), mul(self.v_axis, v))
    }

    fn cell_uv(&self, i: usize, j: usize) -> (f32, f32) {
        (self.u0 + (i as f32 + 0.5) * self.step, self.v0 + (j as f32 + 0.5) * self.step)
    }
}

/// Extracted exterior walls and roofs of one building model.
#[derive(Clone, Debug, Default)]
struct ModelFacets {
    walls: Vec<PlanarSurface>,
    roofs: Vec<PlanarSurface>,
}

fn plane_axes(normal: [f32; 3], is_roof: bool) -> ([f32; 3], [f32; 3]) {
    if !is_roof {
        // Wall: v_axis is straight up, u_axis is horizontal so cross(u_axis, v_axis) == normal.
        let v_axis = [0.0, 1.0, 0.0];
        let u_axis = normalize(cross(v_axis, normal)).unwrap_or([1.0, 0.0, 0.0]);
        // cross(u, v) = cross(cross(v, n), v) = n (since v ⊥ n).
        (u_axis, v_axis)
    } else {
        // Roof: u_axis horizontal along the eave, v_axis up the slope.
        let ref_up = if normal[1].abs() < 0.99 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] };
        let u_axis = normalize(cross(ref_up, normal)).unwrap_or([1.0, 0.0, 0.0]);
        let v_axis = normalize(cross(normal, u_axis)).unwrap_or([0.0, 0.0, 1.0]);
        (u_axis, v_axis)
    }
}

/// Rasterises 2D triangles `(u, v)` into `cells` with `value` (upgrading `CELL_BLOCKED` over
/// `CELL_SURFACE`).
fn raster_tri_2d(
    cells: &mut [u8],
    cols: usize,
    rows: usize,
    u0: f32,
    v0: f32,
    step: f32,
    tri: [[f32; 2]; 3],
    value: u8,
) {
    let min_u = tri[0][0].min(tri[1][0]).min(tri[2][0]);
    let max_u = tri[0][0].max(tri[1][0]).max(tri[2][0]);
    let min_v = tri[0][1].min(tri[1][1]).min(tri[2][1]);
    let max_v = tri[0][1].max(tri[1][1]).max(tri[2][1]);
    let i0 = ((min_u - u0) / step).floor().max(0.0) as usize;
    let i1 = (((max_u - u0) / step).ceil().max(0.0) as usize).min(cols.saturating_sub(1));
    let j0 = ((min_v - v0) / step).floor().max(0.0) as usize;
    let j1 = (((max_v - v0) / step).ceil().max(0.0) as usize).min(rows.saturating_sub(1));
    let denom = (tri[1][0] - tri[0][0]) * (tri[2][1] - tri[0][1])
        - (tri[2][0] - tri[0][0]) * (tri[1][1] - tri[0][1]);
    if denom.abs() < 1e-8 {
        return;
    }
    let inv = 1.0 / denom;
    for j in j0..=j1 {
        let py = v0 + (j as f32 + 0.5) * step;
        let row = j * cols;
        for i in i0..=i1 {
            let px = u0 + (i as f32 + 0.5) * step;
            let b = ((px - tri[0][0]) * (tri[2][1] - tri[0][1])
                - (tri[2][0] - tri[0][0]) * (py - tri[0][1]))
                * inv;
            let c = ((tri[1][0] - tri[0][0]) * (py - tri[0][1])
                - (px - tri[0][0]) * (tri[1][1] - tri[0][1]))
                * inv;
            if b >= -1e-3 && c >= -1e-3 && b + c <= 1.0 + 1e-3 {
                let idx = row + i;
                if value == CELL_BLOCKED || cells[idx] == CELL_EMPTY {
                    cells[idx] = value;
                }
            }
        }
    }
}

/// Extracts exterior wall and roof planes from `surfaces`.
fn extract_facets(surfaces: &Surfaces) -> ModelFacets {
    let all_tris: Vec<Tri> = surfaces.fixed.iter().chain(&surfaces.moving).copied().collect();
    let accel = TriAccel::new(&all_tris);

    // Group triangles into coplanar buckets by quantised normal and plane offset.
    // Separate buckets for walls (`|ny| < 0.25`) and roofs (`|ny| > 0.35`).
    let mut wall_groups: HashMap<(i32, i32), Vec<(Tri, [f32; 3], f32)>> = HashMap::new();
    let mut roof_groups: HashMap<(i32, i32, i32, i32), Vec<(Tri, [f32; 3], f32)>> = HashMap::new();

    for &t in &surfaces.fixed {
        let raw = cross(sub(t[1], t[0]), sub(t[2], t[0]));
        let area = dot(raw, raw).sqrt() * 0.5;
        if area < 0.01 {
            continue;
        }
        let Some(mut n) = normalize(raw) else { continue };
        if n[1].abs() < 0.25 {
            // Vertical wall: project normal to horizontal plane.
            let Some(hn) = normalize([n[0], 0.0, n[2]]) else { continue };
            let ang = hn[2].atan2(hn[0]);
            // Quantise angle to ~10 degrees (36 bins), keeping sign so opposite walls stay separate.
            let ang_bin = (ang / (std::f32::consts::TAU / 36.0)).round() as i32;
            let ang_bin = ang_bin.rem_euclid(36);
            let d = (dot(hn, t[0]) + dot(hn, t[1]) + dot(hn, t[2])) / 3.0;
            let d_bin = (d / 0.30).round() as i32;
            wall_groups.entry((ang_bin, d_bin)).or_default().push((t, hn, area));
        } else if n[1].abs() > 0.35 {
            if n[1] < 0.0 {
                n = mul(n, -1.0);
            }
            let d = (dot(n, t[0]) + dot(n, t[1]) + dot(n, t[2])) / 3.0;
            let key = (
                (n[0] * 10.0).round() as i32,
                (n[1] * 10.0).round() as i32,
                (n[2] * 10.0).round() as i32,
                (d / 0.30).round() as i32,
            );
            roof_groups.entry(key).or_default().push((t, n, area));
        }
    }

    let obstacles: Vec<&Tri> = surfaces.glass.iter().chain(&surfaces.openings).chain(&surfaces.moving).collect();
    let mut out = ModelFacets::default();

    let build_plane = |tris: &[(Tri, [f32; 3], f32)], is_roof: bool| -> Option<PlanarSurface> {
        let total_area: f32 = tris.iter().map(|x| x.2).sum();
        let min_area = if is_roof { 3.5 } else { 2.0 };
        if total_area < min_area {
            return None;
        }
        let mut n_sum = [0.0f32; 3];
        for (_, n, a) in tris {
            n_sum = add(n_sum, mul(*n, *a));
        }
        let mut normal = normalize(n_sum)?;
        if !is_roof {
            normal = normalize([normal[0], 0.0, normal[2]])?;
        } else if normal[1] < 0.0 {
            normal = mul(normal, -1.0);
        }
        // DayZ ODOL meshes often use clockwise winding whose cross product points inward.
        // Probe both +normal and -normal on sample triangles of vertical walls so we always pick
        // the true exterior direction (and reject interior partitions blocked on both sides).
        let probe_max = if is_roof { 16.0 } else { 8.0 };
        if !is_roof {
            let step_t = (tris.len() / 24).max(1);
            let (mut open_pos, mut open_neg) = (0usize, 0usize);
            for (t, _, _) in tris.iter().step_by(step_t) {
                let c = mul(add(add(t[0], t[1]), t[2]), 1.0 / 3.0);
                if !accel.hits(add(c, mul(normal, 0.18)), normal, 0.05, probe_max) {
                    open_pos += 1;
                }
                let neg = mul(normal, -1.0);
                if !accel.hits(add(c, mul(neg, 0.18)), neg, 0.05, probe_max) {
                    open_neg += 1;
                }
            }
            if open_pos == 0 && open_neg == 0 {
                return None;
            }
            if open_neg > open_pos {
                normal = mul(normal, -1.0);
            }
        }
        let mut d_sum = 0.0f32;
        for (t, _, a) in tris {
            let dc = (dot(normal, t[0]) + dot(normal, t[1]) + dot(normal, t[2])) / 3.0;
            d_sum += dc * *a;
        }
        let plane_d = d_sum / total_area;
        let (u_axis, v_axis) = plane_axes(normal, is_roof);

        let (mut min_u, mut max_u) = (f32::MAX, f32::MIN);
        let (mut min_v, mut max_v) = (f32::MAX, f32::MIN);
        for (t, _, _) in tris {
            for p in t {
                let u = dot(*p, u_axis);
                let v = dot(*p, v_axis);
                min_u = min_u.min(u);
                max_u = max_u.max(u);
                min_v = min_v.min(v);
                max_v = max_v.max(v);
            }
        }
        let span_u = max_u - min_u;
        let span_v = max_v - min_v;
        if span_u < 0.6 || span_v < 0.8 {
            return None;
        }
        let step = GRID_STEP.max(span_u.max(span_v) / (MAX_GRID_SIDE - 2) as f32);
        let u0 = min_u - step;
        let v0 = min_v - step;
        let cols = ((span_u / step).ceil() as usize + 2).min(MAX_GRID_SIDE);
        let rows = ((span_v / step).ceil() as usize + 2).min(MAX_GRID_SIDE);
        let mut cells = vec![CELL_EMPTY; cols * rows];

        for (t, _, _) in tris {
            let tri_2d = t.map(|p| [dot(p, u_axis), dot(p, v_axis)]);
            raster_tri_2d(&mut cells, cols, rows, u0, v0, step, tri_2d, CELL_SURFACE);
        }

        // Mark windows (glass) and doors (moving) near this plane as blocked.
        for t in &obstacles {
            let d0 = (dot(normal, t[0]) - plane_d).abs();
            let d1 = (dot(normal, t[1]) - plane_d).abs();
            let d2 = (dot(normal, t[2]) - plane_d).abs();
            if d0.min(d1).min(d2) > 0.55 {
                continue;
            }
            let tri_2d = t.map(|p| [dot(p, u_axis), dot(p, v_axis)]);
            raster_tri_2d(&mut cells, cols, rows, u0, v0, step, tri_2d, CELL_BLOCKED);
        }

        // Mark the cells round the blocked ones (~0.25 m) as near: window frames and door posts.
        if cells.contains(&CELL_BLOCKED) {
            let before = cells.clone();
            for j in 0..rows {
                for i in 0..cols {
                    if before[j * cols + i] != CELL_BLOCKED {
                        continue;
                    }
                    for dj in -1isize..=1 {
                        for di in -1isize..=1 {
                            let ni = i as isize + di;
                            let nj = j as isize + dj;
                            if ni >= 0 && nj >= 0 && ni < cols as isize && nj < rows as isize {
                                let c = &mut cells[nj as usize * cols + ni as usize];
                                if *c != CELL_BLOCKED {
                                    *c = CELL_NEAR;
                                }
                            }
                        }
                    }
                }
            }
        }

        // Filter cells by outward visibility: reject interior room walls and floors under roofs.
        let mut valid_cells = Vec::new();
        let mut v_max = f32::MIN;
        // Check visibility on a coarse 2x2 stride to keep extraction fast on large buildings.
        let mut vis_cache: HashMap<(usize, usize), bool> = HashMap::new();
        for j in 0..rows {
            for i in 0..cols {
                if cells[j * cols + i] != CELL_SURFACE {
                    continue;
                }
                let ck = (i / 2, j / 2);
                let outside = *vis_cache.entry(ck).or_insert_with(|| {
                    let (u, v) = (u0 + (i as f32 + 0.5) * step, v0 + (j as f32 + 0.5) * step);
                    let p = add(add(mul(normal, plane_d), mul(u_axis, u)), mul(v_axis, v));
                    let orig = add(p, mul(normal, 0.18));
                    !accel.hits(orig, normal, 0.05, probe_max)
                });
                if !outside {
                    cells[j * cols + i] = CELL_EMPTY;
                } else {
                    let v = v0 + (j as f32 + 0.5) * step;
                    v_max = v_max.max(v);
                    valid_cells.push((i as u16, j as u16));
                }
            }
        }

        let usable_area = valid_cells.len() as f32 * step * step;
        if usable_area < min_area {
            return None;
        }
        Some(PlanarSurface {
            normal,
            u_axis,
            v_axis,
            plane_d,
            u0,
            v0,
            step,
            cols,
            rows,
            cells,
            valid_cells,
            v_max,
        })
    };

    for tris in wall_groups.values() {
        if let Some(p) = build_plane(tris, false) {
            out.walls.push(p);
        }
    }
    for tris in roof_groups.values() {
        if let Some(p) = build_plane(tris, true) {
            out.roofs.push(p);
        }
    }
    // Sort deterministically so RNG choices are stable across runs.
    out.walls.sort_by(|a, b| {
        a.plane_d
            .total_cmp(&b.plane_d)
            .then_with(|| a.normal[0].total_cmp(&b.normal[0]))
            .then_with(|| a.normal[2].total_cmp(&b.normal[2]))
    });
    out.roofs.sort_by(|a, b| {
        a.plane_d
            .total_cmp(&b.plane_d)
            .then_with(|| a.normal[0].total_cmp(&b.normal[0]))
            .then_with(|| a.normal[2].total_cmp(&b.normal[2]))
    });
    out
}

/// The objects of a world that can receive ivy with `g`, inside `area`.
pub fn buildings(w: &World, db: &ModelDb, g: &IvyGen, area: Option<&PolygonIndex>) -> Vec<(u32, Obj, String)> {
    w.objects
        .iter()
        .filter(|(_, o)| w.object_in_world(o) && w.object_takes_ivy(o) && area.is_none_or(|a| a.contains(o.x, o.z)))
        .filter_map(|(id, o)| {
            let path = w.objects.model_path(o);
            let info = db.get(path);
            (info.known && group_of(path, &info).is_some_and(|k| g.takes(k))).then(|| (id, *o, path.to_string()))
        })
        .collect()
}

/// Oriented bounding box of one neighbouring structure, for accurate wall-contact checks even
/// when buildings stand in angled rows (where axis-aligned boxes overlap neighbours' facades).
struct NeighbourObb {
    id: u32,
    origin: [f32; 3],
    /// Unit rotation columns `[right, up, dir]` of the neighbour.
    axes: [[f32; 3]; 3],
    inv_scale: f32,
    /// Local bounding box inset slightly so touching eaves do not block adjacent facades.
    min: [f32; 3],
    max: [f32; 3],
}

impl NeighbourObb {
    fn contains(&self, p: [f32; 3]) -> bool {
        let d = sub(p, self.origin);
        let lx = dot(d, self.axes[0]) * self.inv_scale;
        let ly = dot(d, self.axes[1]) * self.inv_scale;
        let lz = dot(d, self.axes[2]) * self.inv_scale;
        lx >= self.min[0]
            && lx <= self.max[0]
            && ly >= self.min[1]
            && ly <= self.max[1]
            && lz >= self.min[2]
            && lz <= self.max[2]
    }
}

/// Spatial index of neighbouring structures' oriented bounding boxes, so ivy is not placed on
/// walls pressed against another building, while rotated rows of townhouses stay uncovered only
/// on their shared party walls.
struct Neighbours {
    boxes: Vec<NeighbourObb>,
    grid: HashMap<(i32, i32), Vec<usize>>,
}

const NEIGHBOUR_CELL: f32 = 32.0;

impl Neighbours {
    fn new(w: &World, db: &ModelDb) -> Self {
        let mut boxes = Vec::new();
        let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (id, o) in w.objects.iter().filter(|(_, o)| w.object_in_world(o)) {
            let path = w.objects.model_path(o);
            if !shelters(path) {
                continue;
            }
            let info = db.get(path);
            if !info.known {
                continue;
            }
            // Skip low/flat objects (sidewalks, curbs, bins, wrecks) so street furniture next to
            // a building does not block ivy on its facade.
            let height = (info.max[1] - info.min[1]) * o.scale;
            if height < 1.8 {
                continue;
            }
            let (lo, hi) = world_box(w, o, &info);
            let origin = [o.x, ObjectStore::origin_y(o, &w.height), o.z];
            let axes = rotation(o.yaw, o.pitch, o.roll, 1.0);
            let inv_scale = 1.0 / o.scale.max(1e-4);
            let inset = 0.15 * inv_scale;
            let idx = boxes.len();
            for j in (lo[2] / NEIGHBOUR_CELL).floor() as i32..=(hi[2] / NEIGHBOUR_CELL).floor() as i32 {
                for i in (lo[0] / NEIGHBOUR_CELL).floor() as i32..=(hi[0] / NEIGHBOUR_CELL).floor() as i32 {
                    grid.entry((i, j)).or_default().push(idx);
                }
            }
            boxes.push(NeighbourObb {
                id,
                origin,
                axes,
                inv_scale,
                min: [info.min[0] + inset, info.min[1], info.min[2] + inset],
                max: [info.max[0] - inset, info.max[1], info.max[2] - inset],
            });
        }
        Self { boxes, grid }
    }

    /// True if world point `p` lies inside another building/wall's oriented bounding box.
    fn blocked(&self, self_id: u32, p: [f32; 3]) -> bool {
        let key = ((p[0] / NEIGHBOUR_CELL).floor() as i32, (p[2] / NEIGHBOUR_CELL).floor() as i32);
        let Some(list) = self.grid.get(&key) else { return false };
        for &idx in list {
            let obb = &self.boxes[idx];
            if obb.id == self_id {
                continue;
            }
            if obb.contains(p) {
                return true;
            }
        }
        false
    }
}

/// One placed ivy piece before interning its model path into `World::objects`.
struct PlacedIvy {
    model: &'static str,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    pitch: f32,
    roll: f32,
    scale: f32,
}

/// Computes world-space placement `(yaw, pitch, roll)` of a model on a surface with unit axes
/// `(u, v, n)` (`cross(u, v) == n`), turned by `angle` (radians) in the plane from `v` towards `-u`.
fn orient_piece(name: &str, u: [f32; 3], v: [f32; 3], n: [f32; 3], angle: f32) -> (f32, f32, f32) {
    let (s, c) = angle.sin_cos();
    let grow = add(mul(v, c), mul(u, -s));
    let (up, dir) = if !name.starts_with("dry") {
        // The leaves of a patch face `-Y`, its shoots go along `+Z`.
        (mul(n, -1.0), grow)
    } else {
        (grow, if mirrored(name) { mul(n, -1.0) } else { n })
    };
    let (yaw, pitch, roll, _) = angles(&[cross(up, dir), up, dir]);
    (yaw, pitch, roll)
}

/// The dry stem that faces `-Z`: turned to face away from the wall, its `+X` goes along `-u`.
fn mirrored(name: &str) -> bool {
    name == "dry_j"
}

/// What a leaf at some place of a surface would lie on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Under {
    /// The wall, in this cell of its grid; `None` just below the grid.
    Wall(Option<usize>),
    /// Right beside a window or door.
    Near,
    /// A window or door.
    Blocked,
    /// Under the ground (or outside the edge of a roof), by this many metres.
    Ground(f32),
    /// Nothing: past the edge of the wall or in an opening.
    Air,
}

/// A surface of one placed building, ready to be grown over. Places on it are `[u, v]` in metres
/// of the world (the coordinates of the surface times the scale of the building).
struct Bed<'a> {
    s: &'a PlanarSurface,
    /// Scale of the building.
    scale: f32,
    /// Cells of the surface, without those another building covers.
    cells: Vec<u8>,
    /// The way ivy grows on the surface, of length 1: up on a wall, away from the edge on a roof.
    up: [f32; 2],
    /// First strip across `up`, and one entry for each strip of the width of a cell.
    side0: f32,
    strips: Vec<Strip>,
}

#[derive(Clone, Copy, Debug)]
struct Strip {
    /// Where the ground is along `up`.
    ground: f32,
    /// Where the surface starts, for a strip that a plant can root in.
    root: Option<f32>,
}

impl Bed<'_> {
    fn step(&self) -> f32 {
        self.s.step * self.scale
    }
    fn side(&self, p: [f32; 2]) -> f32 {
        p[0] * self.up[1] - p[1] * self.up[0]
    }
    fn along(&self, p: [f32; 2]) -> f32 {
        p[0] * self.up[0] + p[1] * self.up[1]
    }
    fn at(&self, side: f32, along: f32) -> [f32; 2] {
        [side * self.up[1] + along * self.up[0], along * self.up[1] - side * self.up[0]]
    }
    fn strip(&self, p: [f32; 2]) -> Option<&Strip> {
        let i = ((self.side(p) - self.side0) / self.step()).floor();
        (i >= 0.0).then(|| self.strips.get(i as usize)).flatten()
    }
    fn cell(&self, p: [f32; 2]) -> Option<usize> {
        let i = ((p[0] / self.scale - self.s.u0) / self.s.step).floor();
        let j = ((p[1] / self.scale - self.s.v0) / self.s.step).floor();
        (i >= 0.0 && j >= 0.0 && (i as usize) < self.s.cols && (j as usize) < self.s.rows).then(|| j as usize * self.s.cols + i as usize)
    }
    fn middle(&self, cell: usize) -> [f32; 2] {
        let (u, v) = self.s.cell_uv(cell % self.s.cols, cell / self.s.cols);
        [u * self.scale, v * self.scale]
    }
    fn under(&self, p: [f32; 2]) -> Under {
        let Some(strip) = self.strip(p) else { return Under::Air };
        let along = self.along(p);
        if along < strip.ground {
            return if strip.root.is_some() { Under::Ground(strip.ground - along) } else { Under::Air };
        }
        let cell = self.cell(p);
        match cell.map(|c| self.cells[c]) {
            Some(CELL_SURFACE) => Under::Wall(cell),
            Some(CELL_BLOCKED) => Under::Blocked,
            Some(CELL_NEAR) => Under::Near,
            // A plinth or kerb in another plane, between the ground and the wall.
            _ if strip.root.is_some_and(|r| along < r) => Under::Wall(cell),
            _ => Under::Air,
        }
    }
}

/// One plant: its root and the outline it grows to, in metres on its [`Bed`].
#[derive(Clone, Debug)]
struct Plant {
    /// Where across the bed it has its root.
    side: f32,
    /// Half the width of its foot.
    half: f32,
    height: f32,
    /// Tongues that climb over the foot: how far from the root, half the width, the height.
    tongues: Vec<[f32; 3]>,
}

impl Plant {
    fn new(rng: &mut StdRng, side: f32, half: f32, height: f32) -> Plant {
        let width = |rng: &mut StdRng, h: f32| rng.gen_range(0.55..1.0) + h * 0.06;
        let mut tongues = vec![[half * rng.gen_range(-0.25..=0.25), width(rng, height), height]];
        for _ in 0..rng.gen_range(1..=3) {
            let h = height * rng.gen_range(0.35..0.85);
            tongues.push([half * rng.gen_range(-0.85..=0.85), width(rng, h), h]);
        }
        Plant { side, half, height, tongues }
    }
    /// How high the plant grows at `side`, 0 beside it.
    fn top(&self, side: f32) -> f32 {
        let x = side - self.side;
        let foot = (1.0 - (x / self.half).powi(2)).max(0.0).sqrt() * (self.height * 0.3).clamp(0.7, 2.2);
        self.tongues.iter().map(|t| t[2] * (1.0 - (x - t[0]).abs() / t[1]).max(0.0).powf(0.45)).fold(foot, f32::max)
    }
}

/// A model set on a [`Bed`]: its shape, where its origin is, its angle there and its scale.
#[derive(Clone, Copy, Debug)]
struct Set {
    name: &'static str,
    origin: [f32; 2],
    angle: f32,
    scale: f32,
}

impl Set {
    /// Where the cells of its shape lie on the bed, and which are full.
    fn cells(&self) -> impl Iterator<Item = ([f32; 2], bool)> + '_ {
        let (s, c) = self.angle.sin_cos();
        let flip = if mirrored(self.name) { -1.0 } else { 1.0 };
        PIECES[self.name].cells.iter().map(move |&([x, z], full)| {
            let (x, z) = (x * flip * self.scale, z * self.scale);
            ([self.origin[0] + x * c - z * s, self.origin[1] + x * s + z * c], full)
        })
    }
}

/// Grows `plants` over `bed` with green patches and dry stems. Every piece stands on the ground
/// or on one below it.
fn grow(rng: &mut StdRng, bed: &Bed, plants: &[Plant], g: &IvyGen) -> Vec<Set> {
    let s_lo = g.scale_min.clamp(0.25, 3.0);
    let s_hi = g.scale_max.clamp(s_lo, 3.0);
    let turn = (-bed.up[0]).atan2(bed.up[1]);
    let mut out = Vec::new();
    // Cells full of leaves, and cells a patch may grow from: leaves and stems.
    let mut leaves = vec![false; bed.cells.len()];
    let mut stems = vec![false; bed.cells.len()];

    if g.dry_vines {
        for p in plants {
            // With leaves round them a trunk or two show between the leaves; alone they make the plant.
            let count = if g.walls_ivy { rng.gen_range(0..=2) } else { 2 + (p.half * 1.3) as usize };
            for k in 0..count {
                let reach = if k == 0 { 0.15 } else { 0.85 };
                let side = p.side + p.half * rng.gen_range(-reach..=reach);
                let top = p.top(side).max(1.2);
                let mut foot = match bed.strip(bed.at(side, 0.0)) {
                    Some(Strip { ground, root: Some(_) }) => *ground - 0.05,
                    _ => continue,
                };
                let end = foot + top;
                let mut side = side;
                for storey in 0..8 {
                    // The top of a stem may pass the outline a little.
                    if storey > 0 && foot + 1.6 > end {
                        break;
                    }
                    let names = if storey == 0 && rng.gen_bool(0.7) { TRUNKS } else { TWIGS };
                    let set = Set {
                        name: names[rng.gen_range(0..names.len())],
                        origin: bed.at(side, foot),
                        angle: turn + rng.gen_range(-5.0f32..=5.0).to_radians(),
                        scale: rng.gen_range(s_lo..=s_hi),
                    };
                    let (mut all, mut air, mut hit) = (0, 0, false);
                    let mut tip = bed.at(side, foot);
                    for (q, full) in set.cells() {
                        all += 1;
                        match bed.under(q) {
                            Under::Blocked | Under::Near => hit = true,
                            Under::Air => air += 1,
                            _ => {}
                        }
                        if full && bed.along(q) > bed.along(tip) {
                            tip = q;
                        }
                    }
                    if hit || air * 30 > all {
                        break;
                    }
                    for (q, _) in set.cells() {
                        if let Under::Wall(Some(c)) = bed.under(q) {
                            stems[c] = true;
                        }
                    }
                    foot = bed.along(tip) - 0.35;
                    side = bed.side(tip);
                    out.push(set);
                    if g.walls_ivy {
                        break;
                    }
                }
            }
        }
    }
    if !g.walls_ivy {
        return out;
    }

    // The outline of the plants, from the ground up.
    let mut wanted = vec![false; bed.cells.len()];
    let mut todo: Vec<(f32, usize, f32, f32)> = Vec::new();
    for c in (0..bed.cells.len()).filter(|&c| bed.cells[c] == CELL_SURFACE) {
        let p = bed.middle(c);
        let Some(strip) = bed.strip(p) else { continue };
        let (h, side) = (bed.along(p) - strip.ground, bed.side(p));
        let top = plants.iter().map(|p| p.top(side)).fold(0.0, f32::max);
        if h >= 0.0 && h < top {
            wanted[c] = true;
            todo.push((h + rng.gen_range(0.0..0.6), c, h, top));
        }
    }
    todo.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let step = bed.step();
    // Cells of the wall for one cell of a shape.
    let per = (SHAPE_CELL / step).powi(2);
    // Cells round one that no patch fits on: not tried again, as they would mostly fail too.
    let mut given_up = vec![false; bed.cells.len()];
    for (_, c, h, top) in todo {
        if leaves[c] || given_up[c] {
            continue;
        }
        let part = if h < 0.7 {
            Part::Foot
        } else if h > top * 0.8 && rng.gen_bool(0.6) {
            Part::Shoot
        } else {
            Part::Body
        };
        let ways: Vec<&Way> = WAYS.iter().filter(|w| w.3 == part).collect();
        let total: f32 = ways.iter().map(|w| w.4).sum();
        let goal = bed.middle(c);
        let mut best: Option<(f32, Set)> = None;
        for _ in 0..14 {
            let mut pick = rng.gen_range(0.0..total);
            let way = ways.iter().find(|w| { pick -= w.4; pick < 0.0 }).unwrap_or(&ways[0]);
            let mut set = Set {
                name: way.0,
                origin: [0.0; 2],
                angle: turn + (way.1 + rng.gen_range(-way.2..=way.2)).to_radians(),
                scale: rng.gen_range(s_lo..=s_hi),
            };
            // One of its full cells comes on the cell to be covered.
            let full: Vec<[f32; 2]> = set.cells().filter(|q| q.1).map(|q| q.0).collect();
            let low = full.iter().map(|q| bed.along(*q)).fold(f32::MAX, f32::min);
            if part == Part::Foot {
                // The foot of a patch goes a little into the ground, as on Livonia.
                let at = full[rng.gen_range(0..full.len())];
                let Some(strip) = bed.strip(goal) else { break };
                set.origin = bed.at(bed.side(goal) - bed.side(at), strip.ground - low - rng.gen_range(0.1..0.3));
            } else {
                let low: Vec<_> = full.iter().filter(|q| bed.along(**q) < low + 1.0).collect();
                let at = low[rng.gen_range(0..low.len())];
                set.origin = [goal[0] - at[0], goal[1] - at[1]];
            }
            if let Some(score) = worth(bed, &set, &wanted, &leaves, &stems, per) {
                let score = score * rng.gen_range(0.8..1.2);
                if best.is_none_or(|b| score > b.0) {
                    best = Some((score, set));
                }
            }
        }
        let Some((_, set)) = best else {
            let (i, j) = (c % bed.s.cols, c / bed.s.cols);
            for j in j.saturating_sub(1)..=(j + 1).min(bed.s.rows - 1) {
                for i in i.saturating_sub(1)..=(i + 1).min(bed.s.cols - 1) {
                    given_up[j * bed.s.cols + i] = true;
                }
            }
            continue;
        };
        for (q, full) in set.cells() {
            if let Under::Wall(Some(c)) = bed.under(q) {
                leaves[c] |= full;
            }
        }
        out.push(set);
    }
    out
}

/// How much a green patch adds to the plants: `None` where it cannot be. It must have its foot
/// in the ground, in leaves or on a stem, cover no window or door and not hang in the air.
fn worth(bed: &Bed, set: &Set, wanted: &[bool], leaves: &[bool], stems: &[bool], per: f32) -> Option<f32> {
    let low = set.cells().filter(|q| q.1).map(|q| bed.along(q.0)).fold(f32::MAX, f32::min);
    let (mut all, mut new, mut twice, mut past, mut air, mut deep) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let (mut foot, mut held) = (0, 0);
    for (q, full) in set.cells() {
        let w = if full { 1.0 } else { 0.4 };
        all += w;
        let mut holds = false;
        match bed.under(q) {
            Under::Blocked => return None,
            Under::Near if full => return None,
            Under::Near => {}
            Under::Air => air += w,
            Under::Ground(d) => {
                holds = true;
                if d > 0.45 {
                    deep += w;
                }
            }
            Under::Wall(None) => holds = true,
            Under::Wall(Some(c)) => {
                holds = leaves[c] || stems[c];
                if leaves[c] {
                    twice += w;
                } else if wanted[c] {
                    new += w;
                } else {
                    past += w;
                }
            }
        }
        if full && bed.along(q) < low + 0.45 * set.scale {
            foot += 1;
            held += usize::from(holds);
        }
    }
    if held * 5 < foot * 2 || air > all * 0.08 || deep > all * 0.2 || new < all * 0.3 {
        return None;
    }
    // Shoots past the outline make it uneven, too many blur it.
    let score = (new - past * 0.7 - twice * 0.3 - air * 3.0 - deep) * per;
    (score > 2.0 * per).then_some(score)
}

/// Places ivy onto a single building instance `o` using its cached `facets`.
fn place_on_building(
    w: &World,
    neighbours: &Neighbours,
    g: &IvyGen,
    id: u32,
    o: &Obj,
    facets: &ModelFacets,
) -> Vec<PlacedIvy> {
    let mut rng = StdRng::seed_from_u64(
        (g.seed as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (id as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9),
    );
    let chance = g.building_chance.clamp(0.0, 1.0);
    if rng.gen::<f32>() > chance {
        return Vec::new();
    }

    let coverage = g.coverage.clamp(0.05, 3.0);
    let ground_bias = g.ground_bias.clamp(0.0, 1.0);
    let offset = g.offset.clamp(0.0, 0.5);

    let b_scale = o.scale.max(1e-4);
    let axes = rotation(o.yaw, o.pitch, o.roll, 1.0);
    let b_origin = [o.x, ObjectStore::origin_y(o, &w.height), o.z];
    let to_world_dir = |d: [f32; 3]| add(add(mul(axes[0], d[0]), mul(axes[1], d[1])), mul(axes[2], d[2]));
    let to_world_pt = |p: [f32; 3]| add(b_origin, mul(to_world_dir(p), b_scale));
    // The cells of a surface that no other building covers, tried in blocks of about a metre.
    let free_cells = |s: &PlanarSurface, n_w: [f32; 3]| {
        const BLOCK: usize = 4;
        let mut cells = s.cells.clone();
        for j0 in (0..s.rows).step_by(BLOCK) {
            for i0 in (0..s.cols).step_by(BLOCK) {
                let (i1, j1) = ((i0 + BLOCK).min(s.cols), (j0 + BLOCK).min(s.rows));
                let (a, b) = (s.cell_uv(i0, j0), s.cell_uv(i1 - 1, j1 - 1));
                let p = to_world_pt(s.point_3d((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5));
                if neighbours.blocked(id, add(p, mul(n_w, 0.45))) {
                    for j in j0..j1 {
                        cells[j * s.cols + i0..j * s.cols + i1].fill(CELL_EMPTY);
                    }
                }
            }
        }
        cells
    };

    let mut out: Vec<PlacedIvy> = Vec::new();
    let mut put = |rng: &mut StdRng, bed: &Bed, sets: &[Set]| {
        let (u_w, v_w, n_w) = (to_world_dir(bed.s.u_axis), to_world_dir(bed.s.v_axis), to_world_dir(bed.s.normal));
        for set in sets {
            let on = to_world_pt(bed.s.point_3d(set.origin[0] / b_scale, set.origin[1] / b_scale));
            // Patches over each other lie at slightly different depths, so their leaves do not flicker.
            let depth = if set.name.starts_with("dry") { 0.0 } else { LEAF_DEPTH * set.scale + rng.gen_range(0.0..0.04) };
            let at = add(on, mul(n_w, offset + depth));
            let (yaw, pitch, roll) = orient_piece(set.name, u_w, v_w, n_w, set.angle);
            out.push(PlacedIvy { model: &PIECES[set.name].path, x: at[0], y: at[1], z: at[2], yaw, pitch, roll, scale: set.scale });
        }
    };

    // Where plants reach the top of their wall: the place, half the width there, the wall's normal.
    let mut over: Vec<([f32; 3], f32, [f32; 3])> = Vec::new();
    let climbs = g.walls_ivy || g.dry_vines;
    for wall in facets.walls.iter().filter(|_| climbs) {
        let n_w = to_world_dir(wall.normal);
        let cells = free_cells(wall, n_w);
        // Where the ground meets each column of the wall. A column that starts higher over the
        // ground than a plinth (over a door, a bay, a dormer) takes no root.
        let strips: Vec<Strip> = (0..wall.cols)
            .map(|i| {
                let (u, v) = wall.cell_uv(i, 0);
                let p = to_world_pt(wall.point_3d(u, v));
                let ground = v * b_scale + w.height.sample(p[0], p[2]) - p[1];
                let root = (0..wall.rows)
                    .map(|j| (wall.cell_uv(i, j).1 * b_scale, cells[j * wall.cols + i]))
                    .find(|&(v, c)| v > ground - 0.2 && c == CELL_SURFACE)
                    .map(|(v, _)| v)
                    .filter(|v| v - ground <= 1.25);
                Strip { ground, root }
            })
            .collect();
        let bed = Bed { s: wall, scale: b_scale, cells, up: [0.0, 1.0], side0: wall.u0 * b_scale, strips };
        let sides: Vec<f32> = (0..wall.cols).filter(|&i| bed.strips[i].root.is_some()).map(|i| wall.cell_uv(i, 0).0 * b_scale).collect();
        if sides.is_empty() {
            continue;
        }

        // Some walls of a building are overgrown, others nearly bare.
        let width = sides.len() as f32 * bed.step();
        let spacing = (4.8 / coverage).clamp(1.6, 12.0);
        let expected = (width + 1.5) / spacing * 0.85 * rng.gen_range(0.3..1.7);
        let count = expected as usize + usize::from(rng.gen::<f32>() < expected.fract());
        let apart = (2.2 / coverage.sqrt()).clamp(1.0, 4.0);
        let mut plants: Vec<Plant> = Vec::new();
        for _ in 0..(count * 10).min(80) {
            if plants.len() >= count {
                break;
            }
            let side = sides[rng.gen_range(0..sides.len())];
            if plants.iter().any(|p| (p.side - side).abs() < apart) {
                continue;
            }
            // Higher `ground_bias` keeps most plants on the lower storeys; lower values let them
            // climb to the eaves.
            let strip = bed.strips[(((side - bed.side0) / bed.step()) as usize).min(wall.cols - 1)];
            let room = (wall.v_max * b_scale - strip.ground).max(0.5);
            let mut share = (0.20 + 0.80 * rng.gen::<f32>().powf(0.45 + ground_bias * 2.1)).clamp(0.18, 1.0);
            if g.roofs && rng.gen_bool(0.4) {
                share = 1.05;
            }
            let height = (room * share).max(1.8);
            let half = rng.gen_range(1.2..2.4) * coverage.sqrt().clamp(0.7, 1.4) + height * 0.08;
            plants.push(Plant::new(&mut rng, side, half, height));
        }
        if plants.is_empty() {
            continue;
        }
        let sets = grow(&mut rng, &bed, &plants, g);
        put(&mut rng, &bed, &sets);

        if g.roofs && g.walls_ivy {
            // Leaves within half a metre of the top of the wall, one place for each plant.
            let top = wall.v_max * b_scale;
            for p in &plants {
                let high: Vec<f32> = sets
                    .iter()
                    .filter(|s| !s.name.starts_with("dry"))
                    .flat_map(|s| s.cells().filter(|q| q.1 && q.0[1] > top - 0.5).map(|q| q.0[0]).collect::<Vec<_>>())
                    .filter(|u| (u - p.side).abs() <= p.half)
                    .collect();
                if high.is_empty() {
                    continue;
                }
                let (lo, hi) = (high.iter().copied().fold(f32::MAX, f32::min), high.iter().copied().fold(f32::MIN, f32::max));
                over.push((to_world_pt(wall.point_3d((lo + hi) * 0.5 / b_scale, wall.v_max)), (hi - lo) * 0.5, n_w));
            }
        }
    }

    // On over the edge of the roof, away from the wall the plant came up.
    if g.roofs {
        for roof in &facets.roofs {
            let (u_w, v_w, n_w) = (to_world_dir(roof.u_axis), to_world_dir(roof.v_axis), to_world_dir(roof.normal));
            let places: Vec<([f32; 3], [f32; 2])> = roof
                .valid_cells
                .iter()
                .map(|&(i, j)| {
                    let (u, v) = roof.cell_uv(i as usize, j as usize);
                    (to_world_pt(roof.point_3d(u, v)), [u * b_scale, v * b_scale])
                })
                .collect();
            let mut cells = None;
            for &(at, half, wall_n) in &over {
                // The edge of the roof nearest to the top of the plant.
                let far = |p: [f32; 3]| dot(sub(p, at), sub(p, at));
                let Some(&(edge, edge_uv)) = places.iter().min_by(|a, b| far(a.0).total_cmp(&far(b.0))) else { break };
                if far(edge) > 1.3 * 1.3 {
                    continue;
                }
                let into = mul(wall_n, -1.0);
                let up = [dot(into, u_w), dot(into, v_w)];
                let l = (up[0] * up[0] + up[1] * up[1]).sqrt();
                // Over the eaves only: past the slanted edge of a gable the plant would lie beside its stem.
                if l < 0.3 || (n_w[1] < 0.97 && up[1] < 0.7 * l) {
                    continue;
                }
                let cells = cells.get_or_insert_with(|| free_cells(roof, n_w)).clone();
                let mut bed = Bed { s: roof, scale: b_scale, cells, up: [up[0] / l, up[1] / l], side0: 0.0, strips: Vec::new() };
                let half = (half + 0.4).max(1.0);
                let side = bed.side(edge_uv);
                let step = bed.step();
                // The lowest cell of the roof in each strip near the plant is its edge.
                bed.side0 = side - half - 4.0;
                let mut low = vec![f32::MAX; ((half + 4.0) * 2.0 / step).ceil() as usize];
                for (_, p) in &places {
                    let i = ((bed.side(*p) - bed.side0) / step).floor();
                    if let Some(l) = (i >= 0.0).then(|| low.get_mut(i as usize)).flatten() {
                        *l = l.min(bed.along(*p));
                    }
                }
                let edge_along = bed.along(edge_uv);
                bed.strips = low
                    .iter()
                    .map(|&l| {
                        let ok = (l - edge_along).abs() < 1.2;
                        Strip { ground: if ok { l - step * 0.5 } else { edge_along }, root: ok.then_some(l) }
                    })
                    .collect();
                let height = rng.gen_range(1.0..2.6) * coverage.sqrt().clamp(0.7, 1.6);
                let plant = Plant::new(&mut rng, side, half, height);
                let sets = grow(&mut rng, &bed, &[plant], &IvyGen { dry_vines: false, ..g.clone() });
                put(&mut rng, &bed, &sets);
            }
        }
    }

    out
}

/// Places vanilla ivy models onto `things` (from [`buildings`]).
/// Each unique building model is analysed once in parallel, then ivy is placed per instance.
pub fn ivy_objects(
    w: &mut World,
    db: &ModelDb,
    g: &IvyGen,
    things: &[(u32, Obj, String)],
    job: &Job,
) -> Result<Vec<Obj>> {
    if things.is_empty() || (!g.walls_ivy && !g.dry_vines) {
        return Ok(Vec::new());
    }

    // Collect unique building models and analyse each once in parallel.
    let mut unique: Vec<String> = things.iter().map(|(_, _, p)| p.clone()).collect();
    unique.sort();
    unique.dedup();

    job.stage(format!("Analysing {} building models", unique.len()));
    let doors = DoorParts::default();
    let done = AtomicUsize::new(0);
    let cache: Mutex<HashMap<String, Arc<ModelFacets>>> = Mutex::new(HashMap::new());
    unique.par_iter().try_for_each(|path| -> Result<()> {
        job.check()?;
        let door_names = doors.of(db, path);
        let facets = model_surfaces(db, path, &door_names)
            .map(|s| extract_facets(&s))
            .unwrap_or_default();
        cache.lock().unwrap().insert(path.clone(), Arc::new(facets));
        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
        job.set_progress((n as f32 / unique.len() as f32) * 0.6);
        Ok(())
    })?;
    let cache = cache.into_inner().unwrap();

    job.stage(format!("Placing ivy on {} buildings", things.len()));
    let neighbours = Neighbours::new(w, db);
    let placed_done = AtomicUsize::new(0);
    let per_building: Vec<Vec<PlacedIvy>> = things
        .par_iter()
        .map(|(id, o, path)| -> Result<Vec<PlacedIvy>> {
            job.check()?;
            let res = match cache.get(path) {
                Some(f) if !f.walls.is_empty() || !f.roofs.is_empty() => {
                    place_on_building(w, &neighbours, g, *id, o, f)
                }
                _ => Vec::new(),
            };
            let n = placed_done.fetch_add(1, Ordering::Relaxed) + 1;
            job.set_progress(0.6 + (n as f32 / things.len() as f32) * 0.4);
            Ok(res)
        })
        .collect::<Result<Vec<_>>>()?;

    let mut out = Vec::new();
    for list in per_building {
        for p in list {
            out.push(Obj {
                model: w.objects.intern(p.model),
                x: p.x,
                z: p.z,
                elevation: p.y,
                yaw: p.yaw,
                pitch: p.pitch,
                roll: p.roll,
                scale: p.scale,
                flags: FLAG_ABSOLUTE,
            });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quad(a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]) -> [Tri; 2] {
        [[a, b, c], [a, c, d]]
    }

    /// A simple closed 10x6x8 m box building with a glass window on the +Z wall and a flat roof.
    fn box_building_surfaces() -> Surfaces {
        let mut s = Surfaces::default();
        // +Z exterior wall (z = 4), outward normal +Z
        s.fixed.extend(quad([-5.0, 0.0, 4.0], [5.0, 0.0, 4.0], [5.0, 6.0, 4.0], [-5.0, 6.0, 4.0]));
        // -Z exterior wall (z = -4), outward normal -Z
        s.fixed.extend(quad([5.0, 0.0, -4.0], [-5.0, 0.0, -4.0], [-5.0, 6.0, -4.0], [5.0, 6.0, -4.0]));
        // +X exterior wall (x = 5), outward normal +X
        s.fixed.extend(quad([5.0, 0.0, 4.0], [5.0, 0.0, -4.0], [5.0, 6.0, -4.0], [5.0, 6.0, 4.0]));
        // -X exterior wall (x = -5), outward normal -X
        s.fixed.extend(quad([-5.0, 0.0, -4.0], [-5.0, 0.0, 4.0], [-5.0, 6.0, 4.0], [-5.0, 6.0, -4.0]));
        // Interior partition wall at z = 0 facing +Z (should be rejected by outward ray hitting z = 4)
        s.fixed.extend(quad([-4.5, 0.0, 0.0], [4.5, 0.0, 0.0], [4.5, 5.5, 0.0], [-4.5, 5.5, 0.0]));
        // Roof at y = 6, outward normal +Y
        s.fixed.extend(quad([-5.0, 6.0, 4.0], [5.0, 6.0, 4.0], [5.0, 6.0, -4.0], [-5.0, 6.0, -4.0]));
        // Interior floor at y = 0.2 under the roof (should be rejected by upward ray hitting y = 6)
        s.fixed.extend(quad([-4.8, 0.2, 3.8], [4.8, 0.2, 3.8], [4.8, 0.2, -3.8], [-4.8, 0.2, -3.8]));
        // Glass window on the +Z wall centred at x = 0, y = 2.5 (width 3 m, height 2 m)
        s.glass.extend(quad([-1.5, 1.5, 4.0], [1.5, 1.5, 4.0], [1.5, 3.5, 4.0], [-1.5, 3.5, 4.0]));
        s
    }

    fn flat_world() -> World {
        World::new(crate::world::WorldMeta::new("IvyTest", 64, 4.0), 10.0)
    }

    fn building() -> Obj {
        Obj { model: 0, x: 100.0, z: 100.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 }
    }

    /// The ivy on the box building, for a few seeds, with every wall green.
    fn grown(g: &IvyGen) -> Vec<Vec<PlacedIvy>> {
        let w = flat_world();
        let none = Neighbours { boxes: Vec::new(), grid: HashMap::new() };
        let facets = extract_facets(&box_building_surfaces());
        (0..12).map(|seed| place_on_building(&w, &none, &IvyGen { seed, ..g.clone() }, 7, &building(), &facets)).collect()
    }

    /// Where the full cells of a placed piece (all of a thin stem) are in the world, read back
    /// through its angles as the game does.
    fn leaves(p: &PlacedIvy) -> Vec<[f32; 3]> {
        let (name, piece) = PIECES.iter().find(|(_, x)| x.path == p.model).unwrap();
        let m = rotation(p.yaw, p.pitch, p.roll, p.scale);
        let high = if name.starts_with("dry") { 1 } else { 2 };
        piece.cells.iter().filter(|c| c.1 || high == 1).map(|(c, _)| add([p.x, p.y, p.z], add(mul(m[0], c[0]), mul(m[high], c[1])))).collect()
    }

    #[test]
    fn extracts_exterior_walls_and_roof_and_blocks_window() {
        let facets = extract_facets(&box_building_surfaces());
        // Exactly 4 exterior walls (interior partition at z=0 rejected).
        assert_eq!(facets.walls.len(), 4, "expected 4 exterior walls, got {}", facets.walls.len());
        // Exactly 1 exterior roof (interior floor under roof rejected).
        assert_eq!(facets.roofs.len(), 1, "expected 1 exterior roof, got {}", facets.roofs.len());
        let z_wall = facets.walls.iter().find(|w| w.normal[2] > 0.9).unwrap();
        let at = |u: f32, v: f32| z_wall.cells[((v - z_wall.v0) / z_wall.step) as usize * z_wall.cols + ((u - z_wall.u0) / z_wall.step) as usize];
        assert_eq!(at(0.0, 2.5), CELL_BLOCKED);
        assert_eq!(at(0.0, 3.6), CELL_NEAR);
        assert_eq!(at(3.5, 2.5), CELL_SURFACE);
    }

    #[test]
    fn every_way_to_set_a_patch_has_a_shape() {
        for w in WAYS {
            assert!(PIECES.contains_key(w.0), "{}", w.0);
        }
        for n in TRUNKS.iter().chain(TWIGS) {
            assert!(PIECES.contains_key(n), "{n}");
        }
        assert!(PIECES.values().any(|p| p.path == PREVIEW_MODEL));
        assert!(SHAPES.iter().all(|s| s.rows.iter().all(|r| r.len() == s.rows[0].len())));
    }

    #[test]
    fn leaves_face_away_from_the_wall_and_shoots_go_up() {
        let n = [0.0, 0.0, 1.0];
        let (u, v) = plane_axes(n, false);
        for angle in [0.0f32, 0.3, -1.2] {
            let (yaw, pitch, roll) = orient_piece("m", u, v, n, angle);
            let m = rotation(yaw, pitch, roll, 1.0);
            // The leaves of a patch bulge to -Y, so +Y goes into the wall.
            assert!(dot(m[1], n) < -0.999, "{m:?}");
            assert!((m[2][1] - angle.cos()).abs() < 1e-3, "{m:?}");
        }
        for (name, faces) in [("dry_c", 1.0), ("dry_j", -1.0)] {
            let (yaw, pitch, roll) = orient_piece(name, u, v, n, 0.0);
            let m = rotation(yaw, pitch, roll, 1.0);
            assert!(m[1][1] > 0.999 && (m[2][2] - faces).abs() < 1e-3, "{name} {m:?}");
        }
    }

    #[test]
    fn ivy_is_the_same_each_time_and_keeps_off_the_window() {
        let g = IvyGen { coverage: 2.0, ground_bias: 0.0, ..Default::default() };
        let (a, b) = (grown(&g), grown(&g));
        assert!(a.iter().map(Vec::len).sum::<usize>() > 100);
        for (a, b) in a.iter().flatten().zip(b.iter().flatten()) {
            assert!(a.model == b.model && a.x == b.x && a.y == b.y && a.z == b.z && a.yaw == b.yaw);
        }
        for p in a.iter().flatten() {
            for q in leaves(p) {
                let (x, y, z) = (q[0] - 100.0, q[1] - 10.0, q[2] - 100.0);
                assert!(!(z > 3.9 && x.abs() < 1.4 && y > 1.6 && y < 3.4), "{} covers the window at {x} {y}", p.model);
            }
        }
    }

    #[test]
    fn ivy_grows_from_the_ground_up() {
        for g in [
            IvyGen { coverage: 1.2, ground_bias: 0.0, ..Default::default() },
            IvyGen { coverage: 1.2, ground_bias: 0.0, dry_vines: false, ..Default::default() },
            IvyGen { coverage: 1.2, ground_bias: 0.0, walls_ivy: false, ..Default::default() },
        ] {
            let mut highest = 0.0f32;
            for all in grown(&g) {
                let pieces: Vec<Vec<[f32; 3]>> = all.iter().map(leaves).collect();
                highest = pieces.iter().flatten().fold(highest, |h, q| h.max(q[1] - 10.0));
                // Start with the pieces that reach the ground and follow those that touch.
                let mut held: Vec<bool> = pieces.iter().map(|p| p.iter().any(|q| q[1] < 10.3)).collect();
                loop {
                    let next: Vec<usize> = (0..pieces.len())
                        .filter(|&i| !held[i])
                        .filter(|&i| {
                            (0..pieces.len()).filter(|&j| held[j]).any(|j| {
                                pieces[i].iter().any(|a| pieces[j].iter().any(|b| dot(sub(*a, *b), sub(*a, *b)) < 0.5 * 0.5))
                            })
                        })
                        .collect();
                    if next.is_empty() {
                        break;
                    }
                    next.iter().for_each(|&i| held[i] = true);
                }
                for (i, p) in all.iter().enumerate() {
                    assert!(held[i], "{} at height {:.1} hangs in the air", p.model, p.y - 10.0);
                }
            }
            assert!(highest > 4.5, "plants climb the wall: {highest}");
        }
    }

    #[test]
    fn ivy_thins_out_towards_the_top() {
        let g = IvyGen { coverage: 1.0, dry_vines: false, ..Default::default() };
        let heights: Vec<f32> = grown(&g).iter().flatten().flat_map(leaves).map(|q| q[1] - 10.0).collect();
        let share = |lo: f32, hi: f32| heights.iter().filter(|h| (lo..hi).contains(*h)).count();
        assert!(share(0.0, 2.0) > share(2.0, 4.0) && share(2.0, 4.0) > share(4.0, 6.0), "{} {} {}", share(0.0, 2.0), share(2.0, 4.0), share(4.0, 6.0));
    }

    #[test]
    fn ivy_on_a_roof_comes_over_its_edge() {
        let g = IvyGen { coverage: 1.5, ground_bias: 0.0, roofs: true, ..Default::default() };
        let mut on_roof = 0;
        for all in grown(&g) {
            for p in all.iter().filter(|p| rotation(p.yaw, p.pitch, p.roll, 1.0)[1][1] < -0.9) {
                on_roof += 1;
                let edge = leaves(p).iter().map(|q| (5.0 - (q[0] - 100.0).abs()).min(4.0 - (q[2] - 100.0).abs())).fold(f32::MAX, f32::min);
                assert!(edge < 3.0, "a patch lies {edge} m from the edge");
            }
        }
        assert!(on_roof > 0);
        // Without ivy on the walls none reaches the roof.
        assert!(grown(&IvyGen { walls_ivy: false, dry_vines: false, ..g }).iter().all(Vec::is_empty));
    }

    #[test]
    fn a_wall_over_the_ground_takes_no_ivy() {
        let mut s = Surfaces::default();
        s.fixed.extend(quad([-6.0, 3.0, 4.0], [6.0, 3.0, 4.0], [6.0, 9.0, 4.0], [-6.0, 9.0, 4.0]));
        let none = Neighbours { boxes: Vec::new(), grid: HashMap::new() };
        let g = IvyGen { coverage: 2.0, ..Default::default() };
        assert!(place_on_building(&flat_world(), &none, &g, 1, &building(), &extract_facets(&s)).is_empty());
    }

    #[test]
    fn angled_neighbour_obb_does_not_block_adjacent_facade() {
        // Two 16x12x10 m townhouses standing side by side at 45 degrees along their local X axis.
        let yaw = 45.0f32;
        let axes = rotation(yaw, 0.0, 0.0, 1.0);
        // Building 1 centred at (100, 20, 100); building 2 shifted 16 m along local +X.
        let b1 = [100.0, 20.0, 100.0];
        let b2 = add(b1, mul(axes[0], 16.0));
        let obb2 = NeighbourObb {
            id: 2,
            origin: b2,
            axes,
            inv_scale: 1.0,
            min: [-8.0 + 0.15, 0.0, -5.0 + 0.15],
            max: [8.0 - 0.15, 12.0, 5.0 - 0.15],
        };
        // A point on building 1's front facade (+Z by 5.45 m) near its shared corner must NOT be blocked by building 2.
        let front_probe = add(add(b1, mul(axes[0], 6.0)), mul(axes[2], 5.45));
        assert!(!obb2.contains(front_probe), "angled neighbour OBB must not block adjacent front facade");
        // A point 0.45 m past building 1's shared party wall (+X by 8.45 m) MUST be blocked by building 2.
        let party_probe = add(b1, mul(axes[0], 8.45));
        assert!(obb2.contains(party_probe), "shared party wall between adjoining buildings must be blocked");
    }
}
