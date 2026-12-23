//! Ivy on buildings: places vanilla Livonia ivy models (`dz\plants_bliss\building\ivy_*.p3d`)
//! onto the exterior walls and roofs of buildings and structures already on the map.
//!
//! What the game ships: `DZ\plants_bliss\building\` contains two families of building ivy that
//! work on any structure without custom P3D models:
//! * Flat green leafy patches (`ivy_B`, `ivy_C2`, `ivy_D`, `ivy_F`..`ivy_M`, `ivy_P`, `ivy_R`,
//!   `ivy_S`, `ivy_U`, `ivy_V`) whose mesh lies flat in the X-Z plane around `y = 0` with normal
//!   along `+Y`. Placed with local `up = surface_normal`, they hug any vertical wall or sloped
//!   roof cleanly.
//! * Upright dry climbing vines (`ivy_dry_B`..`ivy_dry_J`) standing vertically in the X-Y plane
//!   from `y = 0` upwards with normal along `+Z` (or `-Z` for `ivy_dry_J`), meant for vertical
//!   walls.
//!
//! How surfaces are found (cached once per unique building model):
//! * The building's visual LOD is read with [`crate::snow::model_surfaces`], which already skips
//!   see-through `_ca` faces and separates glass (`surfaces.glass`) and door parts
//!   (`surfaces.moving`).
//! * Coplanar vertical wall faces and upward-facing roof slopes are grouped into 2D grids
//!   (0.25 m cell). Glass and door parts close to a wall plane mark cells as blocked (with a
//!   margin) so ivy never covers windows or doors; unglazed openings stay empty in the grid.
//! * An outward ray test against the building's own triangles rejects interior room walls and
//!   floors under roofs, keeping only true exterior surfaces.
//! * Per placed building, candidates are checked against terrain height and neighbouring objects'
//!   bounding boxes so ivy is neither buried underground nor placed between adjoining walls.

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
use std::sync::{Arc, Mutex};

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
    /// Put green leafy ivy patches on roofs and ledges.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PieceKind {
    /// Flat in local X-Z with normal `+Y` (green leafy patches).
    GreenPatch,
    /// Upright in local X-Y with base at `y = 0` and normal `+Z` (or `-Z` if `flip`).
    DryVine,
}

#[derive(Clone, Copy, Debug)]
struct IvyPiece {
    path: &'static str,
    kind: PieceKind,
    /// Extent along the model's local U axis (`X`).
    width: f32,
    /// Extent along the model's local V axis (`Z` for GreenPatch, `Y` for DryVine).
    height: f32,
    /// Visual centre offset along local `X` from model origin.
    center_u: f32,
    /// Visual centre offset along local `Z` (GreenPatch) or `Y` (DryVine) from model origin.
    center_v: f32,
    /// True when the model's front normal faces `-Z` instead of `+Z`.
    flip: bool,
}

/// Vanilla green leafy ivy patches from `DZ\plants_bliss\building\`.
/// Dimensions and visual centres are measured directly from the binarised P3D meshes.
const GREEN_PATCHES: &[IvyPiece] = &[
    IvyPiece { path: r"dz\plants_bliss\building\ivy_b.p3d",  kind: PieceKind::GreenPatch, width: 2.4, height: 1.4, center_u:  0.30, center_v:  0.20, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_c2.p3d", kind: PieceKind::GreenPatch, width: 3.7, height: 3.6, center_u:  0.00, center_v:  1.20, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_d.p3d",  kind: PieceKind::GreenPatch, width: 4.4, height: 4.2, center_u: -0.15, center_v: -0.50, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_f.p3d",  kind: PieceKind::GreenPatch, width: 5.3, height: 3.2, center_u:  0.65, center_v: -0.30, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_g.p3d",  kind: PieceKind::GreenPatch, width: 4.0, height: 2.5, center_u:  0.10, center_v:  0.30, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_h.p3d",  kind: PieceKind::GreenPatch, width: 5.1, height: 4.8, center_u: -0.55, center_v: -0.40, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_i.p3d",  kind: PieceKind::GreenPatch, width: 5.2, height: 2.8, center_u:  1.15, center_v: -0.80, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_j.p3d",  kind: PieceKind::GreenPatch, width: 4.4, height: 2.8, center_u:  0.10, center_v:  0.90, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_k.p3d",  kind: PieceKind::GreenPatch, width: 4.2, height: 2.9, center_u:  0.40, center_v:  0.90, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_l.p3d",  kind: PieceKind::GreenPatch, width: 4.9, height: 2.4, center_u: -0.20, center_v:  0.45, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_m.p3d",  kind: PieceKind::GreenPatch, width: 7.7, height: 2.3, center_u:  0.05, center_v:  0.50, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_p.p3d",  kind: PieceKind::GreenPatch, width: 3.0, height: 3.7, center_u:  0.05, center_v:  0.25, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_r.p3d",  kind: PieceKind::GreenPatch, width: 4.3, height: 3.1, center_u:  0.35, center_v:  0.80, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_s.p3d",  kind: PieceKind::GreenPatch, width: 2.7, height: 2.9, center_u: -0.15, center_v:  0.20, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_u.p3d",  kind: PieceKind::GreenPatch, width: 2.5, height: 1.3, center_u:  1.05, center_v:  0.05, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_v.p3d",  kind: PieceKind::GreenPatch, width: 3.0, height: 2.4, center_u: -0.15, center_v:  0.10, flip: false },
];

/// Vanilla upright dry climbing vines from `DZ\plants_bliss\building\`.
const DRY_VINES: &[IvyPiece] = &[
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_b.p3d", kind: PieceKind::DryVine, width: 1.0, height: 2.3, center_u:  0.10, center_v: 1.15, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_c.p3d", kind: PieceKind::DryVine, width: 1.4, height: 4.1, center_u: -0.15, center_v: 2.05, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_d.p3d", kind: PieceKind::DryVine, width: 0.5, height: 2.1, center_u: -0.25, center_v: 1.05, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_f.p3d", kind: PieceKind::DryVine, width: 0.5, height: 2.1, center_u:  0.25, center_v: 1.05, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_g.p3d", kind: PieceKind::DryVine, width: 1.3, height: 2.8, center_u:  0.00, center_v: 1.40, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_h.p3d", kind: PieceKind::DryVine, width: 0.4, height: 2.7, center_u:  0.00, center_v: 1.35, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_i.p3d", kind: PieceKind::DryVine, width: 0.4, height: 2.5, center_u:  0.05, center_v: 1.25, flip: false },
    IvyPiece { path: r"dz\plants_bliss\building\ivy_dry_j.p3d", kind: PieceKind::DryVine, width: 0.4, height: 2.7, center_u:  0.00, center_v: 1.35, flip: true  },
];

/// Default preview model for the generator in the library browser.
pub const PREVIEW_MODEL: &str = r"dz\plants_bliss\building\ivy_g.p3d";

/// Grid resolution on each planar wall/roof surface, in metres.
const GRID_STEP: f32 = 0.25;
/// Maximum grid cells along one axis of a single wall/roof plane.
const MAX_GRID_SIDE: usize = 320;

const CELL_EMPTY: u8 = 0;
const CELL_SURFACE: u8 = 1;
const CELL_BLOCKED: u8 = 2;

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
    /// Approximate usable surface area in m².
    area: f32,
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

    /// Checks whether a rectangle centred at `(u, v)` of size `(w, h)` fits cleanly on this
    /// surface without overlapping any blocked window/door cell or hanging far off an edge.
    fn fits(&self, u: f32, v: f32, w: f32, h: f32) -> bool {
        let hw = (w * 0.44).max(self.step * 0.5);
        let hh = (h * 0.44).max(self.step * 0.5);
        let i0 = ((u - hw - self.u0) / self.step).floor() as isize;
        let i1 = ((u + hw - self.u0) / self.step).floor() as isize;
        let j0 = ((v - hh - self.v0) / self.step).floor() as isize;
        let j1 = ((v + hh - self.v0) / self.step).floor() as isize;
        if i0 < 0 || j0 < 0 || i1 >= self.cols as isize || j1 >= self.rows as isize {
            return false;
        }
        let mut total = 0usize;
        let mut solid = 0usize;
        for j in j0..=j1 {
            let row = j as usize * self.cols;
            for i in i0..=i1 {
                total += 1;
                match self.cells[row + i as usize] {
                    CELL_BLOCKED => return false,
                    CELL_SURFACE => solid += 1,
                    _ => {}
                }
            }
        }
        if total == 0 || (solid as f32 / total as f32) < 0.78 {
            return false;
        }
        // Require at least 3 of the 4 inset corners to lie on solid wall/roof.
        let mut corners = 0usize;
        for (ci, cj) in [(i0, j0), (i1, j0), (i0, j1), (i1, j1)] {
            if self.cells[cj as usize * self.cols + ci as usize] == CELL_SURFACE {
                corners += 1;
            }
        }
        corners >= 3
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

    let obstacles: Vec<&Tri> = surfaces.glass.iter().chain(&surfaces.moving).collect();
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

        // Dilate blocked cells by 1 cell (~0.25 m) so ivy stays clear of window frames and doors.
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
                                cells[nj as usize * cols + ni as usize] = CELL_BLOCKED;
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
            area: usable_area,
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

/// Computes world-space placement `(origin, yaw, pitch, roll)` for `piece` centred at world point
/// `center` on a surface with unit axes `(u_w, v_w, n_w)` (`cross(u_w, v_w) == n_w`).
fn orient_piece(
    piece: &IvyPiece,
    center: [f32; 3],
    u_w: [f32; 3],
    v_w: [f32; 3],
    n_w: [f32; 3],
    scale: f32,
    offset: f32,
    in_plane_angle: f32,
) -> ([f32; 3], f32, f32, f32) {
    let (right, up, dir) = match piece.kind {
        PieceKind::GreenPatch => {
            let (sa, ca) = in_plane_angle.sin_cos();
            let right = normalize(add(mul(u_w, ca), mul(v_w, sa))).unwrap_or(u_w);
            let up = n_w;
            let dir = normalize(cross(right, up)).unwrap_or(mul(v_w, -1.0));
            (right, up, dir)
        }
        PieceKind::DryVine => {
            let up = [0.0, 1.0, 0.0];
            let horiz_n = normalize([n_w[0], 0.0, n_w[2]]).unwrap_or([0.0, 0.0, 1.0]);
            let dir = if piece.flip { mul(horiz_n, -1.0) } else { horiz_n };
            let right = normalize(cross(up, dir)).unwrap_or([1.0, 0.0, 0.0]);
            (right, up, dir)
        }
    };
    let origin = match piece.kind {
        PieceKind::GreenPatch => sub(
            sub(add(center, mul(n_w, offset)), mul(right, piece.center_u * scale)),
            mul(dir, piece.center_v * scale),
        ),
        PieceKind::DryVine => sub(
            sub(add(center, mul(n_w, offset)), mul(right, piece.center_u * scale)),
            mul(up, piece.center_v * scale),
        ),
    };
    let (yaw, pitch, roll, _) = angles(&[right, up, dir]);
    (origin, yaw, pitch, roll)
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
    let s_lo = g.scale_min.clamp(0.25, 3.0);
    let s_hi = g.scale_max.clamp(s_lo, 3.0);
    let offset = g.offset.clamp(0.0, 0.5);

    let b_scale = o.scale.max(1e-4);
    let rot_unit = rotation(o.yaw, o.pitch, o.roll, 1.0);
    let rot_scaled = rotation(o.yaw, o.pitch, o.roll, b_scale);
    let b_origin = [o.x, ObjectStore::origin_y(o, &w.height), o.z];

    let to_world_pt = |p: [f32; 3]| -> [f32; 3] {
        [
            b_origin[0] + rot_scaled[0][0] * p[0] + rot_scaled[1][0] * p[1] + rot_scaled[2][0] * p[2],
            b_origin[1] + rot_scaled[0][1] * p[0] + rot_scaled[1][1] * p[1] + rot_scaled[2][1] * p[2],
            b_origin[2] + rot_scaled[0][2] * p[0] + rot_scaled[1][2] * p[1] + rot_scaled[2][2] * p[2],
        ]
    };
    let to_world_dir = |d: [f32; 3]| -> [f32; 3] {
        normalize([
            rot_unit[0][0] * d[0] + rot_unit[1][0] * d[1] + rot_unit[2][0] * d[2],
            rot_unit[0][1] * d[0] + rot_unit[1][1] * d[1] + rot_unit[2][1] * d[2],
            rot_unit[0][2] * d[0] + rot_unit[1][2] * d[1] + rot_unit[2][2] * d[2],
        ])
        .unwrap_or(d)
    };

    let mut out = Vec::new();
    let mut placed_pts: Vec<([f32; 3], f32)> = Vec::new();

    // 1. Vertical walls: continuous climbing stems rooted at the ground and growing upwards.
    if g.walls_ivy || g.dry_vines {
        // Smaller green patches tried as fallback on narrow wall piers between windows.
        const COMPACT_GREEN: &[usize] = &[0, 13, 14, 15, 11, 4]; // b, s, u, v, p, g

        for wall in &facets.walls {
            if wall.valid_cells.is_empty() {
                continue;
            }
            let n_w = to_world_dir(wall.normal);
            let u_w = to_world_dir(wall.u_axis);
            let v_w = to_world_dir(wall.v_axis);

            // Find ground-contact base cells along each column of this wall.
            // Walls that start well above ground (dormers, chimneys, upper bays) get no detached wall ivy.
            let mut base_points: Vec<(f32, f32)> = Vec::new();
            for i in 0..wall.cols {
                for j in 0..wall.rows {
                    if wall.cells[j * wall.cols + i] != CELL_SURFACE {
                        continue;
                    }
                    let (u, v) = wall.cell_uv(i, j);
                    let wp = to_world_pt(wall.point_3d(u, v));
                    let gy = w.height.sample(wp[0], wp[2]);
                    let over = wp[1] - gy;
                    if over < -0.20 {
                        continue;
                    }
                    if over <= 1.25 {
                        // Make sure this base point is not buried inside a neighbouring building.
                        if !neighbours.blocked(id, add(wp, mul(n_w, 0.45))) {
                            base_points.push((u, v));
                        }
                    }
                    break;
                }
            }
            if base_points.is_empty() {
                continue;
            }

            let base_span_world = (base_points.last().unwrap().0 - base_points.first().unwrap().0).abs() * b_scale;
            let stem_spacing = (4.8 / coverage).clamp(1.6, 12.0);
            let expected_stems = ((base_span_world + 1.5) / stem_spacing) * 0.85;
            let stem_count = (expected_stems.floor() as usize)
                + usize::from(rng.gen::<f32>() < expected_stems.fract());
            if stem_count == 0 {
                continue;
            }

            // Pick well-spaced root positions along the ground line of the wall.
            let min_root_sep = (2.2 / coverage.sqrt()).clamp(1.0, 4.0) / b_scale;
            let mut roots: Vec<(f32, f32)> = Vec::new();
            let root_tries = (stem_count * 10).min(80);
            for _ in 0..root_tries {
                if roots.len() >= stem_count {
                    break;
                }
                let cand = base_points[rng.gen_range(0..base_points.len())];
                if roots.iter().all(|&(ru, _)| (ru - cand.0).abs() >= min_root_sep) {
                    roots.push(cand);
                }
            }

            // Helper to try placing one segment near `(target_u, bottom_v)` on this wall.
            let try_segment = |rng: &mut StdRng,
                               out: &mut Vec<PlacedIvy>,
                               placed_pts: &mut Vec<([f32; 3], f32)>,
                               target_u: f32,
                               bottom_v: f32,
                               prefer_compact: bool,
                               scale_mul: f32,
                               allow_dry_first: bool,
                               lateral_offsets: &[f32]|
             -> Option<(f32, f32, f32, f32)> {
                // Build a short ordered list of candidate pieces so narrow piers between windows
                // fall back to compact green patches or slim dry vines instead of failing.
                let mut candidates: Vec<&IvyPiece> = Vec::with_capacity(4);
                let dry_first = match (g.walls_ivy, g.dry_vines) {
                    (false, true) => true,
                    (true, true) => allow_dry_first && rng.gen::<f32>() < 0.25,
                    _ => false,
                };
                if dry_first {
                    candidates.push(&DRY_VINES[rng.gen_range(0..DRY_VINES.len())]);
                }
                if g.walls_ivy {
                    if !prefer_compact {
                        candidates.push(&GREEN_PATCHES[rng.gen_range(0..GREEN_PATCHES.len())]);
                    }
                    let ci = COMPACT_GREEN[rng.gen_range(0..COMPACT_GREEN.len())];
                    candidates.push(&GREEN_PATCHES[ci]);
                    let ci2 = COMPACT_GREEN[rng.gen_range(0..COMPACT_GREEN.len())];
                    if ci2 != ci {
                        candidates.push(&GREEN_PATCHES[ci2]);
                    }
                }
                if g.dry_vines && !dry_first {
                    candidates.push(&DRY_VINES[rng.gen_range(0..DRY_VINES.len())]);
                }

                for piece in candidates {
                    let base_s = if (s_hi - s_lo).abs() < 1e-4 { s_lo } else { rng.gen_range(s_lo..=s_hi) };
                    let scale = (base_s * scale_mul).clamp(0.45, 2.5);
                    // For green patches, orient the longer side vertically more often so climbs look natural.
                    let quarter = if piece.kind == PieceKind::GreenPatch {
                        let vertical_pref = if piece.width > piece.height * 1.15 && rng.gen::<f32>() < 0.65 {
                            if rng.gen::<bool>() { 1 } else { 3 }
                        } else {
                            rng.gen_range(0..4)
                        };
                        vertical_pref
                    } else {
                        0
                    };
                    let angle = quarter as f32 * std::f32::consts::FRAC_PI_2;
                    let (eff_w, eff_h) = if quarter % 2 == 1 {
                        (piece.height * scale / b_scale, piece.width * scale / b_scale)
                    } else {
                        (piece.width * scale / b_scale, piece.height * scale / b_scale)
                    };
                    let center_v = bottom_v + eff_h * 0.48;

                    for &du in lateral_offsets {
                        let cand_u = target_u + du / b_scale;
                        if !wall.fits(cand_u, center_v, eff_w, eff_h) {
                            continue;
                        }
                        let world_p = to_world_pt(wall.point_3d(cand_u, center_v));
                        let probe = add(world_p, mul(n_w, 0.45));
                        if neighbours.blocked(id, probe) {
                            continue;
                        }
                        // Allow close overlap within the same climbing stem, only block near-identical centres.
                        let min_d = (eff_w.min(eff_h) * b_scale * 0.32).max(0.35);
                        if placed_pts.iter().any(|(q, _)| {
                            let d = sub(world_p, *q);
                            dot(d, d) < min_d * min_d
                        }) {
                            continue;
                        }
                        let (origin, yaw, pitch, roll) =
                            orient_piece(piece, world_p, u_w, v_w, n_w, scale, offset, angle);
                        out.push(PlacedIvy {
                            model: piece.path,
                            x: origin[0],
                            y: origin[1],
                            z: origin[2],
                            yaw,
                            pitch,
                            roll,
                            scale,
                        });
                        placed_pts.push((world_p, eff_w.max(eff_h) * b_scale * 0.4));
                        return Some((cand_u, center_v, eff_w, eff_h));
                    }
                }
                None
            };

            // Grow each climbing stem continuously from its ground root upwards.
            for (u_root, v_root) in roots {
                let wall_avail_h = (wall.v_max - v_root).max(0.5);
                // Higher `ground_bias` keeps most climbs shorter (lower stories); lower values climb to the eaves.
                let climb_frac = (0.20 + 0.80 * rng.gen::<f32>().powf(0.45 + ground_bias * 2.1)).clamp(0.18, 1.0);
                let target_top_v = v_root + (wall_avail_h * climb_frac).max(1.8 / b_scale);

                let mut cur_u = u_root;
                // Anchor the root slightly into the ground line so there is no gap at the base.
                let mut cur_bottom_v = v_root - 0.12 / b_scale;
                let max_steps = 10usize;
                let mut branch_seed: Option<(f32, f32, f32)> = None;

                for step in 0..max_steps {
                    if step > 0 && cur_bottom_v >= target_top_v - 0.4 / b_scale {
                        break;
                    }
                    let progress = ((cur_bottom_v - v_root) / wall_avail_h).clamp(0.0, 1.0);
                    // Taper slightly near the tip of a climb.
                    let scale_mul = if step == 0 {
                        rng.gen_range(0.95..=1.10)
                    } else {
                        (1.02 - progress * 0.25).clamp(0.72, 1.05)
                    };
                    let prefer_compact = step >= 2 && progress > 0.55;
                    let drift = if step == 0 { 0.0 } else { rng.gen_range(-0.40..=0.40) };
                    let offsets: &[f32] = if step == 0 {
                        &[0.0, 0.35, -0.35, 0.75, -0.75]
                    } else {
                        &[drift, drift + 0.55, drift - 0.55, drift + 1.05, drift - 1.05]
                    };

                    let Some((placed_u, placed_v, placed_w, placed_h)) = try_segment(
                        &mut rng,
                        &mut out,
                        &mut placed_pts,
                        cur_u,
                        cur_bottom_v,
                        prefer_compact,
                        scale_mul,
                        step == 0 || step >= 2,
                        offsets,
                    ) else {
                        break;
                    };

                    // Optionally add a slim dry vine right beside the ground root for realistic stems.
                    if step == 0 && g.dry_vines && g.walls_ivy && rng.gen::<f32>() < 0.45 {
                        let side = if rng.gen::<bool>() { 1.0 } else { -1.0 };
                        let vine = &DRY_VINES[rng.gen_range(0..DRY_VINES.len())];
                        let vs = if (s_hi - s_lo).abs() < 1e-4 { s_lo } else { rng.gen_range(s_lo..=s_hi) };
                        let vu = placed_u + side * (placed_w * 0.32);
                        let vv = v_root + (vine.height * vs / b_scale) * 0.46;
                        if wall.fits(vu, vv, vine.width * vs / b_scale, vine.height * vs / b_scale) {
                            let wp = to_world_pt(wall.point_3d(vu, vv));
                            if !neighbours.blocked(id, add(wp, mul(n_w, 0.45))) {
                                let (origin, yaw, pitch, roll) =
                                    orient_piece(vine, wp, u_w, v_w, n_w, vs, offset + 0.01, 0.0);
                                out.push(PlacedIvy {
                                    model: vine.path,
                                    x: origin[0],
                                    y: origin[1],
                                    z: origin[2],
                                    yaw,
                                    pitch,
                                    roll,
                                    scale: vs,
                                });
                            }
                        }
                    }

                    // Remember a mid-stem point for a possible connected side shoot.
                    if step == 1 && branch_seed.is_none() && rng.gen::<f32>() < (0.28 * coverage).min(0.65) {
                        let side = if rng.gen::<bool>() { 1.0 } else { -1.0 };
                        branch_seed = Some((placed_u + side * placed_w * 0.55, placed_v - placed_h * 0.1, side));
                    }

                    // Advance upwards with 30-45% vertical overlap so the stem stays continuous.
                    let advance = placed_h * rng.gen_range(0.55..=0.70);
                    cur_u = placed_u;
                    cur_bottom_v = placed_v - placed_h * 0.5 + advance;
                }

                // Grow one short connected side shoot from the main stem when triggered.
                if let Some((bu, bv, side)) = branch_seed {
                    let _ = try_segment(
                        &mut rng,
                        &mut out,
                        &mut placed_pts,
                        bu,
                        bv,
                        true,
                        0.85,
                        true,
                        &[0.0, side * 0.45, side * 0.85],
                    );
                }
            }
        }
    }

    // 2. Roofs and exposed horizontal/sloped ledges (green patches only).
    if g.roofs {
        for roof in &facets.roofs {
            if roof.valid_cells.is_empty() {
                continue;
            }
            let world_area = roof.area * b_scale * b_scale;
            let expected = (world_area / 28.0) * coverage;
            let count = (expected.floor() as usize) + usize::from(rng.gen::<f32>() < expected.fract());
            if count == 0 {
                continue;
            }

            let n_w = to_world_dir(roof.normal);
            let u_w = to_world_dir(roof.u_axis);
            let v_w = to_world_dir(roof.v_axis);

            let attempts = (count * 10).min(120);
            let mut placed_here = 0usize;
            for _ in 0..attempts {
                if placed_here >= count {
                    break;
                }
                let piece = &GREEN_PATCHES[rng.gen_range(0..GREEN_PATCHES.len())];
                let scale = if (s_hi - s_lo).abs() < 1e-4 { s_lo } else { rng.gen_range(s_lo..=s_hi) };
                let (ci, cj) = roof.valid_cells[rng.gen_range(0..roof.valid_cells.len())];
                let (u, v) = roof.cell_uv(ci as usize, cj as usize);
                let angle = rng.gen_range(0.0..std::f32::consts::TAU);
                let extent = piece.width.max(piece.height) * scale / b_scale;
                if !roof.fits(u, v, extent * 0.85, extent * 0.85) {
                    continue;
                }

                let local_p = roof.point_3d(u, v);
                let world_p = to_world_pt(local_p);
                let probe = add(world_p, mul(n_w, 0.55));
                if neighbours.blocked(id, probe) {
                    continue;
                }

                let radius = (piece.width.max(piece.height) * scale * 0.42).max(0.6);
                if placed_pts.iter().any(|(q, r)| {
                    let d = sub(world_p, *q);
                    let min_d = (radius + *r) * 0.70;
                    dot(d, d) < min_d * min_d
                }) {
                    continue;
                }

                let (origin, yaw, pitch, roll) = orient_piece(piece, world_p, u_w, v_w, n_w, scale, offset, angle);
                out.push(PlacedIvy {
                    model: piece.path,
                    x: origin[0],
                    y: origin[1],
                    z: origin[2],
                    yaw,
                    pitch,
                    roll,
                    scale,
                });
                placed_pts.push((world_p, radius));
                placed_here += 1;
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
    if things.is_empty() || (!g.walls_ivy && !g.dry_vines && !g.roofs) {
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

    #[test]
    fn extracts_exterior_walls_and_roof_and_blocks_window() {
        let s = box_building_surfaces();
        let facets = extract_facets(&s);
        // Exactly 4 exterior walls (interior partition at z=0 rejected).
        assert_eq!(facets.walls.len(), 4, "expected 4 exterior walls, got {}", facets.walls.len());
        // Exactly 1 exterior roof (interior floor under roof rejected).
        assert_eq!(facets.roofs.len(), 1, "expected 1 exterior roof, got {}", facets.roofs.len());
        // On the +Z wall, a patch right over the window (u=0, v=2.5) must not fit.
        let z_wall = facets.walls.iter().find(|w| w.normal[2] > 0.9).unwrap();
        assert!(!z_wall.fits(0.0, 2.5, 2.0, 1.5), "ivy must not cover the window");
        // Clear brick beside the window must fit.
        assert!(z_wall.fits(3.5, 2.5, 2.0, 1.5), "clear wall beside window should fit ivy");
    }

    #[test]
    fn orient_piece_aligns_green_patch_and_dry_vine_to_wall() {
        let n_w = [0.0, 0.0, 1.0];
        let (u_w, v_w) = plane_axes(n_w, false);
        let center = [10.0, 3.0, 4.0];

        // Green patch: local +Y must map to n_w, and visual centre must land on center + n_w * offset.
        let patch = &GREEN_PATCHES[3]; // ivy_f with non-zero center_u/center_v
        let (orig, yaw, pitch, roll) = orient_piece(patch, center, u_w, v_w, n_w, 1.0, 0.05, 0.0);
        let m = rotation(yaw, pitch, roll, 1.0);
        // Up column m[1] must equal n_w.
        assert!((m[1][0] - n_w[0]).abs() < 1e-3 && (m[1][1] - n_w[1]).abs() < 1e-3 && (m[1][2] - n_w[2]).abs() < 1e-3);
        let vis = [
            orig[0] + m[0][0] * patch.center_u + m[2][0] * patch.center_v,
            orig[1] + m[0][1] * patch.center_u + m[2][1] * patch.center_v,
            orig[2] + m[0][2] * patch.center_u + m[2][2] * patch.center_v,
        ];
        assert!((vis[0] - 10.0).abs() < 1e-3 && (vis[1] - 3.0).abs() < 1e-3 && (vis[2] - 4.05).abs() < 1e-3);

        // Dry vine: local +Y stays vertical (0, 1, 0), local +Z maps to n_w (or -n_w when flipped).
        for vine in [DRY_VINES[0], *DRY_VINES.last().unwrap()] {
            let (orig, yaw, pitch, roll) = orient_piece(&vine, center, u_w, v_w, n_w, 1.0, 0.05, 0.0);
            let m = rotation(yaw, pitch, roll, 1.0);
            assert!((m[1][1] - 1.0).abs() < 1e-3, "dry vine must stand vertically");
            let expected_z = if vine.flip { -1.0 } else { 1.0 };
            assert!((m[2][2] - expected_z).abs() < 1e-3);
            let vis = [
                orig[0] + m[0][0] * vine.center_u + m[1][0] * vine.center_v,
                orig[1] + m[0][1] * vine.center_u + m[1][1] * vine.center_v,
                orig[2] + m[0][2] * vine.center_u + m[1][2] * vine.center_v,
            ];
            assert!((vis[0] - 10.0).abs() < 1e-3 && (vis[1] - 3.0).abs() < 1e-3 && (vis[2] - 4.05).abs() < 1e-3);
        }
    }

    #[test]
    fn place_on_building_is_deterministic_and_respects_options() {
        let w = World::new(crate::world::WorldMeta::new("IvyTest", 64, 4.0), 10.0);
        let neighbours = Neighbours { boxes: Vec::new(), grid: HashMap::new() };
        let facets = extract_facets(&box_building_surfaces());
        let o = Obj {
            model: 0,
            x: 100.0,
            z: 100.0,
            elevation: 0.0,
            yaw: 35.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            flags: 0,
        };
        let g = IvyGen { building_chance: 1.0, coverage: 1.2, roofs: true, seed: 42, ..Default::default() };
        let a = place_on_building(&w, &neighbours, &g, 7, &o, &facets);
        let b = place_on_building(&w, &neighbours, &g, 7, &o, &facets);
        assert!(!a.is_empty(), "should place ivy on exterior walls and roof");
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(&b) {
            assert_eq!(x.model, y.model);
            assert!((x.x - y.x).abs() < 1e-6 && (x.y - y.y).abs() < 1e-6 && (x.z - y.z).abs() < 1e-6);
        }
        // Every placed model must be a vanilla plants_bliss ivy model.
        for p in &a {
            assert!(p.model.starts_with(r"dz\plants_bliss\building\ivy_"), "unexpected model {}", p.model);
        }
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

    #[test]
    fn wall_ivy_grows_from_ground_without_floating_patches() {
        // A 12 m wide, 12 m tall exterior wall on flat ground at y = 10.
        let mut s = Surfaces::default();
        s.fixed.extend(quad([-6.0, 0.0, 4.0], [6.0, 0.0, 4.0], [6.0, 12.0, 4.0], [-6.0, 12.0, 4.0]));
        let facets = extract_facets(&s);
        let w = World::new(crate::world::WorldMeta::new("ClimbTest", 64, 4.0), 10.0);
        let neighbours = Neighbours { boxes: Vec::new(), grid: HashMap::new() };
        let o = Obj { model: 0, x: 100.0, z: 100.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, flags: 0 };
        let g = IvyGen { building_chance: 1.0, coverage: 1.2, ground_bias: 0.2, roofs: false, seed: 7, ..Default::default() };
        let placed = place_on_building(&w, &neighbours, &g, 1, &o, &facets);
        assert!(!placed.is_empty(), "should grow climbing ivy on the wall");
        // Every piece placed above y = 13.5 m (3.5 m above ground) must have another piece below it
        // within 3.5 m horizontally and 4.5 m vertically (forming a continuous stem from the ground).
        for (idx, p) in placed.iter().enumerate() {
            if p.y > 13.5 {
                let supported = placed.iter().enumerate().any(|(j, q)| {
                    j != idx && q.y < p.y - 0.1 && (p.y - q.y) < 4.5 && (p.x - q.x).abs() < 3.5
                });
                assert!(supported, "ivy piece at y={:.2} is floating without a stem below it", p.y);
            }
        }
    }
}
