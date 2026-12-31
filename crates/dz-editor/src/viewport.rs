//! Viewports: camera control, tools, draw lists and on-screen overlays.
use crate::app::SelectedWhole;
use crate::app::ShapeTool;
use crate::app::{App, Finish, Gizmo, LineAction, Mode, ViewMode};
use crate::road_draw::RoadDraw;
use crate::camera::{add, dot, mul, norm, sub, View, V3};
use crate::i18n::{t, tf};
use crate::keys::{Action, Hold};
use crate::models::{LOD_BILLBOARD, LOD_FAR, LOD_NEAR};
use crate::render::{self, BrushView, Frame, ObjectDraw, Shading};
use crate::theme;
use dz_core::edit::{Brush, Change, MaskStroke, SculptStroke, SculptTool};
use dz_core::gen;
use dz_core::model_info::ModelInfo;
use dz_core::objects::{grid_key, rotation, Obj, ObjectStore, GRID_CELL};
use dz_core::terrain::Heightmap;
use eframe::egui::{self, pos2, vec2, Color32, Key, PointerButton, Pos2, Rect, Sense, Stroke};
use crate::render::ModelMap;
use rayon::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default, Clone, Copy, Debug)]
pub struct CullingStats {
    pub total_objects: usize,
    pub drawn_meshes: usize,
    pub lod0: usize,
    pub lod1: usize,
    pub lod2_plus: usize,
    pub drawn_impostors: usize,
    pub drawn_proxies: usize,
    pub drawn_boxes: usize,
    pub drawn_clutter: usize,
    pub hidden_manual: usize,
    pub culled_range: usize,
    pub culled_frustum: usize,
    pub culled_small: usize,
    pub occluded_terrain: usize,
    pub occluded_objects: usize,
    pub occluders: usize,
    pub occluder_tris: usize,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct PrepareTimings {
    pub total_ms: f32,
    pub frustum_ms: f32,
    pub occlusion_ms: f32,
    pub clutter_ms: f32,
    pub pack_ms: f32,
}

#[derive(Default)]
pub struct ViewCache {
    pub draw: ObjectDraw,
    eye: V3,
    forward: V3,
    /// Field of view and shape of the view the list was made for.
    lens: [f32; 2],
    rev: u64,
    selection_rev: u64,
    loaded: usize,
    mpp: f32,
    infos: Vec<ModelInfo>,
    tints: Vec<[f32; 4]>,
    /// Which models are plants.
    plants: Vec<bool>,
    /// Where no grass grows round the camera, and what that was worked out for: a camera that
    /// moves within the padded area keeps it without rebuilding.
    bare: Option<(BareKey, [i32; 2], i32, Vec<bool>)>,
    frames_since: u32,
    still_frames: u32,
    toggles: Option<(bool, bool, Shading, i32, bool, u32, i32, u64, bool, (u64, u64), bool, u64)>,
    /// Objects left out of the last view because terrain or other objects hide them.
    pub occluded: usize,
    /// Objects whose geometry hid others in the last view.
    pub occluders: usize,
    pub culling: CullingStats,
    pub timings: PrepareTimings,
    pub rebuild_times: std::collections::VecDeque<std::time::Instant>,
    pub last_frame_rebuilt: bool,
    /// The terrain horizon of the last view, with the terrain revision it was taken from:
    /// a view that only turns keeps it.
    horizon: Option<(u64, crate::occlusion::Horizon)>,
    /// Previous chosen LOD per visible object id, for ±15% hysteresis across LOD thresholds.
    last_lod: std::collections::HashMap<u32, u8>,
}

/// Grass range, objects rev, height rev, pick meshes count, generated roads rev.
type BareKey = (i32, u64, u64, usize, u64);

impl ViewCache {
    /// Makes the next frame rebuild the draw list.
    pub fn invalidate(&mut self) {
        self.toggles = None;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Handle {
    Plane,
    X,
    Y,
    Z,
    /// Turning about the X, Y or Z axis of the gizmo.
    RotX,
    RotY,
    RotZ,
    Scale,
    /// Turning with the mouse held on the object itself.
    Spin,
    /// The arrows of the copy gizmo: a row of copies ahead of the selection or behind it.
    RowAhead,
    RowBehind,
    /// The ring of the copy gizmo: turns the selection about where it joins its neighbour.
    RowTurn,
}

pub struct ObjectDrag {
    /// Object a press would have unselected, had the mouse not moved.
    toggle: Option<u32>,
    /// The mouse moved far enough to count as a drag.
    started: bool,
    handle: Handle,
    before: Vec<(u32, Obj)>,
    pivot: V3,
    start: Pos2,
    /// Screen direction and metres per point for axis handles.
    axis: (egui::Vec2, V3, f32),
    grab_offset: [f32; 2],
    /// The mouse as the drag sees it, and where the real one was last: held for precise
    /// work, the first follows the second slowly.
    virt: Option<(Pos2, Pos2)>,
    /// A release before the mouse moved is a click here, adding to the selection when true.
    click: Option<(Pos2, bool)>,
    /// Turns by whole steps of the angle step, which the wheel changes meanwhile.
    stepped: bool,
    /// The modifier keys that chose what the drag does.
    mods: egui::Modifiers,
    /// The axis a turn goes about, chosen with X, Y and Z while it goes as in Blender:
    /// 0 X, 1 Y (up, the default), 2 Z; and whether it is the object's own axis.
    spin_axis: (u8, bool),
    /// A row of copies being dragged out: how many and the turn in degrees.
    row: (usize, f32),
}

/// Scripted input for automatic checks (`DZWE_AUTO`).
pub struct AutoScript {
    /// Frames left of `spin`, and the degrees of each.
    pub spin: (u32, f32),
    pub steps: Vec<String>,
    pub wait: u32,
    /// Changes that are not saved are asked about, as they are for a user.
    pub asks: bool,
}

/// The point of the terrain a ray hits.
pub fn terrain_hit(h: &Heightmap, o: V3, d: V3, ortho: bool) -> Option<V3> {
    pick_terrain(h, o, d, ortho)
}

pub(crate) fn pick_terrain(h: &Heightmap, o: V3, d: V3, ortho: bool) -> Option<V3> {
    let (w, depth) = (h.width_m(), h.height_m());
    let inside = |x: f32, z: f32| x >= 0.0 && z >= 0.0 && x <= w && z <= depth;
    if ortho {
        return inside(o[0], o[2]).then(|| [o[0], h.sample(o[0], o[2]), o[2]]);
    }
    // From below the terrain there is no ground to point at.
    if inside(o[0], o[2]) && o[1] <= h.sample(o[0], o[2]) {
        return None;
    }
    let mut t = 0.0f32;
    let mut prev = 0.0f32;
    for _ in 0..4000 {
        let p = add(o, mul(d, t));
        if t > 60000.0 {
            return None;
        }
        let ground = h.sample(p[0], p[2]);
        if inside(p[0], p[2]) && p[1] <= ground {
            let (mut a, mut b) = (prev, t);
            for _ in 0..24 {
                let m = (a + b) * 0.5;
                let q = add(o, mul(d, m));
                if q[1] <= h.sample(q[0], q[2]) {
                    b = m;
                } else {
                    a = m;
                }
            }
            let q = add(o, mul(d, b));
            return Some([q[0], h.sample(q[0], q[2]), q[2]]);
        }
        prev = t;
        t += (p[1] - ground).abs().max(h.cell) * 0.5;
    }
    None
}

/// Ray parameter where the ray enters the model's rotated box.
fn ray_box(o: &V3, d: &V3, ob: &Obj, ground: f32, info: &ModelInfo) -> Option<f32> {
    let m = rotation(ob.yaw, ob.pitch, ob.roll, ob.scale.max(0.01));
    let s2 = ob.scale.max(0.01).powi(2);
    let origin = [ob.x, ground, ob.z];
    let rel = sub(*o, origin);
    let lo = [dot(rel, m[0]) / s2, dot(rel, m[1]) / s2, dot(rel, m[2]) / s2];
    let ld = [dot(*d, m[0]) / s2, dot(*d, m[1]) / s2, dot(*d, m[2]) / s2];
    let (mn, mx) = if info.known { (info.min, info.max) } else { ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]) };
    let (mut t0, mut t1) = (f32::MIN, f32::MAX);
    for k in 0..3 {
        if ld[k].abs() < 1e-7 {
            if lo[k] < mn[k] || lo[k] > mx[k] {
                return None;
            }
        } else {
            let (a, b) = ((mn[k] - lo[k]) / ld[k], (mx[k] - lo[k]) / ld[k]);
            t0 = t0.max(a.min(b));
            t1 = t1.min(a.max(b));
        }
    }
    (t0 <= t1 && t1 > 0.0).then_some(t0.max(0.0))
}

/// Positions and triangles of a model, for picking and 3D snapping.
pub struct PickMesh {
    positions: Vec<[f32; 3]>,
    triangles: Vec<u32>,
    /// Where the model stands, for keeping grass out from under it.
    pub footprint: Footprint,
    /// Precomputed 3D snapping features (sharp vertices, key edges, dominant faces, base outline).
    pub snap: dz_core::snap::SnapGeometry,
}

impl PickMesh {
    /// Casts a ray `(ro, rd)` against this mesh in model coordinates, ignoring hits above `clip_y`.
    pub fn raycast(&self, ro: [f32; 3], rd: [f32; 3], clip_y: Option<f32>) -> Option<(f32, [f32; 3])> {
        self.raycast_transformed(ro, rd, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], clip_y)
    }

    /// Casts a ray `(ro, rd)` against this mesh transformed by `(axes, at)`, ignoring hits above `clip_y`.
    pub fn raycast_transformed(&self, ro: [f32; 3], rd: [f32; 3], axes: [[f32; 3]; 3], at: [f32; 3], clip_y: Option<f32>) -> Option<(f32, [f32; 3])> {
        let xform = |p: [f32; 3]| -> [f32; 3] {
            [
                axes[0][0] * p[0] + axes[1][0] * p[1] + axes[2][0] * p[2] + at[0],
                axes[0][1] * p[0] + axes[1][1] * p[1] + axes[2][1] * p[2] + at[1],
                axes[0][2] * p[0] + axes[1][2] * p[1] + axes[2][2] * p[2] + at[2],
            ]
        };
        let mut best: Option<(f32, [f32; 3])> = None;
        for tri in self.triangles.chunks_exact(3) {
            let a = xform(self.positions[tri[0] as usize]);
            let b = xform(self.positions[tri[1] as usize]);
            let c = xform(self.positions[tri[2] as usize]);
            if let Some(cy) = clip_y {
                if a[1] > cy && b[1] > cy && c[1] > cy {
                    continue;
                }
            }
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let h = cross(rd, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-7 {
                continue;
            }
            let inv = 1.0 / det;
            let s = sub(ro, a);
            let u = inv * dot(s, h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = inv * dot(rd, q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = inv * dot(e2, q);
            if t <= 0.01 {
                continue;
            }
            let hit = add(ro, mul(rd, t));
            if clip_y.is_some_and(|cy| hit[1] > cy) {
                continue;
            }
            if best.is_none_or(|b| t < b.0) {
                best = Some((t, hit));
            }
        }
        best
    }

    /// Returns true if ray `(ro, rd)` hits any triangle of this mesh closer than `max_t`,
    /// ignoring hits above `clip_y`. Stops on the first occluding triangle.
    pub fn raycast_any(&self, ro: [f32; 3], rd: [f32; 3], max_t: f32, clip_y: Option<f32>) -> bool {
        self.raycast_any_transformed(ro, rd, [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], [0.0; 3], max_t, clip_y)
    }

    /// Returns true if ray `(ro, rd)` hits any triangle of this transformed mesh closer than `max_t`,
    /// ignoring hits above `clip_y`. Stops on the first occluding triangle.
    pub fn raycast_any_transformed(
        &self,
        ro: [f32; 3],
        rd: [f32; 3],
        axes: [[f32; 3]; 3],
        at: [f32; 3],
        max_t: f32,
        clip_y: Option<f32>,
    ) -> bool {
        if max_t <= 0.01 {
            return false;
        }
        let xform = |p: [f32; 3]| -> [f32; 3] {
            [
                axes[0][0] * p[0] + axes[1][0] * p[1] + axes[2][0] * p[2] + at[0],
                axes[0][1] * p[0] + axes[1][1] * p[1] + axes[2][1] * p[2] + at[1],
                axes[0][2] * p[0] + axes[1][2] * p[1] + axes[2][2] * p[2] + at[2],
            ]
        };
        for tri in self.triangles.chunks_exact(3) {
            let a = xform(self.positions[tri[0] as usize]);
            let b = xform(self.positions[tri[1] as usize]);
            let c = xform(self.positions[tri[2] as usize]);
            if let Some(cy) = clip_y {
                if a[1] > cy && b[1] > cy && c[1] > cy {
                    continue;
                }
            }
            let e1 = sub(b, a);
            let e2 = sub(c, a);
            let h = cross(rd, e2);
            let det = dot(e1, h);
            if det.abs() < 1e-7 {
                continue;
            }
            let inv = 1.0 / det;
            let s = sub(ro, a);
            let u = inv * dot(s, h);
            if !(0.0..=1.0).contains(&u) {
                continue;
            }
            let q = cross(s, e1);
            let v = inv * dot(rd, q);
            if v < 0.0 || u + v > 1.0 {
                continue;
            }
            let t = inv * dot(e2, q);
            if t <= 0.01 || t >= max_t {
                continue;
            }
            let hit_y = ro[1] + rd[1] * t;
            if clip_y.is_some_and(|cy| hit_y > cy) {
                continue;
            }
            return true;
        }
        false
    }
}

/// What of a model is over each cell of the ground, seen from above, in the model's own
/// coordinates: for each cell the lowest height its geometry reaches there.
pub struct Footprint {
    x0: f32,
    z0: f32,
    cell: f32,
    w: usize,
    h: usize,
    low: Vec<f32>,
}

impl Footprint {
    pub fn of(positions: &[[f32; 3]], triangles: &[u32]) -> Footprint {
        let empty = Footprint { x0: 0.0, z0: 0.0, cell: 1.0, w: 0, h: 0, low: Vec::new() };
        if triangles.len() < 3 || positions.is_empty() {
            return empty;
        }
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in positions {
            lo = [lo[0].min(p[0]), lo[1].min(p[2])];
            hi = [hi[0].max(p[0]), hi[1].max(p[2])];
        }
        // Half a metre, coarser for very large models; a cell of margin all round.
        let cell = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 400.0).max(0.5);
        let (x0, z0) = (lo[0] - cell, lo[1] - cell);
        let (w, h) = (((hi[0] - x0) / cell) as usize + 2, ((hi[1] - z0) / cell) as usize + 2);
        let mut low = vec![f32::INFINITY; w * h];
        let mark = |x: f32, z: f32, y: f32, low: &mut Vec<f32>| {
            let (i, j) = (((x - x0) / cell) as usize, ((z - z0) / cell) as usize);
            if i < w && j < h {
                let v = &mut low[j * w + i];
                *v = v.min(y);
            }
        };
        for t in triangles.chunks_exact(3) {
            let [a, b, c] = [positions[t[0] as usize], positions[t[1] as usize], positions[t[2] as usize]];
            let y = a[1].min(b[1]).min(c[1]);
            // The edges, so that walls seen edge-on still count.
            for (p, q) in [(a, b), (b, c), (c, a)] {
                let n = (((q[0] - p[0]).hypot(q[2] - p[2]) / (cell * 0.5)) as usize).min(4000) + 1;
                for k in 0..=n {
                    let f = k as f32 / n as f32;
                    mark(p[0] + (q[0] - p[0]) * f, p[2] + (q[2] - p[2]) * f, y, &mut low);
                }
            }
            // And the cells whose middle the triangle covers.
            let area = (b[0] - a[0]) * (c[2] - a[2]) - (c[0] - a[0]) * (b[2] - a[2]);
            if area.abs() < cell * cell * 0.25 {
                continue;
            }
            let (i0, i1) = (((a[0].min(b[0]).min(c[0]) - x0) / cell) as usize, ((a[0].max(b[0]).max(c[0]) - x0) / cell) as usize);
            let (j0, j1) = (((a[2].min(b[2]).min(c[2]) - z0) / cell) as usize, ((a[2].max(b[2]).max(c[2]) - z0) / cell) as usize);
            for j in j0..=j1.min(h - 1) {
                for i in i0..=i1.min(w - 1) {
                    let (px, pz) = (x0 + (i as f32 + 0.5) * cell, z0 + (j as f32 + 0.5) * cell);
                    let side = |p: [f32; 3], q: [f32; 3]| (q[0] - p[0]) * (pz - p[2]) - (px - p[0]) * (q[2] - p[2]);
                    let (s0, s1, s2) = (side(a, b), side(b, c), side(c, a));
                    if (s0 >= 0.0 && s1 >= 0.0 && s2 >= 0.0) || (s0 <= 0.0 && s1 <= 0.0 && s2 <= 0.0) {
                        let v = &mut low[j * w + i];
                        *v = v.min(y);
                    }
                }
            }
        }
        // Grass is placed a metre apart, so it keeps a little away from the edge.
        let mut grown = low.clone();
        for j in 0..h {
            for i in 0..w {
                let mut m = low[j * w + i];
                for (dj, di) in [(0, 1), (2, 1), (1, 0), (1, 2)] {
                    let (jj, ii) = ((j + dj).wrapping_sub(1), (i + di).wrapping_sub(1));
                    if jj < h && ii < w {
                        m = m.min(low[jj * w + ii]);
                    }
                }
                grown[j * w + i] = m;
            }
        }
        Footprint { x0, z0, cell, w, h, low: grown }
    }

    /// The lowest height of the model over a point, or infinity where nothing is.
    pub fn low_at(&self, x: f32, z: f32) -> f32 {
        let (fx, fz) = ((x - self.x0) / self.cell, (z - self.z0) / self.cell);
        if fx < 0.0 || fz < 0.0 || fx as usize >= self.w || fz as usize >= self.h {
            return f32::INFINITY;
        }
        self.low[fz as usize * self.w + fx as usize]
    }
}

/// Builds the CPU picking mesh, ground footprint and 2D hull for a loaded model.
/// Runs on `ModelLoader` worker threads so the UI thread does not stall on model arrival.
pub fn build_pick_mesh(m: &crate::render::MeshData) -> Option<std::sync::Arc<PickMesh>> {
    if m.key.0 >= crate::road_net_ui::GEN_BASE && m.key.0 < crate::loot_proto_ui::PREVIEW_ID_BASE {
        return None;
    }
    let is_mission_marker = m.key.0 >= MISSION_BASE && m.key.0 < PROXY_BASE;
    if is_mission_marker {
        return None;
    }
    let positions: Vec<[f32; 3]> = m.vertices.chunks_exact(10).map(|v| [v[0], v[1], v[2]]).collect();
    let footprint = Footprint::of(&positions, &m.indices);
    let snap = dz_core::snap::SnapGeometry::from_mesh(&positions, &m.indices);
    Some(std::sync::Arc::new(PickMesh { positions, triangles: m.indices.clone(), footprint, snap }))
}

/// Keeps the finest geometry seen of each model.
pub fn remember_pick_mesh(meshes: &mut HashMap<u32, std::sync::Arc<PickMesh>>, key: (u32, u8), pick: Option<std::sync::Arc<PickMesh>>) {
    let Some(pick) = pick else { return };
    if key.1 != LOD_NEAR && meshes.contains_key(&key.0) {
        return;
    }
    meshes.insert(key.0, pick);
}

/// Ray parameter and outward local triangle normal of the nearest hit, in the units of `d`.
fn ray_mesh_normal(mesh: &PickMesh, o: V3, d: V3) -> Option<(f32, V3)> {
    let mut best: Option<(f32, V3)> = None;
    for t in mesh.triangles.chunks_exact(3) {
        let (a, b, c) = (mesh.positions[t[0] as usize], mesh.positions[t[1] as usize], mesh.positions[t[2] as usize]);
        let (e1, e2) = (sub(b, a), sub(c, a));
        let p = cross(d, e2);
        let det = dot(e1, p);
        if det.abs() < 1e-9 {
            continue;
        }
        let f = 1.0 / det;
        let s = sub(o, a);
        let u = f * dot(s, p);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = cross(s, e1);
        let w = f * dot(d, q);
        if w < 0.0 || u + w > 1.0 {
            continue;
        }
        let hit = f * dot(e2, q);
        if hit > 0.0 && best.is_none_or(|b| hit < b.0) {
            let mut n = norm(cross(e1, e2));
            if dot(n, d) > 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            best = Some((hit, n));
        }
    }
    best
}

/// Ray parameter of the nearest triangle hit, in the units of `d`.
fn ray_mesh(mesh: &PickMesh, o: V3, d: V3) -> Option<f32> {
    ray_mesh_normal(mesh, o, d).map(|(t, _)| t)
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// The ray in a model's own coordinates; distances along it stay those of the world ray.
fn ray_in_model(o: &V3, d: &V3, ob: &Obj, ground: f32) -> (V3, V3) {
    let m = rotation(ob.yaw, ob.pitch, ob.roll, ob.scale.max(0.01));
    let s2 = ob.scale.max(0.01).powi(2);
    let rel = sub(*o, [ob.x, ground, ob.z]);
    ([dot(rel, m[0]) / s2, dot(rel, m[1]) / s2, dot(rel, m[2]) / s2], [dot(*d, m[0]) / s2, dot(*d, m[1]) / s2, dot(*d, m[2]) / s2])
}

/// Which terrain modifiers have their circle on the map: those of roads and all the others are
/// switched on their own in the Show menu. A circle that is not shown cannot be clicked.
struct ModifierMarkers {
    roads: bool,
    others: bool,
    /// The modifiers of roads, when they have to be told from the others.
    of_roads: std::collections::HashSet<u64>,
}

impl ModifierMarkers {
    fn of(app: &App, world: &dz_core::world::World) -> Self {
        Self::new(app.show_road_markers, app.show_modifier_markers, world.routes.iter().filter_map(|r| r.modifier))
    }
    fn new(roads: bool, others: bool, of_roads: impl Iterator<Item = u64>) -> Self {
        Self { roads, others, of_roads: if roads == others { Default::default() } else { of_roads.collect() } }
    }
    fn shown(&self, id: u64) -> bool {
        if self.roads == self.others { self.roads } else if self.of_roads.contains(&id) { self.roads } else { self.others }
    }
}

/// The terrain modifier whose dot is under the cursor; with `inside`, the smallest terrain stamp
/// whose square the cursor is in.
fn pick_modifier(app: &App, v: &View, s: Pos2, inside: bool) -> Option<u64> {
    let world = &app.doc.as_ref()?.world;
    if !inside {
        let markers = ModifierMarkers::of(app, world);
        return world.modifiers.iter().filter(|m| m.enabled && (app.selected_modifiers.contains(&m.id) || markers.shown(m.id))).filter_map(|m| {
            let c = v.project([m.x, world.height.sample(m.x, m.z) + 0.5, m.z])?;
            let d = (c - s).length();
            (d <= 9.0).then_some((d, m.id))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1);
    }
    let (o, d) = v.ray(s);
    let hit = pick_terrain(&world.height, o, d, v.ortho)?;
    world.modifiers.iter().filter(|m| m.enabled).filter_map(|m| {
        let dz_core::world::ModShape::Stamp { size, .. } = &m.shape else { return None };
        let (sin, cos) = m.yaw.to_radians().sin_cos();
        let (dx, dz) = (hit[0] - m.x, hit[2] - m.z);
        let (u, w) = (dx * cos - dz * sin, dx * sin + dz * cos);
        (u.abs() <= size * 0.5 && w.abs() <= size * 0.5).then_some((*size, m.id))
    }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}

fn pick_object(app: &App, v: &View, s: Pos2) -> Option<u32> {
    pick_hits(app, v, s, false).first().copied()
}

/// The objects under the cursor, nearest first; with `all` false only the nearest is looked for.
fn pick_hits(app: &App, v: &View, s: Pos2, all: bool) -> Vec<u32> {
    pick_hits_where(app, v, s, all, &|w, o| w.object_interactive(o))
}

/// The object of the game under the cursor, on a map of the game: these cannot be picked, but
/// can be hidden on the server.
pub(crate) fn pick_game_object(app: &App, v: &View, s: Pos2) -> Option<u32> {
    pick_hits_where(app, v, s, false, &|w, o| w.object_from_game(o) && w.object_visible(o)).first().copied()
}

/// [`pick_hits`] among the objects `keep` lets through.
fn pick_hits_where(app: &App, v: &View, s: Pos2, all: bool, keep: &dyn Fn(&dz_core::world::World, &dz_core::objects::Obj) -> bool) -> Vec<u32> {
    let Some(doc) = app.doc.as_ref() else { return Vec::new() };
    let (o, d) = v.ray(s);
    // A hole lets the ray through to what is underneath.
    let ground_hit = pick_terrain(&doc.world.height, o, d, v.ortho).filter(|p| !doc.world.is_hole(p[0], p[2]));
    let limit = ground_hit.map(|p| dot(sub(p, o), d) + 1.0).unwrap_or(4000.0).min(6000.0);
    let mut seen = std::collections::HashSet::new();
    // Whatever the ray's box test lets through, nearest first.
    let mut candidates: Vec<(f32, u32, bool)> = Vec::new();
    let mut t = 0.0;
    let step = GRID_CELL * 0.5;
    let world = &doc.world;
    while t < limit {
        let p = add(o, mul(d, t));
        if v.ortho {
            t = limit;
        }
        let k = grid_key(p[0], p[2]);
        for gz in k.1 - 1..=k.1 + 1 {
            for gx in k.0 - 1..=k.0 + 1 {
                if !seen.insert((gx, gz)) {
                    continue;
                }
                for &id in world.objects.cell((gx, gz)) {
                    let Some(ob) = world.objects.get(id) else { continue };
                    if !keep(world, ob) || app.hidden_objects.contains(&id) {
                        continue;
                    }
                    let path = world.objects.model_path(ob);
                    let info = app.db.get(path);
                    if path.contains(r"\roads\parts\") || crate::models::is_decal_model(path, &info) {
                        // Road parts bend over the terrain, so they are found where the ray
                        // meets the ground, not at the height of their origin.
                        let Some(g) = ground_hit else { continue };
                        let (lo, _) = ray_in_model(&g, &d, ob, g[1]);
                        if lo[0] >= info.min[0] - 0.3 && lo[0] <= info.max[0] + 0.3 && lo[2] >= info.min[2] - 0.3 && lo[2] <= info.max[2] + 0.3 {
                            candidates.push((dot(sub(g, o), d) - 0.5, id, true));
                        }
                        continue;
                    }
                    let ground = ObjectStore::origin_y(ob, &world.height);
                    if let Some(h) = ray_box(&o, &d, ob, ground, &info) {
                        candidates.push((h, id, false));
                    }
                }
            }
        }
        t += step;
    }
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: Option<(f32, u32)> = None;
    let mut hits: Vec<(f32, u32)> = Vec::new();
    for (h, id, flat) in candidates.into_iter().take(400) {
        if !all && best.is_some_and(|b| h >= b.0) {
            break;
        }
        let Some(ob) = world.objects.get(id) else { continue };
        let hit = match app.pick_meshes.get(&ob.model) {
            Some(mesh) if flat => ground_hit.and_then(|g| {
                let (lo, _) = ray_in_model(&g, &d, ob, g[1]);
                // Straight down through the part at the point under the cursor.
                ray_mesh(mesh, [lo[0], 1000.0, lo[2]], [0.0, -1.0, 0.0]).map(|_| h)
            }),
            Some(mesh) => {
                let (lo, ld) = ray_in_model(&o, &d, ob, ObjectStore::origin_y(ob, &world.height));
                ray_mesh(mesh, lo, ld)
            }
            // Not loaded yet: its box is the best there is.
            None => Some(h),
        };
        if let Some(t) = hit {
            hits.push((t, id));
            if best.is_none_or(|b| t < b.0) {
                best = Some((t, id));
            }
        }
    }
    if !all {
        return best.map(|b| b.1).into_iter().collect();
    }
    hits.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut ids: Vec<u32> = Vec::new();
    for (_, id) in hits {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Intersects a world-space ray against visible object meshes and also returns the world-space
/// outward normal of the hit triangle (or `[0, 1, 0]` for bounding-box fallback).
fn raycast_objects_normal(app: &App, o: V3, d: V3, max_t: f32, skip: &std::collections::BTreeSet<u32>) -> Option<(f32, V3, V3)> {
    let doc = app.doc.as_ref()?;
    let world = &doc.world;
    let mut seen = std::collections::HashSet::new();
    let mut candidates: Vec<(f32, u32)> = Vec::new();
    let step = GRID_CELL * 0.5;
    let vertical = d[0].abs() < 1e-4 && d[2].abs() < 1e-4;
    let mut t = 0.0;
    while t < max_t {
        let p = add(o, mul(d, t));
        let k = grid_key(p[0], p[2]);
        for gz in k.1 - 1..=k.1 + 1 {
            for gx in k.0 - 1..=k.0 + 1 {
                if !seen.insert((gx, gz)) {
                    continue;
                }
                for &id in world.objects.cell((gx, gz)) {
                    if skip.contains(&id) || app.hidden_objects.contains(&id) {
                        continue;
                    }
                    let Some(ob) = world.objects.get(id) else { continue };
                    if !world.object_visible(ob) {
                        continue;
                    }
                    let path = world.objects.model_path(ob);
                    let info = app.db.get(path);
                    if path.contains(r"\roads\parts\") || crate::models::is_decal_model(path, &info) {
                        continue;
                    }
                    let ground = ObjectStore::origin_y(ob, &world.height);
                    if let Some(h) = ray_box(&o, &d, ob, ground, &info) {
                        if h <= max_t {
                            candidates.push((h, id));
                        }
                    }
                }
            }
        }
        if vertical {
            break;
        }
        t += step;
    }
    candidates.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let mut best: Option<(f32, V3)> = None;
    for (h, id) in candidates.into_iter().take(200) {
        if best.is_some_and(|b| h >= b.0) {
            break;
        }
        let Some(ob) = world.objects.get(id) else { continue };
        let hit = match app.pick_meshes.get(&ob.model) {
            Some(mesh) => {
                let (lo, ld) = ray_in_model(&o, &d, ob, ObjectStore::origin_y(ob, &world.height));
                ray_mesh_normal(mesh, lo, ld).map(|(ht, ln)| {
                    let r = rotation(ob.yaw, ob.pitch, ob.roll, 1.0);
                    let wn = norm([
                        ln[0] * r[0][0] + ln[1] * r[1][0] + ln[2] * r[2][0],
                        ln[0] * r[0][1] + ln[1] * r[1][1] + ln[2] * r[2][1],
                        ln[0] * r[0][2] + ln[1] * r[1][2] + ln[2] * r[2][2],
                    ]);
                    (ht, wn)
                })
            }
            None => Some((h, [0.0, 1.0, 0.0])),
        };
        if let Some((ht, wn)) = hit.filter(|(ht, _)| *ht <= max_t) {
            if best.is_none_or(|b| ht < b.0) {
                best = Some((ht, wn));
            }
        }
    }
    best.map(|(ht, wn)| (ht, add(o, mul(d, ht)), wn))
}

/// Intersects a world-space ray against visible object meshes (falling back to bounding boxes
/// for models whose pick mesh has not loaded yet), skipping any object id in `skip`.
fn raycast_objects(app: &App, o: V3, d: V3, max_t: f32, skip: &std::collections::BTreeSet<u32>) -> Option<(f32, V3)> {
    raycast_objects_normal(app, o, d, max_t, skip).map(|(t, p, _)| (t, p))
}

/// Drops the selected objects onto the highest object surface or terrain underneath them.
pub fn drop_selection_on_surface(app: &mut App) {
    if app.selection.is_empty() {
        return;
    }
    let Some(doc) = app.doc.as_ref() else { return };
    let selected: Vec<u32> = app.selection.iter().copied().collect();
    let skip = app.selection.clone();
    let mut updates: Vec<(u32, Obj, Obj)> = Vec::new();
    for id in selected {
        let Some(before) = doc.world.objects.get(id).copied() else { continue };
        if !doc.world.object_interactive(&before) {
            continue;
        }
        let info = app.db.get(doc.world.objects.model_path(&before));
        let ground = doc.world.height.sample(before.x, before.z);
        let cur_y = ObjectStore::origin_y(&before, &doc.world.height);
        let base_elev = -info.bottom() * before.scale;
        // Cast straight down from slightly above the object's base/origin to the terrain.
        let start_y = (cur_y - base_elev).max(cur_y) + 0.35;
        let max_t = (start_y - ground).max(0.0) + 1.0;
        let surface_y = raycast_objects(app, [before.x, start_y, before.z], [0.0, -1.0, 0.0], max_t, &skip)
            .map(|(_, p)| p[1])
            .filter(|&sy| sy > ground)
            .unwrap_or(ground);
        let target_origin_y = surface_y + base_elev;
        let mut after = before;
        after.elevation = if after.flags & dz_core::objects::FLAG_ABSOLUTE != 0 {
            target_origin_y
        } else {
            target_origin_y - ground
        };
        if (after.elevation - before.elevation).abs() > 1e-4 {
            updates.push((id, before, after));
        }
    }
    if updates.is_empty() {
        return;
    }
    let n = updates.len();
    let Some(doc) = app.doc.as_mut() else { return };
    let mut hist = Vec::with_capacity(n);
    for (id, before, after) in updates {
        doc.world.objects.update(id, after);
        hist.push((id, Some(before), Some(after)));
    }
    doc.history.push(t("Drop onto surface"), Change::Objects(hist));
    doc.dirty.objects = true;
    app.info(tf("Dropped {0} objects onto the surface below", &[&n.to_string()]));
}

pub(crate) fn is_plant(path: &str) -> bool {
    dz_core::check::is_plant(path)
}

/// Colour of an object in the top view, by what kind of thing it is.
fn category_tint(path: &str) -> [f32; 4] {
    let c: [f32; 3] = if path.contains("\\tree\\") || path.contains("\\t_") {
        [0.12, 0.42, 0.14]
    } else if path.contains("plants") || path.contains("\\bush") || path.contains("\\b_") {
        [0.32, 0.6, 0.24]
    } else if path.contains("\\roads\\") || path.contains("\\rail\\") {
        [0.62, 0.62, 0.55]
    } else if path.contains("water") {
        [0.2, 0.45, 0.8]
    } else if path.contains("rocks") || path.contains("stone") {
        [0.55, 0.52, 0.48]
    } else if path.contains("structures") {
        [0.85, 0.42, 0.16]
    } else {
        [0.75, 0.3, 0.7]
    };
    [c[0], c[1], c[2], 0.5]
}

/// The orientation an object is drawn with, sheared over the terrain as the game does.
#[inline]
fn placed_matrix(o: &Obj, info: &ModelInfo, height: &dz_core::terrain::Heightmap, y: f32) -> ([[f32; 3]; 3], f32) {
    match dz_core::model_info::skew(o, info, height) {
        Some(s) => {
            let mut m = rotation(o.yaw, 0.0, 0.0, o.scale);
            m[0][1] = s.along_x;
            m[2][1] = s.along_z;
            (m, y + s.lift)
        }
        None => (rotation(o.yaw, o.pitch, o.roll, o.scale), y + dz_core::model_info::tilted_lift(o, info, height)),
    }
}

#[inline]
fn instance(m: &[[f32; 3]; 3], p: V3, tint: [f32; 4]) -> [f32; 16] {
    [m[0][0], m[1][0], m[2][0], p[0], m[0][1], m[1][1], m[2][1], p[1], m[0][2], m[1][2], m[2][2], p[2], tint[0], tint[1], tint[2], tint[3]]
}

#[inline]
fn write_instance(out: &mut Vec<f32>, m: &[[f32; 3]; 3], p: V3, tint: [f32; 4]) {
    out.extend_from_slice(&instance(m, p, tint));
}

/// An object within reach of the 3D view, as it is drawn.
struct Listed<'a> {
    id: u32,
    o: &'a Obj,
    /// Height of its origin.
    y: f32,
    at: V3,
    placed_m: [[f32; 3]; 3],
    /// Distance from the eye, and its largest side.
    d: f32,
    size: f32,
    sel: bool,
    tint: [f32; 4],
    /// In the view; otherwise it may only cast a shadow into it.
    seen: bool,
    /// Already confirmed hidden behind terrain horizon (may still cast shadows).
    behind_terrain: bool,
    /// Building is rendered dynamically with split moving doors in walk mode (keep its proxies!).
    walk_split: bool,
}

fn write_box(out: &mut Vec<f32>, o: &Obj, y: f32, info: &ModelInfo, tint: [f32; 4], min_size: f32) {
    let (mn, mx) = if info.known { (info.min, info.max) } else { ([-0.8, 0.0, -0.8], [0.8, 2.0, 0.8]) };
    let m = rotation(o.yaw, o.pitch, o.roll, o.scale);
    let (sx, sy, sz) = ((mx[0] - mn[0]).max(min_size), (mx[1] - mn[1]).max(0.1), (mx[2] - mn[2]).max(min_size));
    let (cx, cz) = ((mn[0] + mx[0]) * 0.5, (mn[2] + mx[2]) * 0.5);
    let scaled = [mul(m[0], sx), mul(m[1], sy), mul(m[2], sz)];
    let p = [o.x + m[0][0] * cx + m[1][0] * mn[1] + m[2][0] * cz, y + m[0][1] * cx + m[1][1] * mn[1] + m[2][1] * cz, o.z + m[0][2] * cx + m[1][2] * mn[1] + m[2][2] * cz];
    write_instance(out, &scaled, p, tint);
}

/// Model ids at and above this are ground clutter, not objects of the map.
const CLUTTER_BASE: u32 = 0x8000_0000;
/// Model ids at and above this (and below the clutter) are objects of the event groups of the
/// mission, drawn where the events would place them.
pub(crate) const MISSION_BASE: u32 = 0x7000_0000;
/// Model ids at and above this (and below the clutter) are models buildings place through
/// proxies: `crate::proxies::Proxies::models`.
pub(crate) const PROXY_BASE: u32 = 0x7800_0000;
/// How far away the proxies of buildings are drawn, m.
const PROXY_RANGE: f32 = 150.0;

const SELECT_TINT: [f32; 4] = [1.0, 0.55, 0.05, 1.0];
/// What an event places: its textures mixed with the amber of the event spawns, lighter than
/// the orange of the selection, so that it reads as an object of an event.
const EVENT_TINT: [f32; 4] = [1.0, 0.8, 0.35, 1.0];

/// Triangles of nearby buildings and rocks drawn on the CPU each time the 3D view's object
/// list is rebuilt, to find what they hide (lowered during fast camera movement).
const OCCLUDER_TRIANGLES: usize = 75_000;
const OCCLUDER_TRIANGLES_FAST: usize = 18_000;
/// Extra padding around the grass exclusion grid so small camera moves reuse it.
const BARE_PAD: i32 = 20;
/// How much wider than the 3D view its object list is made, in radians, and how far the
/// camera may turn (as 2 - 2 cos of the angle) before the list is made again.
const VIEW_MARGIN: f32 = 0.15;
const TURN_REBUILD: f32 = 0.008;

/// Rebuilds the object draw list when something visible changed.
fn prepare_objects(app: &mut App, v: &View, top: bool) -> ObjectDraw {
    prepare_objects_for(app, v, top, top as u8)
}

/// The objects of view `which`: 0 the 3D view, 1 the top view, 2 the minimap.
fn prepare_objects_for(app: &mut App, v: &View, top: bool, which: u8) -> ObjectDraw {
    crate::road_net_ui::refresh(app);
    let Some(doc) = &app.doc else { return ObjectDraw::default() };
    let world = &doc.world;
    let cache = match which { 0 => &mut app.view3, 1 => &mut app.view2, _ => &mut app.view_mini };
    if !app.show_objects || (world.objects.is_empty() && app.clutter_models.is_empty() && app.net.pieces.is_empty() && crate::mission_ui::ghosts_of(&app.mission, app.mode).is_none()) {
        cache.draw = ObjectDraw::default();
        return ObjectDraw::default();
    }
    // The top view lists more than is on screen, so panning needs no rebuild until it nears the edge.
    let shift = dot(sub(cache.eye, v.eye), sub(cache.eye, v.eye)).sqrt();
    let shadow_range = app.settings.lighting.shadow_range;
    let ghost_version = crate::mission_ui::ghosts_of(&app.mission, app.mode).map_or(0, |g| g.version() | 1);
    let walk_door_objs: std::collections::HashSet<u32> = if !top {
        app.walk
            .as_ref()
            .filter(|w| w.ctrl.doors.values().any(|st| st.phase > 1e-4 || st.target > 0.5))
            .map(|w| {
                let r = app.renderer.lock().unwrap();
                w.ctrl
                    .doors
                    .iter()
                    .filter(|(_, st)| st.phase > 1e-4 || st.target > 0.5)
                    .filter(|(&(oid, _), _)| {
                        world
                            .objects
                            .get(oid)
                            .and_then(|o| w.door_meshes.body_key(o.model))
                            .is_some_and(|bk| r.has_model(bk))
                    })
                    .map(|(&(oid, _), _)| oid)
                    .collect()
            })
            .unwrap_or_default()
    } else {
        std::collections::HashSet::new()
    };
    let mut walk_door_sig = 0u64;
    for &oid in &walk_door_objs {
        walk_door_sig ^= (oid as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(13);
    }
    let toggles = (app.show_grass, app.show_shadows, if top { app.shading2 } else { app.shading3 }, shadow_range as i32, app.grass_under_objects, world.holes_rev, (app.settings.grass_ground_color * 100.0) as i32, ghost_version, app.show_proxies, (app.proxies.rev, app.net.rev), app.settings.occlusion && !app.camera_under, walk_door_sig);
    let toggled = cache.toggles != Some(toggles);
    let mut moving_fast = false;
    let moved = toggled || if v.ortho {
        let margin = v.rect.width().min(v.rect.height()) * v.mpp * 0.2;
        [cache.eye[0] - v.eye[0], cache.eye[2] - v.eye[2]].iter().any(|d| d.abs() > margin) || (cache.mpp - v.mpp).abs() > 0.06 * v.mpp
    } else {
        // The list is made for a view wider than the real one, so it stays valid while panning or
        // turning; while flying fast we relax the shift threshold and snap back once stopped.
        let turned = dot(sub(cache.forward, v.forward), sub(cache.forward, v.forward)) > TURN_REBUILD;
        let move_thresh = (app.camera.speed * 0.08).clamp(4.0, 14.0);
        if shift > 6.0 {
            moving_fast = true;
            cache.still_frames = 0;
        } else {
            cache.still_frames = cache.still_frames.saturating_add(1);
        }
        let settle_rebuild = cache.still_frames == 2 && shift > 2.0;
        shift > move_thresh || turned || settle_rebuild || cache.lens != [v.tan_half_fov, v.aspect]
    };
    // Take only a brief lock to check freshness and snapshot renderer metadata, releasing the
    // mutex before CPU occlusion, object gathering, and clutter placement run.
    // A map of outlines, as the minimap is, shows the same whatever models are loaded.
    let outlines = v.ortho && !(app.settings.top_models && v.mpp < 1.5);
    let (loaded, renderer) = {
        let r = app.renderer.lock().unwrap();
        let loaded = if outlines { 0 } else { r.loaded_count() + app.pick_meshes.len() };
        cache.frames_since += 1;
        let fresh = cache.rev == world.objects.revision && cache.selection_rev == app.selection_rev && !moved && !(loaded != cache.loaded && cache.frames_since > 12);
        if fresh && cache.toggles.is_some() {
            cache.last_frame_rebuilt = false;
            return cache.draw.clone();
        }
        (loaded, r.snapshot())
    };
    let t_start = std::time::Instant::now();
    cache.last_frame_rebuilt = true;
    cache.frames_since = 0;
    cache.toggles = Some(toggles);
    cache.rev = world.objects.revision;
    cache.selection_rev = app.selection_rev;
    cache.eye = v.eye;
    cache.forward = v.forward;
    cache.lens = [v.tan_half_fov, v.aspect];
    cache.mpp = v.mpp;
    cache.loaded = loaded;
    let now_inst = std::time::Instant::now();
    cache.rebuild_times.push_back(now_inst);
    while cache.rebuild_times.front().is_some_and(|t| now_inst.duration_since(*t).as_secs_f32() > 1.0) {
        cache.rebuild_times.pop_front();
    }
    app.road_joins.update(&world.objects, |p| app.db.get(p));
    let joins = &app.road_joins;
    while cache.infos.len() < world.objects.models.len() {
        let path = world.objects.models[cache.infos.len()].path.clone();
        cache.tints.push(category_tint(&path));
        cache.plants.push(is_plant(&path));
        cache.infos.push(app.db.get(&path));
    }
    // Perspective views are culled as if wider, as the list stays while the camera turns.
    let wide = v.widened(VIEW_MARGIN);
    let planes = wide.planes();
    let (hl, hh) = (doc.height_range[0] - 10.0, doc.height_range[1] + 80.0);
    let selection = &app.selection;
    let infos = &cache.infos;
    let tints = &cache.tints;
    let mut requests: Vec<(u32, u8)> = Vec::new();
    let mut req_dist: ModelMap<(u32, u8), f32> = Default::default();
    let mut push_req = |m: u32, l: u8, d: f32| {
        let e = req_dist.entry((m, l)).or_insert(f32::MAX);
        if d < *e {
            if *e == f32::MAX {
                requests.push((m, l));
            }
            *e = d;
        }
    };
    let mut proxy_requests: Vec<(u32, u8)> = Vec::new();
    let show_proxies = app.show_proxies;

    let mut boxes = Vec::new();
    let mut instances: ModelMap<(u32, u8), Vec<f32>> = Default::default();
    let mut min_dist: ModelMap<(u32, u8), f32> = Default::default();
    let mut impostors = Vec::new();
    let mut shadow_cascades: [ModelMap<(u32, u8), Vec<f32>>; 3] = Default::default();
    let (casc_radii, _casc_splits) = cascade_radii_splits(shadow_range);
    let show_shadows = app.show_shadows;
    // Helper to record an instance into the appropriate CSM cascade buckets based on distance & size.
    let mut push_shadow = |m0: u32, want: u8, last: u8, d: f32, size: f32, placed_m: &[[f32; 3]; 3], at: V3, tint: [f32; 4], shadow_triangles: &mut i64, force_last: bool| {
        if !show_shadows || d >= shadow_range || *shadow_triangles <= 0 {
            return;
        }
        let margin = (size * 1.5).min(36.0);
        // Cascade 0: near, full caster detail.
        if d <= casc_radii[0] * 1.6 + margin {
            let target_lod = if force_last { last } else { want.saturating_add(1).min(last) };
            if let Some((lod, n)) = renderer.best_lod(m0, target_lod) {
                *shadow_triangles -= n as i64;
                write_instance(shadow_cascades[0].entry((m0, lod)).or_default(), placed_m, at, tint);
            }
        }
        // Cascade 1: mid, skip tiny props (< 0.8 m).
        if size >= 0.8 && d <= casc_radii[1] * 1.6 + margin {
            let target_lod = if force_last { last } else { want.saturating_add(1).min(last) };
            if let Some((lod, n)) = renderer.best_lod(m0, target_lod) {
                *shadow_triangles -= n as i64;
                write_instance(shadow_cascades[1].entry((m0, lod)).or_default(), placed_m, at, tint);
            }
        }
        // Cascade 2: far, skip small objects (< 3.0 m), use coarsest LOD.
        if size >= 3.0 && d <= casc_radii[2] * 1.65 + margin {
            if let Some((lod, n)) = renderer.best_lod(m0, last) {
                *shadow_triangles -= n as i64;
                write_instance(shadow_cascades[2].entry((m0, lod)).or_default(), placed_m, at, tint);
            }
        }
    };
    // Objects drawn as impostors can still cast shadows, within this many triangles.
    let mut shadow_triangles: i64 = 6_000_000;
    let mut cstats = CullingStats { total_objects: world.objects.len(), ..Default::default() };
    let frustum_ms;
    let mut occlusion_ms = 0.0f32;
    let mut clutter_ms = 0.0f32;
    let mut horizon_kept = None;
    let record_mesh = |m0: u32, lod: u8, d: f32, cstats: &mut CullingStats, min_dist: &mut ModelMap<(u32, u8), f32>| {
        cstats.drawn_meshes += 1;
        match lod {
            0 => cstats.lod0 += 1,
            1 => cstats.lod1 += 1,
            _ => cstats.lod2_plus += 1,
        }
        let e = min_dist.entry((m0, lod)).or_insert(f32::MAX);
        if d < *e { *e = d; }
    };
    if v.ortho && app.settings.top_models && v.mpp < 1.5 {
        // Close up the top view shows the models themselves from above, as a drone would.
        let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
        let (ex, ez) = (v.eye[0], v.eye[2]);
        let mut triangles_left: i64 = 8_000_000;
        let t_f = std::time::Instant::now();
        world.objects.for_each_in(ex - half, ez - half, ex + half, ez + half, |id, o| {
            if !world.object_visible(o) || app.hidden_objects.contains(&id) {
                cstats.hidden_manual += 1;
                return;
            }
            let info = &infos[o.model as usize];
            let sel = selection.contains(&id);
            let size = if info.known { (info.max[0] - info.min[0]).max(info.max[2] - info.min[2]) * o.scale } else { 2.0 };
            // Size on screen in points; what is too small to see stays an outline.
            let px = size / v.mpp;
            let y = ObjectStore::origin_y(o, &world.height);
            if px >= 3.0 {
                let tint = if sel { SELECT_TINT } else { [1.0, 1.0, 1.0, 0.0] };
                let (placed_m, y) = placed_matrix(o, info, &world.height, y);
                let (placed_m, at) = joins.apply(id, info, placed_m, [o.x, y, o.z]);
                let m0 = o.model;
                let last = renderer.lod_count(m0).map_or(u8::MAX, |c| c.saturating_sub(1));
                let want = if px > 400.0 { 0 } else { (((400.0 / px).log2().floor() as u8).saturating_add(1)).min(12).min(last) };
                if let Some((lod, n)) = renderer.best_lod(m0, want).filter(|_| triangles_left > 0) {
                    triangles_left -= n as i64;
                    write_instance(instances.entry((m0, lod)).or_default(), &placed_m, at, tint);
                    record_mesh(m0, lod, 0.0, &mut cstats, &mut min_dist);
                    if lod != want {
                        push_req(m0, want, 0.0);
                    }
                    return;
                }
                push_req(m0, want, 0.0);
            }
            let tint = if sel { SELECT_TINT } else { tints[o.model as usize] };
            write_box(&mut boxes, o, doc.height_range[1] + 5.0, info, tint, (v.mpp * 2.0).max(0.2));
            cstats.drawn_boxes += 1;
        });
        cstats.culled_range = cstats.total_objects.saturating_sub(cstats.drawn_meshes + cstats.drawn_boxes + cstats.hidden_manual);
        frustum_ms = t_f.elapsed().as_secs_f32() * 1000.0;
    } else if v.ortho {
        // Top view: footprints, thinned out when zoomed far out.
        let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
        let (ex, ez) = (v.eye[0], v.eye[2]);
        let keep = (v.mpp / 2.5).floor().max(1.0) as u32;
        let min_size = (v.mpp * 2.0).max(0.2);
        boxes.reserve(1 << 16);
        let t_f = std::time::Instant::now();
        world.objects.for_each_in(ex - half, ez - half, ex + half, ez + half, |id, o| {
            if !world.object_visible(o) || app.hidden_objects.contains(&id) {
                cstats.hidden_manual += 1;
                return;
            }
            let sel = selection.contains(&id);
            if !sel && (keep > 1 && id % keep != 0) {
                cstats.culled_small += 1;
                return;
            }
            let tint = if sel { SELECT_TINT } else { tints[o.model as usize] };
            write_box(&mut boxes, o, doc.height_range[1] + 5.0, &infos[o.model as usize], tint, min_size);
            cstats.drawn_boxes += 1;
        });
        cstats.culled_range = cstats.total_objects.saturating_sub(cstats.drawn_boxes + cstats.hidden_manual + cstats.culled_small);
        frustum_ms = t_f.elapsed().as_secs_f32() * 1000.0;
    } else {
        let range = app.settings.draw_distance;
        let (kx, kz) = grid_key(v.eye[0], v.eye[2]);
        let cells = (range / GRID_CELL).ceil() as i32 + 1;
        let near = app.settings.near_detail;
        let far = near * 4.0;
        let eye = v.eye;
        // Stops very dense views from overwhelming the GPU; the rest falls back to impostors.
        let mut triangles_left: i64 = 9_000_000;
        // Models with no billboard to fall back on draw from a budget of their own.
        let mut no_billboard_left: i64 = 4_000_000;
        // Only plants turn into billboards; buildings go down their own LODs instead.
        let plants = &cache.plants;
        // Nearest cells first: the triangle budget has to go to what is close to the camera.
        // What hides what: the terrain by its horizon, and the solid geometry of the objects
        // drawn so far, nearest first. Not under the terrain, where it hides nothing.
        let occlusion = app.settings.occlusion && !app.camera_under && eye[1] > world.height.sample(eye[0], eye[2]);
        let height_rev = renderer.height_rev;
        let mut last_lod = std::mem::take(&mut cache.last_lod);
        if last_lod.len() > 250_000 {
            last_lod.clear();
        }
        let mut horizon = match cache.horizon.take() {
            Some((rev, mut h)) if occlusion => {
                if rev != height_rev || !h.fits(&world.height, eye, range) {
                    h.reset(&world.height, eye, range);
                }
                Some(h)
            }
            _ => occlusion.then(|| crate::occlusion::Horizon::new(&world.height, eye, range)),
        };
        let horizon_margin = horizon.as_ref().map_or(0.0, |h| h.move_margin(eye));
        if let Some(h) = &mut horizon {
            let half_hfov = (v.tan_half_fov * v.aspect.max(1.0)).atan() + VIEW_MARGIN;
            h.precompute_frustum(&world.height, v.forward, half_hfov);
        }
        let mut depth = occlusion.then(|| crate::occlusion::DepthBuffer::new(&wide, 256));
        // Drawing occluders on the CPU is worth it only up to a point; past it the GPU is
        // quicker at drawing what they would have hidden. Lowered during fast camera movement.
        let occ_cap = if moving_fast { OCCLUDER_TRIANGLES_FAST } else { OCCLUDER_TRIANGLES };
        let mut occluder_triangles_left: usize = occ_cap;
        let t_f = std::time::Instant::now();
        let norm_planes: [[f32; 4]; 6] = planes.map(|p| {
            let l = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt().max(1e-6);
            [p[0] / l, p[1] / l, p[2] / l, p[3] / l]
        });
        let range_sq = range * range;
        let mut order: Vec<(i32, i32, i32)> = Vec::with_capacity(((2 * cells + 1) * (2 * cells + 1)) as usize);
        for gz in kz - cells..=kz + cells {
            for gx in kx - cells..=kx + cells {
                order.push(((gx - kx).pow(2) + (gz - kz).pow(2), gx, gz));
            }
        }
        order.sort_unstable();
        let mut cells_in_frustum_objs = 0usize;
        let mut frustum_cell_objs = 0usize;
        order.retain(|&(_, gx, gz)| {
            let cell = world.objects.cell((gx, gz));
            if cell.is_empty() {
                return false;
            }
            let (cx0, cz0) = (gx as f32 * GRID_CELL, gz as f32 * GRID_CELL);
            // Large meshes (water tiles, dams, bridges) can extend past their grid cell.
            const CELL_MARGIN: f32 = 80.0;
            if crate::camera::box_outside(&planes, [cx0 - CELL_MARGIN, hl, cz0 - CELL_MARGIN], [cx0 + GRID_CELL + CELL_MARGIN, hh, cz0 + GRID_CELL + CELL_MARGIN]) {
                frustum_cell_objs += cell.len();
                return false;
            }
            cells_in_frustum_objs += cell.len();
            true
        });
        cstats.culled_frustum += frustum_cell_objs;
        cstats.culled_range += cstats.total_objects.saturating_sub(cells_in_frustum_objs + frustum_cell_objs);
        // Where each object stands, frustum culling, and read-only terrain horizon occlusion run
        // on all cores; the sequential loop below handles DepthBuffer and triangle budgets.
        let hidden = &app.hidden_objects;
        let horizon_ref = horizon.as_ref();
        let cell_results: Vec<(Vec<Listed>, usize, usize, usize, usize, usize)> = order.par_iter().map(|&(_, gx, gz)| {
            let mut out = Vec::new();
            let (mut n_hid, mut n_rng, mut n_sml, mut n_fru, mut n_occ_t) = (0usize, 0usize, 0usize, 0usize, 0usize);
            for &id in world.objects.cell((gx, gz)) {
                let Some(o) = world.objects.get(id) else { continue };
                if !world.object_visible(o) || hidden.contains(&id) {
                    n_hid += 1;
                    continue;
                }
                let (dx, dz) = (o.x - eye[0], o.z - eye[2]);
                if dx * dx + dz * dz > range_sq {
                    n_rng += 1;
                    continue;
                }
                let info = &infos[o.model as usize];
                let size = if info.known { (info.max[1] - info.min[1]).max(info.max[0] - info.min[0]).max(info.max[2] - info.min[2]) * o.scale } else { 2.0 };
                let y = ObjectStore::origin_y(o, &world.height);
                let dy = y - eye[1];
                let d = (dx * dx + dy * dy + dz * dz).sqrt();
                if d > range {
                    n_rng += 1;
                    continue;
                }
                if size / d < 0.0035 {
                    n_sml += 1;
                    continue;
                }
                let sel = selection.contains(&id);
                // Cheap bounding sphere test with pre-normalized frustum planes before building matrices.
                let (cx, cy, cz, reach) = if info.known {
                    let mid_y = (info.min[1] + info.max[1]) * 0.5 * o.scale;
                    let r = dot(sub(info.max, info.min), sub(info.max, info.min)).sqrt() * 0.5 * o.scale + 1.5;
                    (o.x, y + mid_y, o.z, r)
                } else {
                    (o.x, y, o.z, 3.0)
                };
                let seen = !norm_planes.iter().any(|p| p[0] * cx + p[1] * cy + p[2] * cz + p[3] < -reach);
                if !seen && d >= shadow_range {
                    n_fru += 1;
                    continue;
                }
                // Parallel read-only terrain horizon test before building placement matrices.
                let behind_terrain = seen && !sel && info.known && horizon_ref.is_some_and(|h| {
                    let top = y + info.max[1] * o.scale;
                    let radius = (info.max[0] - info.min[0]).hypot(info.max[2] - info.min[2]) * 0.5 * o.scale;
                    h.hides_readonly(o.x, o.z, top, radius, horizon_margin)
                });
                if behind_terrain && d >= shadow_range {
                    n_occ_t += 1;
                    continue;
                }
                let walk_split = walk_door_objs.contains(&id);
                let tint = if sel { SELECT_TINT } else { [1.0, 1.0, 1.0, 0.0] };
                let (placed_m, y) = placed_matrix(o, info, &world.height, y);
                let (placed_m, at) = joins.apply(id, info, placed_m, [o.x, y, o.z]);
                out.push(Listed { id, o, y, at, placed_m, d, size, sel, tint, seen, behind_terrain, walk_split });
            }
            (out, n_hid, n_rng, n_sml, n_fru, n_occ_t)
        }).collect();
        frustum_ms = t_f.elapsed().as_secs_f32() * 1000.0;
        let t_occ = std::time::Instant::now();
        {
            for (list, n_hid, n_rng, n_sml, n_fru, n_occ_t) in cell_results {
                cstats.hidden_manual += n_hid;
                cstats.culled_range += n_rng;
                cstats.culled_small += n_sml;
                cstats.culled_frustum += n_fru;
                cstats.occluded_terrain += n_occ_t;
                for Listed { id: obj_id, o, y, at, placed_m, d, size, sel, tint, seen, behind_terrain, walk_split } in list {
                    let info = &infos[o.model as usize];
                    let (m0, m1) = (o.model, renderer.impostor_layers.get(&o.model));
                    // Buildings with open/animating doors are drawn dynamically by `append_walk_objects`,
                    // but we still emit their interior/exterior proxies here so furniture never disappears.
                    if walk_split {
                        if seen && !behind_terrain && show_proxies && d < PROXY_RANGE {
                            if let Some(list) = app.proxies.get(&world.objects.models[m0 as usize].path, &app.db, &app.ctx) {
                                for p in list.iter() {
                                    let (axes, pat) = crate::proxies::place(&placed_m, at, p);
                                    let id = PROXY_BASE + p.model;
                                    let want = if d < 40.0 { 0 } else if d < 90.0 { 1 } else { 2 }.min(renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1)));
                                    match renderer.best_lod(id, want).filter(|_| triangles_left > 0) {
                                        Some((plod, pn)) => {
                                            triangles_left -= pn as i64;
                                            write_instance(instances.entry((id, plod)).or_default(), &axes, pat, tint);
                                            cstats.drawn_proxies += 1;
                                            let e = min_dist.entry((id, plod)).or_insert(f32::MAX);
                                            if d < *e { *e = d; }
                                            if plod != want { proxy_requests.push((p.model, want)); }
                                        }
                                        None => proxy_requests.push((p.model, want)),
                                    }
                                }
                            }
                        }
                        continue;
                    }
                    // Out of the view, it only casts its shadow into it.
                    if !seen {
                        cstats.culled_frustum += 1;
                        let last = renderer.lod_count(m0).map_or(u8::MAX, |c| c.saturating_sub(1));
                        let step = near * (size / 12.0).clamp(0.6, 3.0);
                        let want = if d < step { 0 } else { ((d / step).log2().floor() as u8).saturating_add(1) }.min(12).min(last);
                        push_shadow(m0, want, last, d, size, &placed_m, at, tint, &mut shadow_triangles, false);
                        continue;
                    }
                    // Hidden behind the terrain (already checked in parallel) or behind nearer objects.
                    let is_plant = plants.get(m0 as usize).copied().unwrap_or(false);
                    let cheap_billboard = d >= far && is_plant && m1.is_some();
                    if behind_terrain {
                        cstats.occluded_terrain += 1;
                        let last = renderer.lod_count(m0).map_or(u8::MAX, |c| c.saturating_sub(1));
                        push_shadow(m0, last, last, d, size, &placed_m, at, tint, &mut shadow_triangles, true);
                        continue;
                    }
                    if !sel && info.known && !cheap_billboard {
                        let behind_objects = depth.as_mut().is_some_and(|b| b.hides(&crate::occlusion::box_corners(info.min, info.max, &placed_m, at)));
                        if behind_objects {
                            cstats.occluded_objects += 1;
                            let last = renderer.lod_count(m0).map_or(u8::MAX, |c| c.saturating_sub(1));
                            push_shadow(m0, last, last, d, size, &placed_m, at, tint, &mut shadow_triangles, true);
                            continue;
                        }
                    }
                    // A seen building or rock hides what is behind it by its own solid shape.
                    // Only what covers a fair part of the view is worth drawing as an occluder.
                    if let (Some(buf), Some(tris)) = (depth.as_mut(), renderer.occluder(m0)) {
                        let n = tris.len() / 3;
                        if d < 600.0 && size >= 4.0 && size / d.max(1.0) > 0.04 && n <= occluder_triangles_left && !is_plant {
                            occluder_triangles_left -= n;
                            buf.draw(tris, &placed_m, at);
                            cstats.occluders += 1;
                            cstats.occluder_tris += n;
                        }
                    }
                    let last = renderer.lod_count(m0).map_or(u8::MAX, |c| c.saturating_sub(1));
                    // Each LOD of the model takes over at twice the distance of the one before it;
                    // large models keep theirs for longer. Apply ±15% hysteresis to avoid thrashing.
                    let step = near * (size / 12.0).clamp(0.6, 3.0);
                    let mut want = if d < step { 0 } else { ((d / step).log2().floor() as u8).saturating_add(1) }.min(12).min(last);
                    if let Some(&prev) = last_lod.get(&obj_id) {
                        let prev = prev.min(last);
                        if prev.saturating_add(1) == want {
                            let thresh = step * (1u32 << prev.min(12)) as f32;
                            if d < thresh * 1.15 {
                                want = prev;
                            }
                        } else if want.saturating_add(1) == prev {
                            let thresh = step * (1u32 << want.min(12)) as f32;
                            if d > thresh * 0.85 {
                                want = prev;
                            }
                        }
                    }
                    last_lod.insert(obj_id, want);
                    if size < 4.0 && d > near * 0.6 {
                        want = want.max(1).min(last);
                    }
                    let billboard = m1.filter(|_| is_plant);
                    if d < far || sel || billboard.is_none() {
                        if let Some((lod, n)) = renderer.best_lod(m0, want).filter(|_| triangles_left > 0 || (billboard.is_none() && no_billboard_left > 0)) {
                            if triangles_left > 0 {
                                triangles_left -= n as i64;
                            } else {
                                no_billboard_left -= n as i64;
                            }
                            write_instance(instances.entry((m0, lod)).or_default(), &placed_m, at, tint);
                            record_mesh(m0, lod, d, &mut cstats, &mut min_dist);
                            // What the building holds, as the game shows it close up.
                            if show_proxies && d < PROXY_RANGE {
                                if let Some(list) = app.proxies.get(&world.objects.models[m0 as usize].path, &app.db, &app.ctx) {
                                    for p in list.iter() {
                                        let (axes, pat) = crate::proxies::place(&placed_m, at, p);
                                        let id = PROXY_BASE + p.model;
                                        let pwant = if d < 40.0 { 0 } else if d < 90.0 { 1 } else { 2 }.min(renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1)));
                                        match renderer.best_lod(id, pwant).filter(|_| triangles_left > 0) {
                                            Some((plod, pn)) => {
                                                triangles_left -= pn as i64;
                                                write_instance(instances.entry((id, plod)).or_default(), &axes, pat, tint);
                                                cstats.drawn_proxies += 1;
                                                let e = min_dist.entry((id, plod)).or_insert(f32::MAX);
                                                if d < *e { *e = d; }
                                                if plod != pwant { proxy_requests.push((p.model, pwant)); }
                                            }
                                            None => proxy_requests.push((p.model, pwant)),
                                        }
                                    }
                                }
                            }
                            push_shadow(m0, want, last, d, size, &placed_m, at, tint, &mut shadow_triangles, false);
                            if lod != want {
                                push_req(m0, want, d);
                            }
                            if billboard.is_none() && m1.is_none() && is_plant {
                                push_req(m0, LOD_BILLBOARD.min(last), d);
                            }
                            continue;
                        }
                    }
                    push_req(m0, want, d);
                    if m1.is_none() {
                        push_req(m0, LOD_BILLBOARD.min(last), d);
                    }
                    // Proxy-only models (such as `Mil_Tent_Big1_5.p3d`, whose visual LOD consists
                    // solely of proxy triangles) have no direct mesh of their own: render their
                    // proxies directly instead of falling back to an orange placeholder box.
                    if let Some(list) = app.proxies.get(&world.objects.models[m0 as usize].path, &app.db, &app.ctx) {
                        if !list.is_empty() {
                            for p in list.iter() {
                                let (axes, pat) = crate::proxies::place(&placed_m, at, p);
                                let id = PROXY_BASE + p.model;
                                let pwant = if d < 40.0 { 0 } else if d < 90.0 { 1 } else { 2 }.min(renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1)));
                                match renderer.best_lod(id, pwant).filter(|_| triangles_left > 0) {
                                    Some((plod, pn)) => {
                                        triangles_left -= pn as i64;
                                        write_instance(instances.entry((id, plod)).or_default(), &axes, pat, tint);
                                        cstats.drawn_proxies += 1;
                                        let e = min_dist.entry((id, plod)).or_insert(f32::MAX);
                                        if d < *e { *e = d; }
                                        push_shadow(id, plod, plod, d, size, &axes, pat, tint, &mut shadow_triangles, false);
                                        if plod != pwant { proxy_requests.push((p.model, pwant)); }
                                    }
                                    None => proxy_requests.push((p.model, pwant)),
                                }
                            }
                            continue;
                        }
                    }
                    push_shadow(m0, want, last, d, size, &placed_m, at, tint, &mut shadow_triangles, false);
                    if let Some(layer) = m1 {
                        if let Some(fit) = app.impostor_fits.get(&m0) {
                            impostors.extend_from_slice(&[o.x, y, o.z, fit[0] * o.scale, fit[1] * o.scale, fit[2] * o.scale, *layer as f32, 0.0]);
                            cstats.drawn_impostors += 1;
                            continue;
                        }
                    }
                    // Not loaded yet, or nothing to show.
                    write_box(&mut boxes, o, y, info, if sel { SELECT_TINT } else { tints[o.model as usize] }, 0.3);
                    cstats.drawn_boxes += 1;
                }
            }
        }
        occlusion_ms = t_occ.elapsed().as_secs_f32() * 1000.0;
        horizon_kept = horizon.map(|h| (height_rev, h));
        cache.last_lod = last_lod;
    }
    // The objects of the event groups of the mission, where the events would place them.
    let mut ghost_requests: Vec<(u32, u8)> = Vec::new();
    if let Some(g) = crate::mission_ui::ghosts_of(&app.mission, app.mode) {
        let close_top = v.ortho && app.settings.top_models && v.mpp < 1.5;
        if !v.ortho || close_top {
            let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
            let max_d = app.settings.mission_draw_distance;
            for gh in &g.list {
                let d = ((gh.x - v.eye[0]).powi(2) + (gh.z - v.eye[2]).powi(2)).sqrt();
                if if v.ortho { (gh.x - v.eye[0]).abs() > half || (gh.z - v.eye[2]).abs() > half } else { d > max_d } {
                    continue;
                }
                if !v.ortho && crate::camera::box_outside(&planes, [gh.x - 15.0, hl, gh.z - 15.0], [gh.x + 15.0, hh, gh.z + 15.0]) {
                    continue;
                }
                let info = &g.infos[gh.model as usize];
                let o = Obj { x: gh.x, z: gh.z, elevation: gh.y.unwrap_or(0.0), yaw: gh.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: if gh.y.is_some() { dz_core::objects::FLAG_ABSOLUTE } else { 0 } };
                let y0 = ObjectStore::origin_y(&o, &world.height);
                let (m, y) = placed_matrix(&o, info, &world.height, y0);
                let id = MISSION_BASE + gh.model;
                let last = renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1));
                let want = if v.ortho { 0 } else if d < 80.0 { 0 } else if d < 400.0 { 1 } else { 2 }.min(last);
                match renderer.best_lod(id, want) {
                    Some((lod, _)) => {
                        write_instance(instances.entry((id, lod)).or_default(), &m, [gh.x, y, gh.z], EVENT_TINT);
                        if lod != want {
                            ghost_requests.push((gh.model, want));
                        }
                    }
                    None => ghost_requests.push((gh.model, want)),
                }
            }
        }
    }
    ghost_requests.sort_unstable();
    ghost_requests.dedup();
    // The generated roads, unturned on the ground: their points follow the terrain.
    let mut net_requests: Vec<(u32, Arc<dayz_road_tool::mesh3d::ModelMesh>, Vec<(String, Arc<dz_core::road_net::junction::Image>)>, Vec<(String, String)>, crate::models::Lies)> = Vec::new();
    if !v.ortho || (app.settings.top_models && v.mpp < 1.5) {
        let unturned = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        crate::road_net_ui::instances(&app.net, v, world, |p, at| match renderer.best_lod(p.key, 0) {
            Some((lod, _)) => {
                write_instance(instances.entry((p.key, lod)).or_default(), &unturned, at, [1.0, 1.0, 1.0, 0.0]);
                // Bridges throw shadows; roads lie flat.
                if show_shadows && p.lies == crate::models::Lies::Solid {
                    let nd = (at[0] - v.eye[0]).hypot(at[2] - v.eye[2]);
                    if nd < shadow_range + p.radius {
                        for ci in 0..3 {
                            if nd <= casc_radii[ci] * 1.6 + p.radius {
                                write_instance(shadow_cascades[ci].entry((p.key, lod)).or_default(), &unturned, at, [1.0, 1.0, 1.0, 0.0]);
                            }
                        }
                    }
                }
            }
            None => net_requests.push((p.key, p.mesh.clone(), p.textures.clone(), p.materials.clone(), p.lies)),
        });
    }
    // The signs beside them, standing on the ground as placed objects do.
    let mut sign_requests: Vec<(u32, u8)> = Vec::new();
    if !app.net.signs.is_empty() {
        let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
        let close_top = app.settings.top_models && v.mpp < 1.5;
        for (k, s) in &app.net.signs {
            let d = (s.x - v.eye[0]).hypot(s.z - v.eye[2]);
            let far = if v.ortho { !close_top || (s.x - v.eye[0]).abs() > half || (s.z - v.eye[2]).abs() > half } else { d > 1500.0 };
            let Some(info) = app.net.sign_infos.get(*k as usize).filter(|_| !far) else { continue };
            if !v.ortho && crate::camera::box_outside(&planes, [s.x - 4.0, hl, s.z - 4.0], [s.x + 4.0, hh, s.z + 4.0]) {
                continue;
            }
            let o = Obj { x: s.x, z: s.z, elevation: s.elevation, yaw: s.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
            let y0 = ObjectStore::origin_y(&o, &world.height);
            let (m, y) = placed_matrix(&o, info, &world.height, y0);
            let id = crate::road_net_ui::SIGN_BASE + k;
            let last = renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1));
            let want = if v.ortho || d < 80.0 { 0 } else if d < 400.0 { 1 } else { 2 }.min(last);
            match renderer.best_lod(id, want) {
                Some((lod, _)) => {
                    write_instance(instances.entry((id, lod)).or_default(), &m, [s.x, y, s.z], [1.0, 1.0, 1.0, 0.0]);
                    if lod != want {
                        sign_requests.push((*k, want));
                    }
                }
                None => sign_requests.push((*k, want)),
            }
        }
    }
    sign_requests.sort_unstable();
    sign_requests.dedup();
    // Ground clutter on a grid, thinned with distance like the game's clutter range.
    let mut clutter_requests: Vec<(u32, u8)> = Vec::new();
    if !v.ortho && app.show_grass && !app.clutter_models.is_empty() {
        let t_cl = std::time::Instant::now();
        let resolved = dz_core::world_preview::ResolvedMapConfig::of(&world.meta);
        let (range_f, grid_step) = match app.settings.grass_range_source {
            crate::settings::GrassRangeSource::Editor => (app.settings.grass_range.clamp(15.0, 400.0), 1.0_f32),
            crate::settings::GrassRangeSource::MapConfig => (resolved.clutter_dist, resolved.clutter_grid),
        };
        let range_m = range_f.ceil() as i32;
        let shading = if top { app.shading2 } else { app.shading3 };
        if shading.drawn() == Shading::Lit {
            let (ex, ez) = (v.eye[0].round() as i32, v.eye[2].round() as i32);
            let size = world.meta.size_m();
            let mut triangles_left: i64 = 5_000_000;
            // Colour of the satellite image under a clump, and how far it takes that colour.
            let ground = app.settings.grass_ground_color.clamp(0.0, 1.0);
            let ground_tint = |x: f32, z: f32| -> [f32; 4] {
                let Some(s) = world.satellite.as_ref().filter(|s| ground > 0.0 && s.width > 0 && s.height > 0 && !s.data.is_empty()) else { return [1.0, 1.0, 1.0, 0.0] };
                let px = ((x / size * s.width as f32) as usize).min(s.width - 1);
                let py = (((1.0 - z / size) * s.height as f32).max(0.0) as usize).min(s.height - 1);
                let i = (py * s.width + px) * 3;
                [s.data[i] as f32 / 255.0, s.data[i + 1] as f32 / 255.0, s.data[i + 2] as f32 / 255.0, -ground]
            };
            // The game keeps clutter off roads: ruled out cell by cell (1 m) with a padded grid
            // so moving up to `BARE_PAD` metres reuses the cached mask without rebuilding.
            let bare_key: BareKey = (range_m, world.objects.revision, renderer.height_rev, app.pick_meshes.len(), app.net.rev);
            let kept = cache.bare.take().filter(|(k, c, _, _)| {
                *k == bare_key && !toggled && (ex - c[0]).abs() <= BARE_PAD && (ez - c[1]).abs() <= BARE_PAD
            });
            let same_place = kept.is_some();
            let (center, side, mut blocked) = match kept {
                Some((_, c, s, b)) => (c, s as usize, b),
                None => {
                    let s = (2 * (range_m + BARE_PAD + 3) + 1) as usize;
                    ([ex, ez], s, vec![false; s * s])
                }
            };
            let (ox, oz) = (center[0] - (side as i32 / 2), center[1] - (side as i32 / 2));
            let reach = (range_m + BARE_PAD) as f32 + 40.0;
            let under_objects = app.grass_under_objects;
            let meshes = &app.pick_meshes;
            if !same_place { world.objects.for_each_in(center[0] as f32 - reach, center[1] as f32 - reach, center[0] as f32 + reach, center[1] as f32 + reach, |_, o| {
                if !world.object_visible(o) {
                    return;
                }
                let path = world.objects.model_path(o);
                let road = path.contains(r"\roads\parts\");
                if !road && (under_objects || is_plant(path) || crate::models::is_water_model(path)) {
                    return;
                }
                // The shape of the model where it meets the ground, once its geometry is in.
                let footprint = if road { None } else { meshes.get(&o.model).map(|m| &m.footprint).filter(|f| f.w > 0) };
                // A wall's bounding box can span a whole yard, while the wall itself covers next to nothing.
                if footprint.is_none() && !road && (path.contains(r"\walls\") || path.contains("fence")) {
                    return;
                }
                let info = &infos[o.model as usize];
                if !road && !info.known {
                    return;
                }
                let (sin, cos) = o.yaw.to_radians().sin_cos();
                let (cx, cz) = ((info.min[0] + info.max[0]) * 0.5 * o.scale, (info.min[2] + info.max[2]) * 0.5 * o.scale);
                let (hx, hz) = info.footprint();
                let (hx, hz) = (hx * o.scale + 0.3, hz * o.scale + 0.3);
                let (bx, bz) = (o.x + cos * cx + sin * cz, o.z - sin * cx + cos * cz);
                let r = (hx * hx + hz * hz).sqrt();
                let span = |lo: f32, hi: f32, origin: i32| ((lo.floor() as i32 - origin).max(0), (hi.ceil() as i32 - origin).min(side as i32 - 1));
                let (x0, x1) = span(bx - r, bx + r, ox);
                let (z0, z1) = span(bz - r, bz + r, oz);
                if let Some(f) = footprint {
                    // Grass goes where the model has nothing within a metre and a half of the
                    // ground: under eaves and canopies it stays, under walls and floors it does not.
                    let m = rotation(o.yaw, o.pitch, o.roll, o.scale.max(0.01));
                    let s2 = o.scale.max(0.01).powi(2);
                    let origin = ObjectStore::origin_y(o, &world.height);
                    for gz in z0..=z1 {
                        for gx in x0..=x1 {
                            let (wx, wz) = ((ox + gx) as f32 + 0.5, (oz + gz) as f32 + 0.5);
                            let rel = [wx - o.x, world.height.sample(wx, wz) - origin, wz - o.z];
                            let p = [dot(rel, m[0]) / s2, dot(rel, m[1]) / s2, dot(rel, m[2]) / s2];
                            if f.low_at(p[0], p[2]) < p[1] + 1.5 / o.scale.max(0.01) {
                                blocked[gz as usize * side + gx as usize] = true;
                            }
                        }
                    }
                    return;
                }
                for gz in z0..=z1 {
                    for gx in x0..=x1 {
                        let (dx, dz) = ((ox + gx) as f32 + 0.5 - bx, (oz + gz) as f32 + 0.5 - bz);
                        if (dx * cos - dz * sin).abs() < hx && (dx * sin + dz * cos).abs() < hz {
                            blocked[gz as usize * side + gx as usize] = true;
                        }
                    }
                }
            }); }
            // Nor does it grow on generated roads.
            let (min_wx, max_wx) = (ox as f32, (ox + side as i32) as f32);
            let (min_wz, max_wz) = (oz as f32, (oz + side as i32) as f32);
            if !same_place { app.net.for_each_ground_tri_in(min_wx, min_wz, max_wx, max_wz, |tri| {
                let (lo_x, hi_x) = (tri[0][0].min(tri[1][0]).min(tri[2][0]), tri[0][0].max(tri[1][0]).max(tri[2][0]));
                if hi_x < min_wx || lo_x > max_wx {
                    return;
                }
                let (lo_z, hi_z) = (tri[0][1].min(tri[1][1]).min(tri[2][1]), tri[0][1].max(tri[1][1]).max(tri[2][1]));
                if hi_z < min_wz || lo_z > max_wz {
                    return;
                }
                let (x0, x1) = ((lo_x.floor() as i32 - ox).max(0), (hi_x.ceil() as i32 - ox).min(side as i32 - 1));
                let (z0, z1) = ((lo_z.floor() as i32 - oz).max(0), (hi_z.ceil() as i32 - oz).min(side as i32 - 1));
                if x0 > x1 || z0 > z1 {
                    return;
                }
                let edge = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
                for gz in z0..=z1 {
                    for gx in x0..=x1 {
                        let p = [(ox + gx) as f32 + 0.5, (oz + gz) as f32 + 0.5];
                        let (a, b, c) = (edge(tri[0], tri[1], p), edge(tri[1], tri[2], p), edge(tri[2], tri[0], p));
                        if (a >= 0.0 && b >= 0.0 && c >= 0.0) || (a <= 0.0 && b <= 0.0 && c <= 0.0) {
                            blocked[gz as usize * side + gx as usize] = true;
                        }
                    }
                }
            }); }
            let on_ground_kept = |x: f32, z: f32| {
                let (gx, gz) = (x.floor() as i32 - ox, z.floor() as i32 - oz);
                gx >= 0 && gz >= 0 && (gx as usize) < side && (gz as usize) < side && blocked[gz as usize * side + gx as usize]
            };
            let g_cells = (range_f / grid_step).ceil() as i32;
            let (gex, gez) = ((v.eye[0] / grid_step).round() as i32, (v.eye[2] / grid_step).round() as i32);
            let near_band = range_f * 0.32;
            let far_span = (range_f - near_band).max(1.0);
            let fade_band = (range_f * 0.16).clamp(8.0, 25.0);
            let range_sq = range_f * range_f;
            // Frustum-cull clutter in 8x8 cell blocks (~64 cells at once) to skip ~75% of cells behind the camera.
            const BLK: i32 = 8;
            // Each strip of blocks on a core of its own: (model, LOD wanted, LOD there is, instance).
            let clutter_layers = &app.clutter_layers;
            let strips: Vec<i32> = (gez - g_cells..=gez + g_cells).step_by(BLK as usize).collect();
            let clumps: Vec<Vec<(u32, u8, Option<(u8, u32)>, [f32; 16])>> = strips.par_iter().map(|&bz| {
                let mut out = Vec::new();
                let bz_end = (bz + BLK - 1).min(gez + g_cells);
                let mut bx = gex - g_cells;
                while bx <= gex + g_cells {
                    let bx_end = (bx + BLK - 1).min(gex + g_cells);
                    let (x0, x1) = (bx as f32 * grid_step - 2.0, (bx_end + 1) as f32 * grid_step + 2.0);
                    let (z0, z1) = (bz as f32 * grid_step - 2.0, (bz_end + 1) as f32 * grid_step + 2.0);
                    if !crate::camera::box_outside(&planes, [x0, hl, z0], [x1, hh, z1]) {
                        for gz in bz..=bz_end {
                            for gx in bx..=bx_end {
                                let h = (gx as u32).wrapping_mul(73856093) ^ (gz as u32).wrapping_mul(19349663);
                                let h = h.wrapping_mul(2654435761);
                                let (wx, wz) = (
                                    (gx as f32 + ((h >> 10) & 255) as f32 / 255.0) * grid_step,
                                    (gz as f32 + ((h >> 18) & 255) as f32 / 255.0) * grid_step,
                                );
                                let d2 = (wx - v.eye[0]).powi(2) + (wz - v.eye[2]).powi(2);
                                if d2 > range_sq {
                                    continue;
                                }
                                let d = d2.sqrt();
                                let keep = if d < near_band { 1.0 } else { (1.0 - (d - near_band) / far_span).max(0.12) };
                                if (h & 1023) as f32 / 1023.0 > keep {
                                    continue;
                                }
                                if wx < 0.0 || wz < 0.0 || wx >= size || wz >= size || on_ground_kept(wx, wz) {
                                    continue;
                                }
                                if world.is_hole(wx, wz) {
                                    continue;
                                }
                                let r = h.rotate_left(11).wrapping_mul(40503);
                                let pick = (r & 0xFFFF) as f32 / 65535.0;
                                let Some(list) = clutter_layers.get(world.mask.sample(wx, wz, size) as usize) else { continue };
                                let Some(&(model, _, a, b)) = list.iter().find(|e| pick < e.1) else { continue };
                                let y = world.height.sample(wx, wz);
                                if y < world.meta.sea_level || crate::camera::box_outside(&planes, [wx - 2.0, y - 2.0, wz - 2.0], [wx + 2.0, y + 3.0, wz + 2.0]) {
                                    continue;
                                }
                                let id = CLUTTER_BASE + model;
                                let want = if d < 25.0 { LOD_NEAR } else { LOD_FAR }.min(renderer.lod_count(id).map_or(u8::MAX, |c| c.saturating_sub(1)));
                                let k = ((r >> 16) & 1023) as f32 / 1023.0;
                                // Shrinks toward the edge of the range so grass does not pop in.
                                let fade = ((range_f - d) / fade_band).clamp(0.0, 1.0);
                                let yaw = ((r >> 5) & 511) as f32 * 0.7045;
                                out.push((model, want, renderer.best_lod(id, want), instance(&rotation(yaw, 0.0, 0.0, (a + (b - a) * k) * fade), [wx, y, wz], ground_tint(wx, wz))));
                            }
                        }
                    }
                    bx += BLK;
                }
                out
            }).collect();
            for (model, want, there, clump) in clumps.into_iter().flatten() {
                let Some((lod, n)) = there.filter(|_| triangles_left > 0) else {
                    clutter_requests.push((model, want));
                    continue;
                };
                if lod != want {
                    clutter_requests.push((model, want));
                }
                triangles_left -= n as i64;
                instances.entry((CLUTTER_BASE + model, lod)).or_default().extend_from_slice(&clump);
                cstats.drawn_clutter += 1;
            }
            cache.bare = Some((bare_key, center, side as i32, blocked));
        }
        clutter_ms = t_cl.elapsed().as_secs_f32() * 1000.0;
    }
    let t_pack = std::time::Instant::now();
    clutter_requests.sort_unstable();
    clutter_requests.dedup();
    let mut flat = Vec::with_capacity(instances.values().map(|v| v.len()).sum());
    let mut groups = Vec::with_capacity(instances.len());
    // Markings over the generated roads come after them; otherwise sort front-to-back by each
    // group's nearest instance distance to maximize hardware Early-Z rejection on the GPU.
    let mut ordered: Vec<_> = instances.into_iter().collect();
    ordered.sort_by_key(|(k, _)| {
        let over = app.net.over_roads.contains(&k.0);
        let d_bucket = (min_dist.get(k).copied().unwrap_or(10_000.0) * 4.0) as u32;
        (over, d_bucket)
    });
    for (k, list) in ordered {
        groups.push((k, (flat.len() / 16) as u32, (list.len() / 16) as u32));
        flat.extend_from_slice(&list);
    }
    // Keeps first-come order, which is nearest first, so close models load first.
    let mut requested = std::collections::HashSet::new();
    requests.retain(|r| requested.insert(*r));
    let mut shadow_flat: [Arc<Vec<f32>>; 3] = Default::default();
    let mut shadow_groups: [Arc<Vec<((u32, u8), u32, u32)>>; 3] = Default::default();
    for (ci, map) in shadow_cascades.into_iter().enumerate() {
        let mut sflat = Vec::with_capacity(map.values().map(|v| v.len()).sum());
        let mut sgroups = Vec::with_capacity(map.len());
        for (k, list) in map {
            sgroups.push((k, (sflat.len() / 16) as u32, (list.len() / 16) as u32));
            sflat.extend_from_slice(&list);
        }
        shadow_flat[ci] = Arc::new(sflat);
        shadow_groups[ci] = Arc::new(sgroups);
    }
    cache.occluded = cstats.occluded_terrain + cstats.occluded_objects;
    cache.occluders = cstats.occluders;
    cache.culling = cstats;
    if let Some(h) = horizon_kept {
        cache.horizon = Some(h);
    }
    let draw = ObjectDraw {
        instances: Arc::new(flat),
        groups: Arc::new(groups),
        boxes: Arc::new(boxes),
        impostors: Arc::new(impostors),
        shadow_cascades: shadow_flat,
        shadow_cascade_groups: shadow_groups,
        ..Default::default()
    };
    cache.draw = draw.clone();
    let pack_ms = t_pack.elapsed().as_secs_f32() * 1000.0;
    cache.timings = PrepareTimings {
        total_ms: t_start.elapsed().as_secs_f32() * 1000.0,
        frustum_ms,
        occlusion_ms,
        clutter_ms,
        pack_ms,
    };
    let to_load: Vec<(u32, u8, f32, String)> = requests
        .into_iter()
        .map(|(m, l)| {
            let d = req_dist.get(&(m, l)).copied().unwrap_or(1000.0);
            (m, l, d, world.objects.models[m as usize].path.clone())
        })
        .collect();
    for (m, l, d, path) in to_load {
        app.loader.request_at((m, l), &path, d);
    }
    for (key, mesh, textures, materials, lies) in net_requests {
        app.loader.request_mesh((key, 0), mesh, textures, materials, lies);
    }
    for (k, l) in sign_requests {
        if let Some(path) = app.net.sign_models.get(k as usize).cloned() {
            app.loader.request((crate::road_net_ui::SIGN_BASE + k, l), &path);
        }
    }
    for (m, l) in ghost_requests {
        if let Some(path) = app.mission.ghosts.models.get(m as usize).cloned() {
            app.loader.request((MISSION_BASE + m, l), &path);
        }
    }
    let mut seen = std::collections::HashSet::new();
    proxy_requests.retain(|r| seen.insert(*r));
    for (m, l) in proxy_requests {
        if let Some(path) = app.proxies.models.get(m as usize).cloned() {
            app.loader.request((PROXY_BASE + m, l), &path);
        }
    }
    for (m, l) in clutter_requests {
        let path = app.clutter_models[m as usize].clone();
        app.loader.request((CLUTTER_BASE + m, l), &path);
    }
    draw
}

fn begin_paint_or_sculpt(app: &mut App, p: V3, invert: bool, smooth: bool) {
    if app.mode == Mode::Paint {
        app.ensure_mod_layers();
    }
    let Some(doc) = &mut app.doc else { return };
    match app.mode {
        Mode::Paint => {
            if app.paint.into_modifier {
                use dz_core::maskmod::MaskKind;
                let before = doc.world.mask_mods.modifiers.clone();
                let target = app.paint.target.filter(|id| doc.world.mask_mods.modifiers.iter().any(|m| m.id == *id && m.kind == MaskKind::Strokes && m.enabled));
                if invert {
                    // Erasing takes from the modifier the strokes go into.
                    match target {
                        Some(id) => app.mask_mod_stroke = Some(crate::app::MaskModStroke { id, before, erase: true }),
                        None => app.warn(t("Choose the modifier to erase from in the outliner")),
                    }
                    return;
                }
                let id = target.unwrap_or_else(|| {
                    let n = doc.world.mask_mods.modifiers.iter().filter(|m| m.kind == MaskKind::Strokes).count() + 1;
                    doc.world.mask_mods.add(MaskKind::Strokes, tf("Surface strokes {0}", &[&n.to_string()]))
                });
                app.paint.target = Some(id);
                app.mask_mod_stroke = Some(crate::app::MaskModStroke { id, before, erase: false });
            }
            let Some(size) = app.doc.as_ref().map(|d| (d.world.mask.width, d.world.mask.height)) else { return };
            let conditions = app.paint.conditions.clone();
            let ground = crate::brush_ground::mask(app, &conditions, size.0, size.1);
            let Some(doc) = &mut app.doc else { return };
            let guard = dz_core::mask_limit::TileGuard::new(&doc.world);
            let stamp = crate::brushes::stamp(&app.brushes, &app.paint.picture);
            let spray = if app.paint.spray { app.paint.spray_density } else { 0.0 };
            app.mask_stroke = Some(MaskStroke { shape: app.paint.shape, only_on: app.paint.only_on.map(|l| l as u8), ground, guard: Some(guard), stamp, spray, ..Default::default() });
        }
        Mode::Landscape if doc.world.meta.game_map.is_none() => {
            let brush = Brush { radius: app.sculpt.radius, falloff: app.sculpt.falloff, strength: app.sculpt.strength };
            let tool = if smooth {
                SculptTool::Smooth
            } else if invert && app.sculpt.tool == SculptTool::Raise {
                SculptTool::Lower
            } else if invert && app.sculpt.tool == SculptTool::Lower {
                SculptTool::Raise
            } else {
                app.sculpt.tool
            };
            let Some(height) = (tool != SculptTool::SetHeight).then_some(0.0).or(app.sculpt.height) else {
                app.warn(t("Copy a height first: right click or Alt+click the terrain."));
                return;
            };
            let mut stroke = SculptStroke::begin(tool, brush, &doc.world, p[0], p[2]);
            if tool == SculptTool::SetHeight { stroke.target = height; }
            (stroke.erosion.erode, stroke.erosion.deposit, stroke.talus) = (app.sculpt.erode, app.sculpt.deposit, app.sculpt.talus);
            stroke.shape = app.sculpt.shape; stroke.edge_noise = app.sculpt.noise;
            stroke.stamp = crate::brushes::resolve_stamp(&app.brushes, &app.stamps, &app.sculpt.picture);
            stroke.spray = if app.sculpt.spray { app.sculpt.spray_density } else { 0.0 };
            app.stroke = Some(stroke);
        }
        _ => {}
    }
}

/// Lays the surface brush at (x, z), as the stroke in progress says. True while there is one.
fn paint_dab(app: &mut App, x: f32, z: f32, dt: f32) -> bool {
    let into = app.mask_mod_stroke.as_ref().map(|m| (m.id, m.erase));
    if let Some((id, true)) = into {
        let d = app.doc.as_mut().unwrap();
        let size = d.world.meta.size_m();
        let r = MaskStroke::dab_area(&d.world.mask, size, x, z, app.paint.radius).and_then(|(_, c, rp)| d.world.mask_erase_into(id, c, rp));
        if let Some(r) = r {
            app.mask_recomposed(r);
        }
        return true;
    } else if let Some(mut s) = app.mask_stroke.take() {
        s.dt = dt;
        let d = app.doc.as_mut().unwrap();
        let size = d.world.meta.size_m();
        // Into a modifier: the mask of the dab's area as it was, to see what changed.
        let area = into.and_then(|_| MaskStroke::dab_area(&d.world.mask, size, x, z, app.paint.radius)).map(|(a, _, _)| {
            let w = d.world.mask.width;
            let before: Vec<u8> = (a.y0..=a.y1).flat_map(|y| d.world.mask.data[y * w + a.x0..=y * w + a.x1].iter().copied()).collect();
            (a, before)
        });
        s.read_ground(&d.world, x, z, app.paint.radius);
        let r = s.apply(&mut d.world.mask, size, x, z, app.paint.radius, app.paint.layer as u8, app.paint.scatter);
        app.mask_stroke = Some(s);
        match (into, area, r) {
            (Some((id, _)), Some((a, before)), Some(_)) => {
                if let Some(r) = d.world.mask_paint_into(id, a, &before) {
                    app.mask_recomposed(r);
                }
            }
            (_, _, Some(r)) => app.mask_changed(r),
            _ => {}
        }
        return true;
    }
    false
}

fn finish_strokes(app: &mut App) {
    if let (Some(s), Some(doc)) = (app.stroke.take(), app.doc.as_mut()) {
        if let Some(c) = s.finish() {
            doc.history.push(t("Sculpt terrain"), c);
        }
    }
    let into = app.mask_mod_stroke.take();
    if let (Some(s), Some(doc)) = (app.mask_stroke.take(), app.doc.as_mut()) {
        // Nothing was painted: no step to undo, and no new modifier left empty.
        if !s.painted {
            if let Some(m) = into {
                doc.world.mask_mods.modifiers = m.before;
            }
            if s.ground.is_some() && !s.met {
                crate::brush_ground::warn_nothing(app);
            }
            return;
        }
        // A stroke into a modifier is undone by the modifiers as they were.
        let change = match &into {
            Some(m) => Some(Change::MaskMods(m.before.clone())),
            None => s.finish(),
        };
        if let Some(c) = change {
            doc.history.push(t("Paint surface"), c);
        }
    } else if let (Some(m), Some(doc)) = (into, app.doc.as_mut()) {
        if m.before != doc.world.mask_mods.modifiers {
            doc.history.push(t("Erase surface strokes"), Change::MaskMods(m.before));
        }
    }
}

/// Adds the terrain cells under the brush to the holes, or takes them away.
fn paint_holes(app: &mut App, x: f32, z: f32, erase: bool) {
    let radius = app.hole_radius;
    let Some(doc) = &mut app.doc else { return };
    let world = &mut doc.world;
    if app.hole_before.is_none() {
        app.hole_before = Some(world.holes.clone());
    }
    let cell = world.height.cell;
    let (cols, rows) = (world.height.cols as i64 - 1, world.height.rows as i64 - 1);
    let span = |a: f32, limit: i64| (((a - radius) / cell).floor() as i64).clamp(0, limit)..=(((a + radius) / cell).floor() as i64).clamp(0, limit - 1).max(0);
    let mut changed = false;
    for j in span(z, rows) {
        for i in span(x, cols) {
            let tile = [i as u32, j as u32];
            changed |= if erase { world.holes.remove(&tile) } else { world.holes.insert(tile) };
        }
    }
    if changed {
        world.holes_rev += 1;
    }
}

/// The part of the brush circle at (x, z) that no earlier dab of the stroke painted, as spots
/// spread evenly over it in random order; with its area in m² and the centres of the dabs near.
/// None while the brush has not moved on far enough for a new dab, so holding still adds nothing.
pub(crate) fn brush_spots(app: &mut App, x: f32, z: f32, radius: f32) -> Option<(Vec<[f32; 2]>, f32, Vec<[f32; 2]>)> {
    let step = (radius * 0.25).max(0.5);
    if app.place_zone.last().is_some_and(|l| (l[0] - x).hypot(l[1] - z) < step) {
        return None;
    }
    let near: Vec<[f32; 2]> = app.place_zone.iter().copied().filter(|c| (c[0] - x).hypot(c[1] - z) < radius * 2.0).collect();
    app.place_zone.push([x, z]);
    app.place_counter = app.place_counter.wrapping_add(1);
    let mut seed = app.place_counter.wrapping_mul(2654435761) ^ x.to_bits() ^ z.to_bits().rotate_left(7) | 1;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let area = std::f32::consts::PI * radius * radius;
    let samples = (area * 2.0).clamp(128.0, 6000.0) as usize;
    let mut spots = Vec::new();
    for _ in 0..samples {
        let (angle, distance) = (next() * std::f32::consts::TAU, next().sqrt() * radius);
        let p = [x + angle.cos() * distance, z + angle.sin() * distance];
        if near.iter().all(|c| (c[0] - p[0]).powi(2) + (c[1] - p[1]).powi(2) >= radius * radius) {
            spots.push(p);
        }
    }
    if spots.is_empty() {
        return None;
    }
    let fresh = area * spots.len() as f32 / samples as f32;
    Some((spots, fresh, near))
}

/// Objects of some size standing near the circle at (x, z), to keep a brush out of them.
pub(crate) fn solid_objects(app: &App, x: f32, z: f32, radius: f32) -> Vec<(Obj, dz_core::model_info::ModelInfo)> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let mut found = Vec::new();
    doc.world.objects.for_each_in(x - radius - 40.0, z - radius - 40.0, x + radius + 40.0, z + radius + 40.0, |_, o| {
        let info = app.db.get(doc.world.objects.model_path(o));
        let (hx, hz) = info.footprint();
        if info.known && hx >= 0.6 && hz >= 0.6 {
            found.push((*o, info));
        }
    });
    found
}

/// One step of the placement brush: fills the circle up to the spacing, or empties it. The
/// Forest tab has a brush of its own.
fn brush_objects(app: &mut App, x: f32, z: f32, erase: bool) {
    if app.mode == Mode::Forest {
        crate::forest_tool::dab(app, x, z, erase);
        return;
    }
    let (radius, spacing) = (app.place.brush_radius, app.place.brush_spacing.max(0.3));
    if erase {
        let Some(doc) = &mut app.doc else { return };
        let mut found = Vec::new();
        let world = &doc.world;
        world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
            if world.object_interactive(o) && (o.x - x).powi(2) + (o.z - z).powi(2) <= radius * radius {
                found.push(id);
            }
        });
        for id in found {
            if let Some(o) = doc.world.objects.remove(id) {
                app.place_stroke.push((id, Some(o), None));
            }
        }
        return;
    }
    let Some((spots, fresh, _)) = brush_spots(app, x, z, radius) else { return };
    // How many the new part of the zone is owed; without a density, as many as fit.
    let mut want = usize::MAX;
    if app.place.brush_density > 0.0 {
        let owed = app.place.brush_density * fresh / 100.0 + app.place_carry;
        want = owed.floor() as usize;
        app.place_carry = owed - want as f32;
    }
    // Objects of some size that stand about: spots under them are left alone when asked.
    let solid = if app.place.brush_avoid { solid_objects(app, x, z, radius) } else { Vec::new() };
    let max_slope = app.place.brush_max_slope;
    let saved = (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max);
    let mut placed = 0usize;
    for [px, pz] in spots {
        if placed >= want {
            break;
        }
        let Some(doc) = &app.doc else { return };
        // Ground too steep is left out, as the forest generator leaves it.
        if max_slope < 90.0 && doc.world.height.slope(px, pz) > max_slope {
            continue;
        }
        let mut crowded = solid.iter().any(|(o, info)| dz_core::check::contains(o, info, [px, pz], 0.3));
        doc.world.objects.for_each_in(px - spacing, pz - spacing, px + spacing, pz + spacing, |_, o| {
            crowded |= (o.x - px).powi(2) + (o.z - pz).powi(2) < spacing * spacing;
        });
        if crowded {
            continue;
        }
        app.place_counter = app.place_counter.wrapping_add(1);
        let h = app.place_counter.wrapping_mul(2654435761);
        let model = match app.place.preset {
            Some(id) => match crate::library_ui::pick_from_preset(app, id, h) {
                Some((m, s)) => {
                    (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = s;
                    m
                }
                None => return,
            },
            None => match pool_model(app, h) {
                Some(m) => m,
                None => {
                    app.warn(t("Choose a model in the Content Browser first"));
                    return;
                }
            },
        };
        if let Some(object) = insert_placed(app, &model, px, pz) {
            app.place_stroke.push((object.0, None, Some(object.1)));
            placed += 1;
        }
        (app.place.random_yaw, app.place.align, app.place.scale_min, app.place.scale_max) = saved;
    }
}

fn finish_place_stroke(app: &mut App) {
    if app.mode == Mode::Forest {
        crate::forest_tool::finish(app);
        return;
    }
    // The next stroke paints a zone of its own.
    app.place_zone.clear();
    app.place_carry = 0.0;
    finish_object_stroke(app, t("Place object"));
}

/// Puts the objects added or taken away by a brush stroke into the history as one step.
fn finish_object_stroke(app: &mut App, label: String) {
    let e = &mut app.place.eraser;
    e.seen.clear();
    (e.model, e.owned) = (None, None);
    if app.place_stroke.is_empty() {
        return;
    }
    let change = std::mem::take(&mut app.place_stroke);
    if let Some(doc) = &mut app.doc {
        doc.history.push(label, Change::Objects(change));
        doc.dirty.objects = true;
    }
}

/// One step of the object eraser on a map of the game, at (x, z): hides the objects of the game
/// under the brush on the server (`hide`), or shows hidden ones again. Only objects of layers in
/// sight are taken, so showing them again needs the layer of hidden objects turned on. The
/// share and the model of the eraser apply as when it takes objects away.
fn hide_game_objects_under(app: &mut App, x: f32, z: f32, start: bool, hide: bool) {
    let Some(doc) = &mut app.doc else { return };
    let e = &mut app.place.eraser;
    // One stroke does one thing: the key held when it began decides.
    if start || e.game_stroke.is_none() {
        e.game_stroke = Some(hide);
    }
    let hide = e.game_stroke.unwrap_or(hide);
    let radius = e.radius;
    let world = &doc.world;
    let mut near = Vec::new();
    world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
        let d = (o.x - x).powi(2) + (o.z - z).powi(2);
        let fits = world.object_layer(o).is_some_and(|l| l.game && !l.deleted && l.visible && l.hidden != hide);
        if d <= radius * radius && fits && !app.hidden_objects.contains(&id) {
            near.push((d, id, o.model));
        }
    });
    if e.same_model && e.model.is_none() {
        e.model = near.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.2);
    }
    let mut picked = Vec::new();
    for (_, id, model) in near {
        if !e.seen.insert(id) || (e.same_model && e.model != Some(model)) {
            continue;
        }
        let roll = (id.wrapping_mul(2654435761) ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b) >> 8;
        if (roll as f32 / (1u32 << 24) as f32) < e.share {
            picked.push(id);
        }
    }
    if !picked.is_empty() {
        let change = dz_core::game_map::set_hidden(&mut doc.world, &picked, hide);
        app.place_stroke.extend(change);
    }
}

/// One step of the object eraser at (x, z). `start` is the first step of a stroke: the
/// objects of roads and generators and, when asked, the model to take away are found then.
fn erase_objects(app: &mut App, x: f32, z: f32, start: bool) {
    let Some(doc) = &mut app.doc else { return };
    let e = &mut app.place.eraser;
    let radius = e.radius;
    if start || (e.keep_owned && e.owned.is_none()) {
        e.owned = e.keep_owned.then(|| {
            let w = &doc.world;
            w.generators.iter().flat_map(|g| g.objects.iter()).chain(w.routes.iter().flat_map(|r| r.objects.iter())).copied().collect()
        });
    }
    let world = &doc.world;
    let mut near = Vec::new();
    world.objects.for_each_in(x - radius, z - radius, x + radius, z + radius, |id, o| {
        let d = (o.x - x).powi(2) + (o.z - z).powi(2);
        if d <= radius * radius && world.object_interactive(o) && !app.hidden_objects.contains(&id) && e.owned.as_ref().is_none_or(|s| !s.contains(&id)) {
            near.push((d, id, o.model));
        }
    });
    if e.same_model && e.model.is_none() {
        // The model nearest the middle of the brush is the one the stroke takes away.
        e.model = near.iter().min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.2);
    }
    let mut gone = Vec::new();
    for (_, id, model) in near {
        if !e.seen.insert(id) || (e.same_model && e.model != Some(model)) {
            continue;
        }
        // Each object is weighed once, by a number of its own, so a stroke thins out evenly.
        let roll = (id.wrapping_mul(2654435761) ^ 0x9e37_79b9).wrapping_mul(0x85eb_ca6b) >> 8;
        if (roll as f32 / (1u32 << 24) as f32) < e.share {
            gone.push(id);
        }
    }
    for id in gone {
        app.selection.remove(&id);
        if let Some(o) = doc.world.objects.remove(id) {
            app.place_stroke.push((id, Some(o), None));
        }
    }
}

/// Adds an object with the placement options in force. When `surface_y` is given, places the
/// object's base on that world height (for example a roof, floor or deck).
pub(crate) fn insert_placed_at(app: &mut App, model: &str, x: f32, z: f32, surface_y: Option<f32>) -> Option<(u32, Obj)> {
    let seed = (x.to_bits() ^ z.to_bits().rotate_left(13)).wrapping_mul(2654435761);
    let (yaw, scale) = pose(app, seed, app.place.random_yaw, app.place.scale_min, app.place.scale_max);
    insert_posed(app, model, x, z, surface_y, yaw, scale, app.place.align)
}

/// The turn and size an object placed with `seed` gets: a random turn unless the object was
/// turned by hand, and a size in the range.
pub(crate) fn pose(app: &App, seed: u32, random: bool, smin: f32, smax: f32) -> (f32, f32) {
    let mut yaw = if random && !app.place.turned { (seed >> 7) as f32 / (u32::MAX >> 7) as f32 * 360.0 } else { app.place.yaw };
    // With the snap key held the turn goes by whole angle steps.
    if app.settings.keys.held(Hold::AngleSnap, app.modifiers_now) {
        let step = app.settings.angle_step.max(0.1);
        yaw = ((yaw / step).round() * step).rem_euclid(360.0);
    }
    let k = ((seed >> 3) & 1023) as f32 / 1023.0;
    (yaw, smin + (smax - smin) * k)
}

/// Adds an object turned and sized as given, on the target layer.
pub(crate) fn insert_posed(app: &mut App, model: &str, x: f32, z: f32, surface_y: Option<f32>, yaw: f32, scale: f32, align: bool) -> Option<(u32, Obj)> {
    let info = app.db.get(model);
    let doc = app.doc.as_mut()?;
    let layer = doc.world.target_layer();
    if !doc.world.layer_interactive(layer) {
        let w = crate::app::layer_warning(&doc.world, layer);
        app.warn(w);
        return None;
    }
    let model_id = doc.world.objects.intern(model);
    let mut o = posed_object(&doc.world.height, &info, x, z, surface_y, yaw, scale, align);
    o.model = model_id;
    o.set_layer(layer);
    Some((doc.world.objects.insert(o), o))
}

/// An object of a model at (x, z) turned and sized as given, resting on the ground or on
/// `surface_y`; its model is left 0.
pub(crate) fn posed_object(height: &dz_core::terrain::Heightmap, info: &dz_core::model_info::ModelInfo, x: f32, z: f32, surface_y: Option<f32>, yaw: f32, scale: f32, align: bool) -> Obj {
    // Models with a placement property are fitted to the ground by the game; tilting them too
    // would make them lean. When snapping onto another object, keep the object level.
    let (pitch, roll) = if surface_y.is_none() && align && !info.placement.skews() { gen::slope_angles(height, x, z, yaw) } else { (0.0, 0.0) };
    // The model rests on its land contact points (or its bounding-box bottom on another object).
    let base_elev = if info.contact_count > 0 {
        -info.contact_y * scale
    } else if surface_y.is_some() && info.known {
        -info.min[1] * scale
    } else {
        0.0
    };
    let elevation = match surface_y {
        Some(sy) => (sy - height.sample(x, z)) + base_elev,
        None => base_elev,
    };
    Obj { x, z, elevation, yaw, pitch, roll, scale, model: 0, flags: 0 }
}

/// Adds an object with the placement options in force.
pub(crate) fn insert_placed(app: &mut App, model: &str, x: f32, z: f32) -> Option<(u32, Obj)> {
    insert_placed_at(app, model, x, z, None)
}

/// The model to place: one of the models selected together in the browser, or the chosen one.
fn pool_model(app: &App, seed: u32) -> Option<String> {
    let model = app.place.model.clone()?;
    let pool = &app.place.pool;
    if pool.len() > 1 && pool.contains(&model) {
        return Some(pool[(seed >> 8) as usize % pool.len()].clone());
    }
    Some(model)
}

pub fn place_model(app: &mut App, model: &str, x: f32, z: f32) {
    place_model_at(app, model, x, z, None);
}

pub fn place_model_at(app: &mut App, model: &str, x: f32, z: f32, surface_y: Option<f32>) {
    let (auto_pad, falloff) = (app.place.auto_pad, app.place.pad_falloff);
    let Some((id, o)) = insert_placed_at(app, model, x, z, surface_y) else { return };
    let Some(doc) = &mut app.doc else { return };
    doc.history.push(t("Place object"), Change::Objects(vec![(id, None, Some(o))]));
    doc.dirty.objects = true;
    if auto_pad && surface_y.is_none() {
        app.add_pads(&[id], falloff);
    }
}

fn finish_line(app: &mut App) {
    if crate::road_net_ui::active(app) {
        crate::road_net_ui::finish(app);
        return;
    }
    let points = std::mem::take(&mut app.line.points);
    if points.len() < 2 {
        return;
    }
    let (action, family, grade, model, spacing) = (app.line.action, app.line.family.clone(), app.line.grade, app.line.fence_model.clone(), app.line.fence_spacing);
    let Some(doc) = &app.doc else { return };
    match action {
        LineAction::Plain => {
            app.shape.tool = ShapeTool::Polyline;
            app.shape.points = points;
            app.finish_shape();
            app.shape.tool = ShapeTool::Edit;
        }
        LineAction::Fence => {
            if model.is_empty() {
                app.warn(t("Choose a model for the line first"));
                return;
            }
            let mut lite = doc.world.lite();
            let rule = gen::LineRule { model, spacing, offset: 0.0, jitter: 0.0, yaw_offset: 0.0, follow_slope: false };
            app.spawn(t("Placing objects along the line"), move |_| {
                let objects = gen::along_line(&mut lite, &points, &rule, 1);
                let models: Vec<String> = lite.objects.models.iter().map(|m| m.path.clone()).collect();
                Ok(Box::new(move |a: &mut App| {
                    a.merge_generated(&t("Objects along a line"), models, objects);
                }) as Finish)
            });
        }
        LineAction::Edit => {}
        LineAction::Road => {
            let settings = if dayz_road_tool::rails::is_track_family(&family) { app.line.rail_routing.clone() } else { app.line.routing.clone() };
            let (family, settings) = if app.line.motorway { (app.line.motorway_family.clone(), app.line.motorway_routing.clone()) } else { (family, settings) };
            // A live road is built as it was shown, along the clicked line.
            let terrain_route = app.line.route && app.line.draw == RoadDraw::Points;
            // Drawn live with pieces kept, it is built as shown: kept pieces and the new stretch.
            let kept = if app.line.draw == RoadDraw::Live { crate::road_draw::kept_road(app, &points) } else { None };
            app.live.shown = None;
            app.live.kept.clear();
            app.live.marks.clear();
            let mut req = app.route_request(family, points, terrain_route, settings);
            if app.line.motorway {
                let width = dz_core::road_net::RoadStyle::builtin(&req.family).width;
                req.motorway = Some(app.line.motorway_make.motorway(0, width));
                app.start_route(req, None, None, grade);
                return;
            }
            match kept {
                Some(Ok(parts)) => req.laid = parts,
                Some(Err(e)) => {
                    app.warn(format!("{}: {e:#}", t("The road cannot reach this point")));
                    app.line.points = req.points;
                    return;
                }
                None => {}
            }
            // Drawn from next to a free arm of a crossroad, the road starts there.
            if req.laid.is_empty() { crate::crossroads::snap(app, &mut req); }
            // The route remembers this; its modifier is made when the models are in place.
            app.start_route(req, None, None, grade);
        }
    }
}

fn selection_pivot(app: &App) -> Option<V3> {
    let doc = app.doc.as_ref()?;
    let at = |id: &u32| -> Option<V3> {
        let o = doc.world.objects.get(*id)?;
        Some([o.x, ObjectStore::origin_y(o, &doc.world.height), o.z])
    };
    match app.settings.pivot_mode {
        crate::settings::PivotMode::First => app.selection.iter().next().and_then(at),
        crate::settings::PivotMode::Bounds => {
            let (mut lo, mut hi, mut n) = ([f32::MAX; 3], [f32::MIN; 3], 0);
            for id in app.selection.iter().take(2000) {
                let p = at(id)?;
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
                n += 1;
            }
            (n > 0).then(|| mul(add(lo, hi), 0.5))
        }
        crate::settings::PivotMode::Middle => {
            let (mut s, mut n) = ([0.0f32; 3], 0.0);
            for id in app.selection.iter().take(2000) {
                s = add(s, at(id)?);
                n += 1.0;
            }
            (n > 0.0).then(|| mul(s, 1.0 / n))
        }
    }
}

/// The axes the gizmo moves and turns along: those of the world, or of the first selected
/// object when local axes are chosen.
fn gizmo_axes(app: &App) -> [V3; 3] {
    let world = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    if !app.gizmo_local {
        return world;
    }
    let Some(o) = app.selection.iter().next().and_then(|id| app.doc.as_ref()?.world.objects.get(*id)) else { return world };
    let m = rotation(o.yaw, o.pitch, o.roll, 1.0);
    [norm(m[0]), norm(m[1]), norm(m[2])]
}

/// Points of the ring the gizmo turns about `axis` with, and the two axes it spans.
fn ring_points(p: V3, axes: &[V3; 3], axis: usize, radius: f32) -> Vec<V3> {
    let (u, w) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
    (0..=48).map(|k| {
        let a = k as f32 / 48.0 * std::f32::consts::TAU;
        add(p, add(mul(u, a.cos() * radius), mul(w, a.sin() * radius)))
    }).collect()
}

/// Turns `v` about the unit `axis` by `angle` radians, by the right hand.
/// The orientation of `o` turned by `angle` radians about `axis`: (yaw, pitch, roll).
fn turned(o: &Obj, axis: V3, angle: f32) -> (f32, f32, f32) {
    let m = rotation(o.yaw, o.pitch, o.roll, 1.0);
    let rows = [turn(m[0], axis, angle), turn(m[1], axis, angle), turn(m[2], axis, angle)];
    let (yaw, pitch, roll, _) = dz_core::objects::angles(&rows);
    (yaw, pitch, roll)
}

/// The orientation of object `b`, as it was before a drag, moved to `at` and turned by
/// `dyaw` degrees while stuck to the ground. One lying level or as the ground slopes takes
/// the slope where it now stands; one turned by hand keeps its own tilt, changed only as
/// much as the ground's slope changes between the two places, so a rock rolled onto its side
/// stays on its side.
fn stick_to_ground(height: &dz_core::terrain::Heightmap, b: &Obj, at: [f32; 2], dyaw: f32) -> (f32, f32, f32) {
    let yaw = b.yaw + dyaw;
    let (sp, sr) = gen::slope_angles(height, b.x, b.z, b.yaw);
    let follows = |p: f32, r: f32| (b.pitch - p).abs() < 1.0 && (b.roll - r).abs() < 1.0;
    if follows(0.0, 0.0) || follows(sp, sr) {
        let (p, r) = gen::slope_angles(height, at[0], at[1], yaw);
        return (yaw, p, r);
    }
    let (n0, n1) = (height.normal(b.x, b.z), height.normal(at[0], at[1]));
    let mut o = *b;
    // A turn goes about the ground's own up, so the tilt turns with the object.
    if dyaw != 0.0 {
        (o.yaw, o.pitch, o.roll) = turned(&o, n0, dyaw.to_radians());
    }
    let axis = crate::camera::cross(n0, n1);
    let (sin, cos) = (dot(axis, axis).sqrt(), dot(n0, n1));
    if sin > 1e-5 {
        (o.yaw, o.pitch, o.roll) = turned(&o, mul(axis, 1.0 / sin), sin.atan2(cos));
    }
    (o.yaw, o.pitch, o.roll)
}

fn turn(v: V3, axis: V3, angle: f32) -> V3 {
    let (s, c) = angle.sin_cos();
    let cr = crate::camera::cross(axis, v);
    add(add(mul(v, c), mul(cr, s)), mul(axis, dot(axis, v) * (1.0 - c)))
}

/// Turns objects from where they were (`before`) by `angle` about `axis` through `pivot`, as
/// one: each about the axis, several about their common middle. Returns the terrain that
/// attached modifiers changed.
fn turn_objects(world: &mut dz_core::world::World, before: &[(u32, Obj)], pivot: V3, axis: V3, angle: f32) -> Option<dz_core::terrain::Rect> {
    let mut area: Option<dz_core::terrain::Rect> = None;
    let mut updates = Vec::new();
    for (id, b) in before {
        let mut o = *b;
        let m = rotation(b.yaw, b.pitch, b.roll, 1.0);
        let rows = [turn(m[0], axis, angle), turn(m[1], axis, angle), turn(m[2], axis, angle)];
        let (yaw, pitch, roll, _) = dz_core::objects::angles(&rows);
        (o.yaw, o.pitch, o.roll) = (yaw, pitch, roll);
        // Several objects turn about their common middle.
        let rel = [b.x - pivot[0], ObjectStore::origin_y(b, &world.height) - pivot[1], b.z - pivot[2]];
        let moved = turn(rel, axis, angle);
        o.x = pivot[0] + moved[0];
        o.z = pivot[2] + moved[2];
        o.elevation = b.elevation + (moved[1] - rel[1]);
        updates.push((*id, o));
    }
    for (id, o) in updates {
        world.objects.update(id, o);
        if let Some(r) = world.sync_attached(id) {
            area = Some(area.map_or(r, |a| a.union(r)));
        }
    }
    area
}

fn gizmo_size(v: &View, p: V3) -> f32 {
    if v.ortho {
        v.mpp * 90.0
    } else {
        dot(sub(p, v.eye), v.forward).max(1.0) * 0.14
    }
}

/// Whether a handle works on the selection. A whole road or generator only slides over the
/// map and turns about the vertical, the moves its line and shapes follow.
fn handle_allowed(app: &App, h: Handle) -> bool {
    app.whole.is_none() || matches!(h, Handle::Plane | Handle::X | Handle::Z | Handle::RotY | Handle::Spin)
}

fn gizmo_handle(app: &App, v: &View, p: V3, mouse: Pos2) -> Option<(Handle, egui::Vec2, V3, f32)> {
    gizmo_handle_any(app, v, p, mouse).filter(|h| handle_allowed(app, h.0))
}

fn gizmo_handle_any(app: &App, v: &View, p: V3, mouse: Pos2) -> Option<(Handle, egui::Vec2, V3, f32)> {
    let c = v.project(p)?;
    let size = gizmo_size(v, p);
    match app.gizmo {
        Gizmo::Move => {
            if (mouse - c).length() < 9.0 {
                return Some((Handle::Plane, vec2(0.0, 0.0), [0.0; 3], 0.0));
            }
            let g = gizmo_axes(app);
            for (h, a) in [(Handle::X, g[0]), (Handle::Z, g[2]), (Handle::Y, g[1])] {
                let Some(e) = v.project(add(p, mul(a, size))) else { continue };
                let (dir, len) = ((e - c).normalized(), (e - c).length());
                // An axis seen end on cannot be dragged along.
                if len < 12.0 {
                    continue;
                }
                let along = (mouse - c).dot(dir);
                let off = ((mouse - c) - dir * along).length();
                if along > 8.0 && along < len + 8.0 && off < 6.0 {
                    return Some((h, dir, a, size / len.max(1.0)));
                }
            }
            None
        }
        Gizmo::Rotate => {
            // Three rings, one about each axis; seen from above only the one about the vertical.
            let g = gizmo_axes(app);
            let mut best: Option<(f32, Handle, V3)> = None;
            for (k, h) in [(0, Handle::RotX), (1, Handle::RotY), (2, Handle::RotZ)] {
                if (v.ortho && !app.gizmo_local && k != 1) || !handle_allowed(app, h) {
                    continue;
                }
                let pts: Vec<Pos2> = ring_points(p, &g, k, size * 0.85).into_iter().filter_map(|q| v.project(q)).collect();
                for s in pts.windows(2) {
                    let d = near_segment(mouse, s[0], s[1]);
                    if d < 7.0 && best.is_none_or(|b| d < b.0) {
                        best = Some((d, h, g[k]));
                    }
                }
            }
            best.map(|(_, h, a)| (h, vec2(0.0, 0.0), a, 0.0))
        }
        Gizmo::Scale => (mouse - c).length().lt(&60.0).then_some((Handle::Scale, vec2(0.0, 0.0), [0.0; 3], 0.0)),
        Gizmo::Copy => {
            if app.whole.is_some() {
                return None;
            }
            if let Some(h) = row_arrows(app, v).into_iter().find(|(_, a, b)| near_segment(mouse, *a, *b) < 8.0) {
                return Some((h.0, vec2(0.0, 0.0), [0.0; 3], 0.0));
            }
            let pts = turn_ring(app, v)?.1;
            pts.windows(2).any(|s| near_segment(mouse, s[0], s[1]) < 7.0).then_some((Handle::RowTurn, vec2(0.0, 0.0), [0.0; 3], 0.0))
        }
    }
}

/// The arrows of the copy gizmo on screen: from where the selection ends along its long side,
/// out ahead and behind.
fn row_arrows(app: &App, v: &View) -> Vec<(Handle, Pos2, Pos2)> {
    let Some(doc) = &app.doc else { return Vec::new() };
    let items = app.selection_items();
    let mut out = Vec::new();
    for (h, ahead) in [(Handle::RowAhead, true), (Handle::RowBehind, false)] {
        let Some(row) = app.selection_row(&items, ahead) else { continue };
        let y = doc.world.height.sample(row.joint[0], row.joint[1]) + 0.3;
        let a = [row.joint[0], y, row.joint[1]];
        let len = gizmo_size(v, a) * 0.8;
        let b = [row.joint[0] + row.dir[0] * len, y, row.joint[1] + row.dir[1] * len];
        if let (Some(pa), Some(pb)) = (v.project(a), v.project(b)) {
            out.push((h, pa, pb));
        }
    }
    out
}

/// The point the copy gizmo turns the selection about, on the ground, and its ring on screen:
/// where the selection joins its neighbour, or else where it ends behind.
fn turn_ring(app: &App, v: &View) -> Option<(V3, Vec<Pos2>)> {
    let doc = app.doc.as_ref()?;
    let at = match app.selection_link() {
        Some((_, theirs, _)) => theirs,
        None => app.selection_row(&app.selection_items(), false)?.joint,
    };
    let p = [at[0], doc.world.height.sample(at[0], at[1]) + 0.3, at[1]];
    let r = gizmo_size(v, p) * 0.45;
    let pts = (0..=48).filter_map(|k| {
        let a = k as f32 / 48.0 * std::f32::consts::TAU;
        v.project([p[0] + a.sin() * r, p[1], p[2] + a.cos() * r])
    }).collect();
    Some((p, pts))
}

/// The row a drag of the copy gizmo lays: its copies on the ground, for the preview.
fn row_preview(app: &App, drag: &ObjectDrag) -> Vec<Obj> {
    let items: Vec<_> = drag.before.iter().filter_map(|(_, o)| Some((*o, app.db.get(app.doc.as_ref()?.world.objects.model_path(o))))).collect();
    let Some(row) = app.selection_row(&items, drag.handle == Handle::RowAhead) else { return Vec::new() };
    let mut copies = dz_core::objects::row_copies(&items, &row, drag.row.0, drag.row.1);
    app.row_models(&mut copies);
    app.row_random_turns(&mut copies, &items);
    copies
}

/// A point snapped so the line to it from `from` runs at a whole step of `step` degrees,
/// counted clockwise from north as yaw is.
pub fn snap_direction(from: [f32; 2], to: [f32; 2], step: f32) -> [f32; 2] {
    let (dx, dz) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dz);
    if len < 1e-4 || step <= 0.0 {
        return to;
    }
    let a = (dx.atan2(dz).to_degrees() / step).round() * step;
    let (sin, cos) = a.to_radians().sin_cos();
    [from[0] + sin * len, from[1] + cos * len]
}

/// Where a new point of a line or shape goes: with the snap key held, at a whole angle step
/// from the point before it.
pub(crate) fn line_point(app: &App, points: &[[f32; 2]], p: [f32; 2], modifiers: egui::Modifiers) -> [f32; 2] {
    match points.last() {
        Some(last) if app.settings.keys.held(Hold::AngleSnap, modifiers) => snap_direction(*last, p, app.settings.angle_step),
        _ => p,
    }
}

/// True while the wheel turns the angle step of the line being drawn: the snap key is held
/// over a road or line with a point already set, as the wheel does while turning objects.
pub fn line_angle_wheel(app: &App, m: egui::Modifiers) -> bool {
    let drawing = match app.mode {
        Mode::Lines => match app.line.action {
            LineAction::Road | LineAction::Fence | LineAction::Plain => !app.line.points.is_empty() && !app.line.roundabout_armed,
            // A route being edited snaps its dragged and added points.
            LineAction::Edit => app.line.selected_route.is_some(),
        },
        Mode::Shapes => !app.shape.points.is_empty(),
        _ => false,
    };
    drawing && app.settings.keys.held(Hold::AngleSnap, m)
}

/// Clicks of the mouse wheel this frame, up positive: one per wheel event, so a click is one
/// step however egui scales or smooths it (it turns Ctrl+wheel into zoom).
fn wheel_clicks(ctx: &egui::Context) -> i32 {
    ctx.input(|i| i.events.iter().map(|e| match e {
        egui::Event::MouseWheel { delta, .. } => { let d = delta.y + delta.x; if d > 0.0 { 1 } else if d < 0.0 { -1 } else { 0 } }
        _ => 0,
    }).sum())
}

/// With the snap key held over a line, shape or route being drawn or edited, each click of
/// the wheel turns the angle step by one degree.
fn line_angle_step_input(app: &mut App, ctx: &egui::Context) {
    if !app.view_hovered_last || !line_angle_wheel(app, app.modifiers_now) {
        return;
    }
    let clicks = wheel_clicks(ctx);
    if clicks != 0 {
        app.settings.angle_step = (app.settings.angle_step.round() + clicks as f32).clamp(1.0, 90.0);
        app.settings.save();
    }
}

/// The next angle step up or down, of the steps the wheel goes through.
pub fn step_angle(step: f32, up: bool) -> f32 {
    const STEPS: [f32; 9] = [1.0, 2.5, 5.0, 10.0, 15.0, 22.5, 30.0, 45.0, 90.0];
    let now = STEPS.iter().position(|s| *s >= step - 0.01).unwrap_or(4);
    STEPS[if up { (now + 1).min(STEPS.len() - 1) } else { now.saturating_sub(1) }]
}

/// The angle and length of the segment being drawn, next to the cursor, with the angle step
/// while it snaps.
fn segment_label(painter: &egui::Painter, v: &View, world: &dz_core::world::World, from: [f32; 2], to: [f32; 2], step: Option<f32>) {
    let (dx, dz) = (to[0] - from[0], to[1] - from[1]);
    let len = dx.hypot(dz);
    if len < 0.5 {
        return;
    }
    let angle = dx.atan2(dz).to_degrees().rem_euclid(360.0);
    if let Some(s) = v.project([to[0], world.height.sample(to[0], to[1]), to[1]]) {
        let text = match step {
            Some(st) => format!("{angle:.1}°  {len:.1} m   {}", crate::i18n::tf("step {0}° (wheel)", &[&format!("{st}")])),
            None => format!("{angle:.0}°  {len:.1} m"),
        };
        painter.text(s + vec2(12.0, -12.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(12.0), Color32::WHITE);
    }
}

fn apply_object_drag(app: &mut App, v: &View, mouse: Pos2, snap: bool) {
    let Some(mut drag) = app.drag.take() else { return };
    // Held for precise work, the drag follows the mouse five times slower.
    // The key for slow moves does not slow a drag it chose itself (Alt scales).
    let precise = app.settings.keys.held(Hold::Precise, app.modifiers_now) && !app.settings.keys.held(Hold::Precise, drag.mods);
    let (seen, last) = drag.virt.unwrap_or((mouse, mouse));
    let seen = seen + (mouse - last) * if precise { 0.2 } else { 1.0 };
    drag.virt = Some((seen, mouse));
    let mouse = seen;
    let angle_snap = app.settings.keys.held(Hold::AngleSnap, app.modifiers_now);
    let step = app.settings.angle_step.max(0.1);
    let delta = mouse - drag.start;
    if !drag.started {
        if delta.length() < 3.0 {
            app.drag = Some(drag);
            return;
        }
        drag.started = true;
    }
    let pass = v_pass(app);
    let obj_snap = effective_object_snap(app);
    let mut snap_hit: Option<dz_core::snap::SnapCandidate> = None;
    let Some(doc) = &mut app.doc else { return };
    let world = &mut doc.world;
    let mut area: Option<dz_core::terrain::Rect> = None;
    let (mut dx, mut dy, mut dz, mut dyaw, mut factor) = (0.0, 0.0, 0.0, 0.0, 1.0);
    // A turn of each object about its own origin, from a face snap with Align rotation.
    let mut own_turn = 0.0;
    match drag.handle {
        Handle::Plane => {
            let (o, d) = v.ray(mouse);
            // Without ground under the cursor the object slides at its own height.
            let on_level = (d[1].abs() > 1e-4).then(|| (drag.pivot[1] - o[1]) / d[1]).filter(|t| *t > 0.0).map(|t| add(o, mul(d, t)));
            if let Some(p) = pick_terrain(&world.height, o, d, v.ortho).or(on_level) {
                dx = p[0] + drag.grab_offset[0] - drag.pivot[0];
                dz = p[2] + drag.grab_offset[1] - drag.pivot[2];
                // With the grid on, the middle of the selection lands on its points.
                if app.settings.grid_snap {
                    let g = app.settings.grid_step.max(0.01);
                    dx = ((drag.pivot[0] + dx) / g).round() * g - drag.pivot[0];
                    dz = ((drag.pivot[2] + dz) / g).round() * g - drag.pivot[2];
                }
                // Pulled against the objects next to it in 3D; Ctrl temporarily inverts snap.
                if obj_snap && drag.before.len() <= 200 && app.whole.is_none() {
                    let reach = snap_reach(v, [drag.pivot[0] + dx, drag.pivot[1], drag.pivot[2] + dz], app.settings.snap.reach_px);
                    let ids: std::collections::HashSet<u32> = drag.before.iter().map(|(id, _)| *id).collect();
                    let moving_objs: Vec<(u32, Obj)> = drag.before.iter().map(|(id, b)| {
                        let mut o = *b;
                        o.x += dx;
                        o.z += dz;
                        (*id, o)
                    }).collect();
                    if let Some(cand) = solve_drag_snap(
                        world,
                        &app.db,
                        &app.pick_meshes,
                        &app.hidden_objects,
                        &moving_objs,
                        &ids,
                        dz_core::snap::MoveConstraint::PlaneXZ,
                        &app.settings.snap,
                        &mut app.snap_session,
                        reach,
                    ) {
                        dx += cand.shift[0];
                        dz += cand.shift[2];
                        if drag.before.len() == 1 {
                            own_turn = cand.turn_yaw;
                        }
                        snap_hit = Some(cand);
                    }
                }
            }
        }
        Handle::Spin => {
            dyaw = delta.x * 0.5;
            if angle_snap || drag.stepped { dyaw = (dyaw / step).round() * step; }
            let (k, local) = drag.spin_axis;
            if k != 1 || local {
                // About another axis, as Blender turns after X, Y or Z.
                let axis = match (local, drag.before.first()) {
                    (true, Some((_, b))) => norm(rotation(b.yaw, b.pitch, b.roll, 1.0)[k as usize]),
                    _ => [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]][k as usize],
                };
                // Turned with the mouse to the right the way yaw turns (clockwise from above).
                let angle = if k == 1 { -dyaw } else { dyaw }.to_radians();
                area = turn_objects(world, &drag.before, drag.pivot, axis, angle);
                doc.dirty.objects = true;
                app.drag = Some(drag);
                if let Some(r) = area {
                    app.height_changed(r);
                }
                return;
            }
        }
        Handle::X | Handle::Y | Handle::Z => {
            let along = delta.dot(drag.axis.0) * drag.axis.2;
            // Ctrl, or the grid while it is on, moves by whole steps: metres, or the grid's.
            let along = if app.settings.grid_snap { let g = app.settings.grid_step.max(0.01); (along / g).round() * g } else if snap { along.round() } else { along };
            dx = drag.axis.1[0] * along;
            dy = drag.axis.1[1] * along;
            dz = drag.axis.1[2] * along;
            // 3D axis snap: align along X, Y or Z to nearby objects' vertices/edges (Ctrl inverts).
            if obj_snap && drag.before.len() <= 200 && app.whole.is_none() {
                let pivot_now = [drag.pivot[0] + dx, drag.pivot[1] + dy, drag.pivot[2] + dz];
                let reach = snap_reach(v, pivot_now, app.settings.snap.reach_px);
                let ids: std::collections::HashSet<u32> = drag.before.iter().map(|(id, _)| *id).collect();
                let moving_objs: Vec<(u32, Obj)> = drag.before.iter().map(|(id, b)| {
                    let mut o = *b;
                    o.x += dx;
                    o.elevation += dy;
                    o.z += dz;
                    (*id, o)
                }).collect();
                let dir = norm(drag.axis.1);
                if let Some(cand) = solve_drag_snap(
                    world,
                    &app.db,
                    &app.pick_meshes,
                    &app.hidden_objects,
                    &moving_objs,
                    &ids,
                    dz_core::snap::MoveConstraint::Axis { origin: pivot_now, dir },
                    &app.settings.snap,
                    &mut app.snap_session,
                    reach,
                ) {
                    dx += cand.shift[0];
                    dy += cand.shift[1];
                    dz += cand.shift[2];
                    snap_hit = Some(cand);
                }
            }
        }
        Handle::RotX | Handle::RotY | Handle::RotZ => {
            let axis = norm(drag.axis.1);
            let c = v.project(drag.pivot).unwrap_or(drag.start);
            let mut a = (mouse - c).angle() - (drag.start - c).angle();
            a = (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
            // Which way the ring runs on screen decides which way the mouse turns it.
            let (u, w) = { let n = if axis[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] }; let u = norm(crate::camera::cross(n, axis)); (u, crate::camera::cross(axis, u)) };
            let size = gizmo_size(v, drag.pivot);
            if let (Some(pu), Some(pw)) = (v.project(add(drag.pivot, mul(u, size))), v.project(add(drag.pivot, mul(w, size)))) {
                let (su, sw) = (pu - c, pw - c);
                if su.x * sw.y - su.y * sw.x < 0.0 { a = -a; }
            }
            let mut deg = a.to_degrees();
            if snap || angle_snap { deg = (deg / step).round() * step; }
            area = turn_objects(world, &drag.before, drag.pivot, axis, deg.to_radians());
            doc.dirty.objects = true;
            app.drag = Some(drag);
            if let Some(r) = area {
                app.height_changed(r);
            }
            return;
        }
        Handle::Scale => {
            factor = (1.0 + delta.x * 0.01).max(0.05);
        }
        Handle::RowTurn => {
            // Moved back to the joint, then turned about it by the angle the mouse swept.
            let piv = [drag.pivot[0], drag.pivot[2]];
            let ground = |s: Pos2| { let (o, d) = v.ray(s); pick_terrain(&world.height, o, d, v.ortho) };
            if let (Some(p), Some(p0)) = (ground(mouse), ground(drag.start)) {
                let yaw_of = |q: V3| (q[0] - piv[0]).atan2(q[2] - piv[1]).to_degrees();
                let mut turn = (yaw_of(p) - yaw_of(p0) + 180.0).rem_euclid(360.0) - 180.0;
                if snap || angle_snap { turn = (turn / step).round() * step; }
                drag.row.1 = turn;
                let before: Vec<Obj> = drag.before.iter().map(|(_, o)| *o).collect();
                let moved = dz_core::objects::shift_and_turn(&before, drag.grab_offset, piv, turn);
                for ((id, b), mut o) in drag.before.iter().zip(moved) {
                    if app.settings.align_to_ground && !app.db.get(world.objects.model_path(&o)).placement.skews() {
                        (o.pitch, o.roll) = gen::slope_angles(&world.height, o.x, o.z, o.yaw);
                    } else {
                        (o.pitch, o.roll) = (b.pitch, b.roll);
                    }
                    world.objects.update(*id, o);
                    if let Some(r) = world.sync_attached(*id) { area = Some(area.map_or(r, |a| a.union(r))); }
                }
                doc.dirty.objects = true;
            }
            app.drag = Some(drag);
            if let Some(r) = area { app.height_changed(r); }
            return;
        }
        Handle::RowAhead | Handle::RowBehind => {
            // Nothing moves: the row is shown and laid when the button comes up.
            let (o, d) = v.ray(mouse);
            if let Some(p) = pick_terrain(&world.height, o, d, v.ortho) {
                let items: Vec<_> = drag.before.iter().map(|(_, o)| (*o, app.db.get(world.objects.model_path(o)))).collect();
                if let Some(row) = app.selection_row(&items, drag.handle == Handle::RowAhead) {
                    drag.row = dz_core::objects::row_to(&row, [p[0], p[2]], (snap || angle_snap).then_some(step), 4.0);
                }
            }
            app.drag = Some(drag);
            return;
        }
    }
    let (sin, cos) = dyaw.to_radians().sin_cos();
    let mut updates = Vec::new();
    for (id, b) in &drag.before {
        let mut o = *b;
        o.x += dx;
        o.z += dz;
        o.elevation += dy;
        if dyaw != 0.0 {
            let (rx, rz) = (b.x - drag.pivot[0], b.z - drag.pivot[2]);
            o.x = drag.pivot[0] + rx * cos + rz * sin;
            o.z = drag.pivot[2] - rx * sin + rz * cos;
            o.yaw = b.yaw + dyaw;
        }
        if own_turn != 0.0 {
            o.yaw = (b.yaw + own_turn).rem_euclid(360.0);
        }
        o.scale = b.scale * factor;
        updates.push((*id, o));
    }
    // Stuck to the ground, moved and turned objects take its tilt; a whole road or
    // generator keeps its own, and models the game fits to the ground stay level.
    if app.settings.align_to_ground && app.whole.is_none() && matches!(drag.handle, Handle::Plane | Handle::X | Handle::Z | Handle::Spin) {
        for (id, o) in &mut updates {
            if app.db.get(world.objects.model_path(o)).placement.skews() {
                continue;
            }
            let Some(b) = drag.before.iter().find(|(i, _)| i == id).map(|(_, b)| *b) else { continue };
            (o.yaw, o.pitch, o.roll) = stick_to_ground(&world.height, &b, [o.x, o.z], dyaw + own_turn);
        }
    }
    for (id, o) in updates {
        world.objects.update(id, o);
        if let Some(r) = world.sync_attached(id) {
            area = Some(area.map_or(r, |a| a.union(r)));
        }
    }
    doc.dirty.objects = true;
    app.drag = Some(drag);
    if let Some(hit) = snap_hit {
        app.snap_hit = Some((hit, pass));
    }
    if let Some(r) = area {
        app.height_changed(r);
    }
}

/// The pass of the frame being drawn, to tell a snap hit of this frame from an old one.
fn v_pass(app: &App) -> u64 {
    app.ctx.cumulative_pass_nr()
}

/// Ends a drag; a release before the mouse moved gives back the click it was.
fn end_object_drag(app: &mut App) -> Option<(Pos2, bool)> {
    app.snap_session.reset();
    let Some(drag) = app.drag.take() else { return None };
    if matches!(drag.handle, Handle::RowAhead | Handle::RowBehind) {
        app.copy_selection_row(drag.handle == Handle::RowAhead, drag.row.0, drag.row.1);
        return None;
    }
    if !drag.started {
        if let Some(c) = drag.click {
            return Some(c);
        }
    }
    if let (Some(id), false) = (drag.toggle, drag.started) {
        app.selection.remove(&id);
        app.selection_rev += 1;
        return None;
    }
    let Some(doc) = &mut app.doc else { return None };
    let change: Vec<_> = drag.before.iter().filter_map(|(id, b)| {
        let now = doc.world.objects.get(*id).copied()?;
        (now != *b).then_some((*id, Some(*b), Some(now)))
    }).collect();
    if change.is_empty() {
        return None;
    }
    // A whole road or generator brings its line, modifier and shape along; a change of size
    // leaves them as they are.
    let motion = change.first().and_then(|(_, b, n)| Some((b.as_ref()?, n.as_ref()?))).filter(|(b, n)| (b.scale - n.scale).abs() < 1e-5).map(|(b, n)| dz_core::world::Motion::between(b, n, [drag.pivot[0], drag.pivot[2]]));
    let extra = match motion.filter(|m| !m.is_still()) {
        Some(m) if app.whole.is_some() => app.move_whole(&m),
        _ => Vec::new(),
    };
    let Some(doc) = &mut app.doc else { return None };
    if extra.is_empty() {
        doc.history.push(t("Transform objects"), Change::Objects(change));
    } else {
        let mut steps = vec![Change::Objects(change)];
        steps.extend(extra);
        doc.history.push(t("Transform objects"), Change::Group(steps));
    }
    None
}

/// How high above the surface the camera stands after a jump: the eyes of a person.
const JUMP_EYE: f32 = 1.8;

/// Where the camera goes when the wheel is clicked at `mouse`: to the ground, water or object
/// there, a metre nearer than the point itself so it is in front of a wall and not in it, and
/// at eye height over what is below. With `keep_height` it stays as high as it is, unless that
/// is too low to be above the surface. None when there is nothing under the pointer.
fn jump_target(app: &App, v: &View, mouse: Pos2, keep_height: bool) -> Option<V3> {
    let world = &app.doc.as_ref()?.world;
    let (h, sea) = (&world.height, world.meta.sea_level);
    let (mut o, d) = v.ray(mouse);
    let ground = pick_terrain(h, o, d, v.ortho);
    if v.ortho {
        // From above everything that stands there.
        o[1] = ground?[1].max(sea) + 500.0;
    }
    let mut reach = ground.map(|p| dot(sub(p, o), d));
    if d[1] < 0.0 && o[1] > sea {
        // The sea hides its bed.
        let t = (sea - o[1]) / d[1];
        let p = add(o, mul(d, t));
        let inside = (0.0..=h.width_m()).contains(&p[0]) && (0.0..=h.height_m()).contains(&p[2]);
        if inside && reach.is_none_or(|r| t < r) {
            reach = Some(t);
        }
    }
    let none = std::collections::BTreeSet::new();
    let t = raycast_objects(app, o, d, reach.unwrap_or(2000.0), &none).map(|(t, _)| t).or(reach)?;
    let p = add(o, mul(d, t - (t * 0.5).min(1.0)));
    let bottom = h.sample(p[0], p[2]).max(sea);
    let below = raycast_objects(app, p, [0.0, -1.0, 0.0], (p[1] - bottom).max(0.0), &none).map_or(bottom, |(_, q)| q[1]);
    let y = if keep_height { app.camera.pos[1] } else { p[1] };
    Some([p[0], y.max(below + JUMP_EYE), p[2]])
}

fn camera_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, top: bool, typing: bool) {
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let hover = resp.hovered() || resp.dragged();
    app.view_hovered |= hover;
    let (scroll, modifiers) = ctx.input(|i| (i.smooth_scroll_delta.y, i.modifiers));
    // A click of the wheel takes the 3D camera there, from the top view too; a drag still pans.
    if resp.clicked_by(PointerButton::Middle) {
        if let Some(to) = resp.interact_pointer_pos().and_then(|m| jump_target(app, v, m, modifiers.shift)) {
            app.camera.pos = to;
            ctx.request_repaint();
        }
    }
    if top {
        let drag = if resp.dragged_by(PointerButton::Middle) || resp.dragged_by(PointerButton::Secondary) { resp.drag_delta() } else { vec2(0.0, 0.0) };
        app.top_center[0] -= drag.x * app.top_mpp;
        app.top_center[1] += drag.y * app.top_mpp;
        if hover && scroll != 0.0 && !brush_wheel(app, modifiers) && !line_angle_wheel(app, modifiers) && !app.minimap_hover {
            if let Some(m) = resp.hover_pos() {
                let (ox, oz) = ((m.x - v.rect.center().x) * app.top_mpp, (v.rect.center().y - m.y) * app.top_mpp);
                let before = [app.top_center[0] + ox, app.top_center[1] + oz];
                app.top_mpp = (app.top_mpp * (-scroll * 0.0025).exp()).clamp(0.02, 60.0);
                app.top_center = [before[0] - (m.x - v.rect.center().x) * app.top_mpp, before[1] - (v.rect.center().y - m.y) * app.top_mpp];
                ctx.request_repaint();
            }
        }
        return;
    }
    let looking = resp.dragged_by(PointerButton::Secondary);
    if looking {
        let d = resp.drag_delta();
        app.camera.yaw += d.x * 0.0038;
        app.camera.pitch = (app.camera.pitch - d.y * 0.0038).clamp(-1.54, 1.54);
        if scroll != 0.0 {
            app.camera.speed = (app.camera.speed * (scroll * 0.002).exp()).clamp(1.0, 4000.0);
            app.settings.camera_speed = app.camera.speed;
        }
    } else if hover && scroll != 0.0 && !brush_wheel(app, modifiers) && !line_angle_wheel(app, modifiers) && !app.minimap_hover && !app.drag.as_ref().is_some_and(|d| d.stepped) {
        let f = app.camera.forward();
        let clearance = app.doc.as_ref().map(|d| (app.camera.pos[1] - d.world.height.sample(app.camera.pos[0], app.camera.pos[2])).abs()).unwrap_or(50.0);
        app.camera.pos = add(app.camera.pos, mul(f, scroll * (clearance * 0.0035).max(0.15)));
        ctx.request_repaint();
    }
    if resp.dragged_by(PointerButton::Middle) {
        let d = resp.drag_delta();
        let k = app.camera.speed * 0.012;
        let (r, u) = (v.right, v.up);
        app.camera.pos = add(add(app.camera.pos, mul(r, -d.x * k)), mul(u, d.y * k));
    }
    if (looking || hover) && !typing {
        let (mut mv, mut fast) = ([0.0f32; 3], false);
        let keys = &app.settings.keys;
        ctx.input(|i| {
            let f = app.camera.forward();
            let r = app.camera.right();
            fast = keys.held(Hold::Fast, i.modifiers);
            if looking {
                if keys.down(i, Action::CameraForward) { mv = add(mv, f); }
                if keys.down(i, Action::CameraBack) { mv = sub(mv, f); }
                if keys.down(i, Action::CameraRight) { mv = add(mv, r); }
                if keys.down(i, Action::CameraLeft) { mv = sub(mv, r); }
                if keys.down(i, Action::CameraUp) { mv = add(mv, [0.0, 1.0, 0.0]); }
                if keys.down(i, Action::CameraDown) { mv = sub(mv, [0.0, 1.0, 0.0]); }
            }
            if i.key_down(Key::ArrowUp) { mv = add(mv, f); }
            if i.key_down(Key::ArrowDown) { mv = sub(mv, f); }
            if i.key_down(Key::ArrowRight) { mv = add(mv, r); }
            if i.key_down(Key::ArrowLeft) { mv = sub(mv, r); }
        });
        if dot(mv, mv) > 0.0 {
            let speed = app.camera.speed * if fast { 4.0 } else { 1.0 };
            app.camera.pos = add(app.camera.pos, mul(norm(mv), speed * dt));
            ctx.request_repaint();
        }
    }
    // Stay above the ground.
    if let Some(d) = &app.doc {
        let g = d.world.height.sample(app.camera.pos[0], app.camera.pos[2]);
        if !app.camera_under { app.camera.pos[1] = app.camera.pos[1].max(g + 0.6); }
    }
}

fn modifiers_pivot(app: &App) -> Option<V3> {
    let doc = app.doc.as_ref()?;
    let (mut s, mut n) = ([0.0f32; 3], 0.0);
    for m in doc.world.modifiers.iter().filter(|m| app.selected_modifiers.contains(&m.id)) {
        s = add(s, [m.x, doc.world.height.sample(m.x, m.z) + 0.5, m.z]);
        n += 1.0;
    }
    (n > 0.0).then(|| mul(s, 1.0 / n))
}

fn focus_selection(app: &mut App) {
    let Some(p) = selection_pivot(app).or_else(|| modifiers_pivot(app)) else { return };
    let f = app.camera.forward();
    app.camera.pos = sub(p, mul(f, 40.0));
    app.top_center = [p[0], p[2]];
    app.top_mpp = app.top_mpp.min(0.5);
}

fn tool_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hover: Option<V3>) {
    if app.measure.active {
        measure_input(app, ctx, resp, v);
        return;
    }
    // Interactive Base Point snapping (`Shift+B`): Step 1 picks a source vertex/midpoint on the
    // selection, Step 2 moves the selection by leading that point to any 3D snap target.
    if app.snap_base_pick.is_some() {
        snap_base_pick_input(app, ctx, resp, v, hover);
        return;
    }
    // A terrain stamp waiting for its place.
    if app.stamps.armed.is_some() && app.mode == Mode::Landscape && !app.ground_locked() {
        if ctx.input(|i| i.key_pressed(Key::Escape)) || resp.secondary_clicked() {
            app.stamps.armed = None;
            return;
        }
        if resp.clicked() {
            if let Some(h) = hover {
                crate::stamps_ui::lay(app, h[0], h[2]);
                app.stamps.armed = None;
            }
        }
        return;
    }
    // The merge of team work is writing the project; it is opened again afterwards.
    if app.team.merging() {
        return;
    }
    // While something is dragged onto the view egui does not count it as hovered, so the drop
    // takes the pointer as it is.
    let Some(mouse) = resp.hover_pos().or_else(|| resp.interact_pointer_pos()).or_else(|| resp.contains_pointer().then(|| ctx.pointer_latest_pos()).flatten()) else { return };
    let dt = ctx.input(|i| i.stable_dt).min(0.1);
    let Some(doc) = &app.doc else { return };
    let hit = if resp.hover_pos() == Some(mouse) {
        hover
    } else {
        let (o, d) = v.ray(mouse);
        pick_terrain(&doc.world.height, o, d, v.ortho)
    };
    let modifiers = ctx.input(|i| i.modifiers);
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let pressed = resp.is_pointer_button_down_on() && ctx.input(|i| i.pointer.primary_pressed());

    // A satellite colour for a generator.
    if pressed && app.sampling.is_some() {
        if let Some(h) = hit {
            crate::library_ui::take_sample(app, h[0], h[2]);
        }
        return;
    }
    // An object whose direction the selection takes.
    if app.pick_direction {
        if ctx.input(|i| i.key_pressed(Key::Escape)) || app.selection.is_empty() {
            app.pick_direction = false;
            app.status.clear();
            return;
        }
        if pressed {
            match pick_object(app, v, mouse) {
                Some(id) => {
                    app.pick_direction = false;
                    app.copy_direction_from(id);
                }
                None => app.status = t("Click an object to take its direction, Esc cancels"),
            }
            return;
        }
    }
    // A wicket or gate waiting to be placed on its fence.
    if app.pick_opening.is_some() {
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            app.pick_opening = None;
            app.status.clear();
            return;
        }
        if pressed {
            if let Some(h) = hit { crate::library_ui::place_opening(app, [h[0], h[2]]); }
            return;
        }
    }
    // The uplift map of a Realistic terrain generator.
    if crate::library_ui::landform_ui::paint_input(app, ctx, resp, hit) {
        return;
    }
    // The rivers and lakes of a Biomes generator, switched off and on.
    if crate::library_ui::biomes_ui::water_input(app, ctx, resp, v, hit, mouse) {
        return;
    }
    // The places of a settlement network, moved, left out and added.
    if crate::library_ui::places_ui::map_input(app, ctx, resp, v, hit, mouse) {
        return;
    }
    // The roads of a road network, left out and added.
    if crate::library_ui::road_plan_ui::map_input(app, ctx, resp, v, hit, mouse) {
        return;
    }
    // The railways of a railway network, left out and added.
    if crate::library_ui::rail_plan_ui::map_input(app, ctx, resp, v, hit, mouse) {
        return;
    }
    // Planner previews: drag to move sites, click to switch sites or power lines off.
    if crate::library_ui::planner_ui::map_input(app, ctx, resp, v, hit, mouse) {
        return;
    }
    // Generators and presets dropped from their libraries.
    if let Some(p) = crate::theme::take::<crate::library_ui::LibDrag>(&resp) {
        if let Some(h) = hit {
            use crate::library_ui::LibDrag as L;
            match (*p).clone() {
                L::Generator(id) => {
                    let (shape, route) = drop_targets(app, v, mouse, hit);
                    crate::library_ui::add_instance(app, id, Some(crate::library_ui::Dropped { shape, route, at: [h[0], h[2]] }));
                }
                L::ForestPreset(name) => {
                    let (shape, route) = drop_targets(app, v, mouse, hit);
                    crate::library_ui::add_forest(app, &name, Some(crate::library_ui::Dropped { shape, route, at: [h[0], h[2]] }));
                }
                L::SurfaceBiome(i) => {
                    let (shape, route) = drop_targets(app, v, mouse, hit);
                    crate::library_ui::biomes_ui::add(app, i, Some(crate::library_ui::Dropped { shape, route, at: [h[0], h[2]] }));
                }
                L::ObjectPreset(id) => crate::library_ui::place_preset(app, id, h[0], h[2]),
                L::Prefab(id) => {
                    let yaw = if app.place.turned { app.place.yaw } else { 0.0 };
                    let (sx, sz) = snap_prefab_pos(app, v, id, h, None, yaw);
                    app.place_prefab(id, sx, sz);
                }
            }
        }
        return;
    }
    // Several things dragged out of the content browser at once.
    if let Some(p) = crate::theme::take::<crate::asset_browser::Dragged>(&resp) {
        let (target, surface_y) = place_target(app, v, mouse, hit);
        if let Some(h) = target {
            use crate::asset_browser::Pick;
            match p.0.as_slice() {
                [Pick::Model(m)] => {
                    let yaw = if app.place.turned { app.place.yaw } else if app.place.random_yaw {
                        let seed = next_seed(app);
                        (seed >> 7) as f32 / (u32::MAX >> 7) as f32 * 360.0
                    } else { app.place.yaw };
                    let scale = (app.place.scale_min + app.place.scale_max) * 0.5;
                    let snapped = snap_new(app, v, m, h[0], h[2], surface_y, yaw, scale);
                    let n = NextPlace { model: m.clone(), yaw: snapped.yaw, scale, align: app.place.align };
                    place_next(app, &n, snapped.at[0], snapped.at[2], snapped.surface_y.or(surface_y));
                }
                [Pick::Prefab(id)] => {
                    let yaw = if app.place.turned { app.place.yaw } else { 0.0 };
                    let (sx, sz) = snap_prefab_pos(app, v, *id, h, surface_y, yaw);
                    app.place_prefab(*id, sx, sz);
                }
                _ => crate::asset_browser::drop_many(app, &p.0, h[0], h[2], surface_y),
            }
        }
        return;
    }
    // Models dropped from the content browser.
    if let Some(p) = crate::theme::take::<String>(&resp) {
        let (target, surface_y) = place_target(app, v, mouse, hit);
        if let Some(h) = target {
            let m = (*p).clone();
            let yaw = if app.place.turned { app.place.yaw } else { app.place.yaw };
            let scale = (app.place.scale_min + app.place.scale_max) * 0.5;
            let snapped = snap_new(app, v, &m, h[0], h[2], surface_y, yaw, scale);
            let n = NextPlace { model: m, yaw: snapped.yaw, scale, align: app.place.align };
            place_next(app, &n, snapped.at[0], snapped.at[2], snapped.surface_y.or(surface_y));
        }
        return;
    }

    // The modifiers held while using a brush, the same for every brush.
    let keys = &app.settings.keys;
    let (invert, smooth, pick) = (keys.held(Hold::Invert, modifiers), keys.held(Hold::Smooth, modifiers), keys.held(Hold::Pick, modifiers));
    match app.mode {
        Mode::Landscape if app.hole_tool => {
            if primary_down && resp.contains_pointer() {
                if let Some(h) = hit {
                    paint_holes(app, h[0], h[2], app.hole_erase ^ invert);
                    ctx.request_repaint();
                }
            } else if let Some(before) = app.hole_before.take() {
                if let Some(d) = &mut app.doc { d.history.push(t("Terrain holes"), Change::Holes(before)); }
            }
        }
        Mode::Satellite => {
            if pressed {
                if let Some(h) = hit {
                    // With the pick key a click chooses where to copy from; with invert it erases.
                    if pick && app.sat.brush == crate::satellite::SatBrush::Clone {
                        crate::satellite::pick_source(app, h[0], h[2]);
                    } else if pick && app.sat.brush == crate::satellite::SatBrush::Colour {
                        crate::satellite::pick_colour(app, h[0], h[2]);
                    } else {
                        crate::satellite::begin_stroke(app, h[0], h[2], invert);
                    }
                }
            }
            if !primary_down {
                crate::satellite::finish_stroke(app);
            } else if let Some(h) = hit {
                if crate::satellite::continue_stroke(app, h[0], h[2]) {
                    ctx.request_repaint();
                }
            }
        }
        Mode::Place if app.place.eraser.on => {
            let game = app.place.eraser.game && app.doc.as_ref().is_some_and(|d| d.world.meta.game_map.is_some());
            if primary_down && resp.contains_pointer() {
                if let Some(h) = hit {
                    if game {
                        hide_game_objects_under(app, h[0], h[2], pressed, !invert);
                    } else {
                        erase_objects(app, h[0], h[2], pressed);
                    }
                    ctx.request_repaint();
                }
            } else if let Some(hide) = app.place.eraser.game_stroke.take() {
                let n = app.place_stroke.len();
                finish_object_stroke(app, if hide { t("Hide objects of the game") } else { t("Show objects of the game") });
                if n > 0 {
                    app.game_objects_hidden(n, hide);
                }
            } else {
                finish_object_stroke(app, t("Erase objects"));
            }
        }
        Mode::Landscape | Mode::Paint => {
            // The eyedropper: the tool's button, or a click with the pick modifier while painting.
            let pick = pick && app.mode == Mode::Paint;
            if pressed && app.mode == Mode::Paint && (app.paint.picking || pick) {
                if let (Some(h), Some(d)) = (hit, &app.doc) {
                    app.paint.layer = d.world.mask.sample(h[0], h[2], d.world.meta.size_m()) as usize;
                }
                app.paint.picking = false;
                return;
            }
            // The set height brush copies the height of the terrain the same way.
            let copy_height = app.mode == Mode::Landscape && !app.ground_locked() && app.sculpt.tool == SculptTool::SetHeight && (resp.secondary_clicked() || (pressed && keys.held(Hold::Pick, modifiers)));
            if copy_height {
                if let (Some(h), Some(d)) = (hit, &app.doc) {
                    let height = d.world.height.sample(h[0], h[2]);
                    app.sculpt.height = Some(height);
                    app.info(tf("Height {0} m copied", &[&format!("{height:.1}")]));
                }
                return;
            }
            if pressed && !pick {
                if let Some(h) = hit {
                    begin_paint_or_sculpt(app, h, invert, smooth);
                }
            }
            if !primary_down {
                finish_strokes(app);
            }
            if let Some(h) = hit {
                if let Some(mut s) = app.stroke.take() {
                    let r = s.apply(&mut app.doc.as_mut().unwrap().world, h[0], h[2], dt);
                    app.stroke = Some(s);
                    if let Some(r) = r {
                        app.height_changed(r);
                    }
                    ctx.request_repaint();
                }
                if paint_dab(app, h[0], h[2], dt) {
                    ctx.request_repaint();
                }
            }
        }
        Mode::Forest | Mode::Place if app.mode == Mode::Forest || app.place.brush => {
            if primary_down && resp.contains_pointer() {
                if let Some(h) = hit {
                    brush_objects(app, h[0], h[2], invert);
                    ctx.request_repaint();
                }
            } else {
                finish_place_stroke(app);
            }
        }
        Mode::Forest => {}
        Mode::Place => {
            place_slow_input(app, ctx, resp, modifiers);
            if place_turn_input(app, ctx, resp, v, modifiers) {
                return;
            }
            if let Some((at, _)) = app.place_slow {
                // Held for precise work, the click places where the slowed object stands.
                if resp.clicked() {
                    let (o, d) = v.ray(at);
                    let hit = app.doc.as_ref().and_then(|doc| pick_terrain(&doc.world.height, o, d, v.ortho));
                    place_click(app, v, at, hit);
                }
            } else if resp.clicked() && !modifiers.alt {
                place_click(app, v, mouse, hit);
            }
        }
        Mode::Lines if crate::road_net_ui::active(app) && app.line.action == LineAction::Edit => crate::road_net_ui::edit_input(app, ctx, resp, v, hit, mouse),
        Mode::Lines if app.line.action == LineAction::Road && app.line.roundabout_armed && !crate::road_net_ui::active(app) => {
            crate::roundabouts::ring(app);
            if resp.clicked() && app.task.is_none() {
                if let Some(h) = hit { crate::roundabouts::place(app, [h[0], h[2]]); }
            }
            if ctx.input(|i| i.key_pressed(Key::Escape)) { app.line.roundabout_armed = false; }
        }
        Mode::Lines if app.line.action == LineAction::Edit => routes_input(app, ctx, resp, v, hit, mouse),
        Mode::Lines if app.line.action == LineAction::Road && app.line.draw == RoadDraw::Parts && !crate::road_net_ui::active(app) => {
            if resp.clicked() {
                if let Some(h) = hit {
                    crate::road_draw::parts_click(app, [h[0], h[2]]);
                }
            }
            let typing = ctx.wants_keyboard_input();
            let (enter, esc, back) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.key_pressed(Key::Backspace)));
            if !typing {
                if back { crate::drawing::undo(app); }
                if enter { crate::road_draw::parts_finish(app, app.line.grade); }
            }
            if esc {
                app.road_parts = crate::road_draw::PartsDraw { next: app.road_parts.next.take(), left: app.road_parts.left, ..Default::default() };
            }
        }
        Mode::Lines => {
            // Generated roads are drawn with the same points, joining roads they are put on.
            let generated = crate::road_net_ui::active(app);
            let live = !generated && app.line.action == LineAction::Road && app.line.draw == RoadDraw::Live;
            if live {
                let cursor = hit.map(|h| line_point(app, &app.line.points, [h[0], h[2]], modifiers));
                crate::road_draw::live_update(app, cursor, ctx);
            }
            if resp.clicked() {
                if let Some(h) = hit {
                    let mut p = line_point(app, &app.line.points, [h[0], h[2]], modifiers);
                    if generated {
                        p = crate::road_net_ui::snap(app, v, mouse, p);
                    }
                    if live { crate::road_draw::live_click(app, p) } else { app.line.points.push(p) }
                }
            }
            let (enter, esc, back) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.key_pressed(Key::Backspace)));
            if back && !ctx.wants_keyboard_input() {
                crate::drawing::undo(app);
            }
            if esc {
                app.line.points.clear();
            }
            if enter && !ctx.wants_keyboard_input() {
                finish_line(app);
            }
        }
        Mode::Shapes => shapes_input(app, ctx, resp, v, hit, mouse),
        Mode::KeyPoints => {
            if app.shape.keypoint_adding {
                if resp.clicked() {
                    if let Some(h) = hit { app.add_keypoint(h[0], h[2]); }
                }
            } else {
                keypoint_input(app, ctx, resp, v, hit, mouse);
            }
        }
        Mode::Mission => crate::mission_ui::map_input(app, ctx, resp, v, hit, mouse),
        Mode::Generate => {}
        Mode::Select => {
            let pivot = selection_pivot(app);
            if pressed {
                if let Some(p) = pivot {
                    if let Some((handle, dir, axis, scale)) = gizmo_handle(app, v, p, mouse) {
                        let doc = app.doc.as_ref().unwrap();
                        let before: Vec<_> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| (*id, *o))).collect();
                        let grab = hit.map(|h| [p[0] - h[0], p[2] - h[2]]).unwrap_or([0.0, 0.0]);
                        // The ring of the copy gizmo turns about the joint with the neighbour, after
                        // moving the selection back to meet it.
                        let (pivot, grab) = match (handle, app.join_shift(), turn_ring(app, v)) {
                            (Handle::RowTurn, Some((shift, theirs)), _) => ([theirs[0], 0.0, theirs[1]], shift),
                            (Handle::RowTurn, None, Some((q, _))) => (q, [0.0, 0.0]),
                            _ => (p, grab),
                        };
                        app.drag = Some(ObjectDrag { toggle: None, started: true, handle, before, pivot, start: mouse, axis: (dir, axis, scale), grab_offset: grab , virt: None, click: None, stepped: false, mods: egui::Modifiers::NONE, spin_axis: (1, false), row: (0, 0.0) });
                        return;
                    }
                }
                // Held keys make a drag anywhere turn or scale the selection about its middle:
                // Shift turns it, Ctrl+Shift turns it by steps, Alt scales it. A click without
                // moving still selects, Shift adding to the selection. Shift+Alt leaves the
                // selection alone and draws a box or lasso that adds to it.
                let stepped = modifiers.shift && (modifiers.ctrl || modifiers.command);
                let turn = modifiers.shift && !modifiers.alt && !(modifiers.ctrl || modifiers.command);
                let scale = modifiers.alt && !modifiers.shift && !(modifiers.ctrl || modifiers.command) && handle_allowed(app, Handle::Scale);
                if let (true, Some(mut p)) = (turn || stepped || scale, pivot) {
                    // A turn can take the spot of the press for its centre.
                    if (turn || stepped) && app.settings.turn_about_press {
                        if let Some(h) = hit { p = h; }
                    }
                    let doc = app.doc.as_ref().unwrap();
                    let before: Vec<_> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| (*id, *o))).collect();
                    let handle = if scale { Handle::Scale } else { Handle::Spin };
                    app.drag = Some(ObjectDrag { toggle: None, started: false, handle, before, pivot: p, start: mouse, axis: (vec2(0.0, 0.0), [0.0; 3], 0.0), grab_offset: [0.0, 0.0], virt: None, click: Some((mouse, modifiers.shift || modifiers.ctrl)), stepped, mods: modifiers, spin_axis: (1, false), row: (0, 0.0) });
                    return;
                }
                // Held by its shape, an object slides over the ground; one not yet selected is
                // picked first, as a click would.
                if app.settings.drag_by_body && !modifiers.shift && !modifiers.ctrl {
                    if let (Some(id), Some(h)) = (pick_object(app, v, mouse), hit) {
                        // A click on the one object already picked goes on to the one under it.
                        let again = (app.selection.len() == 1 && app.selection.contains(&id)).then_some((mouse, false));
                        if !app.selection.contains(&id) {
                            finish_selection(app, v, mouse, mouse, false);
                        }
                        if let (true, Some(p)) = (app.selection.contains(&id), selection_pivot(app)) {
                            let doc = app.doc.as_ref().unwrap();
                            let before: Vec<_> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| (*id, *o))).collect();
                            app.drag = Some(ObjectDrag { toggle: None, started: false, handle: Handle::Plane, before, pivot: p, start: mouse, axis: (vec2(0.0, 0.0), [0.0; 3], 0.0), grab_offset: [p[0] - h[0], p[2] - h[2]] , virt: None, click: again, stepped: false, mods: egui::Modifiers::NONE, spin_axis: (1, false), row: (0, 0.0) });
                            return;
                        }
                    }
                }
                // Held on a selected object, Ctrl scales it.
                if modifiers.ctrl && !modifiers.shift && handle_allowed(app, Handle::Scale) {
                    if let (Some(p), Some(id)) = (pivot, pick_object(app, v, mouse).filter(|id| app.selection.contains(id))) {
                        let doc = app.doc.as_ref().unwrap();
                        let before: Vec<_> = app.selection.iter().filter_map(|id| doc.world.objects.get(*id).map(|o| (*id, *o))).collect();
                        let handle = if modifiers.shift { Handle::Spin } else { Handle::Scale };
                        app.drag = Some(ObjectDrag { toggle: Some(id), started: false, handle, before, pivot: p, start: mouse, axis: (vec2(0.0, 0.0), [0.0; 3], 0.0), grab_offset: [0.0, 0.0] , virt: None, click: None, stepped: false, mods: egui::Modifiers::NONE, spin_axis: (1, false), row: (0, 0.0) });
                        return;
                    }
                }
                // Shift (or Shift+Alt while something is selected, since Shift alone turns it)
                // adds what the box takes in, Ctrl takes it out, as a click with them does.
                let op = if modifiers.ctrl || modifiers.command { BoxOp::Remove } else if modifiers.shift { BoxOp::Add } else { BoxOp::Replace };
                app.box_select = Some((mouse, mouse, op));
                app.lasso_points = if app.settings.lasso && !app.settings.select_brush { vec![mouse] } else { Vec::new() };
                app.brush_select_moved = false;
            }
            let whole = app.whole.is_some();
            if let Some(d) = app.drag.as_mut().filter(|d| d.handle == Handle::Spin && !whole) {
                for (key, k) in [(egui::Key::X, 0u8), (egui::Key::Y, 1), (egui::Key::Z, 2)] {
                    if ctx.input(|i| i.key_pressed(key)) {
                        // Again on the same axis: the object's own one, then back.
                        d.spin_axis = if d.spin_axis.0 == k { (k, !d.spin_axis.1) } else { (k, false) };
                    }
                }
            }
            if app.drag.as_ref().is_some_and(|d| d.stepped || (matches!(d.handle, Handle::RowAhead | Handle::RowBehind) && app.settings.keys.held(Hold::AngleSnap, modifiers))) {
                let wheel = ctx.input(|i| i.raw_scroll_delta.y + i.raw_scroll_delta.x);
                if wheel != 0.0 {
                    app.settings.angle_step = step_angle(app.settings.angle_step, wheel > 0.0);
                }
            }
            if app.drag.is_some() {
                if primary_down {
                    let snap = modifiers.ctrl && app.drag.as_ref().is_some_and(|d| d.toggle.is_none());
                    apply_object_drag(app, v, mouse, snap);
                    ctx.request_repaint();
                } else if let Some((at, add)) = end_object_drag(app) {
                    finish_selection(app, v, at, at, add);
                }
                return;
            }
            if app.settings.select_brush && app.box_select.is_some() {
                brush_select(app, v, mouse, hit, primary_down);
                ctx.request_repaint();
                return;
            }
            if let Some(sel) = &mut app.box_select {
                sel.1 = mouse;
                if app.settings.lasso && app.lasso_points.last().is_none_or(|p| (*p - mouse).length() > 3.0) {
                    app.lasso_points.push(mouse);
                }
                if !primary_down {
                    let (a, b, op) = app.box_select.take().unwrap();
                    let outline = std::mem::take(&mut app.lasso_points);
                    if outline.len() >= 3 {
                        let r = outline.iter().fold(Rect::NOTHING, |r, p| r.union(Rect::from_min_max(*p, *p)));
                        finish_selection_in(app, v, r.min, r.max, op, Some(&outline));
                    } else {
                        finish_selection_in(app, v, a, b, op, None);
                    }
                }
                ctx.request_repaint();
            }
        }
    }
}

/// The mouse is on a handle of the selection or on one of its objects, which a press takes hold of.
pub(crate) fn on_selection(app: &App, v: &View, mouse: Pos2) -> bool {
    selection_pivot(app).is_some_and(|p| gizmo_handle(app, v, p, mouse).is_some()) || !app.selection.is_empty() && pick_object(app, v, mouse).is_some_and(|id| app.selection.contains(&id))
}

/// The road or generator under a click, with all its objects.
fn owner_of(world: &dz_core::world::World, id: u32) -> Option<(SelectedWhole, Vec<u32>)> {
    if let Some(g) = world.generators.iter().find(|g| g.objects.contains(&id)) {
        // The streets of a town go with its houses.
        return Some((SelectedWhole::Generator(g.id), dz_core::owned::own(world, g.id).objects));
    }
    world.routes.iter().find(|r| r.objects.contains(&id)).map(|r| (SelectedWhole::Route(r.id), r.objects.clone()))
}

fn whole_at(app: &App, v: &View, m: Pos2, picked: Option<u32>) -> Option<(SelectedWhole, Vec<u32>)> {
    let world = &app.doc.as_ref()?.world;
    if let Some(id) = picked {
        return owner_of(world, id);
    }
    // Road surfaces lie flat and are hard to hit, so their line counts too.
    if app.show_lines {
        if let RouteHit::Route(i) = route_hit(world, v, None, m) {
            let r = &world.routes[i];
            return Some((SelectedWhole::Route(r.id), r.objects.clone()));
        }
    }
    None
}

/// True when `p` lies inside the closed outline.
fn inside_outline(outline: &[Pos2], p: Pos2) -> bool {
    let mut inside = false;
    let mut j = outline.len() - 1;
    for i in 0..outline.len() {
        let (a, b) = (outline[i], outline[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// One frame of a drag with the selection brush: what the brush passes over is selected, or
/// taken out with Ctrl. A press that does not move picks as a click with the box does.
fn brush_select(app: &mut App, v: &View, mouse: Pos2, hit: Option<V3>, primary_down: bool) {
    let Some((a, _, op)) = app.box_select else { return };
    app.box_select = Some((a, mouse, op));
    if !app.brush_select_moved && (mouse - a).length() >= 4.0 {
        app.brush_select_moved = true;
        app.leave_browser();
        if op == BoxOp::Replace {
            app.selection.clear();
            app.selected_modifiers.clear();
            app.selected_generator = None;
            app.whole = None;
        }
    }
    if app.brush_select_moved {
        if let (Some(h), Some(doc)) = (hit, &app.doc) {
            let (world, r) = (&doc.world, app.settings.select_brush_radius);
            let mut found = Vec::new();
            world.objects.for_each_in(h[0] - r, h[2] - r, h[0] + r, h[2] + r, |id, o| {
                if (o.x - h[0]).powi(2) + (o.z - h[2]).powi(2) <= r * r && world.object_interactive(o) && !app.hidden_objects.contains(&id) {
                    found.push(id);
                }
            });
            let markers = ModifierMarkers::of(app, world);
            let found_mods: Vec<u64> = world.modifiers.iter()
                .filter(|m| m.enabled && (app.selected_modifiers.contains(&m.id) || markers.shown(m.id)))
                .filter(|m| (m.x - h[0]).powi(2) + (m.z - h[2]).powi(2) <= r * r)
                .map(|m| m.id)
                .collect();
            let before = (app.selection.len(), app.selected_modifiers.len());
            apply_box_selection(app, op, found, found_mods);
            if (app.selection.len(), app.selected_modifiers.len()) != before {
                app.selection_rev += 1;
            }
        }
    }
    if !primary_down {
        app.box_select = None;
        if !std::mem::take(&mut app.brush_select_moved) {
            finish_selection_in(app, v, a, a, op, None);
        }
    }
}

/// What a box or lasso does with the selection.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BoxOp {
    /// Picks only what it takes in.
    Replace,
    /// Adds what it takes in (Shift).
    Add,
    /// Takes what it takes in out of the selection (Ctrl).
    Remove,
}

fn finish_selection(app: &mut App, v: &View, a: Pos2, b: Pos2, add_mode: bool) {
    finish_selection_in(app, v, a, b, if add_mode { BoxOp::Add } else { BoxOp::Replace }, None);
}

fn apply_box_selection(app: &mut App, op: BoxOp, found_objects: Vec<u32>, found_mods: Vec<u64>) {
    match op {
        BoxOp::Remove => {
            if !app.selection.is_empty() {
                for id in found_objects { app.selection.remove(&id); }
            }
            if !app.selected_modifiers.is_empty() {
                for id in found_mods { app.selected_modifiers.remove(&id); }
            }
        }
        BoxOp::Add => {
            if app.selection.is_empty() && !app.selected_modifiers.is_empty() {
                app.selected_modifiers.extend(found_mods);
            } else if !found_objects.is_empty() {
                app.selection.extend(found_objects);
            } else if app.selection.is_empty() {
                app.selected_modifiers.extend(found_mods);
            }
        }
        BoxOp::Replace => {
            if !found_objects.is_empty() {
                app.selection.extend(found_objects);
            } else {
                app.selected_modifiers.extend(found_mods);
            }
        }
    }
}

/// Selects what is in the box from `a` to `b`, or within `outline` when one is drawn. A click
/// (a box too small to count) with Shift or Ctrl turns the object under it on or off.
fn finish_selection_in(app: &mut App, v: &View, a: Pos2, b: Pos2, op: BoxOp, outline: Option<&[Pos2]>) {
    let add_mode = op != BoxOp::Replace;
    app.leave_browser();
    // The one object picked before, for a click on the same spot to go to the one under it.
    let only = (app.selection.len() == 1).then(|| app.selection.iter().next().copied()).flatten();
    let again = app.last_click.take().is_some_and(|p| (p - b).length() < 6.0);
    if !add_mode {
        app.selection.clear();
        app.selected_modifiers.clear();
        // Whatever the outliner had chosen gives way to what is picked here.
        app.selected_generator = None;
        app.whole = None;
    }
    let r = Rect::from_two_pos(a, b);
    if r.width() < 4.0 && r.height() < 4.0 {
        if !add_mode {
            app.shape.selection.clear();
            app.shape.vertices.clear();
        }
        let picked = match (only, again && !add_mode) {
            (Some(prev), true) => {
                let hits = pick_hits(app, v, b, true);
                match hits.iter().position(|id| *id == prev) {
                    Some(k) => hits.get((k + 1) % hits.len()).copied(),
                    None => hits.first().copied(),
                }
            }
            _ => pick_object(app, v, b),
        };
        app.last_click = Some(b);
        // The dot of a terrain modifier is picked before what stands round it.
        if let Some(id) = pick_modifier(app, v, b, false) {
            if add_mode && app.selected_modifiers.contains(&id) {
                app.selected_modifiers.remove(&id);
            } else {
                if !add_mode { app.selected_modifiers.clear(); }
                app.selected_modifiers.insert(id);
            }
            app.selected_generator = None;
            return;
        }
        let whole = if app.select_whole && !add_mode { whole_at(app, v, b, picked) } else { None };
        if let Some((target, ids)) = whole {
            app.selection.extend(ids);
            app.whole = Some(target);
            app.selected_generator = if let SelectedWhole::Generator(id) = target { Some(id) } else { None };
        } else if let Some(id) = picked {
            app.selected_generator = None;
            if !add_mode { app.selected_modifiers.clear(); }
            if add_mode && app.selection.contains(&id) {
                app.selection.remove(&id);
            } else {
                app.selection.insert(id);
            }
        } else if let Some(id) = (!add_mode).then(|| crate::road_net_ui::pick(app, v, b)).flatten() {
            app.whole = Some(SelectedWhole::NetRoad(id));
        } else if let Some(id) = pick_modifier(app, v, b, true) {
            // Nothing solid under the cursor, but inside a terrain stamp.
            if add_mode && app.selected_modifiers.contains(&id) {
                app.selected_modifiers.remove(&id);
            } else {
                app.selected_modifiers.insert(id);
            }
        } else if app.show_shapes {
            // Nothing solid under the cursor: shapes can be picked from this tool as well.
            if let Some(doc) = &app.doc {
                let (o, d) = v.ray(b);
                let hit = pick_terrain(&doc.world.height, o, d, v.ortho);
                if let Some(s) = pick_shape(&doc.world, v, b, hit) {
                    app.shape.selection.insert(s);
                }
            }
        }
    } else if let Some(doc) = &app.doc {
        let world = &doc.world;
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        let corners = [r.left_top(), r.right_top(), r.left_bottom(), r.right_bottom()];
        for c in corners {
            let (o, d) = v.ray(c);
            let p = pick_terrain(&world.height, o, d, v.ortho).unwrap_or_else(|| add(o, mul(d, 800.0)));
            x0 = x0.min(p[0]);
            z0 = z0.min(p[2]);
            x1 = x1.max(p[0]);
            z1 = z1.max(p[2]);
        }
        // Rays that meet no ground end far away, so what is near the camera counts too.
        if !v.ortho {
            (x0, z0, x1, z1) = (x0.min(v.eye[0]), z0.min(v.eye[2]), x1.max(v.eye[0]), z1.max(v.eye[2]));
        }
        let mut found = Vec::new();
        world.objects.for_each_in(x0, z0, x1, z1, |id, o| {
            if !world.object_interactive(o) || app.hidden_objects.contains(&id) {
                return;
            }
            if let Some(s) = v.project([o.x, ObjectStore::origin_y(o, &world.height), o.z]) {
                if r.contains(s) && outline.is_none_or(|l| inside_outline(l, s)) {
                    found.push(id);
                }
            }
        });
        let markers = ModifierMarkers::of(app, world);
        let mut found_mods = Vec::new();
        for m in world.modifiers.iter().filter(|m| m.enabled && (app.selected_modifiers.contains(&m.id) || markers.shown(m.id))) {
            if let Some(s) = v.project([m.x, world.height.sample(m.x, m.z) + 0.5, m.z]) {
                if r.contains(s) && outline.is_none_or(|l| inside_outline(l, s)) {
                    found_mods.push(m.id);
                }
            }
        }
        apply_box_selection(app, op, found, found_mods);
    }
    app.selection_rev += 1;
}

fn draw_gizmo(app: &App, painter: &egui::Painter, v: &View, p: V3, hover: Option<Handle>) {
    let Some(c) = v.project(p) else { return };
    let size = gizmo_size(v, p);
    let color = |h: Handle, base: Color32| if hover == Some(h) { Color32::YELLOW } else { base };
    match app.gizmo {
        Gizmo::Move => {
            let g = gizmo_axes(app);
            for (h, a, col) in [(Handle::X, g[0], Color32::from_rgb(230, 60, 60)), (Handle::Y, g[1], Color32::from_rgb(70, 200, 70)), (Handle::Z, g[2], Color32::from_rgb(70, 110, 240))] {
                if !handle_allowed(app, h) || v.project(add(p, mul(a, size))).is_none_or(|e| (e - c).length() < 12.0) {
                    continue;
                }
                if let Some(e) = v.project(add(p, mul(a, size))) {
                    let col = color(h, col);
                    painter.line_segment([c, e], Stroke::new(2.5_f32, col));
                    painter.circle_filled(e, 5.0, col);
                }
            }
            painter.circle_filled(c, 7.0, color(Handle::Plane, Color32::from_rgb(230, 230, 80)));
        }
        Gizmo::Rotate => {
            let g = gizmo_axes(app);
            for (k, h, col) in [(0, Handle::RotX, Color32::from_rgb(230, 60, 60)), (1, Handle::RotY, Color32::from_rgb(70, 200, 70)), (2, Handle::RotZ, Color32::from_rgb(70, 110, 240))] {
                if v.ortho && !app.gizmo_local && k != 1 {
                    continue;
                }
                let pts: Vec<Pos2> = ring_points(p, &g, k, size * 0.85).into_iter().filter_map(|q| v.project(q)).collect();
                painter.add(egui::Shape::line(pts, Stroke::new(if hover == Some(h) { 3.5_f32 } else { 2.5 }, color(h, col))));
            }
            // The angle while turning.
            if let Some(d) = app.drag.as_ref().filter(|d| matches!(d.handle, Handle::RotX | Handle::RotY | Handle::RotZ)) {
                if let (Some(b), Some(o)) = (d.before.first(), app.selection.iter().next().and_then(|id| app.doc.as_ref()?.world.objects.get(*id))) {
                    let text = format!("Y {:.1}°  P {:.1}°  R {:.1}°", o.yaw - b.1.yaw, o.pitch - b.1.pitch, o.roll - b.1.roll);
                    painter.text(c + vec2(0.0, -size.min(400.0) * 0.0 - 24.0), egui::Align2::CENTER_BOTTOM, text, egui::FontId::proportional(12.0), Color32::WHITE);
                }
            }
        }
        Gizmo::Copy => {
            // The ring turning about the joint with the neighbour, and the joint itself.
            if let Some((q, pts)) = turn_ring(app, v) {
                painter.add(egui::Shape::line(pts, Stroke::new(if hover == Some(Handle::RowTurn) { 3.5_f32 } else { 2.5 }, color(Handle::RowTurn, Color32::from_rgb(70, 200, 70)))));
                if let Some(s) = v.project(q) {
                    painter.circle_filled(s, 4.0, Color32::from_rgb(70, 200, 70));
                    if let Some(d) = app.drag.as_ref().filter(|d| d.handle == Handle::RowTurn) {
                        painter.text(s + vec2(0.0, -14.0), egui::Align2::CENTER_BOTTOM, format!("{:.1}°", d.row.1), egui::FontId::proportional(13.0), Color32::WHITE);
                    }
                }
            }
            for (h, a, b) in row_arrows(app, v) {
                let col = color(h, if h == Handle::RowAhead { Color32::from_rgb(230, 60, 60) } else { Color32::from_rgb(200, 120, 120) });
                painter.line_segment([a, b], Stroke::new(3.0_f32, col));
                let dir = (b - a).normalized();
                let side = vec2(-dir.y, dir.x) * 6.0;
                painter.add(egui::Shape::convex_polygon(vec![b + dir * 10.0, b + side, b - side], col, Stroke::NONE));
                painter.circle_filled(a, 4.0, col);
            }
            // The copies the drag will lay, as outlines on the ground.
            if let (Some(d), Some(doc)) = (app.drag.as_ref().filter(|d| matches!(d.handle, Handle::RowAhead | Handle::RowBehind)), app.doc.as_ref()) {
                let w = &doc.world;
                for o in row_preview(app, d) {
                    let info = app.db.get(w.objects.model_path(&o));
                    let m = rotation(o.yaw, 0.0, 0.0, o.scale);
                    let y = ObjectStore::origin_y(&o, &w.height) + info.min[1] * o.scale;
                    let corner = |x: f32, z: f32| v.project([o.x + x * m[0][0] + z * m[2][0], y, o.z + x * m[0][2] + z * m[2][2]]);
                    let pts: Vec<Pos2> = [(info.min[0], info.min[2]), (info.max[0], info.min[2]), (info.max[0], info.max[2]), (info.min[0], info.max[2]), (info.min[0], info.min[2])].iter().filter_map(|(x, z)| corner(*x, *z)).collect();
                    if pts.len() == 5 {
                        painter.add(egui::Shape::line(pts, Stroke::new(2.0_f32, Color32::from_rgb(255, 120, 90))));
                    }
                }
                if let Some(m) = app.drag.as_ref().and_then(|d| d.virt.map(|v| v.0)) {
                    let text = format!("× {}   {:.1}°", d.row.0, d.row.1);
                    painter.text(m + vec2(14.0, -14.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(13.0), Color32::WHITE);
                }
            }
        }
        Gizmo::Scale if !handle_allowed(app, Handle::Scale) => {}
        Gizmo::Scale => {
            painter.rect_filled(Rect::from_center_size(c, vec2(14.0, 14.0)), 1.0, color(Handle::Scale, Color32::from_rgb(90, 170, 240)));
            painter.circle_stroke(c, 60.0, Stroke::new(1.0_f32, Color32::from_gray(150)));
        }
    }
}

const SHAPE_COLORS: [Color32; 6] = [Color32::from_rgb(120, 220, 120), Color32::from_rgb(110, 200, 255), Color32::from_rgb(255, 150, 200), Color32::from_rgb(255, 205, 90), Color32::from_rgb(190, 160, 255), Color32::from_rgb(120, 235, 215)];

fn shape_screen(world: &dz_core::world::World, v: &View, p: [f32; 2]) -> Option<Pos2> {
    v.project([p[0], world.height.sample(p[0], p[1]) + 0.3, p[1]])
}

fn shape_pt3(world: &dz_core::world::World, s: &dz_core::shapes::MapShape, i: usize) -> V3 {
    let p = s.points[i];
    let y = if s.has_heights() { s.point_y(i, &world.height) } else { world.height.sample(p[0], p[1]) + 0.3 };
    [p[0], y, p[1]]
}

fn shape_pt_screen(world: &dz_core::world::World, v: &View, s: &dz_core::shapes::MapShape, i: usize) -> Option<Pos2> {
    v.project(shape_pt3(world, s, i))
}

fn shape_edit_pt3(world: &dz_core::world::World, s: &dz_core::shapes::MapShape, i: usize) -> V3 {
    let p = s.edit_points()[i];
    let y = if s.edit_has_heights() { s.edit_point_y(i, &world.height) } else { world.height.sample(p[0], p[1]) + 0.3 };
    [p[0], y, p[1]]
}

fn shape_edit_pt_screen(world: &dz_core::world::World, v: &View, s: &dz_core::shapes::MapShape, i: usize) -> Option<Pos2> {
    v.project(shape_edit_pt3(world, s, i))
}

fn near_segment(m: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let t = ((m - a).dot(ab) / ab.length_sq().max(1e-3)).clamp(0.0, 1.0);
    (a + ab * t - m).length()
}

/// Segments of a shape as index pairs, closing polygons.
fn shape_segments(s: &dz_core::shapes::MapShape) -> impl Iterator<Item = (usize, usize)> + '_ {
    let n = s.points.len();
    let closed = s.kind == dz_core::shapes::ShapeKind::Polygon;
    (0..n.saturating_sub(1)).map(|i| (i, i + 1)).chain((closed && n > 2).then_some((n - 1, 0)))
}

/// Segments between editable points (control points for a spline, vertices otherwise).
fn shape_edit_segments(s: &dz_core::shapes::MapShape) -> impl Iterator<Item = (usize, usize)> + '_ {
    let n = s.edit_points().len();
    let closed = s.kind == dz_core::shapes::ShapeKind::Polygon;
    (0..n.saturating_sub(1)).map(|i| (i, i + 1)).chain((closed && n > 2).then_some((n - 1, 0)))
}

fn pick_shape(world: &dz_core::world::World, v: &View, m: Pos2, hit: Option<V3>) -> Option<(usize, usize)> {
    use dz_core::shapes::{point_in_polygon, ShapeKind};
    let mut inside = None;
    for (li, l) in world.shape_layers.iter().enumerate().rev().filter(|(_, l)| l.visible) {
        for (si, s) in l.shapes.iter().enumerate().rev() {
            let near = if s.kind == ShapeKind::Point {
                shape_pt_screen(world, v, s, 0).is_some_and(|p| (p - m).length() < 9.0)
            } else {
                shape_segments(s).any(|(a, b)| match (shape_pt_screen(world, v, s, a), shape_pt_screen(world, v, s, b)) {
                    (Some(a), Some(b)) => near_segment(m, a, b) < 7.0,
                    _ => false,
                })
            };
            if near {
                return Some((li, si));
            }
            if inside.is_none() && s.kind == ShapeKind::Polygon && hit.is_some_and(|h| point_in_polygon(&s.points, h[0], h[2])) {
                inside = Some((li, si));
            }
        }
    }
    inside
}

/// The shape and the route under the cursor, for what is dropped on the map.
fn drop_targets(app: &App, v: &View, mouse: Pos2, hit: Option<V3>) -> (Option<(usize, usize)>, Option<u64>) {
    let Some(doc) = &app.doc else { return (None, None) };
    let route = match route_hit(&doc.world, v, None, mouse) {
        RouteHit::Route(i) => doc.world.routes.get(i).map(|r| r.id),
        _ => None,
    }
    .or_else(|| crate::road_net_ui::road_at(app, v, mouse, hit?));
    (pick_shape(&doc.world, v, mouse, hit), route)
}

/// While a generator is dragged over the view: what it would work on if dropped here, lit on
/// the map and said next to the cursor.
fn drop_target_hint(app: &mut App, painter: &egui::Painter, v: &View, mouse: Pos2, at: V3) {
    let Some(drag) = egui::DragAndDrop::payload::<crate::library_ui::LibDrag>(painter.ctx()) else { return };
    let (shape, route) = drop_targets(app, v, mouse, Some(at));
    let Some((hint, lines)) = crate::library_ui::drop_hint(app, &drag, crate::library_ui::Dropped { shape, route, at: [at[0], at[2]] }) else { return };
    if let Some(doc) = &app.doc {
        for l in &lines {
            let pts: Vec<Pos2> = l.iter().filter_map(|p| shape_screen(&doc.world, v, *p)).collect();
            painter.add(egui::Shape::line(pts, Stroke::new(4.0f32, Color32::from_rgba_unmultiplied(255, 200, 60, 220))));
        }
    }
    app.browser.drop_hint = Some(hint);
}

/// Picks a waypoint, a "+" handle between two waypoints, or a route.
enum RouteHit {
    Point(usize),
    Between(usize, [f32; 2]),
    Route(usize),
    Nothing,
}

fn route_hit(world: &dz_core::world::World, v: &View, selected: Option<usize>, m: Pos2) -> RouteHit {
    if let Some(r) = selected.and_then(|i| world.routes.get(i)) {
        let screen: Vec<Option<Pos2>> = r.points.iter().map(|p| shape_screen(world, v, *p)).collect();
        if let Some(i) = screen.iter().enumerate().filter_map(|(i, s)| Some((i, ((*s)? - m).length()))).filter(|(_, d)| *d < 11.0).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i) {
            return RouteHit::Point(i);
        }
        for i in 0..r.points.len().saturating_sub(1) {
            let mid = [(r.points[i][0] + r.points[i + 1][0]) * 0.5, (r.points[i][1] + r.points[i + 1][1]) * 0.5];
            if shape_screen(world, v, mid).is_some_and(|s| (s - m).length() < 9.0) {
                return RouteHit::Between(i, mid);
            }
        }
    }
    for (i, r) in world.routes.iter().enumerate() {
        for w in r.centerline.windows(2) {
            if let (Some(a), Some(b)) = (shape_screen(world, v, w[0]), shape_screen(world, v, w[1])) {
                if near_segment(m, a, b) < 8.0 {
                    return RouteHit::Route(i);
                }
            }
        }
    }
    RouteHit::Nothing
}

/// The route under the pointer the selected one can be joined to, and which of its ends: the one
/// pointed at, or the nearer one of a road pointed at elsewhere.
fn join_target(app: &App, v: &View, mouse: Pos2, hit: Option<V3>) -> Option<(usize, bool)> {
    let world = &app.doc.as_ref()?.world;
    let others = || world.routes.iter().enumerate().filter(|(i, _)| app.line.selected_route != Some(*i));
    let ends = others().flat_map(|(i, r)| [false, true].map(|e| (i, e, crate::joining::end_of(r, e))));
    let near = ends.filter_map(|(i, e, p)| Some((i, e, (shape_screen(world, v, p?)? - mouse).length()))).filter(|n| n.2 < 16.0).min_by(|a, b| a.2.total_cmp(&b.2));
    if let Some((i, e, _)) = near { return Some((i, e)); }
    let RouteHit::Route(i) = route_hit(world, v, None, mouse) else { return None };
    let at = hit?;
    (app.line.selected_route != Some(i)).then(|| (i, crate::joining::nearer_end(&world.routes[i], [at[0], at[2]])))
}

/// The end of route `a` that is joined to `target`: the nearer one.
fn join_end(world: &dz_core::world::World, a: usize, target: (usize, bool)) -> bool {
    let at = world.routes.get(target.0).and_then(|r| crate::joining::end_of(r, target.1));
    world.routes.get(a).zip(at).is_none_or(|(r, p)| crate::joining::nearer_end(r, p))
}

fn routes_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<V3>, mouse: Pos2) {
    let (del, esc) = ctx.input(|i| (i.key_pressed(Key::Delete), i.key_pressed(Key::Escape)));
    let typing = ctx.wants_keyboard_input();
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    if app.line.point_drag.is_some() {
        let (route, point) = (app.line.selected_route, app.line.selected_point);
        if primary_down {
            if let (Some(h), Some(r), Some(p)) = (hit, route, point) {
                // With the snap key held the point keeps a whole angle step from the one before.
                let snap = app.settings.keys.held(Hold::AngleSnap, app.modifiers_now).then_some(app.settings.angle_step);
                if let Some(x) = app.doc.as_mut().unwrap().world.routes.get_mut(r) {
                    let at = match (snap, p.checked_sub(1).and_then(|k| x.points.get(k).copied())) {
                        (Some(step), Some(prev)) => snap_direction(prev, [h[0], h[2]], step),
                        _ => [h[0], h[2]],
                    };
                    if let Some(q) = x.points.get_mut(p) { *q = at; }
                }
                if app.doc.as_ref().and_then(|d| d.world.routes.get(r)).is_some_and(|x| x.method == RoadDraw::Live) {
                    crate::road_draw::live_route(app, r, ctx);
                }
            }
            ctx.request_repaint();
        } else if let (Some(before), Some(r)) = (app.line.point_drag.take(), route) {
            app.live.shown = None;
            app.refit_route(r, before);
        }
        return;
    }
    // A route laid piece by piece is changed piece by piece, from the panel and the keys.
    let pieces = app.line.selected_route.and_then(|i| app.doc.as_ref()?.world.routes.get(i)).is_some_and(|r| r.method == RoadDraw::Parts);
    if pieces && app.road_parts.target.is_some() && !ctx.wants_keyboard_input() {
        let (enter, esc, back) = ctx.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape), i.key_pressed(Key::Backspace)));
        if back { crate::road_draw::parts_back(app); }
        if enter && app.task.is_none() { crate::road_draw::parts_finish(app, false); }
        if esc {
            // Taken again from the route by the panel.
            app.road_parts.stamp = 0;
            return;
        }
    }
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let selected = app.line.selected_route.filter(|i| *i < world.routes.len());
    if selected.is_none() {
        app.line.selected_point = None;
    }
    let busy = app.task.is_some();
    // Its waypoints have no handles then.
    let handles = if pieces { None } else { selected };
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
        if let (RouteHit::Point(i), false, Some(r)) = (route_hit(world, v, handles, origin), busy, handles) {
            app.line.selected_point = Some(i);
            app.line.point_drag = Some(world.routes[r].points.clone());
            remember_fit(app, r);
        }
        return;
    }
    // The end of another road is clicked to join the selected one to it.
    if app.line.join_armed {
        if esc || selected.is_none() {
            app.line.join_armed = false;
            return;
        }
        if resp.clicked() && !busy {
            if let (Some(a), Some(target)) = (selected, join_target(app, v, mouse, hit)) {
                let (b, b_end) = target;
                let own = join_end(world, a, target);
                crate::joining::join_routes(app, a, own, b, b_end);
            }
        }
        return;
    }
    // A crossroad waiting to be put in goes where the selected route is clicked.
    if app.line.crossroad_armed {
        if esc {
            app.line.crossroad_armed = false;
            return;
        }
        if resp.clicked() && !busy {
            if let (Some(r), Some(h)) = (selected, hit) {
                let model = app.line.crossroad_model.clone();
                crate::crossroads::insert(app, r, [h[0], h[2]], &model);
            }
            return;
        }
    }
    let ctrl = ctx.input(|i| i.modifiers.command);
    // A click on a point or on a + is that, also while extending.
    let on_handle = matches!(route_hit(world, v, handles, mouse), RouteHit::Point(_) | RouteHit::Between(..));
    let extending = handles.is_some() && !on_handle && (ctrl || app.line.extend.is_some());
    // A route edited live is fitted again as soon as its points change, as a new one is drawn.
    let live = selected.and_then(|r| world.routes.get(r)).is_some_and(|x| x.method == RoadDraw::Live);
    // Where a click would add a point: the route's points with it, and whether at the start.
    let extended = |at: [f32; 2]| -> Option<(Vec<[f32; 2]>, bool)> {
        let points = &world.routes.get(selected?)?.points;
        let distance = |p: [f32; 2]| (p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2);
        let start = app.line.extend.unwrap_or_else(|| distance(points[0]) < distance(*points.last().unwrap()));
        // With the snap key held the new point keeps a whole angle step from the end it extends
        // (the key also extends, without the Extend buttons).
        let snap = app.settings.keys.held(Hold::AngleSnap, app.modifiers_now);
        let at = if snap { snap_direction(if start { points[0] } else { *points.last().unwrap() }, at, app.settings.angle_step) } else { at };
        let mut list = points.clone();
        if start { list.insert(0, at) } else { list.push(at) }
        Some((list, start))
    };
    let candidate = if extending { hit.and_then(|h| extended([h[0], h[2]])) } else { None };
    if live && extending && !busy {
        if let (Some(r), Some((list, _))) = (selected, candidate.clone()) {
            crate::road_draw::live_route_with(app, r, list, ctx);
        }
    } else if live && app.live.shown.is_some() {
        app.live.shown = None;
    }
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    if resp.clicked() && extending {
        // New road beyond either end; the models follow on "Fit again", or at once when live.
        if let (Some(r), Some((list, start))) = (selected, candidate) {
            if live {
                if let Err(e) = crate::road_draw::live_fits(app, &list) {
                    app.warn(format!("{}: {e}", t("The road cannot reach this point")));
                    return;
                }
            }
            let previous = world.routes.clone();
            let before = world.routes[r].points.clone();
            remember_fit(app, r);
            let doc = app.doc.as_mut().unwrap();
            app.line.selected_point = Some(if start { 0 } else { list.len() - 1 });
            doc.world.routes[r].points = list;
            doc.history.push(t("Edit route"), Change::Routes(previous));
            if live && !busy { app.refit_route(r, before); }
        }
        return;
    }
    if resp.clicked() {
        match route_hit(world, v, handles, mouse) {
            RouteHit::Point(i) => app.line.selected_point = Some(i),
            RouteHit::Between(i, at) if !busy => {
                // A new point waits for "Fit again" or for being dragged.
                let r = selected.unwrap();
                let previous = world.routes.clone();
                let before = world.routes[r].points.clone();
                remember_fit(app, r);
                let doc = app.doc.as_mut().unwrap();
                doc.world.routes[r].points.insert(i + 1, at);
                doc.history.push(t("Edit route"), Change::Routes(previous));
                app.line.selected_point = Some(i + 1);
                if live { app.refit_route(r, before); }
            }
            RouteHit::Between(..) => {}
            RouteHit::Route(i) => {
                app.line.selected_route = Some(i);
                app.line.selected_point = None;
            }
            RouteHit::Nothing => {
                app.line.selected_route = None;
                app.line.selected_point = None;
            }
        }
        return;
    }
    // Delete or Backspace takes the selected point off the route.
    let back = ctx.input(|i| i.key_pressed(Key::Backspace));
    if (del || back) && !typing && !pieces {
        if let (Some(r), Some(p)) = (selected, app.line.selected_point) {
            app.delete_route_point(r, p);
        }
    }
    if esc {
        if app.line.extend.take().is_none() {
            app.line.selected_route = None;
            app.line.selected_point = None;
        }
    }
}

/// Notes the waypoints of a route's fit before they are changed, for a route that has no
/// record of it (made before routes kept one, or brought in): only then does a point added
/// past an end tell apart from one added in between.
pub(crate) fn remember_fit(app: &mut App, r: usize) {
    if let Some(route) = app.doc.as_mut().and_then(|d| d.world.routes.get_mut(r)) {
        if route.fitted.len() < 2 { route.fitted = route.points.clone(); }
    }
}

/// A grip on the selected shapes.
#[derive(Clone, Copy, PartialEq)]
enum ShapeHandle {
    /// 3D move gizmo axis (X, Y, Z or XZ plane) at the active vertex selection or whole shape.
    Gizmo(crate::app::ShapeAxis),
    Vertex(usize),
    /// Bezier tangent handle of a spline control point: `(index, is_outgoing)`.
    Tangent(usize, bool),
    /// Adds a point after this one.
    Edge(usize),
}

/// 3D pivot of the active shape gizmo, and whether it moves the whole selection (`true`) or only
/// the selected vertices of the single selected shape (`false`).
fn shape_gizmo_pivot(
    world: &dz_core::world::World,
    selection: &std::collections::BTreeSet<(usize, usize)>,
    vertices: &std::collections::BTreeSet<usize>,
) -> Option<(V3, bool)> {
    if selection.len() == 1 && !vertices.is_empty() {
        let (l, s) = *selection.iter().next().unwrap();
        let shape = world.shape_layers.get(l)?.shapes.get(s)?;
        let (mut sum, mut n) = ([0.0f32; 3], 0usize);
        for &i in vertices {
            if i < shape.edit_points().len() {
                let p = shape_edit_pt3(world, shape, i);
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                n += 1;
            }
        }
        if n > 0 {
            let inv = 1.0 / n as f32;
            return Some(([sum[0] * inv, sum[1] * inv, sum[2] * inv], false));
        }
    }
    let (mut sum, mut n) = ([0.0f32; 3], 0usize);
    for (l, s) in selection {
        if let Some(shape) = world.shape_layers.get(*l).and_then(|x| x.shapes.get(*s)) {
            for i in 0..shape.edit_points().len() {
                let p = shape_edit_pt3(world, shape, i);
                sum[0] += p[0];
                sum[1] += p[1];
                sum[2] += p[2];
                n += 1;
            }
        }
    }
    (n > 0).then(|| {
        let inv = 1.0 / n as f32;
        ([sum[0] * inv, sum[1] * inv, sum[2] * inv], true)
    })
}

fn shape_axis_vec(axis: crate::app::ShapeAxis) -> V3 {
    match axis {
        crate::app::ShapeAxis::X => [1.0, 0.0, 0.0],
        crate::app::ShapeAxis::Y => [0.0, 1.0, 0.0],
        crate::app::ShapeAxis::Z => [0.0, 0.0, 1.0],
        crate::app::ShapeAxis::Plane => [0.0, 0.0, 0.0],
    }
}

fn pick_shape_gizmo(v: &View, pivot: V3, m: Pos2) -> Option<crate::app::ShapeAxis> {
    use crate::app::ShapeAxis;
    let c = v.project(pivot)?;
    if (m - c).length() < 11.0 {
        return Some(ShapeAxis::Plane);
    }
    let size = gizmo_size(v, pivot) * 0.85;
    let mut best: Option<(ShapeAxis, f32)> = None;
    for axis in [ShapeAxis::Y, ShapeAxis::X, ShapeAxis::Z] {
        if v.ortho && axis == ShapeAxis::Y {
            continue;
        }
        let a = shape_axis_vec(axis);
        if let Some(e) = v.project(add(pivot, mul(a, size))) {
            if (e - c).length() < 10.0 {
                continue;
            }
            let d = near_segment(m, c, e).min((m - e).length());
            if d < 9.0 && best.is_none_or(|b| d < b.1) {
                best = Some((axis, d));
            }
        }
    }
    best.map(|b| b.0)
}

fn draw_shape_gizmo(painter: &egui::Painter, v: &View, pivot: V3, hover: Option<crate::app::ShapeAxis>) {
    use crate::app::ShapeAxis;
    let Some(c) = v.project(pivot) else { return };
    let size = gizmo_size(v, pivot) * 0.85;
    for (axis, col) in [
        (ShapeAxis::X, Color32::from_rgb(230, 60, 60)),
        (ShapeAxis::Y, Color32::from_rgb(70, 210, 80)),
        (ShapeAxis::Z, Color32::from_rgb(70, 115, 240)),
    ] {
        if v.ortho && axis == ShapeAxis::Y {
            continue;
        }
        let a = shape_axis_vec(axis);
        if let Some(e) = v.project(add(pivot, mul(a, size))) {
            if (e - c).length() < 10.0 {
                continue;
            }
            let col = if hover == Some(axis) { Color32::YELLOW } else { col };
            painter.line_segment([c, e], Stroke::new(2.5_f32, col));
            painter.circle_filled(e, 4.5, col);
        }
    }
    let col = if hover == Some(ShapeAxis::Plane) { Color32::WHITE } else { Color32::from_rgb(245, 210, 70) };
    painter.circle_filled(c, 6.5, col);
}

/// (point after which one is added, its map position, optional 3D Y, on screen) for edges long enough to have a grip.
fn edge_grips(world: &dz_core::world::World, v: &View, s: &dz_core::shapes::MapShape) -> Vec<(usize, [f32; 2], Option<f32>, Pos2)> {
    let pts = s.edit_points();
    shape_edit_segments(s).filter_map(|(a, b)| {
        let (pa, pb) = (shape_edit_pt_screen(world, v, s, a)?, shape_edit_pt_screen(world, v, s, b)?);
        if (pa - pb).length() < 44.0 {
            return None;
        }
        let at = [(pts[a][0] + pts[b][0]) * 0.5, (pts[a][1] + pts[b][1]) * 0.5];
        let ay = s.edit_has_heights().then(|| (s.edit_point_y(a, &world.height) + s.edit_point_y(b, &world.height)) * 0.5);
        let pos = match ay {
            Some(y) => v.project([at[0], y, at[1]])?,
            None => shape_screen(world, v, at)?,
        };
        Some((a, at, ay, pos))
    }).collect()
}

fn shape_handle(
    world: &dz_core::world::World,
    v: &View,
    selection: &std::collections::BTreeSet<(usize, usize)>,
    vertices: &std::collections::BTreeSet<usize>,
    m: Pos2,
) -> Option<ShapeHandle> {
    if let Some((pivot, _)) = shape_gizmo_pivot(world, selection, vertices) {
        if let Some(axis) = pick_shape_gizmo(v, pivot, m) {
            return Some(ShapeHandle::Gizmo(axis));
        }
    }
    let single = (selection.len() == 1).then(|| *selection.iter().next().unwrap());
    let shape = single.and_then(|(l, s)| world.shape_layers.get(l)?.shapes.get(s));
    if let Some(s) = shape {
        let near = (0..s.edit_points().len())
            .filter_map(|i| Some((i, (shape_edit_pt_screen(world, v, s, i)? - m).length())))
            .filter(|(_, d)| *d < 10.0)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near {
            return Some(ShapeHandle::Vertex(i));
        }
        if s.is_spline() {
            for &i in vertices {
                let y = if s.edit_has_heights() { Some(s.edit_point_y(i, &world.height)) } else { None };
                for out in [false, true] {
                    if let Some(hp) = s.spline_handle_world(i, out) {
                        let screen = match y {
                            Some(yy) => v.project([hp[0], yy, hp[1]]),
                            None => shape_screen(world, v, hp),
                        };
                        if screen.is_some_and(|p| (p - m).length() < 10.0) {
                            return Some(ShapeHandle::Tangent(i, out));
                        }
                    }
                }
            }
        }
    }
    let s = shape?;
    edge_grips(world, v, s).into_iter().find(|g| (g.3 - m).length() < 9.0).map(|g| ShapeHandle::Edge(g.0))
}

/// Picks, drags and deletes key points. True when the input was theirs.
fn keypoint_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<V3>, mouse: Pos2) -> bool {
    let Some(doc) = &mut app.doc else { return false };
    let (pressed, down, del, esc) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.key_pressed(Key::Delete), i.key_pressed(Key::Escape)));
    if app.shape.keypoint_moving {
        let i = app.shape.keypoint.unwrap_or(usize::MAX);
        if esc {
            if let Some(before) = app.shape.keypoints_before.take() { doc.world.keypoints = before; }
            app.shape.keypoint_moving = false;
            return true;
        }
        if down {
            if let (Some(h), Some(k)) = (hit, doc.world.keypoints.get_mut(i)) { (k.x, k.z) = (h[0], h[2]); }
            return true;
        }
        if let Some(before) = app.shape.keypoints_before.take() {
            if before != doc.world.keypoints { doc.history.push(t("Move key point"), Change::KeyPoints(before)); }
        }
        app.shape.keypoint_moving = false;
        return true;
    }
    if del && !ctx.wants_keyboard_input() {
        if let Some(i) = app.shape.keypoint {
            app.delete_keypoint(i);
            return true;
        }
    }
    if pressed && resp.hovered() {
        let world = &doc.world;
        let near = world.keypoints.iter().enumerate().filter_map(|(i, k)| {
            let s = v.project([k.x, world.height.sample(k.x, k.z) + 1.0, k.z])?;
            let d = s.distance(mouse);
            (d < 12.0).then_some((i, d))
        }).min_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = near {
            app.shape.keypoint = Some(i);
            app.shape.selection.clear();
            app.shape.keypoints_before = Some(world.keypoints.clone());
            app.shape.keypoint_moving = true;
            return true;
        }
        app.shape.keypoint = None;
    }
    false
}

fn shapes_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<V3>, mouse: Pos2) {
    use crate::app::{ShapeAxis, ShapeGizmoDrag};
    let typing = ctx.wants_keyboard_input();
    let (enter, esc, back, del, select_all, modifiers) = ctx.input(|i| {
        (
            i.key_pressed(Key::Enter),
            i.key_pressed(Key::Escape),
            i.key_pressed(Key::Backspace),
            i.key_pressed(Key::Delete),
            i.modifiers.command && i.key_pressed(Key::A),
            i.modifiers,
        )
    });
    if app.shape.tool != ShapeTool::Edit {
        if resp.double_clicked() && app.shape.tool != ShapeTool::Point {
            app.finish_shape();
            return;
        }
        if resp.clicked() {
            if let Some(h) = hit {
                let p = line_point(app, &app.shape.points, [h[0], h[2]], modifiers);
                app.shape.points.push(p);
                if !app.shape.snap_to_ground {
                    let gy = app.doc.as_ref().map_or(h[1], |d| d.world.height.sample(p[0], p[1]));
                    app.shape.draw_heights.push(gy + app.shape.draw_offset);
                }
                if app.shape.tool == ShapeTool::Point {
                    app.finish_shape();
                }
            }
        }
        if !typing {
            if back { crate::drawing::undo(app); }
            if enter { app.finish_shape(); }
        }
        if esc {
            app.shape.points.clear();
            app.shape.draw_heights.clear();
        }
        return;
    }
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    // A drag in progress, whichever kind (3D gizmo axis, vertex drag, or whole-shape move).
    if app.shape.drag_before.is_some() {
        if esc {
            if let Some(before) = app.shape.drag_before.take() { app.doc.as_mut().unwrap().world.shape_layers = before; }
            app.shape.move_from = None;
            app.shape.gizmo_drag = None;
            app.shape.handle_drag = None;
            return;
        }
        if primary_down {
            if let Some((ci, is_out)) = app.shape.handle_drag {
                if let (Some(h), Some((l, s))) = (hit, app.shape.selection.iter().next().copied()) {
                    let doc = app.doc.as_mut().unwrap();
                    if let Some(shape) = doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)) {
                        shape.set_spline_handle(ci, is_out, [h[0], h[2]], modifiers.alt);
                    }
                }
            } else if let Some(drag) = app.shape.gizmo_drag.clone() {
                let before = app.shape.drag_before.as_ref().unwrap();
                let doc = app.doc.as_mut().unwrap();
                let snap = modifiers.command;
                match drag.axis {
                    ShapeAxis::X | ShapeAxis::Y | ShapeAxis::Z => {
                        let along_raw = (mouse - drag.start_mouse).dot(drag.screen_dir) * drag.screen_scale;
                        let along = if app.settings.grid_snap {
                            let g = app.settings.grid_step.max(0.01);
                            (along_raw / g).round() * g
                        } else if snap {
                            along_raw.round()
                        } else {
                            along_raw
                        };
                        let height = &doc.world.height;
                        if drag.whole {
                            for &(l, s) in &app.shape.selection {
                                if let (Some(src), Some(dst)) = (
                                    before.get(l).and_then(|x| x.shapes.get(s)),
                                    doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)),
                                ) {
                                    *dst = src.clone();
                                    if drag.axis == ShapeAxis::Y {
                                        dst.offset_heights(along, height);
                                    } else if drag.axis == ShapeAxis::X {
                                        dst.translate(along, 0.0);
                                    } else {
                                        dst.translate(0.0, along);
                                    }
                                }
                            }
                        } else if let Some((l, s)) = app.shape.selection.iter().next().copied() {
                            if let (Some(src), Some(dst)) = (
                                before.get(l).and_then(|x| x.shapes.get(s)),
                                doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)),
                            ) {
                                *dst = src.clone();
                                if drag.axis == ShapeAxis::Y {
                                    dst.ensure_edit_heights(height);
                                }
                                for &i in &app.shape.vertices {
                                    if i < dst.edit_points().len() {
                                        match drag.axis {
                                            ShapeAxis::X => dst.move_edit_point(i, along, 0.0),
                                            ShapeAxis::Z => dst.move_edit_point(i, 0.0, along),
                                            ShapeAxis::Y => {
                                                let y = dst.edit_point_y(i, height) + along;
                                                dst.set_edit_height(i, y, height);
                                            }
                                            ShapeAxis::Plane => {}
                                        }
                                    }
                                }
                            }
                        }
                    }
                    ShapeAxis::Plane => {
                        if let (Some(h), Some(from)) = (hit, drag.start_ground) {
                            let dx = h[0] - from[0];
                            let dz = h[2] - from[1];
                            if drag.whole {
                                for &(l, s) in &app.shape.selection {
                                    if let (Some(src), Some(dst)) = (
                                        before.get(l).and_then(|x| x.shapes.get(s)),
                                        doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)),
                                    ) {
                                        *dst = src.clone();
                                        dst.translate(dx, dz);
                                    }
                                }
                            } else if let Some((l, s)) = app.shape.selection.iter().next().copied() {
                                if let (Some(src), Some(dst)) = (
                                    before.get(l).and_then(|x| x.shapes.get(s)),
                                    doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)),
                                ) {
                                    *dst = src.clone();
                                    for &i in &app.shape.vertices {
                                        dst.move_edit_point(i, dx, dz);
                                    }
                                }
                            }
                        }
                    }
                }
            } else if let Some(h) = hit {
                let doc = app.doc.as_mut().unwrap();
                if let Some((l, s)) = app.shape.selection.iter().next().copied() {
                    if let Some(from) = app.shape.move_from {
                        let dx = h[0] - from[0];
                        let dz = h[2] - from[1];
                        if let Some(shape) = doc.world.shape_layers.get_mut(l).and_then(|x| x.shapes.get_mut(s)) {
                            for &i in &app.shape.vertices {
                                shape.move_edit_point(i, dx, dz);
                            }
                        }
                        app.shape.move_from = Some([h[0], h[2]]);
                    }
                }
            }
            ctx.request_repaint();
        } else if let Some(before) = app.shape.drag_before.take() {
            app.shape.move_from = None;
            app.shape.gizmo_drag = None;
            app.shape.handle_drag = None;
            app.doc.as_mut().unwrap().history.push(t("Edit shape"), Change::Shapes(before));
        }
        return;
    }
    if app.shape.boxing.is_some() && !primary_down {
        app.leave_browser();
    }
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    if let Some((_, end, _)) = &mut app.shape.boxing {
        *end = mouse;
        if !primary_down {
            let (a, b, add) = app.shape.boxing.take().unwrap();
            let r = Rect::from_two_pos(a, b);
            // If a single shape is selected and the box catches its vertices, multi-select those vertices.
            let mut picked_verts = Vec::new();
            if app.shape.selection.len() == 1 {
                let (l, s) = *app.shape.selection.iter().next().unwrap();
                if let Some(shape) = world.shape_layers.get(l).and_then(|x| x.shapes.get(s)) {
                    for i in 0..shape.edit_points().len() {
                        if shape_edit_pt_screen(world, v, shape, i).is_some_and(|q| r.contains(q)) {
                            picked_verts.push(i);
                        }
                    }
                }
            }
            if !picked_verts.is_empty() {
                if !add {
                    app.shape.vertices.clear();
                }
                app.shape.vertices.extend(picked_verts);
            } else {
                if !add {
                    app.shape.selection.clear();
                }
                app.shape.vertices.clear();
                for (li, l) in world.shape_layers.iter().enumerate().filter(|(_, l)| l.visible) {
                    for (si, s) in l.shapes.iter().enumerate() {
                        if (0..s.points.len()).any(|i| shape_pt_screen(world, v, s, i).is_some_and(|q| r.contains(q))) {
                            app.shape.selection.insert((li, si));
                        }
                    }
                }
            }
        }
        ctx.request_repaint();
        return;
    }
    let single = (app.shape.selection.len() == 1).then(|| *app.shape.selection.iter().next().unwrap());
    let shape = single.and_then(|(l, s)| world.shape_layers.get(l)?.shapes.get(s));
    if select_all && !typing {
        if let Some(s) = shape {
            app.shape.vertices = (0..s.edit_points().len()).collect();
            return;
        }
    }
    let vertex_near = |m: Pos2| shape.and_then(|s| {
        (0..s.edit_points().len())
            .filter_map(|i| Some((i, (shape_edit_pt_screen(world, v, s, i)? - m).length())))
            .filter(|(_, d)| *d < 10.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    if let Some(h) = resp.hover_pos().and_then(|m| shape_handle(world, v, &app.shape.selection, &app.shape.vertices, m)) {
        ctx.set_cursor_icon(match h {
            ShapeHandle::Gizmo(_) => egui::CursorIcon::Move,
            _ => egui::CursorIcon::Grab,
        });
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let origin = ctx.input(|i| i.pointer.press_origin()).unwrap_or(mouse);
        let (ro, rd) = v.ray(origin);
        let ground = pick_terrain(&world.height, ro, rd, v.ortho);
        match (shape_handle(world, v, &app.shape.selection, &app.shape.vertices, origin), single) {
            (Some(ShapeHandle::Gizmo(axis)), _) => {
                if let Some((pivot, whole)) = shape_gizmo_pivot(world, &app.shape.selection, &app.shape.vertices) {
                    let size = gizmo_size(v, pivot) * 0.85;
                    let (screen_dir, screen_scale) = if axis == ShapeAxis::Plane {
                        (egui::Vec2::ZERO, 1.0)
                    } else if let (Some(c), Some(e)) = (v.project(pivot), v.project(add(pivot, mul(shape_axis_vec(axis), size)))) {
                        let d = e - c;
                        let len = d.length().max(1.0);
                        (d / len, size / len)
                    } else {
                        (egui::Vec2::new(0.0, -1.0), 0.05)
                    };
                    app.shape.gizmo_drag = Some(ShapeGizmoDrag {
                        axis,
                        start_mouse: origin,
                        screen_dir,
                        screen_scale,
                        start_ground: ground.map(|g| [g[0], g[2]]),
                        whole,
                        pivot,
                    });
                    app.shape.handle_drag = None;
                    app.shape.move_from = None;
                    app.shape.drag_before = Some(world.shape_layers.clone());
                }
            }
            (Some(ShapeHandle::Tangent(i, is_out)), _) => {
                app.shape.handle_drag = Some((i, is_out));
                app.shape.gizmo_drag = None;
                app.shape.move_from = None;
                app.shape.drag_before = Some(world.shape_layers.clone());
            }
            (Some(ShapeHandle::Vertex(i)), _) => {
                if !app.shape.vertices.contains(&i) {
                    if !modifiers.shift {
                        app.shape.vertices.clear();
                    }
                    app.shape.vertices.insert(i);
                }
                app.shape.gizmo_drag = None;
                app.shape.handle_drag = None;
                app.shape.move_from = ground.map(|g| [g[0], g[2]]);
                app.shape.drag_before = Some(world.shape_layers.clone());
            }
            (Some(ShapeHandle::Edge(a)), Some((l, s))) => {
                let before = world.shape_layers.clone();
                let grip = edge_grips(world, v, &world.shape_layers[l].shapes[s]).into_iter().find(|g| g.0 == a);
                if let Some((_, at, ay, _)) = grip {
                    let doc = app.doc.as_mut().unwrap();
                    let h = &doc.world.height;
                    doc.world.shape_layers[l].shapes[s].insert_point(a + 1, at, ay, h);
                    app.shape.vertices.clear();
                    app.shape.vertices.insert(a + 1);
                    app.shape.gizmo_drag = None;
                    app.shape.handle_drag = None;
                    app.shape.move_from = Some(at);
                    app.shape.drag_before = Some(before);
                }
            }
            _ => app.shape.boxing = Some((origin, mouse, modifiers.shift)),
        }
        return;
    }
    if resp.secondary_clicked() {
        if let Some(ShapeHandle::Vertex(i)) = shape_handle(world, v, &app.shape.selection, &app.shape.vertices, mouse) {
            app.shape.vertices.clear();
            app.shape.vertices.insert(i);
            app.delete_shape_part();
            return;
        }
    }
    if resp.clicked() {
        if modifiers.command {
            // Ctrl+click on an edge of the selected shape adds a vertex there.
            let at = shape.and_then(|s| shape_edit_segments(s).find(|(a, b)| match (shape_edit_pt_screen(world, v, s, *a), shape_edit_pt_screen(world, v, s, *b)) {
                (Some(a), Some(b)) => near_segment(mouse, a, b) < 8.0,
                _ => false,
            }));
            if let (Some((a, b)), Some(h), Some((l, s))) = (at, hit, single) {
                let before = world.shape_layers.clone();
                let doc = app.doc.as_mut().unwrap();
                let sh = &mut doc.world.shape_layers[l].shapes[s];
                let ay = sh.edit_has_heights().then(|| (sh.edit_point_y(a, &doc.world.height) + sh.edit_point_y(b, &doc.world.height)) * 0.5);
                sh.insert_point(a + 1, [h[0], h[2]], ay, &doc.world.height);
                doc.history.push(t("Edit shape"), Change::Shapes(before));
                app.shape.vertices.clear();
                app.shape.vertices.insert(a + 1);
            }
        } else if let Some(i) = vertex_near(mouse) {
            if modifiers.shift {
                if !app.shape.vertices.remove(&i) {
                    app.shape.vertices.insert(i);
                }
            } else {
                app.shape.vertices.clear();
                app.shape.vertices.insert(i);
            }
        } else if let (Some(ShapeHandle::Edge(a)), Some((l, s))) = (shape_handle(world, v, &app.shape.selection, &app.shape.vertices, mouse), single) {
            let before = world.shape_layers.clone();
            if let Some((_, at, ay, _)) = edge_grips(world, v, &world.shape_layers[l].shapes[s]).into_iter().find(|g| g.0 == a) {
                let doc = app.doc.as_mut().unwrap();
                let h = &doc.world.height;
                doc.world.shape_layers[l].shapes[s].insert_point(a + 1, at, ay, h);
                doc.history.push(t("Edit shape"), Change::Shapes(before));
                app.shape.vertices.clear();
                app.shape.vertices.insert(a + 1);
            }
        } else if matches!(shape_handle(world, v, &app.shape.selection, &app.shape.vertices, mouse), Some(ShapeHandle::Gizmo(_))) {
            // Gizmo axes act on drag.
        } else {
            let picked = pick_shape(world, v, mouse, hit);
            app.leave_browser();
            app.shape.vertices.clear();
            if modifiers.shift {
                if let Some(p) = picked {
                    if !app.shape.selection.remove(&p) {
                        app.shape.selection.insert(p);
                    }
                }
            } else {
                app.shape.selection = picked.into_iter().collect();
            }
        }
    }
    if del && !typing {
        app.delete_shape_part();
    }
    if esc {
        if !app.shape.vertices.is_empty() {
            app.shape.vertices.clear();
        } else {
            app.shape.selection.clear();
        }
    }
}

/// A line over the ground through map points. Long sides follow the terrain between their
/// points, and a side seen only in part (passing behind the camera, or with both ends off
/// screen) is still drawn where it shows.
pub(crate) fn draw_polyline(painter: &egui::Painter, v: &View, world: &dz_core::world::World, points: &[[f32; 2]], stroke: Stroke) {
    draw_polyline_within(painter, v, world, points, stroke, f32::INFINITY);
}

/// How far a shape is drawn in a view: `setting` metres in the 3D view, everything from above
/// and at the largest setting.
fn shape_reach(v: &View, setting: f32) -> f32 {
    if v.ortho || setting >= crate::settings::SHAPE_DISTANCE_MAX { f32::INFINITY } else { setting }
}

/// Ground distance from the eye to the nearest point of the side `a`-`b`.
fn eye_distance(v: &View, a: [f32; 2], b: [f32; 2]) -> f32 {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let len2 = dx * dx + dz * dz;
    let t = if len2 < 1e-6 { 0.0 } else { (((v.eye[0] - a[0]) * dx + (v.eye[2] - a[1]) * dz) / len2).clamp(0.0, 1.0) };
    (v.eye[0] - (a[0] + dx * t)).hypot(v.eye[2] - (a[1] + dz * t))
}

/// `draw_polyline` leaving out the sides farther than `max_dist` metres from the eye. Points
/// closer than a point and a half of the screen to the last one drawn are passed over: seen
/// from far, that is most of a road.
pub(crate) fn draw_polyline_within(painter: &egui::Painter, v: &View, world: &dz_core::world::World, points: &[[f32; 2]], stroke: Stroke, max_dist: f32) {
    let ground = |x: f32, z: f32| [x, world.height.sample(x, z) + 0.3, z];
    let area = v.rect.expand(stroke.width + 2.0);
    let draw = |a: V3, b: V3| {
        if let Some((p, q)) = v.segment(a, b) {
            if Rect::from_two_pos(p, q).intersects(area) {
                painter.line_segment([p, q], stroke);
            }
        }
    };
    let Some((first, rest)) = points.split_first() else { return };
    let mut from = *first;
    for (i, &b) in rest.iter().enumerate() {
        let a = from;
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let near = eye_distance(v, a, b);
        let screen_point = if v.ortho { v.mpp } else { near * 2.0 * v.tan_half_fov / v.rect.height().max(1.0) };
        if len < screen_point * 1.5 && i + 1 < rest.len() {
            continue;
        }
        from = b;
        if near > max_dist {
            continue;
        }
        // Near the eye a side is split finely so it lies on the ground; far off, coarsely.
        let pieces = if v.ortho || len < 1e-3 { 1 } else { ((len / (near * 0.03).max(4.0)).ceil() as usize).clamp(1, 256) };
        let mut prev = ground(a[0], a[1]);
        for k in 1..=pieces {
            let s = k as f32 / pieces as f32;
            let next = ground(a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s);
            draw(prev, next);
            prev = next;
        }
    }
}

/// The start (green) or end (red) of a road, with its name, so the way it runs shows.
fn end_marker(painter: &egui::Painter, v: &View, world: &dz_core::world::World, p: [f32; 2], start: bool) {
    let Some(s) = v.project([p[0], world.height.sample(p[0], p[1]), p[1]]) else { return };
    let (col, text) = if start { (Color32::from_rgb(70, 210, 90), t("Start")) } else { (Color32::from_rgb(230, 70, 60), t("End")) };
    painter.circle_stroke(s, 10.0, Stroke::new(2.5_f32, col));
    painter.circle_filled(s, 3.0, col);
    let at = s + vec2(13.0, 13.0);
    let font = egui::FontId::proportional(12.0);
    let galley = painter.layout_no_wrap(text.clone(), font.clone(), Color32::WHITE);
    painter.rect_filled(Rect::from_min_size(at - vec2(3.0, 1.0), galley.size() + vec2(6.0, 2.0)), 3.0, col.gamma_multiply(0.85));
    painter.text(at, egui::Align2::LEFT_TOP, text, font, Color32::WHITE);
}

/// The ends the selected road can be joined to, and the join the pointer would make.
fn draw_join(app: &App, painter: &egui::Painter, v: &View, world: &dz_core::world::World, mouse: Option<Pos2>) {
    let Some(a) = app.line.selected_route.filter(|i| *i < world.routes.len()) else { return };
    let family = &world.routes[a].family;
    let target = mouse.and_then(|m| join_target(app, v, m, app.cursor_ground));
    let col = Color32::from_rgb(90, 200, 255);
    for (i, r) in world.routes.iter().enumerate().filter(|(i, r)| *i != a && r.family == *family) {
        for at_end in [false, true] {
            let Some(s) = crate::joining::end_of(r, at_end).filter(|_| crate::joining::is_free(r, at_end, &app.road_catalog)).and_then(|p| shape_screen(world, v, p)) else { continue };
            if !v.rect.contains(s) { continue; }
            let lit = target == Some((i, at_end));
            painter.circle_filled(s, if lit { 7.0 } else { 4.0 }, col);
            painter.circle_stroke(s, if lit { 13.0 } else { 10.0 }, Stroke::new(2.0_f32, if lit { Color32::WHITE } else { col }));
        }
    }
    let Some((b, b_end)) = target else { return };
    let from = crate::joining::end_of(&world.routes[a], join_end(world, a, (b, b_end)));
    let to = crate::joining::end_of(&world.routes[b], b_end);
    if let (Some(p), Some(q)) = (from.and_then(|p| shape_screen(world, v, p)), to.and_then(|p| shape_screen(world, v, p))) {
        let ok = world.routes[b].family == *family;
        painter.extend(egui::Shape::dashed_line(&[p, q], Stroke::new(2.5_f32, if ok { Color32::WHITE } else { Color32::from_rgb(235, 70, 60) }), 7.0, 5.0));
    }
}

/// The measuring tool: a click adds a point, Backspace takes the last back, Esc or a right
/// click ends.
fn measure_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View) {
    let Some(doc) = &app.doc else { return };
    if ctx.input(|i| i.key_pressed(Key::Escape)) || resp.secondary_clicked() {
        app.measure = Default::default();
        app.status.clear();
        return;
    }
    if ctx.input(|i| i.key_pressed(Key::Backspace)) {
        app.measure.points.pop();
    }
    let Some(mouse) = resp.hover_pos() else { return };
    let (o, d) = v.ray(mouse);
    if resp.clicked() {
        if let Some(h) = pick_terrain(&doc.world.height, o, d, v.ortho) {
            app.measure.points.push([h[0], h[2]]);
        }
    }
    app.status = t("Measuring: a click adds a point, Backspace takes the last back, Esc or a right click ends");
}

/// What the measured line says: its length on the map and along the ground, the climb, and the
/// area it closes.
pub fn measure_text(world: &dz_core::world::World, points: &[[f32; 2]]) -> String {
    if points.len() < 2 {
        return t("Click on the map to start measuring");
    }
    let (mut flat, mut ground) = (0.0f32, 0.0f32);
    for s in points.windows(2) {
        let d = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        flat += d;
        // Along the ground, in steps of about a metre.
        let n = (d.ceil() as usize).clamp(1, 4000);
        let mut prev = [s[0][0], world.height.sample(s[0][0], s[0][1]), s[0][1]];
        for k in 1..=n {
            let t = k as f32 / n as f32;
            let p = [s[0][0] + (s[1][0] - s[0][0]) * t, 0.0, s[0][1] + (s[1][1] - s[0][1]) * t];
            let p = [p[0], world.height.sample(p[0], p[2]), p[2]];
            ground += ((p[0] - prev[0]).powi(2) + (p[1] - prev[1]).powi(2) + (p[2] - prev[2]).powi(2)).sqrt();
            prev = p;
        }
    }
    let (a, b) = (points[0], points[points.len() - 1]);
    let climb = world.height.sample(b[0], b[1]) - world.height.sample(a[0], a[1]);
    let mut text = tf("{0} m, {1} m along the ground, {2} m height", &[&format!("{flat:.1}"), &format!("{ground:.1}"), &format!("{climb:+.1}")]);
    if points.len() >= 3 {
        let mut area = 0.0f32;
        for k in 0..points.len() {
            let (p, q) = (points[k], points[(k + 1) % points.len()]);
            area += p[0] * q[1] - q[0] * p[1];
        }
        let area = area.abs() * 0.5;
        text.push_str(&format!("   {}", tf("area {0} m² ({1} ha)", &[&format!("{area:.0}"), &format!("{:.2}", area / 10_000.0)])));
    }
    text
}

fn draw_overlays(app: &App, ui: &egui::Ui, v: &View, resp: &egui::Response, hover: Option<V3>) {
    let painter = ui.painter_at(v.rect);
    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    crate::library_ui::biomes_ui::draw_water(app, &painter, v, hover);
    crate::library_ui::places_ui::draw(app, &painter, v);
    crate::library_ui::road_plan_ui::draw(app, &painter, v);
    crate::library_ui::rail_plan_ui::draw(app, &painter, v);
    crate::library_ui::planner_ui::draw(app, &painter, v);
    // How far the selected village, town, summer camp, military base, airfield or castle reaches.
    for (line, strong) in crate::library_ui::town_ui::outlines(app)
        .into_iter()
        .chain(crate::library_ui::camp_ui::outlines(app))
        .chain(crate::library_ui::military_ui::outlines(app))
        .chain(crate::library_ui::airfield_ui::outlines(app))
        .chain(crate::library_ui::runway_ui::outlines(app))
        .chain(crate::library_ui::castle_ui::outlines(app))
    {
        for (width, col) in [(3.0f32, Color32::from_black_alpha(150)), (1.6, Color32::from_rgb(255, 170, 90))] {
            draw_polyline(&painter, v, world, &line, Stroke::new(width, col.gamma_multiply(strong)));
        }
    }
    // Preview of the hollows a selected Lakes generator will fill, before Generate runs.
    if let Some(id) = app.selected_generator.filter(|id| *id == app.lakes_preview.for_id) {
        let _ = id;
        for lake in &app.lakes_preview.lakes {
            if lake.points.len() >= 3 {
                let mut closed = lake.points.clone();
                closed.push(lake.points[0]);
                for (width, col) in [(3.0f32, Color32::BLACK), (1.6f32, Color32::from_rgb(70, 185, 255))] {
                    draw_polyline(&painter, v, world, &closed, Stroke::new(width, col));
                }
            }
            for hole in &lake.holes {
                if hole.len() >= 3 {
                    let mut closed = hole.clone();
                    closed.push(hole[0]);
                    for (width, col) in [(2.5f32, Color32::BLACK), (1.4f32, Color32::from_rgb(230, 210, 110))] {
                        draw_polyline(&painter, v, world, &closed, Stroke::new(width, col));
                    }
                }
            }
        }
    }
    // The square an armed stamp will cover.
    if let (Some(size), Some(c), Mode::Landscape) = (crate::stamps_ui::armed_size(app), app.cursor_ground.filter(|_| resp.hovered() && !app.ground_locked()), app.mode) {
        let h = size * 0.5;
        let square = [[c[0] - h, c[2] - h], [c[0] + h, c[2] - h], [c[0] + h, c[2] + h], [c[0] - h, c[2] + h], [c[0] - h, c[2] - h]];
        for (width, col) in [(3.0f32, Color32::BLACK), (1.5f32, Color32::from_rgb(205, 175, 60))] {
            draw_polyline(&painter, v, world, &square, Stroke::new(width, col));
        }
    }
    if app.measure.active {
        let mut line = app.measure.points.clone();
        if let Some(c) = app.cursor_ground.filter(|_| resp.hovered()) { line.push([c[0], c[2]]); }
        if line.len() >= 3 {
            let closing = [line[line.len() - 1], line[0]];
            draw_polyline(&painter, v, world, &closing, Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 230, 80, 120)));
        }
        for (width, col) in [(3.5f32, Color32::BLACK), (1.8f32, Color32::from_rgb(255, 230, 80))] {
            draw_polyline(&painter, v, world, &line, Stroke::new(width, col));
        }
        for p in &app.measure.points {
            if let Some(c) = shape_screen(world, v, *p) { painter.circle_filled(c, 4.0, Color32::from_rgb(255, 230, 80)); }
        }
        if let (Some(last), Some(p)) = (app.measure.points.last(), line.last()) { segment_label(&painter, v, world, *last, *p, None); }
        let text = measure_text(world, &line);
        // Under the bar of the view, clear of the minimap.
        let at = v.rect.center_top() + vec2(0.0, 44.0);
        painter.text(at + vec2(1.0, 1.0), egui::Align2::CENTER_TOP, &text, egui::FontId::proportional(14.0), Color32::BLACK);
        painter.text(at, egui::Align2::CENTER_TOP, &text, egui::FontId::proportional(14.0), Color32::from_rgb(255, 230, 80));
    }
    // Where the clone brush copies from, as it moves with the cursor.
    if app.mode == Mode::Satellite && resp.hovered() {
        if let Some((s, r)) = app.cursor_ground.and_then(|c| crate::satellite::source_on_map(app, c[0], c[2])) {
            let ring: Vec<[f32; 2]> = (0..=48).map(|k| { let a = k as f32 / 48.0 * std::f32::consts::TAU; [s[0] + r * a.cos(), s[1] + r * a.sin()] }).collect();
            for (width, col) in [(3.0f32, Color32::BLACK), (1.5f32, Color32::from_rgb(255, 210, 60))] {
                draw_polyline(&painter, v, world, &ring, Stroke::new(width, col));
                draw_polyline(&painter, v, world, &[[s[0] - r * 0.3, s[1]], [s[0] + r * 0.3, s[1]]], Stroke::new(width, col));
                draw_polyline(&painter, v, world, &[[s[0], s[1] - r * 0.3], [s[0], s[1] + r * 0.3]], Stroke::new(width, col));
            }
        }
    }
    // Shapes, road lines and modifier markers farther than this are left out of the 3D view.
    let reach = shape_reach(v, app.settings.shape_draw_distance);
    if app.show_lines {
        for (i, r) in world.routes.iter().enumerate() {
            let selected = app.line.selected_route == Some(i);
            let col = if selected { Color32::from_rgb(255, 170, 40) } else if dayz_road_tool::rails::is_track_family(&r.family) { Color32::from_rgb(200, 150, 255) } else { Color32::from_rgb(120, 230, 150) };
            draw_polyline_within(&painter, v, world, &r.centerline, Stroke::new(if selected { 2.6_f32 } else { 1.6 }, col), if selected { f32::INFINITY } else { reach });
        }
    }
    if app.mode == Mode::Lines && app.line.action == LineAction::Edit {
        // Where the selected route begins and ends, whichever way it is edited.
        if let Some(r) = app.line.selected_route.and_then(|i| world.routes.get(i)) {
            let line = if r.centerline.len() >= 2 { &r.centerline } else { &r.points };
            if let (Some(a), Some(b)) = (line.first(), line.last()) {
                end_marker(&painter, v, world, *a, true);
                if (a[0] - b[0]).hypot(a[1] - b[1]) > 0.5 { end_marker(&painter, v, world, *b, false); }
            }
        }
        if app.line.join_armed { draw_join(app, &painter, v, world, resp.hover_pos()); }
        if let Some(r) = app.line.selected_route.and_then(|i| world.routes.get(i)).filter(|r| r.method != RoadDraw::Parts && !app.line.join_armed) {
            let col = Color32::from_rgb(255, 170, 40);
            draw_polyline(&painter, v, world, &r.points, Stroke::new(1.0_f32, col));
            for (i, p) in r.points.iter().enumerate() {
                if let Some(c) = shape_screen(world, v, *p) {
                    let marked = app.line.selected_point == Some(i);
                    painter.circle_filled(c, if marked { 7.0 } else { 5.0 }, if marked { Color32::WHITE } else { col });
                }
            }
            for w in r.points.windows(2) {
                if let Some(c) = shape_screen(world, v, [(w[0][0] + w[1][0]) * 0.5, (w[0][1] + w[1][1]) * 0.5]) {
                    painter.circle_stroke(c, 6.0, Stroke::new(1.0_f32, col));
                    painter.text(c, egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(12.0), col);
                }
            }
        }
    }
    if app.show_shapes {
        use dz_core::shapes::ShapeKind;
        let grip = if app.mode == Mode::Shapes && app.shape.tool == ShapeTool::Edit {
            resp.hover_pos().and_then(|m| shape_handle(world, v, &app.shape.selection, &app.shape.vertices, m))
        } else {
            None
        };
        for (li, l) in world.shape_layers.iter().enumerate().filter(|(_, l)| l.visible) {
            for (si, s) in l.shapes.iter().enumerate() {
                let selected = app.shape.selection.contains(&(li, si));
                let col = if selected { Color32::from_rgb(255, 150, 30) } else { SHAPE_COLORS[li % SHAPE_COLORS.len()] };
                let max_dist = if selected { f32::INFINITY } else { reach };
                if s.kind == ShapeKind::Point {
                    if eye_distance(v, s.points[0], s.points[0]) > max_dist {
                        continue;
                    }
                    if let Some(c) = shape_pt_screen(world, v, s, 0).filter(|c| v.rect.contains(*c)) {
                        painter.circle_filled(c, if selected { 5.5 } else { 3.5 }, col);
                    }
                } else if s.has_heights() {
                    let stroke = Stroke::new(if selected { 2.6_f32 } else { 1.5 }, col);
                    for (a, b) in shape_segments(s) {
                        if eye_distance(v, s.points[a], s.points[b]) > max_dist {
                            continue;
                        }
                        if let (Some(pa), Some(pb)) = (shape_pt_screen(world, v, s, a), shape_pt_screen(world, v, s, b)) {
                            painter.line_segment([pa, pb], stroke);
                        }
                    }
                    // Vertical height stems from ground surface to sunk/raised 3D vertices.
                    for i in 0..s.points.len() {
                        let p3 = shape_pt3(world, s, i);
                        let gy = world.height.sample(p3[0], p3[2]);
                        if (p3[1] - gy).abs() > 0.15 {
                            if let (Some(sp), Some(sg)) = (v.project(p3), v.project([p3[0], gy + 0.15, p3[2]])) {
                                let stem_col = if p3[1] < gy { Color32::from_rgba_unmultiplied(110, 190, 255, 175) } else { Color32::from_rgba_unmultiplied(255, 225, 120, 175) };
                                painter.line_segment([sg, sp], Stroke::new(1.2_f32, stem_col));
                                painter.circle_stroke(sg, 3.0, Stroke::new(1.0_f32, stem_col));
                            }
                        }
                    }
                } else {
                    draw_polyline_within(&painter, v, world, &s.points, Stroke::new(if selected { 2.6_f32 } else { 1.4 }, col), max_dist);
                    if s.kind == ShapeKind::Polygon && s.points.len() > 2 {
                        draw_polyline_within(&painter, v, world, &[*s.points.last().unwrap(), s.points[0]], Stroke::new(if selected { 2.6_f32 } else { 1.4 }, col), max_dist);
                    }
                }
                if selected && app.mode == Mode::Shapes && app.shape.selection.len() == 1 && app.shape.tool == ShapeTool::Edit {
                    if s.is_spline() {
                        let cage = Stroke::new(1.0_f32, col.gamma_multiply(0.45));
                        for (a, b) in shape_edit_segments(s) {
                            if let (Some(pa), Some(pb)) = (shape_edit_pt_screen(world, v, s, a), shape_edit_pt_screen(world, v, s, b)) {
                                painter.line_segment([pa, pb], cage);
                            }
                        }
                    }
                    for i in 0..s.edit_points().len() {
                        if let Some(c) = shape_edit_pt_screen(world, v, s, i) {
                            let is_sel = app.shape.vertices.contains(&i);
                            let lit = is_sel || grip == Some(ShapeHandle::Vertex(i));
                            painter.circle_filled(c, if lit { 6.5 } else { 4.5 }, if is_sel { Color32::WHITE } else if lit { Color32::YELLOW } else { col });
                            if is_sel && s.is_spline() {
                                let hy = if s.edit_has_heights() { Some(s.edit_point_y(i, &world.height)) } else { None };
                                let hcol = Color32::from_rgb(80, 210, 255);
                                for out in [false, true] {
                                    if let Some(hp) = s.spline_handle_world(i, out) {
                                        let hs = match hy {
                                            Some(yy) => v.project([hp[0], yy, hp[1]]),
                                            None => shape_screen(world, v, hp),
                                        };
                                        if let Some(hs) = hs {
                                            let hlit = grip == Some(ShapeHandle::Tangent(i, out)) || app.shape.handle_drag == Some((i, out));
                                            painter.line_segment([c, hs], Stroke::new(if hlit { 2.0_f32 } else { 1.3_f32 }, if hlit { Color32::YELLOW } else { hcol }));
                                            painter.circle_filled(hs, if hlit { 6.0 } else { 4.5 }, if hlit { Color32::YELLOW } else { hcol });
                                        }
                                    }
                                }
                            }
                        }
                    }
                    for (a, _, _, c) in edge_grips(world, v, s) {
                        let lit = grip == Some(ShapeHandle::Edge(a));
                        painter.circle_stroke(c, if lit { 8.0 } else { 6.0 }, Stroke::new(1.0_f32, if lit { Color32::WHITE } else { col }));
                        painter.text(c, egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(12.0), if lit { Color32::WHITE } else { col });
                    }
                }
            }
        }
        // Draw the 3D move gizmo on top of the selected point(s) or whole shape.
        if app.mode == Mode::Shapes && app.shape.tool == ShapeTool::Edit {
            if let Some((pivot, _)) = shape_gizmo_pivot(world, &app.shape.selection, &app.shape.vertices) {
                let hover_axis = match grip {
                    Some(ShapeHandle::Gizmo(a)) => Some(a),
                    _ => app.shape.gizmo_drag.as_ref().map(|d| d.axis),
                };
                draw_shape_gizmo(&painter, v, pivot, hover_axis);
                // Show elevation readout while dragging vertically.
                if let Some(drag) = app.shape.gizmo_drag.as_ref().filter(|d| d.axis == crate::app::ShapeAxis::Y) {
                    if let Some(c) = v.project(pivot) {
                        let gy = world.height.sample(pivot[0], pivot[2]);
                        let rel = pivot[1] - gy;
                        let dy = pivot[1] - drag.pivot[1];
                        let label = format!("Y {:.1} m  ({:+.1} m vs ground, dY {:+.1} m)", pivot[1], rel, dy);
                        painter.text(c + vec2(0.0, -26.0), egui::Align2::CENTER_BOTTOM, label, egui::FontId::proportional(12.0), Color32::WHITE);
                    }
                }
            }
        }
    }
    if let Some((a, b, _)) = app.shape.boxing {
        painter.rect(Rect::from_two_pos(a, b), 0.0, crate::palette::tint(theme::pal().accent, 40), Stroke::new(1.0_f32, theme::pal().accent), egui::StrokeKind::Inside);
    }
    if app.mode == Mode::Shapes && !app.shape.points.is_empty() {
        let col = Color32::from_rgb(255, 120, 40);
        let mut pts = app.shape.points.clone();
        let mut hs = app.shape.draw_heights.clone();
        let mods = painter.ctx().input(|i| i.modifiers);
        if let Some(h) = hover {
            let p = line_point(app, &app.shape.points, [h[0], h[2]], mods);
            if let Some(last) = app.shape.points.last() { segment_label(&painter, v, world, *last, p, None); }
            pts.push(p);
            if !app.shape.snap_to_ground {
                hs.push(world.height.sample(p[0], p[1]) + app.shape.draw_offset);
            }
        }
        let closed = app.shape.tool == ShapeTool::Polygon && pts.len() > 2;
        let (draw_pts, draw_hs) = if app.shape.draw_spline && pts.len() >= 2 {
            let (mut sp, mut sh) = dz_core::shapes::sample_spline(&pts, if !app.shape.snap_to_ground && hs.len() == pts.len() { &hs } else { &[] }, closed, app.shape.spline_steps);
            if closed && !sp.is_empty() {
                sp.push(sp[0]);
                if !sh.is_empty() { sh.push(sh[0]); }
            }
            (sp, sh)
        } else {
            if closed {
                pts.push(pts[0]);
                if !hs.is_empty() { hs.push(hs[0]); }
            }
            (pts, hs)
        };
        if !app.shape.snap_to_ground && draw_hs.len() == draw_pts.len() {
            for w in 0..draw_pts.len().saturating_sub(1) {
                if let (Some(a), Some(b)) = (v.project([draw_pts[w][0], draw_hs[w], draw_pts[w][1]]), v.project([draw_pts[w + 1][0], draw_hs[w + 1], draw_pts[w + 1][1]])) {
                    painter.line_segment([a, b], Stroke::new(2.5_f32, col));
                }
            }
            for (p, &y) in app.shape.points.iter().zip(&app.shape.draw_heights) {
                if let Some(s) = v.project([p[0], y, p[1]]) {
                    painter.circle_filled(s, 4.0, col);
                    let gy = world.height.sample(p[0], p[1]);
                    if (y - gy).abs() > 0.15 {
                        if let Some(sg) = v.project([p[0], gy + 0.15, p[1]]) {
                            painter.line_segment([sg, s], Stroke::new(1.2_f32, Color32::from_rgba_unmultiplied(110, 190, 255, 175)));
                        }
                    }
                }
            }
        } else {
            draw_polyline(&painter, v, world, &draw_pts, Stroke::new(2.5_f32, col));
            for p in &app.shape.points {
                if let Some(s) = shape_screen(world, v, *p) {
                    painter.circle_filled(s, 4.0, col);
                }
            }
        }
    }
    if !app.tile_limit.issues.is_empty() {
        let step = world.meta.tile_step();
        let size = world.meta.size_m();
        let limit = world.meta.max_tile_surfaces.max(1);
        let mpp_x = size / world.mask.width.max(1) as f32;
        let mpp_y = size / world.mask.height.max(1) as f32;
        if v.ortho {
            let mut drawn_runs = 0usize;
            const MAX_RUNS_2D: usize = 6000;
            for issue in &app.tile_limit.issues {
                let selected = app.tile_limit.selected == Some((issue.col, issue.row));
                let (x, z) = (issue.col as f32 * step, size - (issue.row as f32 + 1.0) * step);
                if let (Some(a), Some(b)) = (v.project([x, 0.0, z + step]), v.project([x + step, 0.0, z])) {
                    let rect = Rect::from_two_pos(a, b);
                    if !rect.intersects(v.rect) {
                        continue;
                    }
                    let fill = if selected {
                        Color32::from_rgba_unmultiplied(255, 200, 40, 38)
                    } else {
                        Color32::from_rgba_unmultiplied(230, 40, 40, 42)
                    };
                    let stroke = if selected {
                        Stroke::new(2.5_f32, Color32::from_rgb(255, 220, 60))
                    } else {
                        Stroke::new(1.5_f32, Color32::from_rgb(235, 60, 60))
                    };
                    painter.rect(rect, 0.0, fill, stroke, egui::StrokeKind::Inside);
                    if rect.width() > 54.0 && rect.height() > 22.0 {
                        let tag = format!("{:03}_{:03} ({}/{})", issue.col, issue.row, issue.surfaces.len(), limit);
                        painter.text(
                            rect.left_top() + egui::vec2(4.0, 3.0),
                            egui::Align2::LEFT_TOP,
                            tag,
                            egui::FontId::proportional(11.0),
                            if selected { Color32::from_rgb(255, 235, 110) } else { Color32::from_rgb(255, 190, 180) },
                        );
                    }
                    if app.tile_limit.show_pixels && drawn_runs < MAX_RUNS_2D && !issue.runs.is_empty() {
                        let budget = MAX_RUNS_2D - drawn_runs;
                        let stride = (issue.runs.len() / budget.max(1)).max(1);
                        let px_fill = if selected {
                            Color32::from_rgba_unmultiplied(255, 230, 40, 210)
                        } else {
                            Color32::from_rgba_unmultiplied(255, 50, 220, 200)
                        };
                        let px_stroke = Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(20, 10, 20, 210));
                        for run in issue.runs.iter().step_by(stride) {
                            let wx0 = run.x0 as f32 * mpp_x;
                            let wx1 = run.x1 as f32 * mpp_x;
                            let wz1 = size - run.y as f32 * mpp_y;
                            let wz0 = size - (run.y + 1) as f32 * mpp_y;
                            if let (Some(p0), Some(p1)) = (v.project([wx0, 0.0, wz1]), v.project([wx1, 0.0, wz0])) {
                                let mut r = Rect::from_two_pos(p0, p1);
                                if !r.intersects(v.rect) {
                                    continue;
                                }
                                // Keep single-pixel specks clearly visible when zoomed out.
                                if r.width() < 4.0 || r.height() < 4.0 {
                                    let c = r.center();
                                    r = Rect::from_center_size(c, egui::vec2(r.width().max(4.0), r.height().max(4.0)));
                                    painter.rect(r, 0.0, px_fill, px_stroke, egui::StrokeKind::Outside);
                                } else {
                                    painter.rect_filled(r, 0.0, px_fill);
                                    if r.height() >= 8.0 {
                                        painter.rect_stroke(r, 0.0, px_stroke, egui::StrokeKind::Inside);
                                    }
                                }
                                drawn_runs += 1;
                                if drawn_runs >= MAX_RUNS_2D {
                                    break;
                                }
                            }
                        }
                    }
                }
            }
        } else if app.tile_limit.show_pixels {
            // In 3D view, show excess pixels on nearby tiles right on the terrain surface.
            let mut drawn_runs = 0usize;
            const MAX_RUNS_3D: usize = 1500;
            let cam = app.camera.pos;
            for issue in &app.tile_limit.issues {
                let selected = app.tile_limit.selected == Some((issue.col, issue.row));
                let cx = (issue.col as f32 + 0.5) * step;
                let cz = size - (issue.row as f32 + 0.5) * step;
                let reach = if selected { step + 500.0 } else { step + 250.0 };
                if (cam[0] - cx).abs() > reach || (cam[2] - cz).abs() > reach {
                    continue;
                }
                let budget = MAX_RUNS_3D.saturating_sub(drawn_runs);
                if budget == 0 {
                    break;
                }
                let stride = (issue.runs.len() / budget.max(1)).max(1);
                let col = if selected {
                    Color32::from_rgb(255, 230, 50)
                } else {
                    Color32::from_rgb(255, 70, 225)
                };
                for run in issue.runs.iter().step_by(stride) {
                    let wx0 = (run.x0 as f32 + 0.5) * mpp_x;
                    let wx1 = (run.x1 as f32 - 0.5).max(run.x0 as f32 + 0.5) * mpp_x;
                    let wz = size - (run.y as f32 + 0.5) * mpp_y;
                    let dist2 = (cam[0] - wx0).powi(2) + (cam[2] - wz).powi(2);
                    if dist2 > 400.0 * 400.0 {
                        continue;
                    }
                    let y0 = world.height.sample(wx0, wz) + 0.15;
                    if run.x1 - run.x0 <= 1 {
                        if let Some(p) = v.project([wx0, y0, wz]) {
                            if v.rect.contains(p) {
                                painter.circle_filled(p, 3.5, col);
                                drawn_runs += 1;
                            }
                        }
                    } else {
                        let y1 = world.height.sample(wx1, wz) + 0.15;
                        if let (Some(p0), Some(p1)) = (v.project([wx0, y0, wz]), v.project([wx1, y1, wz])) {
                            if v.rect.contains(p0) || v.rect.contains(p1) {
                                painter.line_segment([p0, p1], Stroke::new(3.0_f32, col));
                                drawn_runs += 1;
                            }
                        }
                    }
                    if drawn_runs >= MAX_RUNS_3D {
                        break;
                    }
                }
            }
        }
    }
    // Hidden markers stay hidden, but a selected one still shows.
    let markers = ModifierMarkers::of(app, world);
    for m in world.modifiers.iter().filter(|m| m.enabled) {
        let selected = app.selected_modifiers.contains(&m.id);
        if !selected && (!markers.shown(m.id) || eye_distance(v, [m.x, m.z], [m.x, m.z]) > reach) {
            continue;
        }
        if let Some(c) = v.project([m.x, world.height.sample(m.x, m.z) + 0.5, m.z]) {
            if v.rect.contains(c) {
                painter.circle_stroke(c, if selected { 7.0 } else { 4.0 }, Stroke::new(1.5_f32, if selected { Color32::from_rgb(255, 170, 40) } else { Color32::from_rgb(120, 220, 255) }));
            }
        }
        // The square a selected stamp covers, turned with it.
        if let (true, dz_core::world::ModShape::Stamp { size, .. }) = (selected, &m.shape) {
            let (s, c) = m.yaw.to_radians().sin_cos();
            let h = size * 0.5;
            let corner = |u: f32, w: f32| [m.x + u * c + w * s, m.z - u * s + w * c];
            let square = [corner(-h, -h), corner(h, -h), corner(h, h), corner(-h, h), corner(-h, -h)];
            draw_polyline(&painter, v, world, &square, Stroke::new(1.5_f32, Color32::from_rgb(255, 170, 40)));
        }
    }
    // Wire box round the first selected objects.
    for id in app.selection.iter().take(250) {
        let Some(o) = world.objects.get(*id) else { continue };
        let info = app.db.get(world.objects.model_path(o));
        let (mn, mx) = if info.known { (info.min, info.max) } else { ([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]) };
        let m = rotation(o.yaw, o.pitch, o.roll, o.scale);
        let origin = [o.x, ObjectStore::origin_y(o, &world.height), o.z];
        let corner = |x: f32, y: f32, z: f32| add(origin, add(add(mul(m[0], x), mul(m[1], y)), mul(m[2], z)));
        let c: Vec<Option<Pos2>> = [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1), (0, 1, 0), (1, 1, 0), (1, 1, 1), (0, 1, 1)].iter().map(|&(a, b, d)| {
            v.project(corner(if a == 0 { mn[0] } else { mx[0] }, if b == 0 { mn[1] } else { mx[1] }, if d == 0 { mn[2] } else { mx[2] }))
        }).collect();
        for (a, b) in [(0, 1), (1, 2), (2, 3), (3, 0), (4, 5), (5, 6), (6, 7), (7, 4), (0, 4), (1, 5), (2, 6), (3, 7)] {
            if let (Some(p), Some(q)) = (c[a], c[b]) {
                painter.line_segment([p, q], Stroke::new(1.0_f32, Color32::from_rgb(255, 170, 40)));
            }
        }
    }
    for (i, k) in world.keypoints.iter().enumerate().filter(|_| app.show_keypoints) {
        let selected = app.shape.keypoint == Some(i);
        if app.mode == Mode::KeyPoints {
            let (sin, cos) = k.angle.to_radians().sin_cos();
            let ring: Vec<Option<Pos2>> = (0..=48).map(|n| {
                let a = n as f32 / 48.0 * std::f32::consts::TAU;
                let (dx, dz) = (k.width * a.cos(), k.height * a.sin());
                let (x, z) = (k.x + cos * dx + sin * dz, k.z - sin * dx + cos * dz);
                v.project([x, world.height.sample(x, z) + 1.0, z])
            }).collect();
            let color = if selected { Color32::from_rgb(255, 210, 90) } else { Color32::from_rgb(120, 190, 255) };
            for w in ring.windows(2) {
                if let (Some(p), Some(q)) = (w[0], w[1]) { painter.line_segment([p, q], Stroke::new(1.0_f32, color)); }
            }
        }
        // Those the game's map leaves out ("Show on map" off) still show here, dimmer.
        let dim = if k.show || selected || app.mode == Mode::KeyPoints { 1.0 } else { 0.55 };
        if let Some(s) = v.project([k.x, world.height.sample(k.x, k.z) + 1.0, k.z]).filter(|s| v.rect.expand(100.0).contains(*s)) {
            painter.circle_filled(s, if selected { 5.0 } else { 3.5 }, if selected { Color32::from_rgb(255, 210, 90) } else { Color32::from_rgb(120, 190, 255).gamma_multiply(dim) });
            painter.text(s + vec2(7.0, -2.0), egui::Align2::LEFT_CENTER, if k.text.is_empty() { &k.name } else { &k.text }, egui::FontId::proportional(11.0), Color32::WHITE.gamma_multiply(dim));
        }
    }
    if let Some(s) = v.project([world.meta.spawn[0], world.height.sample(world.meta.spawn[0], world.meta.spawn[1]) + 1.0, world.meta.spawn[1]]) {
        painter.circle_filled(s, 5.0, Color32::from_rgb(90, 220, 110));
        painter.text(s + vec2(8.0, -2.0), egui::Align2::LEFT_CENTER, t("Player start"), egui::FontId::proportional(11.0), Color32::WHITE);
    }
    if crate::road_net_ui::active(app) {
        let mods = painter.ctx().input(|i| i.modifiers);
        let cursor = resp.hover_pos().zip(hover).map(|(m, h)| crate::road_net_ui::snap(app, v, m, line_point(app, &app.line.points, [h[0], h[2]], mods)));
        crate::road_net_ui::draw(app, &painter, v, world, cursor);
    } else if let (Mode::Select, Some(SelectedWhole::NetRoad(id))) = (app.mode, app.whole) {
        crate::road_net_ui::draw_picked(app, &painter, v, world, id);
    }
    if app.mode == Mode::Lines && !app.line.points.is_empty() {
        let mut pts = app.line.points.clone();
        let mods = painter.ctx().input(|i| i.modifiers);
        if let Some(h) = hover {
            let p = line_point(app, &app.line.points, [h[0], h[2]], mods);
            let step = app.settings.keys.held(Hold::AngleSnap, mods).then_some(app.settings.angle_step);
            if let Some(last) = app.line.points.last() { segment_label(&painter, v, world, *last, p, step); }
            pts.push(p);
        }
        draw_polyline(&painter, v, world, &pts, Stroke::new(2.5_f32, Color32::from_rgb(255, 120, 40)));
        for p in &app.line.points {
            if let Some(s) = v.project([p[0], world.height.sample(p[0], p[1]), p[1]]) {
                painter.circle_filled(s, 4.0, Color32::from_rgb(255, 120, 40));
            }
        }
        end_marker(&painter, v, world, app.line.points[0], true);
    }
    if app.mode == Mode::Lines && !crate::road_net_ui::active(app) && matches!(app.line.action, LineAction::Road | LineAction::Edit) {
        let cursor = hover.map(|h| [h[0], h[2]]);
        if app.line.action == LineAction::Road && app.line.roundabout_armed {
            crate::roundabouts::draw(app, &painter, v, world, cursor);
        } else {
            crate::road_draw::draw(app, &painter, v, world, cursor);
        }
    }
    if let Some((a, b, op)) = app.box_select {
        // A box that takes objects out is drawn red.
        let (line, fill) = if op == BoxOp::Remove { (Color32::from_rgb(230, 80, 70), Color32::from_rgba_unmultiplied(224, 60, 50, 40)) } else { (theme::pal().accent, crate::palette::tint(theme::pal().accent, 40)) };
        if app.lasso_points.len() >= 2 {
            // The outline drawn so far, closed back to where it began.
            let mut pts = app.lasso_points.clone();
            pts.push(pts[0]);
            painter.add(egui::Shape::line(pts, Stroke::new(1.5_f32, line)));
        } else if !app.settings.lasso && !app.settings.select_brush {
            let r = Rect::from_two_pos(a, b);
            painter.rect(r, 0.0, fill, Stroke::new(1.0_f32, line), egui::StrokeKind::Inside);
        }
    }
    if app.mode == Mode::Select {
        if let Some(p) = selection_pivot(app) {
            let hover = resp.hover_pos().and_then(|m| gizmo_handle(app, v, p, m)).map(|h| h.0);
            draw_gizmo(app, &painter, v, p, app.drag.as_ref().map(|d| d.handle).or(hover));
        }
    }
    crate::mission_ui::draw_map(app, &painter, v, resp);
    crate::team_ui::draw_diff_overlay(app, &painter, v);
    // Frames per second, tile debug and compass: shifted into the unobstructed HUD rect in full
    // screen, and hidden altogether in clean view.
    let clean_view = app.fullscreen && app.fullscreen_clean;
    if !clean_view {
        let hud = hud_rect_for(app, painter.ctx(), v.rect);
        if hud.width() > 80.0 && hud.height() > 60.0 {
            if app.settings.show_fps && app.frame_ms > 0.0 {
                let text = format!("{:.0} FPS  {:.1} ms", 1000.0 / app.frame_ms, app.frame_ms);
                let font = egui::FontId::monospace(11.0);
                let galley = painter.layout_no_wrap(text, font, Color32::from_gray(225));
                let at = pos2(hud.right() - galley.size().x - 10.0, hud.top() + 8.0);
                painter.rect_filled(Rect::from_min_size(at - vec2(5.0, 3.0), galley.size() + vec2(10.0, 6.0)), 4.0, Color32::from_black_alpha(130));
                painter.galley(at, galley, Color32::from_gray(225));
            }
            draw_tile_debug(app, &painter, v, hud);
            // Compass.
            let c = pos2(hud.right() - 34.0, hud.bottom() - 34.0);
            let (nx, nz) = if v.ortho { (0.0, -1.0) } else { (-v.right[2], -(v.forward[2] * 0.5 + 0.5).max(0.3)) };
            let n = vec2(nx, nz).normalized() * 18.0;
            painter.circle_filled(c, 22.0, Color32::from_black_alpha(110));
            painter.arrow(c - n * 0.6, n * 1.5, Stroke::new(2.0_f32, Color32::from_rgb(230, 80, 70)));
            painter.text(c + n * 1.15, egui::Align2::CENTER_CENTER, "N", egui::FontId::proportional(10.0), Color32::WHITE);
        }
    }
}

/// Viewport sub-rectangle unobstructed by visible full screen edge panels, for HUD overlays.
fn hud_rect_for(app: &App, ctx: &egui::Context, rect: Rect) -> Rect {
    if !app.fullscreen {
        return rect;
    }
    let screen = ctx.screen_rect();
    let [top_in, left_in, right_in, bot_in] = app.fullscreen_insets;
    let safe = Rect::from_min_max(
        pos2(screen.left() + left_in, screen.top() + top_in),
        pos2(screen.right() - right_in, screen.bottom() - bot_in),
    );
    rect.intersect(safe)
}

/// Counts the surfaces of the texture tile under the brush when the Paint tool shows it: again
/// when the brush moves to another tile, after an edit, and every frame while painting.
fn refresh_tile_debug(app: &mut App, hover: Option<V3>) {
    if app.mode != Mode::Paint || !app.paint.tile_debug {
        app.paint.tile_debug_cache = None;
        return;
    }
    let Some(doc) = &app.doc else { return };
    let Some(tile) = hover.and_then(|h| dz_core::mask_limit::tile_at(&doc.world, h[0], h[2])) else {
        app.paint.tile_debug_cache = None;
        return;
    };
    let rev = doc.history.revision;
    let painting = app.mask_stroke.is_some() || app.mask_mod_stroke.is_some();
    if !painting && app.paint.tile_debug_cache.as_ref().is_some_and(|c| c.0 == tile && c.1 == rev) {
        return;
    }
    let info = dz_core::mask_limit::tile_info(&doc.world, tile.0, tile.1);
    app.paint.tile_debug_cache = Some((tile, rev, info));
}

/// The outline of the texture tile under the brush and the list of its surfaces in the top
/// right corner of the view.
fn draw_tile_debug(app: &App, painter: &egui::Painter, v: &View, hud: Rect) {
    let (Some((_, _, info)), Some(doc)) = (&app.paint.tile_debug_cache, &app.doc) else { return };
    let world = &doc.world;
    let n = info.surfaces.len();
    let status = if n > info.limit {
        Color32::from_rgb(235, 70, 60)
    } else if n == info.limit {
        Color32::from_rgb(240, 180, 50)
    } else {
        Color32::from_rgb(90, 210, 110)
    };
    let ring = |r: [f32; 4]| [[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]], [r[0], r[1]]];
    draw_polyline(painter, v, world, &ring(info.overlap_m), Stroke::new(1.0_f32, status.gamma_multiply(0.45)));
    for (width, col) in [(3.5f32, Color32::BLACK), (2.0f32, status)] {
        draw_polyline(painter, v, world, &ring(info.bounds_m), Stroke::new(width, col));
    }
    let name = format!("{:03}_{:03}", info.col, info.row);
    if v.ortho {
        if let (Some(a), Some(b)) = (v.project([info.bounds_m[0], 0.0, info.bounds_m[3]]), v.project([info.bounds_m[2], 0.0, info.bounds_m[1]])) {
            let r = Rect::from_two_pos(a, b);
            if r.width() > 54.0 && r.height() > 22.0 {
                let g = painter.layout_no_wrap(name.clone(), egui::FontId::proportional(11.0), status);
                let at = r.left_top() + vec2(4.0, 3.0);
                painter.rect_filled(Rect::from_min_size(at - vec2(3.0, 1.0), g.size() + vec2(6.0, 2.0)), 3.0, Color32::from_black_alpha(170));
                painter.galley(at, g, status);
            }
        }
    }
    // The list, in the top right corner under the frame rate.
    let font = egui::FontId::proportional(12.0);
    let small = egui::FontId::proportional(11.0);
    let width = 250.0f32;
    let line = 17.0f32;
    let brush = app.paint.layer;
    let fits = u8::try_from(brush).is_ok_and(|l| info.allows(l));
    let rows = n + 2;
    let top = hud.top() + if app.settings.show_fps && app.frame_ms > 0.0 { 34.0 } else { 8.0 };
    let frame = Rect::from_min_size(pos2(hud.right() - width - 10.0, top), vec2(width, rows as f32 * line + 10.0));
    painter.rect_filled(frame, 4.0, Color32::from_black_alpha(160));
    painter.rect_stroke(frame, 4.0, Stroke::new(1.0_f32, status.gamma_multiply(0.6)), egui::StrokeKind::Inside);
    let mut y = frame.top() + 5.0;
    let x = frame.left() + 8.0;
    painter.text(pos2(x, y), egui::Align2::LEFT_TOP, tf("Tile {0}", &[&name]), font.clone(), Color32::from_gray(235));
    painter.text(pos2(frame.right() - 8.0, y), egui::Align2::RIGHT_TOP, tf("{0} of {1} surfaces", &[&n.to_string(), &info.limit.to_string()]), font.clone(), status);
    y += line;
    let total = info.total_px.max(1) as f32;
    for &(layer, px) in &info.surfaces {
        let l = world.layers.get(layer as usize);
        let colour = l.map_or(Color32::GRAY, |l| Color32::from_rgb(l.color[0], l.color[1], l.color[2]));
        let mine = layer as usize == brush;
        let text_col = if mine { Color32::from_rgb(255, 220, 90) } else { Color32::from_gray(215) };
        if mine {
            painter.text(pos2(x - 2.0, y + 1.0), egui::Align2::LEFT_TOP, crate::icons::PAINT_BRUSH, small.clone(), text_col);
        }
        let sw = Rect::from_min_size(pos2(x + 12.0, y + 2.0), vec2(12.0, 12.0));
        painter.rect_filled(sw, 2.0, colour);
        painter.rect_stroke(sw, 2.0, Stroke::new(1.0_f32, Color32::from_black_alpha(200)), egui::StrokeKind::Inside);
        let share = format!("{:.1} %", px as f32 / total * 100.0);
        let share_g = painter.layout_no_wrap(share, small.clone(), Color32::from_gray(180));
        let name_room = width - 12.0 - 30.0 - share_g.size().x - 10.0;
        let label = l.map_or_else(|| format!("L{layer:02}"), |l| l.name.clone());
        let mut job = egui::text::LayoutJob::single_section(label, egui::TextFormat::simple(small.clone(), text_col));
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_room.max(20.0));
        let name_g = painter.layout_job(job);
        painter.galley(pos2(x + 30.0, y + 1.0), name_g, text_col);
        painter.galley(pos2(frame.right() - 8.0 - share_g.size().x, y + 1.0), share_g, Color32::from_gray(180));
        y += line;
    }
    let (msg, col) = if fits {
        (t("The brush can add this surface here"), Color32::from_rgb(140, 210, 150))
    } else {
        (t("Tile full: the brush will not add this surface"), Color32::from_rgb(240, 120, 100))
    };
    y += 2.0;
    let mut job = egui::text::LayoutJob::single_section(msg, egui::TextFormat::simple(small, col));
    job.wrap = egui::text::TextWrapping::truncate_at_width(width - 16.0);
    painter.galley(pos2(x, y), painter.layout_job(job), col);
}

/// Orthographic sun cascade depth covering hills, tall buildings, and distant ridges.
fn shadow_depth(range: f32) -> f32 {
    (range * 2.4).max(700.0)
}

pub(crate) fn cascade_radii_splits(range: f32) -> ([f32; 3], [f32; 3]) {
    let range = range.max(60.0);
    let r0 = (range * 0.14).clamp(24.0, 48.0).min(range * 0.35);
    let r1 = (range * 0.44).clamp(r0 * 2.2, 180.0).min(range * 0.72);
    let r2 = range.max(r1 * 1.5);
    ([r0, r1, r2], [r0 * 1.35, r1 * 1.35, r2 * 1.45])
}

/// Builds 3 texel-snapped orthographic Cascaded Shadow Map views (`near`, `mid`, `far`).
fn sun_cascades(v: &View, sun: V3, range: f32, tex_size: u32) -> render::ShadowCascades {
    let (radii, splits) = cascade_radii_splits(range);
    let side = (tex_size / 2).clamp(1024, 2048) as f32;

    let l = norm(sun);
    let up = if l[1].abs() > 0.98 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
    let r_axis = norm(crate::camera::cross(up, l));
    let u_axis = crate::camera::cross(l, r_axis);
    let horiz = norm([v.forward[0], 0.0, v.forward[2]]);

    let mut matrices = [[0.0f32; 16]; 3];
    let mut biases = [0.0f32; 3];
    for i in 0..3 {
        let r = radii[i];
        let depth = shadow_depth(r);
        let texel = r * 2.0 / side;
        let snap_world = (r * 0.05).max(texel * 4.0);
        let c = add(v.eye, mul(horiz, r * 0.55));
        let c = [
            (c[0] / snap_world).round() * snap_world,
            c[1],
            (c[2] / snap_world).round() * snap_world,
        ];
        let rc = (dot(r_axis, c) / texel).round() * texel;
        let uc = (dot(u_axis, c) / texel).round() * texel;
        matrices[i] = [
            r_axis[0] / r, u_axis[0] / r, -l[0] / depth, 0.0,
            r_axis[1] / r, u_axis[1] / r, -l[1] / depth, 0.0,
            r_axis[2] / r, u_axis[2] / r, -l[2] / depth, 0.0,
            -rc / r, -uc / r, dot(l, c) / depth, 1.0,
        ];
        biases[i] = (0.35 + texel * 1.8) / (2.0 * depth);
    }
    render::ShadowCascades { matrices, splits, biases }
}

fn frame_lighting(app: &App) -> render::LightGpu {
    if app.settings.game_lighting {
        app.settings.lighting.gpu_game(crate::sky::game_light(app), app.overcast)
    } else {
        app.settings.lighting.gpu()
    }
}

fn brush_of(app: &App, hit: Option<V3>) -> Option<BrushView> {
    let h = hit?;
    match app.mode {
        Mode::Landscape if app.hole_tool || app.ground_locked() => {
            let erase = app.hole_erase ^ app.settings.keys.held(Hold::Invert, app.modifiers_now);
            let color = if erase { [0.25, 0.85, 0.45] } else { [1.0, 0.3, 0.3] };
            Some(BrushView { x: h[0], z: h[2], radius: app.hole_radius, falloff: 0.0, color, shape: 1 })
        }
        Mode::Landscape => Some(BrushView { x: h[0], z: h[2], radius: app.sculpt.radius, falloff: if app.sculpt.picture.is_some() { 0.0 } else { app.sculpt.falloff }, color: [0.25, 0.65, 1.0], shape: if app.sculpt.picture.is_some() { 1 } else { app.sculpt.shape as i32 } }),
        Mode::Place if app.place.eraser.on => Some(BrushView { x: h[0], z: h[2], radius: app.place.eraser.radius, falloff: 0.0, color: [1.0, 0.3, 0.3], shape: 0 }),
        Mode::Select if app.settings.select_brush => Some(BrushView { x: h[0], z: h[2], radius: app.settings.select_brush_radius, falloff: 0.0, color: [0.35, 0.7, 1.0], shape: 0 }),
        Mode::Paint => Some(BrushView { x: h[0], z: h[2], radius: app.paint.radius, falloff: 0.0, color: [1.0, 0.75, 0.2], shape: if app.paint.picture.is_some() { 1 } else { app.paint.shape as i32 } }),
        Mode::Place => {
            let has_item = app.place.model.is_some() || app.place.preset.is_some() || app.place.prefab.is_some();
            (app.place.brush && has_item).then_some(BrushView { x: h[0], z: h[2], radius: app.place.brush_radius, falloff: 0.0, color: [0.3, 1.0, 0.4], shape: 0 })
        }
        Mode::Forest => Some(BrushView { x: h[0], z: h[2], radius: app.forest_tool.radius, falloff: 0.0, color: [0.55, 0.85, 0.25], shape: 0 }),
        Mode::Satellite => Some(BrushView { x: h[0], z: h[2], radius: app.sat.radius, falloff: 1.0 - app.sat.hardness, color: [1.0, 0.82, 0.24], shape: 0 }),
        Mode::Mission => crate::mission_ui::brush(app, h),
        Mode::Generate => crate::library_ui::landform_ui::brush(app, h),
        _ => None,
    }
}

/// The wickets and gates of the selected fence generator on its line, and while one waits for
/// a click, where on the fence it would go.
fn fence_openings(app: &App, painter: &egui::Painter, v: &View, ctx: &egui::Context, resp: &egui::Response) {
    let Some(d) = &app.doc else { return };
    let id = app.pick_opening.map(|p| p.0).or(app.selected_generator);
    let Some(g) = id.and_then(|id| d.world.generators.iter().find(|g| g.id == id)) else { return };
    let dz_core::library::GeneratorKind::Fence(f) = &g.kind else { return };
    let lines = crate::library_ui::fence_lines(&d.world, g);
    let at = |p: [f32; 2]| v.project([p[0], d.world.height.sample(p[0], p[1]) + 0.5, p[1]]);
    let color = Color32::from_rgb(255, 200, 60);
    for line in &lines {
        for (k, o) in f.openings.iter().enumerate() {
            let Some(c) = at(gen::point_along(line, o.at)) else { continue };
            let waiting = app.pick_opening == Some((g.id, k));
            painter.circle_filled(c, if waiting { 9.0 } else { 7.0 }, if waiting { theme::pal().accent } else { color });
            let name = match o.kind {
                dz_core::library::OpeningKind::Gap => t("Empty gap"),
                dz_core::library::OpeningKind::Damaged => t("Damaged stretch"),
                dz_core::library::OpeningKind::Object if o.gate => t("Gate"),
                dz_core::library::OpeningKind::Object => t("Wicket"),
            };
            painter.text(c + vec2(0.0, -12.0), egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(12.0), Color32::WHITE);
        }
    }
    // While picking, the point of the fence nearest the cursor.
    if app.pick_opening.is_some_and(|p| p.0 == g.id) {
        let Some(m) = ctx.pointer_latest_pos().filter(|_| resp.contains_pointer()) else { return };
        let (o, dir) = v.ray(m);
        let Some(h) = pick_terrain(&d.world.height, o, dir, v.ortho) else { return };
        let mut best: Option<(f32, [f32; 2])> = None;
        for line in &lines {
            for s in line.windows(2) {
                let (ab, ap) = ([s[1][0] - s[0][0], s[1][1] - s[0][1]], [h[0] - s[0][0], h[2] - s[0][1]]);
                let u = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
                let q = [s[0][0] + ab[0] * u, s[0][1] + ab[1] * u];
                let off = (q[0] - h[0]).hypot(q[1] - h[2]);
                if best.is_none_or(|b| off < b.0) { best = Some((off, q)); }
            }
        }
        if let Some((off, q)) = best.filter(|b| b.0 < 30.0) {
            if let Some(c) = at(q) {
                painter.circle_stroke(c, 10.0, Stroke::new(2.5_f32, theme::pal().accent));
                painter.text(c + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, format!("{off:.1} m"), egui::FontId::proportional(11.0), Color32::WHITE);
            }
        }
        ctx.request_repaint();
    }
}

fn view_header(app: &mut App, ui: &mut egui::Ui, rect: Rect, top: bool) {
    let area = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(rect.width() - 12.0, 24.0));
    // The backing is sized to the controls once they are laid out, so it always takes all of them.
    let backing = ui.painter().add(egui::Shape::Noop);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(egui::Layout::left_to_right(egui::Align::Center)));
    let shading = if top { &mut app.shading2 } else { &mut app.shading3 };
    egui::ComboBox::from_id_salt(if top { "shade2" } else { "shade3" }).selected_text(t(shading.name())).width(110.0).height(400.0).show_ui(&mut child, |ui| {
        for s in Shading::ALL.into_iter().filter(|s| !top || *s != Shading::Wireframe) {
            ui.selectable_value(shading, s, t(s.name()));
        }
    });
    if top {
        // The name of the view lies on the backing of the controls, which is dark or light with the theme.
        let (name, plate) = if theme::pal().dark { (Color32::WHITE, Color32::from_black_alpha(100)) } else { (theme::pal().text_bright, Color32::TRANSPARENT) };
        child.label(egui::RichText::new(t("Top")).color(name).background_color(plate));
        top_view_menu(app, &mut child);
    }
    if !top {
        let mut speed = app.camera.speed;
        if child.add(crate::theme::ValueField::new(&mut speed, 1.0..=4000.0).logarithmic(true).suffix(" m/s").show_value(true).text("")).changed() {
            // The speed is kept in the settings too, so the next start opens with it.
            app.camera.speed = speed;
            app.settings.camera_speed = speed;
        }
        lighting_menu(app, &mut child);
        show_menu(app, &mut child);
        camera_menu(app, &mut child);
    }
    let used = child.min_rect();
    let back = Rect::from_min_max(rect.min + vec2(2.0, 2.0), pos2((used.right() + 6.0).min(rect.right() - 2.0), rect.top() + 32.0));
    ui.painter().set(backing, egui::Shape::rect_filled(back, 3.0, theme::pal().overlay));
    let cur_shading = if top { app.shading2 } else { app.shading3 };
    let legend = match cur_shading {
        Shading::Slope => Some(t("Slope: <20° cars · 20–42° foot · >42° steep")),
        Shading::Density => Some(t("Density (per 100 m): green <150 · yellow 300 · red 600+")),
        _ => None,
    };
    if let Some(text) = legend {
        let p = ui.painter();
        let galley = p.layout_no_wrap(text, egui::FontId::proportional(11.5), Color32::WHITE);
        let pos = pos2(rect.left() + 8.0, rect.top() + 36.0);
        let bg = Rect::from_min_size(pos - vec2(5.0, 2.0), galley.size() + vec2(10.0, 4.0));
        p.rect_filled(bg, 3.0, Color32::from_black_alpha(150));
        p.galley(pos, galley, Color32::WHITE);
    }
}

/// Resolved Map config of the open project, if any.
fn resolved_config(app: &App) -> Option<dz_core::world_preview::ResolvedMapConfig> {
    app.doc.as_ref().map(|d| dz_core::world_preview::ResolvedMapConfig::of(&d.world.meta))
}

/// Active `MaxTide` in metres: from Map config (falling back to 1.5 m).
fn max_tide_of(app: &App) -> f32 {
    resolved_config(app).map_or(1.5, |r| r.max_tide)
}

/// The tide now: the one chosen, or the cycle running through all of it.
fn tide(app: &App, ctx: &egui::Context) -> f32 {
    let max_tide = max_tide_of(app);
    if max_tide <= 0.0 {
        return 0.0;
    }
    if app.settings.tide_cycle {
        max_tide * (ctx.input(|i| i.time) as f32 * std::f32::consts::TAU / 120.0).sin()
    } else {
        app.settings.sea_tide.clamp(-max_tide, max_tide)
    }
}

/// Computes the effective `(surface_range, show_water, sea_waves, MapConfigGpu)` for the current frame.
fn frame_map_config(app: &App, resolved: &dz_core::world_preview::ResolvedMapConfig, top: bool) -> (f32, bool, f32, crate::render::MapConfigGpu) {
    use crate::settings::PreviewSource;
    let terrain_cfg = app.settings.terrain_look_source == PreviewSource::MapConfig;
    let sea_cfg = app.settings.sea_source == PreviewSource::MapConfig;
    let sky_cfg = app.settings.sky_source == PreviewSource::MapConfig;

    let (surface_range, full_detail_dist, height_blending, bicubic) = if terrain_cfg {
        (resolved.no_detail_dist, resolved.full_detail_dist, resolved.height_blending, resolved.bicubic)
    } else {
        (app.settings.surface_range, app.settings.surface_range * 0.21, true, !app.settings.game_surfaces)
    };

    let (show_water, sea_waves, wave_amplitude, wave_frequency, wave_octaves, wave_persistence, ocean) = if sea_cfg {
        let ocean = (if app.overcast >= 0.5 { app.map_cfg_ocean_storm } else { app.map_cfg_ocean_nice }).unwrap_or_else(|| dz_core::world_preview::OceanMaterial::engine(app.overcast >= 0.5));
        (
            app.show_water && resolved.has_ocean,
            resolved.max_wave,
            resolved.wave_amplitude,
            resolved.wave_frequency,
            resolved.wave_octaves as i32,
            resolved.wave_persistence,
            ocean,
        )
    } else {
        (app.show_water, app.settings.sea_waves, 0.081, 9.0, 6, 0.745, dz_core::world_preview::OceanMaterial::engine(app.overcast >= 0.5))
    };

    let (haze_dist_coef, haze_fog_coef, vol_fog_offset, stars_intensity, use_env_texture, use_atmosphere_texture) = if sky_cfg {
        (resolved.haze_dist_coef, resolved.haze_fog_coef, resolved.vol_fog_offset, resolved.stars_intensity, true, true)
    } else {
        (0.0, 1.0, 0.0, 0.0, false, false)
    };

    let gpu = crate::render::MapConfigGpu {
        full_detail_dist,
        height_blending,
        bicubic,
        use_mid_detail: terrain_cfg,
        use_terrain_normal: terrain_cfg,
        sat_norm_start: resolved.sat_normal_blend_start,
        sat_norm_end: resolved.sat_normal_blend_end,
        terrain_norm_power: resolved.terrain_normal_power,
        outside_enabled: terrain_cfg && app.settings.show_outside_terrain && !top,
        outside_synth: resolved.outside_synth,
        wave_amplitude,
        wave_frequency,
        wave_octaves,
        wave_persistence,
        ocean,
        haze_dist_coef,
        haze_fog_coef,
        vol_fog_offset,
        stars_intensity,
        overcast: app.overcast,
        use_env_texture,
        use_atmosphere_texture,
        sky: if top { None } else { crate::sky::frame(app) },
    };
    (surface_range, show_water, sea_waves, gpu)
}

/// Small inline link button that opens `File > Map config` directly.
fn edit_in_map_config_button(app: &mut App, ui: &mut egui::Ui) {
    if ui.small_button(crate::icons::with(crate::icons::SLIDERS_HORIZONTAL, &t("Edit in Map config..."))).clicked() {
        app.dialog = crate::app::Dialog::MapConfig;
        ui.close_menu();
    }
}

/// Where the cameras are, to see that one moved while a menu of the view is open.
fn camera_pose(app: &App) -> [f32; 7] {
    let (c, t) = (&app.camera, app.top_center);
    [c.pos[0], c.pos[1], c.pos[2], c.yaw, c.pitch, t[0], t[1]]
}

/// A menu of the bar over a view. Once one is open, pointing at another button opens that one.
/// It closes by itself as the work goes on: at a press of any button, a turn of the wheel or a
/// camera key outside it, and soon after the pointer has left it and the bar.
fn view_menu(ui: &mut egui::Ui, camera: [f32; 7], title: String, add: impl FnOnce(&mut egui::Ui)) {
    /// Seconds the pointer may be away, so that cutting a corner does not close the menu.
    const AWAY: f64 = 0.5;
    #[derive(Clone, Copy)]
    struct Open {
        frame: u64,
        since: Option<f64>,
        camera: [f32; 7],
    }
    let bar = ui.max_rect().expand(6.0);
    ui.menu_button(title, |ui| {
        add(ui);
        let ctx = ui.ctx().clone();
        let id = ui.id().with("view_menu_open");
        let frame = ctx.cumulative_pass_nr();
        let mut open = ctx.data(|d| d.get_temp::<Open>(id)).filter(|o| o.frame + 1 >= frame).unwrap_or(Open { frame, since: None, camera });
        let near = ui.min_rect().expand(12.0);
        // A list or a colour picker opened from the menu may reach out of it; a value being
        // dragged or typed keeps the menu too.
        let held = ctx.memory(|m| m.any_popup_open());
        let typing = ctx.wants_keyboard_input();
        let (now, pointer, pressed, down, wheel, keys) = ctx.input(|i| (i.time, i.pointer.latest_pos(), i.pointer.secondary_pressed() || i.pointer.button_pressed(PointerButton::Middle), i.pointer.any_down(), i.raw_scroll_delta != egui::Vec2::ZERO, !i.keys_down.is_empty()));
        let outside = !held && pointer.is_some_and(|p| !near.contains(p));
        let away = outside && pointer.is_some_and(|p| !bar.contains(p));
        let moved = keys && !typing && camera != open.camera;
        (open.frame, open.camera) = (frame, camera);
        open.since = if away && !down && !typing { Some(open.since.unwrap_or(now)) } else { None };
        let left = open.since.map(|s| AWAY - (now - s));
        // The left button is left to the menu itself, which knows its own button.
        if (outside && pressed) || (away && wheel) || moved || left.is_some_and(|l| l <= 0.0) {
            ui.close_menu();
            ctx.request_repaint();
        } else if let Some(l) = left {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(l));
        }
        ctx.data_mut(|d| d.insert_temp(id, open));
    });
}

/// What the top view shows and how the split view is laid out.
fn top_view_menu(app: &mut App, ui: &mut egui::Ui) {
    let camera = camera_pose(app);
    view_menu(ui, camera, crate::icons::with(crate::icons::MAP_TRIFOLD, &t("Top view")), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let mut changed = ui.checkbox(&mut app.settings.top_models, t("Models from above")).on_hover_text(t("Close up the top view draws the models themselves, as a drone sees them, instead of their outlines.")).changed();
        changed |= ui.checkbox(&mut app.settings.top_follow, t("Follow the 3D camera")).on_hover_text(t("In the split view the top view keeps the 3D camera in its middle.")).changed();
        changed |= ui.checkbox(&mut app.settings.top_config_grid, t("Map config grid (Zoom 1–3)"))
            .on_hover_text(t("Draws the in-game map grid from File > Map config > Map grid, switching between Zoom 1, 2 and 3 as you zoom.")).changed();
        if let Some(r) = resolved_config(app) {
            if app.settings.top_config_grid {
                let step = r.grid_step_for_mpp(app.top_mpp);
                ui.weak(tf("Active grid: {0} m ({1} / {2} / {3} m)", &[
                    &format!("{step:.0}"),
                    &r.grid_steps[0].to_string(),
                    &r.grid_steps[1].to_string(),
                    &r.grid_steps[2].to_string(),
                ]));
            }
            let center_label = if r.center_custom {
                tf("Go to map centre ({0}, {1} · Map config)", &[&format!("{:.0}", r.center[0]), &format!("{:.0}", r.center[1])])
            } else {
                t("Go to map centre")
            };
            if ui.button(center_label).clicked() {
                app.top_center = r.center;
                ui.close_menu();
            }
            edit_in_map_config_button(app, ui);
        }
        ui.separator();
        ui.label(t("Split view"));
        changed |= ui.radio_value(&mut app.settings.split_stacked, false, t("Side by side")).changed();
        changed |= ui.radio_value(&mut app.settings.split_stacked, true, t("One above the other")).changed();
        changed |= ui.checkbox(&mut app.settings.split_swapped, t("Top view first")).changed();
        if ui.button(t("Share the room evenly")).clicked() {
            app.settings.split_ratio = 0.5;
            changed = true;
        }
        if changed { app.settings.save(); }
    });
}

fn source_combo(ui: &mut egui::Ui, id: &str, label: &str, value: &mut crate::settings::PreviewSource) -> bool {
    use crate::settings::PreviewSource;
    let name = |s: PreviewSource| match s {
        PreviewSource::Editor => t("Editor settings"),
        PreviewSource::MapConfig => t("Map config (CfgWorlds)"),
    };
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label);
        egui::ComboBox::from_id_salt(id)
            .selected_text(name(*value))
            .show_ui(ui, |ui| {
                changed |= ui.selectable_value(value, PreviewSource::Editor, name(PreviewSource::Editor)).changed();
                changed |= ui.selectable_value(value, PreviewSource::MapConfig, name(PreviewSource::MapConfig)).changed();
            });
    });
    changed
}

fn camera_menu(app: &mut App, ui: &mut egui::Ui) {
    use crate::settings::{GrassRangeSource, PreviewSource};
    let camera = camera_pose(app);
    view_menu(ui, camera, crate::icons::with(crate::icons::CAMERA, &t("Camera")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.set_min_width(310.0);
        let mut save = false;
        let row = |ui: &mut egui::Ui, label: String, v: &mut f32, range: std::ops::RangeInclusive<f32>| {
            ui.add(crate::theme::ValueField::new(v, range).text(label));
        };
        let resolved = resolved_config(app);
        let status = app.map_cfg_asset_status;

        // Master preview source quick switch so the user always sees and controls where values come from.
        ui.horizontal(|ui| {
            ui.label(t("Preview source"));
            if ui.selectable_label(!app.settings.any_map_config(), t("Editor")).clicked() {
                app.settings.all_from_editor();
                save = true;
            }
            if ui.selectable_label(app.settings.is_all_map_config(), t("Map config")).clicked() {
                app.settings.all_from_map_config();
                save = true;
            }
            edit_in_map_config_button(app, ui);
        });
        ui.separator();

        let tip = app.settings.keys.tip(crate::keys::Action::CameraBelow);
        ui.checkbox(&mut app.camera_under, t("Camera below the terrain")).on_hover_text(tip);
        row(ui, t("Field of view"), &mut app.settings.fov, 20.0..=120.0);
        app.camera.fov = app.settings.fov.to_radians();
        row(ui, t("Movement speed"), &mut app.settings.camera_speed, 1.0..=4000.0);
        app.camera.speed = app.settings.camera_speed;
        row(ui, t("Object draw distance"), &mut app.settings.draw_distance, 300.0..=8000.0);
        row(ui, t("Object full detail distance"), &mut app.settings.near_detail, 30.0..=5000.0);

        ui.separator();
        save |= source_combo(ui, "cam_terrain_src", &t("Terrain look"), &mut app.settings.terrain_look_source);
        match app.settings.terrain_look_source {
            PreviewSource::Editor => {
                row(ui, t("Surface texture range m"), &mut app.settings.surface_range, 60.0..=5000.0);
            }
            PreviewSource::MapConfig => {
                if let Some(r) = &resolved {
                    let on_off = |b: bool| if b { t("On") } else { t("Off") };
                    ui.weak(tf("Detail: {0}–{1} m · Height blend: {2} · Bicubic: {3}", &[
                        &format!("{:.0}", r.full_detail_dist),
                        &format!("{:.0}", r.no_detail_dist),
                        &on_off(r.height_blending),
                        &on_off(r.bicubic),
                    ])).on_hover_text(t("Uses fullDetailDist, noDetailDist, heightBlendingMode and bicubicMode from File > Map config."));
                    let ok = |b: bool| if b { "✓" } else { "–" };
                    ui.weak(tf("Textures: Mid {0} · Normal {1} · Outside {2}", &[
                        ok(status.mid_detail),
                        ok(status.terrain_normal),
                        ok(status.outside_satellite || status.outside_texture),
                    ])).on_hover_text(t("Uses midDetailTexture, terrainNormalTexture and OutsideTerrain from File > Map config (loaded from the work drive)."));
                    save |= ui.checkbox(&mut app.settings.show_outside_terrain, t("Show outside terrain")).changed();
                }
            }
        }
        surface_relief_ui(ui, &mut app.settings);

        ui.separator();
        {
            let src_label = |s: GrassRangeSource| match s {
                GrassRangeSource::Editor => t("Editor settings"),
                GrassRangeSource::MapConfig => t("Map config (CfgWorlds)"),
            };
            ui.horizontal(|ui| {
                ui.label(t("Grass range"));
                egui::ComboBox::from_id_salt("cam_grass_src")
                    .selected_text(src_label(app.settings.grass_range_source))
                    .show_ui(ui, |ui| {
                        save |= ui.selectable_value(&mut app.settings.grass_range_source, GrassRangeSource::Editor, src_label(GrassRangeSource::Editor)).changed();
                        save |= ui.selectable_value(&mut app.settings.grass_range_source, GrassRangeSource::MapConfig, src_label(GrassRangeSource::MapConfig)).changed();
                    });
            });
            match app.settings.grass_range_source {
                GrassRangeSource::Editor => {
                    row(ui, t("Grass draw distance m"), &mut app.settings.grass_range, 15.0..=300.0);
                }
                GrassRangeSource::MapConfig => {
                    let (dist, grid) = resolved.as_ref().map_or((125.0, 1.0), |r| (r.clutter_dist, r.clutter_grid));
                    ui.weak(tf("From Map config: {0} m (grid {1} m)", &[&format!("{dist:.0}"), &format!("{grid:.2}")]))
                        .on_hover_text(t("Uses clutterDist and clutterGrid from File > Map config (falling back to the base world's defaults)."));
                }
            }
        }

        ui.separator();
        save |= source_combo(ui, "cam_sea_src", &t("Sea and waves"), &mut app.settings.sea_source);
        let max_tide = resolved.as_ref().map_or(1.5, |r| r.max_tide);
        match app.settings.sea_source {
            PreviewSource::Editor => {
                row(ui, t("Sea waves m"), &mut app.settings.sea_waves, 0.0..=1.0);
                ui.weak(t("How far the swell runs up the shore and back; the game's MaxWave is 0.25 m."));
            }
            PreviewSource::MapConfig => {
                if let Some(r) = &resolved {
                    if !r.has_ocean {
                        ui.colored_label(theme::pal().warn, t("Ocean is turned off in Map config (hasOcean = 0)."));
                    } else {
                        ui.weak(tf("MaxWave {0} m · amp {1} · freq {2} · oct {3}", &[
                            &format!("{:.2}", r.max_wave),
                            &format!("{:.3}", r.wave_amplitude),
                            &format!("{:.1}", r.wave_frequency),
                            &r.wave_octaves.to_string(),
                        ])).on_hover_text(t("Uses hasOcean, MaxWave and wave parameters from File > Map config > Sea and waves."));
                        let mat_path = r.ocean_material_for(app.overcast);
                        let mat_loaded = if app.overcast >= 0.5 { status.ocean_storm } else { status.ocean_nice };
                        if mat_loaded {
                            let short = mat_path.rsplit(['\\', '/']).next().unwrap_or(mat_path);
                            ui.weak(tf("Ocean material: {0}", &[short]));
                        } else {
                            ui.weak(t("Ocean material: vanilla defaults (MatOceanOld)"));
                        }
                    }
                }
            }
        }
        let tide_hi = max_tide.max(0.01);
        app.settings.sea_tide = app.settings.sea_tide.clamp(-tide_hi, tide_hi);
        ui.add_enabled(!app.settings.tide_cycle && max_tide > 0.0, crate::theme::ValueField::new(&mut app.settings.sea_tide, -tide_hi..=tide_hi).text(t("Tide m")));
        ui.checkbox(&mut app.settings.tide_cycle, t("Tide rises and falls"))
            .on_hover_text(tf("Runs through the map's full tide range (MaxTide {0} m from Map config) in two minutes.", &[&format!("{max_tide:.2}")]));
        if save {
            app.settings.save();
        }
    });
}

fn show_menu(app: &mut App, ui: &mut egui::Ui) {
    let camera = camera_pose(app);
    view_menu(ui, camera, crate::icons::with(crate::icons::EYE, &t("Show")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend); crate::panels::visibility_toggles(app, ui) });
}

fn lighting_menu(app: &mut App, ui: &mut egui::Ui) {
    use crate::settings::{Lighting, PreviewSource};
    let camera = camera_pose(app);
    view_menu(ui, camera, crate::icons::with(crate::icons::SUN, &t("Lighting")), |ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        ui.set_min_width(290.0);
        let mut save = false;
        let resolved = resolved_config(app);
        let status = app.map_cfg_asset_status;
        let mut apply_cfg = false;
        ui.horizontal_wrapped(|ui| {
            for (name, preset, cloud) in [("Morning", Lighting::MORNING, 0.3), ("Noon", Lighting::NOON, 0.3), ("Evening", Lighting::EVENING, 0.3), ("Overcast", Lighting::OVERCAST, 0.6)] {
                if ui.button(t(name)).clicked() {
                    app.settings.lighting = preset;
                    // The sky follows the light.
                    app.overcast = cloud;
                }
            }
            if resolved.is_some()
                && ui.button(crate::icons::with(crate::icons::SLIDERS_HORIZONTAL, &t("Map config")))
                    .on_hover_text(t("Sets the sun from startTime, startDate and latitude in File > Map config."))
                    .clicked()
            {
                apply_cfg = true;
            }
        });
        if apply_cfg {
            app.apply_map_config_lighting();
        }
        ui.separator();
        // The sun of an hour of the map's day, at its latitude (using the base world's start date when unset).
        let (lat, day, date_str, start_str) = resolved
            .as_ref()
            .map(|r| (r.latitude, r.start_day, r.start_date_str.clone(), r.start_time_str.clone()))
            .unwrap_or_else(|| (50.0, 237, "25/8/2015".into(), "9:00".into()));
        let mut changed = false;
        changed |= crate::theme::slider_field(ui, &t("Time of day"), crate::theme::ValueField::new(&mut app.time_of_day, 0.0..=24.0).custom_formatter(|v, _| format!("{}:{:02}", (v as u32) % 24, ((v.fract()) * 60.0) as u32))).changed();
        changed |= crate::theme::slider_field(ui, &t("Overcast"), crate::theme::ValueField::new(&mut app.overcast, 0.0..=1.0)).changed();
        if changed {
            let shadow_range = app.settings.lighting.shadow_range;
            let exposure = app.settings.lighting.exposure;
            let mut nl = Lighting::at(app.time_of_day, app.overcast, lat, day);
            nl.shadow_range = shadow_range;
            nl.exposure = exposure;
            app.settings.lighting = nl;
        }
        ui.weak(tf("Map config: lat {0}° · date {1} · start {2}", &[&format!("{lat:.1}"), &date_str, &start_str]));

        ui.separator();
        save |= source_combo(ui, "light_sky_src", &t("Atmosphere and sky"), &mut app.settings.sky_source);
        if app.sky.is_game() {
            ui.weak(t("Sky and clouds: as in the game"))
                .on_hover_text(t("The clouds, haze and colours of the sky come from the weather of the base world. Overcast picks the clouds, and the height of the sun the colours."));
        } else {
            ui.weak(t("Sky and clouds: simple")).on_hover_text(t("The sky of the game needs the game data on the work drive."));
        }
        if app.settings.sky_source == PreviewSource::MapConfig {
            if let Some(r) = &resolved {
                let ok = |b: bool| if b { "✓" } else { "–" };
                ui.weak(tf("Haze dist {0} · fog ×{1} · vol {2} m · stars {3}", &[
                    &format!("{:.2}", r.haze_dist_coef),
                    &format!("{:.2}", r.haze_fog_coef),
                    &format!("{:.0}", r.vol_fog_offset),
                    &format!("{:.2}", r.stars_intensity),
                ])).on_hover_text(t("Uses hazeDistCoef, hazeFogCoef, volFogOffset and starsIntensity from File > Map config > Atmosphere and sky."));
                ui.weak(tf("Textures: Sky {0} · Env {1}", &[ok(status.atmosphere_texture), ok(status.env_texture)]))
                    .on_hover_text(t("Uses atmosphereTexture and envTexture from File > Map config (loaded from the work drive)."));
            }
            edit_in_map_config_button(app, ui);
        }

        ui.separator();
        save |= theme::check_row(ui, &mut app.settings.game_lighting, t("DayZ game lighting (HDR)"))
            .on_hover_text(t("Uses DayZ's lighting table and filmic tonemapping for a match with the game."))
            .changed();
        if app.settings.game_lighting {
            save |= theme::check_row(ui, &mut app.settings.auto_exposure, t("Auto exposure"))
                .on_hover_text(t("Adapts brightness to bright sky and dark shadow areas like the game."))
                .changed();
        }
        save |= theme::check_row(ui, &mut app.settings.bloom, t("Bloom"))
            .on_hover_text(t("Adds soft HDR glow around the sun, bright sky and water highlights."))
            .changed();
        save |= theme::check_row(ui, &mut app.settings.godrays, t("Sun shafts"))
            .on_hover_text(t("Draws volumetric light shafts streaming past terrain and trees when facing the sun."))
            .changed();

        ui.separator();
        let game_light = app.settings.game_lighting;
        let l = &mut app.settings.lighting;
        crate::theme::slider_field(ui, &t("Sun azimuth"), crate::theme::ValueField::new(&mut l.azimuth, 0.0..=360.0).suffix("°"));
        crate::theme::slider_field(ui, &t("Sun elevation"), crate::theme::ValueField::new(&mut l.elevation, -20.0..=90.0).suffix("°"));
        if !game_light {
            crate::theme::slider_field(ui, &t("Sun strength"), crate::theme::ValueField::new(&mut l.strength, 0.0..=2.0));
            theme::row(ui, &t("Sun colour"), |ui| { ui.color_edit_button_rgb(&mut l.color); });
            crate::theme::slider_field(ui, &t("Ambient"), crate::theme::ValueField::new(&mut l.ambient, 0.0..=2.0));
        }
        crate::theme::slider_field(ui, &t("Exposure"), crate::theme::ValueField::new(&mut l.exposure, 0.25..=2.5));
        crate::theme::slider_field(ui, &t("Fog"), crate::theme::ValueField::new(&mut l.fog, 0.0..=6.0));
        ui.checkbox(&mut app.show_shadows, t("Shadows"));
        crate::theme::slider_field(ui, &t("Shadow range"), crate::theme::ValueField::new(&mut l.shadow_range, 60.0..=2000.0).logarithmic(true).suffix(" m"));
        if ui.button(t("Reset")).clicked() {
            app.settings.lighting = Lighting::default();
        }
        if save {
            app.settings.save();
        }
    });
}

/// The day of the year of a start date written as "25/8/2015"; the end of August without one.
#[cfg(test)]
pub fn start_day(date: &str) -> u32 {
    dz_core::world_preview::parse_day_of_year(date).unwrap_or(237)
}

/// The parallax and blending of the surfaces, from the relief in their alpha channel.
pub fn surface_relief_ui(ui: &mut egui::Ui, s: &mut crate::settings::Settings) {
    // Turned on or off, the ground is uploaded again by the app (see `App::sync_game_surfaces`).
    ui.checkbox(&mut s.game_surfaces, t("Surfaces as the game shows them")).on_hover_text(t("The ground shows the surfaces the built map will have: at most the surfaces a texture tile may hold, and two in each block of 4 metres, as the game's compressed masks keep them. Specks of a third surface at an edge go, as in the game. The Mask shading shows the same."));
    ui.checkbox(&mut s.surface_pixels, t("Hard mask pixels")).on_hover_text(t("The ground shows each pixel of the mask as one surface, with hard edges and no blending: to see exactly what is painted where."));
    ui.add(crate::theme::ValueField::new(&mut s.surface_parallax, 0.0..=15.0).text(t("Surface parallax cm"))).on_hover_text(t("How deep the relief in the alpha channel of the surface textures looks close up; 0 leaves them flat."));
    ui.add(crate::theme::ValueField::new(&mut s.surface_blend, 0.0..=1.0).text(t("Surface blend by relief"))).on_hover_text(t("Where two surfaces of the mask meet, the taller parts of their relief show through first; higher makes the border sharper."));
}

/// Model id namespace for Place-one and drag-and-drop 3D ghost previews of models not yet placed on the map.
const PLACE_PREVIEW_BASE: u32 = 0x8800_0000;

/// Resolves the placement point under `mouse`: on top of another object when `snap_surface` is on
/// in 3D view (returning also its surface normal for 3D normal alignment), otherwise on the terrain.
fn place_target_normal(app: &App, v: &View, mouse: Pos2, terrain_hit: Option<V3>) -> (Option<V3>, Option<f32>, Option<V3>) {
    let surface = if !v.ortho && app.place.snap_surface {
        let (ro, rd) = v.ray(mouse);
        let max_t = terrain_hit.map(|p| dot(sub(p, ro), rd)).unwrap_or(2000.0).min(2000.0);
        raycast_objects_normal(app, ro, rd, max_t, &std::collections::BTreeSet::new()).map(|(_, p, n)| (p, n))
    } else {
        None
    };
    (surface.map(|s| s.0).or(terrain_hit), surface.map(|s| s.0[1]), surface.map(|s| s.1))
}

/// Resolves the placement point under `mouse`: on top of another object when `snap_surface` is on
/// in 3D view, otherwise on the terrain.
fn place_target(app: &App, v: &View, mouse: Pos2, terrain_hit: Option<V3>) -> (Option<V3>, Option<f32>) {
    let (p, sy, _) = place_target_normal(app, v, mouse, terrain_hit);
    (p, sy)
}

/// What one click of the Place tool puts down next, the same the ghost shows.
pub(crate) struct NextPlace {
    pub model: String,
    pub yaw: f32,
    pub scale: f32,
    /// Leans with the slope of the ground.
    pub align: bool,
}

/// The model, turn and size the click with `seed` places: a tree of the forest, a model of the
/// preset, or the chosen model. None when there is nothing to place.
pub(crate) fn next_place(app: &mut App, seed: u32) -> Option<NextPlace> {
    // The turn and size from other bits than the choice of model, so the two do not go together.
    let pose_seed = seed.wrapping_mul(0x85EB_CA6B).rotate_left(13);
    if let Some(id) = app.place.preset {
        let (model, (random, align, lo, hi)) = crate::library_ui::pick_in_preset(app.object_preset(id)?, seed)?;
        let (yaw, scale) = pose(app, pose_seed, random, lo, hi);
        return Some(NextPlace { model, yaw, scale, align });
    }
    let model = pool_model(app, seed)?;
    let (yaw, scale) = pose(app, pose_seed, app.place.random_yaw, app.place.scale_min, app.place.scale_max);
    Some(NextPlace { model, yaw, scale, align: app.place.align })
}

/// Why nothing can be placed: no model chosen, or a preset or forest with nothing in it.
pub(crate) fn nothing_to_place(app: &App) -> String {
    if app.mode == Mode::Forest {
        match app.forest_tool.preset() {
            Some(_) => t("None of the trees of this forest were found on the work drive"),
            None => t("Choose a forest first"),
        }
    } else if app.place.preset.is_some() {
        t("This preset has no models yet")
    } else {
        t("Choose a model in the Content Browser first")
    }
}

/// Puts down what `next_place` chose at (x, z), as one step to undo.
fn place_next(app: &mut App, n: &NextPlace, x: f32, z: f32, surface_y: Option<f32>) {
    let (auto_pad, falloff) = (app.place.auto_pad, app.place.pad_falloff);
    let Some((id, o)) = insert_posed(app, &n.model, x, z, surface_y, n.yaw, n.scale, n.align) else { return };
    let Some(doc) = &mut app.doc else { return };
    doc.history.push(t("Place object"), Change::Objects(vec![(id, None, Some(o))]));
    doc.dirty.objects = true;
    if auto_pad && surface_y.is_none() {
        app.add_pads(&[id], falloff);
    }
}

/// The seed of the next click of the Place tool; the ghost shows what it places.
fn next_seed(app: &App) -> u32 {
    app.place_counter.wrapping_add(1).wrapping_mul(2654435761)
}

/// The outline of a model seen from above, in its own coordinates: the hull of its mesh once
/// Precomputed 3D snapping geometry for a model: from its loaded `PickMesh`, or its bounding box
/// until the mesh finishes loading.
fn model_snap_geom<'a>(
    meshes: &'a HashMap<u32, std::sync::Arc<PickMesh>>,
    model: Option<u32>,
    info: &dz_core::model_info::ModelInfo,
) -> std::borrow::Cow<'a, dz_core::snap::SnapGeometry> {
    match model.and_then(|m| meshes.get(&m)).filter(|m| !m.snap.vertices.is_empty()) {
        Some(m) => std::borrow::Cow::Borrowed(&m.snap),
        None if info.known => std::borrow::Cow::Owned(dz_core::snap::SnapGeometry::from_box(info.min, info.max)),
        None => std::borrow::Cow::Owned(dz_core::snap::SnapGeometry::default()),
    }
}

/// How far, in metres, an object is pulled onto its neighbours near `p`, scaled by `reach_px`.
fn snap_reach(v: &View, p: V3, reach_px: f32) -> f32 {
    let scale = (reach_px.clamp(4.0, 48.0) / 14.0) * 0.16;
    (gizmo_size(v, p) * scale).clamp(0.02, 25.0)
}

/// Owned neighbour snapshot prepared for `dz_core::snap::solve_snap`.
struct NeighbourSnap<'a> {
    id: u32,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    roll: f32,
    scale: f32,
    geom: std::borrow::Cow<'a, dz_core::snap::SnapGeometry>,
}

/// Gathers up to 48 nearest visible non-plant, non-road-part, non-decal neighbour objects around
/// `center` within `search_r` metres, skipping ids for which `skip(id)` is true.
fn collect_neighbours<'a>(
    world: &dz_core::world::World,
    db: &dz_core::model_info::ModelDb,
    meshes: &'a HashMap<u32, std::sync::Arc<PickMesh>>,
    hidden: &std::collections::HashSet<u32>,
    area_xz: [f32; 4],
    search_r: f32,
    skip: &dyn Fn(u32) -> bool,
) -> Vec<NeighbourSnap<'a>> {
    let cx = (area_xz[0] + area_xz[2]) * 0.5;
    let cz = (area_xz[1] + area_xz[3]) * 0.5;
    let mut found: Vec<(f32, u32, Obj)> = Vec::new();
    world.objects.for_each_in(
        area_xz[0] - search_r,
        area_xz[1] - search_r,
        area_xz[2] + search_r,
        area_xz[3] + search_r,
        |id, o| {
            if !skip(id) && !hidden.contains(&id) && world.object_visible(o) {
                let path = world.objects.model_path(o);
                if !path.contains(r"\roads\parts\") && !is_plant(path) {
                    let d2 = (o.x - cx) * (o.x - cx) + (o.z - cz) * (o.z - cz);
                    found.push((d2, id, *o));
                }
            }
        },
    );
    if found.len() > 36 {
        found.select_nth_unstable_by(35, |a, b| a.0.total_cmp(&b.0));
        found.truncate(36);
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = Vec::with_capacity(found.len().min(24));
    for (_, id, o) in found {
        let path = world.objects.model_path(&o);
        let info = db.get(path);
        if crate::models::is_decal_model(path, &info) {
            continue;
        }
        let geom = model_snap_geom(meshes, Some(o.model), &info);
        if geom.vertices.is_empty() {
            continue;
        }
        let y = ObjectStore::origin_y(&o, &world.height);
        out.push(NeighbourSnap { id, pos: [o.x, y, o.z], yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom });
        if out.len() >= 24 {
            break;
        }
    }
    out
}

/// Solves 3D snapping for a set of dragged world objects with session hysteresis.
fn solve_drag_snap(
    world: &dz_core::world::World,
    db: &dz_core::model_info::ModelDb,
    meshes: &HashMap<u32, std::sync::Arc<PickMesh>>,
    hidden: &std::collections::HashSet<u32>,
    moving_objs: &[(u32, Obj)],
    skip_ids: &std::collections::HashSet<u32>,
    constraint: dz_core::snap::MoveConstraint,
    config: &dz_core::snap::SnapConfig,
    session: &mut dz_core::snap::SnapSession,
    reach: f32,
) -> Option<dz_core::snap::SnapCandidate> {
    if moving_objs.is_empty() {
        return None;
    }
    let owned_moving: Vec<NeighbourSnap<'_>> = moving_objs.iter().filter_map(|(id, o)| {
        let info = db.get(world.objects.model_path(o));
        let geom = model_snap_geom(meshes, Some(o.model), &info);
        (!geom.vertices.is_empty()).then(|| {
            let y = ObjectStore::origin_y(o, &world.height);
            NeighbourSnap { id: *id, pos: [o.x, y, o.z], yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom }
        })
    }).collect();
    if owned_moving.is_empty() {
        return None;
    }
    let moving: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_moving.iter().map(|m| dz_core::snap::PlacedSnapObj {
        id: m.id, pos: m.pos, yaw: m.yaw, pitch: m.pitch, roll: m.roll, scale: m.scale, geom: &m.geom,
    }).collect();
    let (mut ax0, mut az0, mut ax1, mut az1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for m in &moving {
        let (a, b) = m.world_bounds();
        ax0 = ax0.min(a[0]);
        az0 = az0.min(a[2]);
        ax1 = ax1.max(b[0]);
        az1 = az1.max(b[2]);
    }
    let search_r = match constraint {
        dz_core::snap::MoveConstraint::Axis { .. } => (reach + 45.0).max(45.0),
        _ => reach * 1.5 + 35.0,
    };
    let owned_others = collect_neighbours(world, db, meshes, hidden, [ax0, az0, ax1, az1], search_r, &|id| skip_ids.contains(&id));
    let others: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_others.iter().map(|o| dz_core::snap::PlacedSnapObj {
        id: o.id, pos: o.pos, yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom: &o.geom,
    }).collect();
    let cands = dz_core::snap::solve_snap(&moving, &others, constraint, config, reach);
    session.resolve(&cands, reach)
}

/// Where an object lands after 3D snapping: its 3D position, its turn, optional surface height,
/// and the winning snap candidate for 3D visual markers.
pub(crate) struct Snapped {
    pub at: [f32; 3],
    pub yaw: f32,
    pub surface_y: Option<f32>,
    pub hit: Option<dz_core::snap::SnapCandidate>,
}

/// Effective 3D object-snapping state: holding Ctrl temporarily inverts `settings.object_snap`
/// (except while Shift-turning in Place mode, where Ctrl snaps rotation angles).
fn effective_object_snap(app: &App) -> bool {
    let ctrl = (app.modifiers_now.ctrl || app.modifiers_now.command) && app.place_turn.is_none();
    app.settings.object_snap ^ ctrl
}

/// Where a newly placed object of `model` lands near `(x, z)` with 3D Snap to objects enabled.
fn snap_new(app: &mut App, v: &View, model: &str, x: f32, z: f32, surface_y: Option<f32>, yaw: f32, scale: f32) -> Snapped {
    let base_y = surface_y.unwrap_or_else(|| app.doc.as_ref().map_or(0.0, |d| d.world.height.sample(x, z)));
    let snap_on = effective_object_snap(app);
    let Some(doc) = app.doc.as_ref().filter(|_| snap_on) else {
        return Snapped { at: [x, base_y, z], yaw, surface_y, hit: None };
    };
    let world = &doc.world;
    let info = app.db.get(model);
    let id = world.objects.models.iter().position(|p| p.path.eq_ignore_ascii_case(model)).map(|i| i as u32);
    let geom = model_snap_geom(&app.pick_meshes, id, &info);
    if geom.vertices.is_empty() {
        return Snapped { at: [x, base_y, z], yaw, surface_y, hit: None };
    }
    let y = match surface_y {
        Some(sy) => sy - info.bottom() * scale,
        None => world.height.sample(x, z),
    };
    let reach = snap_reach(v, [x, y, z], app.settings.snap.reach_px);
    let moving = [dz_core::snap::PlacedSnapObj {
        id: u32::MAX, pos: [x, y, z], yaw, pitch: 0.0, roll: 0.0, scale, geom: &geom,
    }];
    let (a, b) = moving[0].world_bounds();
    let owned_others = collect_neighbours(world, &app.db, &app.pick_meshes, &app.hidden_objects, [a[0], a[2], b[0], b[2]], reach * 1.5 + 35.0, &|_| false);
    let others: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_others.iter().map(|o| dz_core::snap::PlacedSnapObj {
        id: o.id, pos: o.pos, yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom: &o.geom,
    }).collect();
    let constraint = if surface_y.is_some() { dz_core::snap::MoveConstraint::Free3D } else { dz_core::snap::MoveConstraint::PlaneXZ };
    let cands = dz_core::snap::solve_snap(&moving, &others, constraint, &app.settings.snap, reach);
    match app.snap_session.resolve(&cands, reach) {
        Some(c) => Snapped {
            at: [x + c.shift[0], y + c.shift[1], z + c.shift[2]],
            yaw: (yaw + c.turn_yaw).rem_euclid(360.0),
            surface_y: surface_y.map(|sy| sy + c.shift[1]),
            hit: Some(c),
        },
        None => Snapped { at: [x, y, z], yaw, surface_y, hit: None },
    }
}

/// Computes the snapped `(x, z)` placement shift for a prefab placed at `target`.
fn snap_prefab_items(
    app: &mut App,
    v: &View,
    items: &[(String, f32, f32, f32, f32, f32, f32, Option<f32>)],
    target: V3,
) -> ([f32; 3], Option<dz_core::snap::SnapCandidate>) {
    let snap_on = effective_object_snap(app);
    let Some(doc) = app.doc.as_ref().filter(|_| snap_on && !items.is_empty() && items.len() <= 200) else {
        return ([0.0; 3], None);
    };
    let world = &doc.world;
    let reach = snap_reach(v, target, app.settings.snap.reach_px);
    let owned_moving: Vec<NeighbourSnap<'_>> = items.iter().enumerate().filter_map(|(idx, (m, x, z, yaw, pitch, roll, scale, sy))| {
        let info = app.db.get(m);
        let id = world.objects.models.iter().position(|p| p.path.eq_ignore_ascii_case(m)).map(|i| i as u32);
        let geom = model_snap_geom(&app.pick_meshes, id, &info);
        (!geom.vertices.is_empty()).then(|| {
            let y = match sy {
                Some(h) => h - info.bottom() * *scale,
                None => world.height.sample(*x, *z),
            };
            NeighbourSnap { id: u32::MAX - idx as u32, pos: [*x, y, *z], yaw: *yaw, pitch: *pitch, roll: *roll, scale: *scale, geom }
        })
    }).collect();
    if owned_moving.is_empty() {
        return ([0.0; 3], None);
    }
    let moving: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_moving.iter().map(|m| dz_core::snap::PlacedSnapObj {
        id: m.id, pos: m.pos, yaw: m.yaw, pitch: m.pitch, roll: m.roll, scale: m.scale, geom: &m.geom,
    }).collect();
    let (mut ax0, mut az0, mut ax1, mut az1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for m in &moving {
        let (a, b) = m.world_bounds();
        ax0 = ax0.min(a[0]);
        az0 = az0.min(a[2]);
        ax1 = ax1.max(b[0]);
        az1 = az1.max(b[2]);
    }
    let owned_others = collect_neighbours(world, &app.db, &app.pick_meshes, &app.hidden_objects, [ax0, az0, ax1, az1], reach * 1.5 + 35.0, &|_| false);
    let others: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_others.iter().map(|o| dz_core::snap::PlacedSnapObj {
        id: o.id, pos: o.pos, yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom: &o.geom,
    }).collect();
    let mut cfg = app.settings.snap;
    cfg.align_rotation = false; // Whole prefabs translate cleanly without per-item rotation skew.
    let cands = dz_core::snap::solve_snap(&moving, &others, dz_core::snap::MoveConstraint::PlaneXZ, &cfg, reach);
    match app.snap_session.resolve(&cands, reach) {
        Some(c) => (c.shift, Some(c)),
        None => ([0.0; 3], None),
    }
}

/// Snapped `(x, z)` for placing prefab `id` at `target`.
fn snap_prefab_pos(app: &mut App, v: &View, id: u64, target: V3, surface_y: Option<f32>, yaw: f32) -> (f32, f32) {
    let Some(pf) = app.prefab(id).cloned() else { return (target[0], target[2]) };
    let items = prefab_ghost(&pf, target, surface_y, yaw);
    let (shift, _) = snap_prefab_items(app, v, &items, target);
    (target[0] + shift[0], target[2] + shift[2])
}

/// Draws 3D visual feedback for the active snap candidate: target face quad + normal, highlighted
/// 3D edge, shape-coded marker (diamond = vertex, triangle = midpoint, circle = edge, cross = face),
/// source-to-target connection line, and a compact HUD badge.
fn draw_snap_overlay(painter: &egui::Painter, v: &View, cand: &dz_core::snap::SnapCandidate, active_idx: usize, cand_count: usize) {
    use dz_core::snap::SnapKind;
    let dark_outline = Color32::from_rgba_unmultiplied(15, 18, 24, 220);

    // 1. Target 3D face quad + outward normal arrow.
    if let Some(quad) = cand.face_quad {
        let pts: Vec<Pos2> = quad.iter().filter_map(|p| v.project(*p)).collect();
        if pts.len() == 4 {
            let fill = Color32::from_rgba_unmultiplied(245, 95, 55, 42);
            let edge_col = Color32::from_rgb(245, 95, 55);
            painter.add(egui::Shape::convex_polygon(pts.clone(), fill, Stroke::new(2.0_f32, edge_col)));
            if let Some(n) = cand.face_normal {
                let c3 = [
                    (quad[0][0] + quad[1][0] + quad[2][0] + quad[3][0]) * 0.25,
                    (quad[0][1] + quad[1][1] + quad[2][1] + quad[3][1]) * 0.25,
                    (quad[0][2] + quad[1][2] + quad[2][2] + quad[3][2]) * 0.25,
                ];
                let arrow_len = (gizmo_size(v, c3) * 0.35).clamp(0.15, 2.5);
                let tip3 = add(c3, mul(n, arrow_len));
                if let (Some(a), Some(b)) = (v.project(c3), v.project(tip3)) {
                    painter.line_segment([a, b], Stroke::new(2.2_f32, edge_col));
                    painter.circle_filled(b, 3.0, edge_col);
                }
            }
        }
    }

    // 2. Highlighted 3D edge for Edge / Midpoint snaps, or dashed Smart Guide line.
    if let Some([ea, eb]) = cand.edge {
        if let (Some(a), Some(b)) = (v.project(ea), v.project(eb)) {
            if cand.kind == SnapKind::Guide {
                let dir = b - a;
                let px_len = dir.length();
                if px_len > 4.0 {
                    let u = dir / px_len;
                    let mut d = 0.0;
                    let col = Color32::from_rgb(195, 135, 255);
                    while d < px_len {
                        let e = (d + 7.0).min(px_len);
                        painter.line_segment([a + u * d, a + u * e], Stroke::new(1.8_f32, col));
                        d += 12.0;
                    }
                }
            } else {
                painter.line_segment([a, b], Stroke::new(4.0_f32, dark_outline));
                painter.line_segment([a, b], Stroke::new(2.2_f32, Color32::from_rgb(65, 215, 245)));
            }
        }
    }

    // 3. Connection line between source and target when they are separated (e.g. axis snap).
    let sep = sub(cand.target_pt, cand.source_pt);
    let sep_len = (sep[0] * sep[0] + sep[1] * sep[1] + sep[2] * sep[2]).sqrt();
    if sep_len > 0.08 {
        if let (Some(sa), Some(tb)) = (v.project(cand.source_pt), v.project(cand.target_pt)) {
            let dir = tb - sa;
            let px_len = dir.length();
            if px_len > 6.0 {
                let u = dir / px_len;
                let mut d = 0.0;
                let dash = 6.0;
                let gap = 4.0;
                let line_col = Color32::from_rgba_unmultiplied(120, 200, 255, 210);
                while d < px_len {
                    let e = (d + dash).min(px_len);
                    painter.line_segment([sa + u * d, sa + u * e], Stroke::new(1.5_f32, line_col));
                    d += dash + gap;
                }
                painter.circle_filled(sa, 3.5, Color32::from_rgb(90, 170, 255));
                painter.circle_stroke(sa, 4.0, Stroke::new(1.2_f32, dark_outline));
            }
        }
    }

    // 4. Shape-coded marker at target_pt + compact HUD badge.
    let Some(tp) = v.project(cand.target_pt) else { return };
    let (accent, label) = match cand.kind {
        SnapKind::Vertex => (Color32::from_rgb(255, 175, 45), t("Vertex")),
        SnapKind::Midpoint => (Color32::from_rgb(65, 225, 245), t("Midpoint")),
        SnapKind::Edge => (Color32::from_rgb(80, 210, 240), t("Edge")),
        SnapKind::Face => (Color32::from_rgb(245, 95, 55), t("Face")),
        SnapKind::Grid => (Color32::from_rgb(180, 210, 255), t("Grid")),
        SnapKind::Guide => (Color32::from_rgb(190, 130, 255), t("Guide")),
    };
    match cand.kind {
        SnapKind::Vertex => {
            let r = 6.5;
            let pts = vec![tp + vec2(0.0, -r), tp + vec2(r, 0.0), tp + vec2(0.0, r), tp + vec2(-r, 0.0)];
            painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(255, 175, 45, 70), Stroke::new(3.5_f32, dark_outline)));
            painter.add(egui::Shape::convex_polygon(pts, Color32::TRANSPARENT, Stroke::new(2.0_f32, accent)));
        }
        SnapKind::Midpoint => {
            let r = 7.0;
            let pts = vec![tp + vec2(0.0, -r), tp + vec2(r * 0.88, r * 0.65), tp + vec2(-r * 0.88, r * 0.65)];
            painter.add(egui::Shape::convex_polygon(pts.clone(), Color32::from_rgba_unmultiplied(65, 225, 245, 70), Stroke::new(3.5_f32, dark_outline)));
            painter.add(egui::Shape::convex_polygon(pts, Color32::TRANSPARENT, Stroke::new(2.0_f32, accent)));
        }
        SnapKind::Edge | SnapKind::Grid | SnapKind::Guide => {
            painter.circle_stroke(tp, 6.0, Stroke::new(3.5_f32, dark_outline));
            painter.circle_stroke(tp, 6.0, Stroke::new(2.0_f32, accent));
            painter.circle_filled(tp, 2.2, accent);
        }
        SnapKind::Face => {
            let r = 5.5;
            painter.circle_stroke(tp, r, Stroke::new(3.2_f32, dark_outline));
            painter.circle_stroke(tp, r, Stroke::new(1.8_f32, accent));
            painter.line_segment([tp + vec2(-r, 0.0), tp + vec2(r, 0.0)], Stroke::new(1.5_f32, accent));
            painter.line_segment([tp + vec2(0.0, -r), tp + vec2(0.0, r)], Stroke::new(1.5_f32, accent));
        }
    }

    // Compact badge slightly offset from the marker.
    let mut badge = if cand.kind == SnapKind::Guide {
        let d = sub(cand.target_pt, cand.source_pt);
        let dist = (d[0] * d[0] + d[2] * d[2]).sqrt();
        format!("{label} · {dist:.1} m")
    } else if cand.turn_yaw.abs() >= 0.1 {
        format!("{label} · {:+.1}°", cand.turn_yaw)
    } else {
        label
    };
    if cand_count > 1 {
        badge.push_str(&format!(" · Tab {}/{}", active_idx + 1, cand_count));
    }
    let font = egui::FontId::proportional(11.5);
    let galley = painter.layout_no_wrap(badge, font, Color32::WHITE);
    let pos = tp + vec2(12.0, -galley.size().y - 8.0);
    let bg = egui::Rect::from_min_size(pos - vec2(5.0, 2.0), galley.size() + vec2(10.0, 4.0));
    painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(18, 22, 30, 210));
    painter.rect_stroke(bg, 4.0, Stroke::new(1.0_f32, accent.gamma_multiply(0.85)), egui::StrokeKind::Outside);
    painter.galley(pos, galley, Color32::WHITE);
}

/// Held over the view, the key for precise work (Alt) makes the object about to be placed
/// follow the mouse five times slower, as it slows moving objects. When the key is let go the
/// cursor is put where the object is, so nothing jumps.
fn place_slow_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, modifiers: egui::Modifiers) {
    let flying = ctx.input(|i| i.pointer.secondary_down() || i.pointer.middle_down());
    // With Shift as well the key slows the turn instead, and the object stays put.
    let held = app.settings.keys.held(Hold::Precise, modifiers) && !flying && !ctx.wants_keyboard_input();
    let Some(mouse) = ctx.pointer_latest_pos().filter(|_| held && (resp.hovered() || app.place_slow.is_some())) else {
        if let Some((seen, _)) = app.place_slow.take() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(seen));
        }
        return;
    };
    // Begun during a turn, it goes on from where the object stands.
    let (seen, last) = app.place_slow.unwrap_or((app.place_turn.map_or(mouse, |t| t.at), mouse));
    let step = if modifiers.shift || app.place_turn.is_some() { vec2(0.0, 0.0) } else { (mouse - last) * 0.2 };
    app.place_slow = Some((seen + step, mouse));
    ctx.request_repaint();
}

/// Where the Place tool points: the slowed cursor while the key for precise work is held.
fn place_pointer(app: &App, mouse: Option<Pos2>) -> Option<Pos2> {
    app.place_slow.map(|s| s.0).or(mouse)
}

/// Held over the view, Shift turns the object about to be placed as the mouse moves sideways,
/// with Alt as well slowly and with Ctrl by angle steps; no button is needed. The object stays
/// where the cursor was when Shift went down, and a click places it there with that turn, which
/// later clicks keep until Random rotation is ticked again. Letting Shift go brings the object
/// back under the cursor; Esc gives back the turn it had. True while a turn is going on, so the
/// click is not taken as well.
fn place_turn_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, modifiers: egui::Modifiers) -> bool {
    // Shift also speeds up the camera while a button other than the left one steers it.
    let (flying, primary_down, pressed) = ctx.input(|i| (i.pointer.secondary_down() || i.pointer.middle_down(), i.pointer.primary_down(), i.pointer.primary_pressed()));
    let can_start = modifiers.shift && !flying && !primary_down && resp.hovered() && !ctx.wants_keyboard_input();
    if app.place_turn.is_none() && can_start {
        let Some(at) = place_pointer(app, resp.hover_pos()) else { return false };
        // Starts from the turn the ghost shows.
        let seed = next_seed(app);
        let yaw0 = match app.place.prefab {
            Some(_) => if app.place.turned { app.place.yaw } else { 0.0 },
            None => match next_place(app, seed) {
                Some(n) => n.yaw,
                None => return false,
            },
        };
        app.place_turn = Some(crate::app::PlaceTurn { at, before: (app.place.turned, app.place.yaw), yaw0, virt: (at, at) });
    }
    let Some(mut turn) = app.place_turn else { return false };
    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        (app.place.turned, app.place.yaw) = turn.before;
        app.place_turn = None;
        return true;
    }
    // Shift let go: the object follows the cursor again. A click that ends now began during the
    // turn, and placed already.
    if !modifiers.shift || flying {
        if !primary_down {
            app.place_turn = None;
            // The object stays where it was turned: the cursor goes there, or the slowed one.
            match app.place_slow.as_mut() {
                Some(slow) => slow.0 = turn.at,
                None if !flying => ctx.send_viewport_cmd(egui::ViewportCommand::CursorPosition(turn.at)),
                None => {}
            }
            return resp.clicked() || resp.drag_stopped();
        }
        return true;
    }
    if let Some(mouse) = ctx.pointer_latest_pos() {
        let precise = app.settings.keys.held(Hold::Precise, modifiers);
        let (seen, last) = turn.virt;
        let seen = seen + (mouse - last) * if precise { 0.2 } else { 1.0 };
        turn.virt = (seen, mouse);
        // Moved, the turn is the user's: random rotation is off from now on.
        if (seen.x - turn.at.x).abs() >= 1.0 || app.place.turned {
            let mut yaw = turn.yaw0 + (seen.x - turn.at.x) * 0.5;
            if modifiers.ctrl || modifiers.command || app.settings.keys.held(Hold::AngleSnap, modifiers) {
                let step = app.settings.angle_step.max(0.1);
                yaw = (yaw / step).round() * step;
            }
            app.place.turned = true;
            app.place.yaw = yaw.rem_euclid(360.0);
        }
        app.place_turn = Some(turn);
        ctx.request_repaint();
    }
    // A click places the object where it stands, with the turn it has.
    if pressed && resp.is_pointer_button_down_on() {
        let (o, d) = v.ray(turn.at);
        let hit = app.doc.as_ref().and_then(|doc| pick_terrain(&doc.world.height, o, d, v.ortho));
        place_click(app, v, turn.at, hit);
    }
    true
}

/// Handles input for Interactive Base Point snapping (`Shift+B`).
fn snap_base_pick_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hover: Option<V3>) {
    use crate::app::SnapBasePick;
    let esc = ctx.input(|i| i.key_pressed(Key::Escape));
    let cancel = esc || resp.secondary_clicked();
    let Some(mut state) = app.snap_base_pick.take() else { return };
    if cancel {
        // Restore original transforms if we already moved the selection in Step 2.
        if let SnapBasePick::Moving { before, .. } = state {
            if let Some(doc) = &mut app.doc {
                let mut area: Option<dz_core::terrain::Rect> = None;
                for (id, o) in before {
                    doc.world.objects.update(id, o);
                    if let Some(r) = doc.world.sync_attached(id) {
                        area = Some(area.map_or(r, |a| a.union(r)));
                    }
                }
                doc.dirty.objects = true;
                if let Some(r) = area { app.height_changed(r); }
            }
        }
        app.snap_session.reset();
        app.snap_hit = None;
        return;
    }

    let mouse = resp.hover_pos().or_else(|| ctx.pointer_latest_pos());
    match &mut state {
        SnapBasePick::Picking { before, hover: hovered_pt } => {
            *hovered_pt = None;
            if let (Some(m), Some(doc)) = (mouse, app.doc.as_ref()) {
                let mut best: Option<(f32, [f32; 3])> = None;
                for (_, o) in before.iter() {
                    let info = app.db.get(doc.world.objects.model_path(o));
                    let geom = model_snap_geom(&app.pick_meshes, Some(o.model), &info);
                    let y = ObjectStore::origin_y(o, &doc.world.height);
                    let placed = dz_core::snap::PlacedSnapObj {
                        id: 0, pos: [o.x, y, o.z], yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom: &geom,
                    };
                    for &lv in &geom.vertices {
                        let wp = placed.to_world(lv);
                        if let Some(sp) = v.project(wp) {
                            let d = (sp - m).length();
                            if d < 28.0 && best.is_none_or(|b| d < b.0) {
                                best = Some((d, wp));
                            }
                        }
                    }
                    for le in &geom.edges {
                        let wp = placed.to_world(le.mid());
                        if let Some(sp) = v.project(wp) {
                            let d = (sp - m).length();
                            if d < 28.0 && best.is_none_or(|b| d < b.0) {
                                best = Some((d, wp));
                            }
                        }
                    }
                }
                *hovered_pt = best.map(|b| b.1);
            }
            if resp.clicked() {
                if let Some(base_pt) = *hovered_pt {
                    let before = std::mem::take(before);
                    app.snap_session.reset();
                    app.snap_base_pick = Some(SnapBasePick::Moving { before, base_pt });
                    ctx.request_repaint();
                    return;
                }
            }
            app.snap_base_pick = Some(state);
            ctx.request_repaint();
        }
        SnapBasePick::Moving { before, base_pt } => {
            if let Some(m) = mouse {
                let (o, d) = v.ray(m);
                let skip: std::collections::BTreeSet<u32> = before.iter().map(|(id, _)| *id).collect();
                let target_3d = if !v.ortho && app.place.snap_surface {
                    raycast_objects(app, o, d, 2000.0, &skip).map(|(_, p)| p)
                } else {
                    None
                }.or_else(|| {
                    let on_level = (d[1].abs() > 1e-4).then(|| (base_pt[1] - o[1]) / d[1]).filter(|t| *t > 0.0).map(|t| add(o, mul(d, t)));
                    on_level.or(hover)
                });
                if let Some(tgt) = target_3d {
                    let mut shift = [tgt[0] - base_pt[0], tgt[1] - base_pt[1], tgt[2] - base_pt[2]];
                    if !app.place.snap_surface {
                        shift[1] = 0.0;
                    }
                    let pass = v_pass(app);
                    let mut hit: Option<dz_core::snap::SnapCandidate> = None;
                    if let Some(doc) = &mut app.doc {
                        let world = &mut doc.world;
                        let ids: std::collections::HashSet<u32> = before.iter().map(|(id, _)| *id).collect();
                        let moved_base = [base_pt[0] + shift[0], base_pt[1] + shift[1], base_pt[2] + shift[2]];
                        let reach = snap_reach(v, moved_base, app.settings.snap.reach_px);
                        let moving_objs: Vec<(u32, Obj)> = before.iter().map(|(id, b)| {
                            let mut obj = *b;
                            obj.x += shift[0];
                            obj.elevation += shift[1];
                            obj.z += shift[2];
                            (*id, obj)
                        }).collect();
                        let owned_moving: Vec<NeighbourSnap<'_>> = moving_objs.iter().filter_map(|(id, obj)| {
                            let info = app.db.get(world.objects.model_path(obj));
                            let geom = model_snap_geom(&app.pick_meshes, Some(obj.model), &info);
                            (!geom.vertices.is_empty()).then(|| {
                                let y = ObjectStore::origin_y(obj, &world.height);
                                NeighbourSnap { id: *id, pos: [obj.x, y, obj.z], yaw: obj.yaw, pitch: obj.pitch, roll: obj.roll, scale: obj.scale, geom }
                            })
                        }).collect();
                        let moving: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_moving.iter().map(|x| dz_core::snap::PlacedSnapObj {
                            id: x.id, pos: x.pos, yaw: x.yaw, pitch: x.pitch, roll: x.roll, scale: x.scale, geom: &x.geom,
                        }).collect();
                        let owned_others = collect_neighbours(
                            world, &app.db, &app.pick_meshes, &app.hidden_objects,
                            [moved_base[0] - reach, moved_base[2] - reach, moved_base[0] + reach, moved_base[2] + reach],
                            reach * 1.5 + 35.0,
                            &|id| ids.contains(&id),
                        );
                        let others: Vec<dz_core::snap::PlacedSnapObj<'_>> = owned_others.iter().map(|x| dz_core::snap::PlacedSnapObj {
                            id: x.id, pos: x.pos, yaw: x.yaw, pitch: x.pitch, roll: x.roll, scale: x.scale, geom: &x.geom,
                        }).collect();
                        let constraint = if app.place.snap_surface { dz_core::snap::MoveConstraint::Free3D } else { dz_core::snap::MoveConstraint::PlaneXZ };
                        let cands = dz_core::snap::solve_snap_with_base(&moving, &others, constraint, &app.settings.snap, reach, Some(moved_base));
                        if let Some(c) = app.snap_session.resolve(&cands, reach) {
                            shift[0] += c.shift[0];
                            shift[1] += c.shift[1];
                            shift[2] += c.shift[2];
                            hit = Some(c);
                        }
                        let mut area: Option<dz_core::terrain::Rect> = None;
                        for (id, b) in before.iter() {
                            let mut obj = *b;
                            obj.x += shift[0];
                            obj.elevation += shift[1];
                            obj.z += shift[2];
                            world.objects.update(*id, obj);
                            if let Some(r) = world.sync_attached(*id) {
                                area = Some(area.map_or(r, |a| a.union(r)));
                            }
                        }
                        doc.dirty.objects = true;
                        if let Some(r) = area { app.height_changed(r); }
                    }
                    if let Some(h) = hit {
                        app.snap_hit = Some((h, pass));
                    }
                }
            }
            if resp.clicked() {
                if let Some(doc) = &mut app.doc {
                    let change: Vec<_> = before.iter().filter_map(|(id, b)| {
                        let now = doc.world.objects.get(*id).copied()?;
                        (now != *b).then_some((*id, Some(*b), Some(now)))
                    }).collect();
                    if !change.is_empty() {
                        doc.history.push(t("Move objects"), Change::Objects(change));
                        doc.dirty.objects = true;
                    }
                }
                app.snap_session.reset();
                app.snap_hit = None;
                return;
            }
            app.snap_base_pick = Some(state);
            ctx.request_repaint();
        }
    }
}

/// Draws visual markers for Interactive Base Point snapping (`Shift+B`).
fn draw_snap_base_pick_overlay(app: &App, painter: &egui::Painter, v: &View) {
    use crate::app::SnapBasePick;
    let Some(state) = app.snap_base_pick.as_ref() else { return };
    let Some(doc) = app.doc.as_ref() else { return };
    let dark = Color32::from_rgba_unmultiplied(15, 18, 24, 220);
    let blue = Color32::from_rgb(80, 175, 255);
    match state {
        SnapBasePick::Picking { before, hover } => {
            for (_, o) in before {
                let info = app.db.get(doc.world.objects.model_path(o));
                let geom = model_snap_geom(&app.pick_meshes, Some(o.model), &info);
                let y = ObjectStore::origin_y(o, &doc.world.height);
                let placed = dz_core::snap::PlacedSnapObj {
                    id: 0, pos: [o.x, y, o.z], yaw: o.yaw, pitch: o.pitch, roll: o.roll, scale: o.scale, geom: &geom,
                };
                for &lv in &geom.vertices {
                    if let Some(sp) = v.project(placed.to_world(lv)) {
                        painter.circle_filled(sp, 3.0, Color32::from_rgba_unmultiplied(80, 175, 255, 160));
                    }
                }
            }
            if let Some(hp) = hover {
                if let Some(sp) = v.project(*hp) {
                    painter.circle_stroke(sp, 7.5, Stroke::new(3.5_f32, dark));
                    painter.circle_stroke(sp, 7.5, Stroke::new(2.2_f32, blue));
                    painter.circle_filled(sp, 2.8, Color32::WHITE);
                    let text = t("Click base point · Esc / Right-click: cancel");
                    let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE);
                    let pos = sp + vec2(12.0, -galley.size().y - 8.0);
                    let bg = egui::Rect::from_min_size(pos - vec2(5.0, 2.0), galley.size() + vec2(10.0, 4.0));
                    painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(18, 22, 30, 215));
                    painter.rect_stroke(bg, 4.0, Stroke::new(1.0_f32, blue), egui::StrokeKind::Outside);
                    painter.galley(pos, galley, Color32::WHITE);
                }
            }
        }
        SnapBasePick::Moving { .. } => {
            if let Some(m) = painter.ctx().pointer_latest_pos() {
                let text = t("Click target · Tab: next · Esc / Right-click: cancel");
                let galley = painter.layout_no_wrap(text, egui::FontId::proportional(12.0), Color32::WHITE);
                let pos = m + vec2(14.0, 14.0);
                let bg = egui::Rect::from_min_size(pos - vec2(5.0, 2.0), galley.size() + vec2(10.0, 4.0));
                painter.rect_filled(bg, 4.0, Color32::from_rgba_unmultiplied(18, 22, 30, 210));
                painter.galley(pos, galley, Color32::WHITE);
            }
        }
    }
}

/// A click of the Place tool (not the brush) at `mouse`.
fn place_click(app: &mut App, v: &View, mouse: Pos2, hit: Option<V3>) {
    let (target, surface_y, surface_normal) = place_target_normal(app, v, mouse, hit);
    let Some(h) = target else { return };
    if let Some(id) = app.place.prefab {
        let yaw = if app.place.turned { app.place.yaw } else { 0.0 };
        let (sx, sz) = snap_prefab_pos(app, v, id, h, surface_y, yaw);
        app.place_prefab(id, sx, sz);
        return;
    }
    app.place_counter = app.place_counter.wrapping_add(1);
    let seed = app.place_counter.wrapping_mul(2654435761);
    match next_place(app, seed) {
        Some(mut n) => {
            let snapped = snap_new(app, v, &n.model, h[0], h[2], surface_y, n.yaw, n.scale);
            n.yaw = snapped.yaw;
            let sy = snapped.surface_y.or(surface_y);
            let (auto_pad, falloff) = (app.place.auto_pad, app.place.pad_falloff);
            let Some((id, mut o)) = insert_posed(app, &n.model, snapped.at[0], snapped.at[2], sy, n.yaw, n.scale, n.align) else { return };
            // 3D Surface Normal Align: tilt the placed object onto vertical walls or sloped roofs.
            if let Some(sn) = surface_normal.filter(|_| app.settings.snap.align_rotation && sy.is_some()) {
                let (pitch, roll) = dz_core::snap::angles_from_surface_normal(sn, o.yaw);
                o.pitch = pitch;
                o.roll = roll;
                if let Some(doc) = &mut app.doc {
                    doc.world.objects.update(id, o);
                }
            }
            let Some(doc) = &mut app.doc else { return };
            doc.history.push(t("Place object"), Change::Objects(vec![(id, None, Some(o))]));
            doc.dirty.objects = true;
            if auto_pad && sy.is_none() {
                app.add_pads(&[id], falloff);
            }
        }
        None => {
            let why = nothing_to_place(app);
            app.warn(why);
        }
    }
}

/// The objects of a prefab for its ghost at `target`, turned by `yaw` degrees about its middle:
/// (model, x, z, yaw, pitch, roll, scale, surface height).
fn prefab_ghost(pf: &dz_core::library::Prefab, target: V3, surface_y: Option<f32>, yaw: f32) -> Vec<(String, f32, f32, f32, f32, f32, f32, Option<f32>)> {
    let m = dz_core::world::Motion { pivot: [0.0, 0.0], yaw, shift: [target[0], target[2]] };
    pf.items.iter().map(|it| {
        let p = m.apply([it.x, it.z]);
        (it.model.clone(), p[0], p[1], it.yaw + yaw, it.pitch, it.roll, it.scale, surface_y.map(|sy| sy + it.elevation))
    }).collect()
}

/// Appends a 3D ghost preview of the object (or prefab) about to be placed either in `Mode::Place`
/// (`Place one` mode) or while dragging models/presets/prefabs out of the Content Browser,
/// resting on the terrain or on top of another object when `snap_surface` is on.
fn append_place_preview(app: &mut App, ctx: &egui::Context, v: &View, resp: &egui::Response, hover: Option<V3>, objects: &mut ObjectDraw) {
    let dragging = egui::DragAndDrop::has_any_payload(ctx) && resp.contains_pointer();
    let place_one = app.mode == Mode::Place && !app.place.brush && !app.place.eraser.on && (resp.hovered() || app.place_turn.is_some());
    if !dragging && !place_one {
        return;
    }
    // While it is turned the object stays where the button went down.
    let turning = app.place_turn.filter(|_| !dragging).map(|t| t.at);
    let mouse = if dragging { ctx.pointer_latest_pos() } else { turning.or(place_pointer(app, resp.hover_pos())) };
    let Some(mouse) = mouse else { return };
    let terrain_hit = if resp.hover_pos() == Some(mouse) {
        hover
    } else if dragging || turning.is_some() || app.place_slow.is_some() {
        let Some(d) = app.doc.as_ref() else { return };
        let (ro, rd) = v.ray(mouse);
        pick_terrain(&d.world.height, ro, rd, v.ortho)
    } else {
        hover
    };
    let (target, surface_y, surface_normal) = place_target_normal(app, v, mouse, terrain_hit);
    let Some(target) = target else { return };

    // Collect (model_path, world_x, world_z, yaw, pitch, roll, scale, surface_y) items to ghost.
    let mut items: Vec<(String, f32, f32, f32, f32, f32, f32, Option<f32>)> = Vec::new();
    let seed = next_seed(app);
    let mut from_prefab = false;
    let mut align = app.place.align;
    // Turned by hand, everything placed takes that turn.
    let turned = app.place.turned.then_some(app.place.yaw);

    if dragging {
        use crate::asset_browser::Pick;
        let picks = crate::asset_browser::dragged_picks(ctx);
        let mut models: Vec<(String, f32, bool, f32)> = Vec::new();
        for p in &picks {
            match p {
                Pick::Model(m) => {
                    let s = (app.place.scale_min + app.place.scale_max) * 0.5;
                    models.push((m.clone(), app.place.scale_max, app.place.random_yaw, s));
                }
                Pick::Preset(id) => {
                    if let Some(pr) = app.object_preset(*id) {
                        if let Some((m, _)) = pr.items.first() {
                            models.push((m.clone(), pr.scale_max, pr.random_yaw, (pr.scale_min + pr.scale_max) * 0.5));
                        }
                    }
                }
                Pick::Prefab(id) => {
                    if let Some(pf) = app.prefab(*id) {
                        from_prefab = true;
                        items.extend(prefab_ghost(pf, target, surface_y, turned.unwrap_or(0.0)));
                    }
                }
                _ => {}
            }
        }
        if !models.is_empty() {
            let layout = crate::asset_browser::drop_layout(app, &models.iter().map(|(m, smax, _, _)| (m.clone(), *smax)).collect::<Vec<_>>());
            for ((m, _, rand_yaw, scale), (_, dx, dz)) in models.into_iter().zip(layout) {
                let yaw = match turned {
                    Some(y) => y,
                    None if rand_yaw => (seed >> 7) as f32 / (u32::MAX >> 7) as f32 * 360.0,
                    None => app.place.yaw,
                };
                items.push((m, target[0] + dx, target[2] + dz, yaw, 0.0, 0.0, scale, surface_y));
            }
        }
    } else if let Some(pid) = app.place.prefab {
        if let Some(pf) = app.prefab(pid) {
            from_prefab = true;
            items.extend(prefab_ghost(pf, target, surface_y, turned.unwrap_or(0.0)));
        }
    } else if let Some(n) = next_place(app, seed) {
        align = n.align;
        items.push((n.model, target[0], target[2], n.yaw, 0.0, 0.0, n.scale, surface_y));
    }
    if items.is_empty() {
        return;
    }
    // Single object or prefab is pulled against its neighbours in 3D as the click/drop will pull it.
    if let ([item], false) = (items.as_mut_slice(), from_prefab) {
        let snapped = snap_new(app, v, &item.0, item.1, item.2, item.7, item.3, item.6);
        (item.1, item.2, item.3, item.7) = (snapped.at[0], snapped.at[2], snapped.yaw, snapped.surface_y);
        if let Some(hit) = snapped.hit {
            app.snap_hit = Some((hit, ctx.cumulative_pass_nr()));
        }
    } else if from_prefab {
        let (shift, hit) = snap_prefab_items(app, v, &items, target);
        if shift[0] != 0.0 || shift[2] != 0.0 {
            for item in &mut items {
                item.1 += shift[0];
                item.2 += shift[2];
            }
        }
        if let Some(hit) = hit {
            app.snap_hit = Some((hit, ctx.cumulative_pass_nr()));
        }
    }

    let Some(doc) = &app.doc else { return };
    let world = &doc.world;
    let renderer = app.renderer.clone();
    let renderer = renderer.lock().unwrap();
    let mut requests: Vec<(u32, String)> = Vec::new();
    const GHOST_TINT: [f32; 4] = [0.45, 1.0, 0.65, 0.32];

    for (model, x, z, yaw, pitch, roll, scale, sy) in items {
        let info = app.db.get(&model);
        let mut o = posed_object(&world.height, &info, x, z, sy, yaw, scale, align && !from_prefab);
        if from_prefab {
            (o.pitch, o.roll) = (pitch, roll);
        } else if let Some(sn) = surface_normal.filter(|_| app.settings.snap.align_rotation && sy.is_some()) {
            (o.pitch, o.roll) = dz_core::snap::angles_from_surface_normal(sn, o.yaw);
        }
        let y = ObjectStore::origin_y(&o, &world.height);
        let (placed_m, placed_y) = placed_matrix(&o, &info, &world.height, y);

        let id = world.objects.models.iter().position(|p| p.path.eq_ignore_ascii_case(&model)).map(|i| i as u32).unwrap_or_else(|| {
            let mut h: u32 = 2166136261;
            for b in model.bytes() {
                h ^= u32::from(b.to_ascii_lowercase());
                h = h.wrapping_mul(16777619);
            }
            PLACE_PREVIEW_BASE | (h & 0x00FF_FFFF)
        });
        match renderer.best_lod(id, LOD_NEAR) {
            Some((lod, _)) => {
                let first = (objects.preview_instances.len() / 16) as u32;
                write_instance(&mut objects.preview_instances, &placed_m, [x, placed_y, z], GHOST_TINT);
                objects.preview_groups.push(((id, lod), first, 1));
                if lod != LOD_NEAR {
                    requests.push((id, model));
                }
            }
            None => {
                write_box(&mut objects.preview_boxes, &o, y, &info, GHOST_TINT, 0.3);
                requests.push((id, model));
            }
        }
    }
    drop(renderer);
    for (id, path) in requests {
        app.loader.request((id, LOD_NEAR), &path);
    }
}

/// Appends the animated DayZ character and any buildings with open/swinging doors into the
/// frame's dynamic preview draw list so they render smoothly every frame without rebuilding
/// the static scene draw list.
fn append_walk_objects(app: &mut App, objects: &mut ObjectDraw) {
    let Some(doc) = &app.doc else { return };
    let Some(walk) = &mut app.walk else { return };
    let world = &doc.world;
    let neutral = [1.0, 1.0, 1.0, 0.0];

    // 1. Character parts (head hidden in 1PP).
    let (c_axes, c_at) = walk.character_transform();
    let keys = walk.rig.visible_keys(walk.ctrl.first_person);
    let mut r = app.renderer.lock().unwrap();
    for key in keys {
        if r.has_model(key) {
            let first = (objects.preview_instances.len() / 16) as u32;
            write_instance(&mut objects.preview_instances, &c_axes, c_at, neutral);
            objects.preview_groups.push((key, first, 1));
        }
    }

    // 2. Poll async split-door mesh loads and pre-warm any building whose door is in reach so
    // pressing F opens it immediately with zero UI freeze.
    if walk.door_meshes.poll(&mut r) {
        app.view3.invalidate();
    }
    if let Some(dz_core::walk::InteractPrompt::Door { obj_id, .. }) = walk.ctrl.prompt {
        if let Some(o) = world.objects.get(obj_id) {
            let path = world.objects.model_path(o);
            walk.door_meshes.request_load(o.model, path, &app.db, &mut walk.coll_cache, &app.ctx);
        }
    }

    // 3. Buildings with active/open doors: draw doorless hull + hinged/sliding leaves.
    let active_oids: Vec<u32> = {
        let mut set = std::collections::BTreeSet::new();
        for (&(oid, _), st) in &walk.ctrl.doors {
            if st.phase > 1e-4 || st.target > 0.5 {
                set.insert(oid);
            }
        }
        set.into_iter().collect()
    };
    for oid in active_oids {
        let Some(o) = world.objects.get(oid) else { continue };
        let path = world.objects.model_path(o);
        let info = app.db.get(path);
        let y = ObjectStore::origin_y(o, &world.height);
        let (placed_m, placed_y) = placed_matrix(o, &info, &world.height, y);
        let at = [o.x, placed_y, o.z];
        let coll = walk.coll_cache.get(path, &app.db);
        if let Some(split) = walk.door_meshes.get_or_request(o.model, path, &app.db, &mut walk.coll_cache, &app.ctx) {
            if let Some(bkey) = split.body_key {
                if r.has_model(bkey) {
                    let first = (objects.preview_instances.len() / 16) as u32;
                    write_instance(&mut objects.preview_instances, &placed_m, at, neutral);
                    objects.preview_groups.push((bkey, first, 1));
                } else {
                    // Wait for GPU upload of the split body before hiding the static building.
                    app.view3.invalidate();
                    continue;
                }
            }
            for &(di, lkey) in &split.leaf_keys {
                if !r.has_model(lkey) {
                    continue;
                }
                let Some(door) = coll.doors.get(di) else { continue };
                let phase = walk.ctrl.doors.get(&(oid, di)).map_or(0.0, |s| s.phase);
                let (l_axes, l_at) = crate::walk_mode::WalkSession::compose_door_transform(&placed_m, at, door, phase);
                let first = (objects.preview_instances.len() / 16) as u32;
                write_instance(&mut objects.preview_instances, &l_axes, l_at, neutral);
                objects.preview_groups.push((lkey, first, 1));
            }
        }
    }
}

fn draw_view(app: &mut App, ui: &mut egui::Ui, rect: Rect, top: bool) {
    let id = ui.id().with(if top { "top" } else { "persp" });
    let resp = ui.interact(rect, id, Sense::click_and_drag());
    let walking = !top && app.walk.is_some();
    let walk_near = if app.walk.as_ref().is_some_and(|w| w.ctrl.first_person) { 0.04 } else { 0.08 };
    let v = {
        let Some(doc) = &app.doc else { return };
        if top {
            View::top(app.top_center, app.top_mpp, rect)
        } else if walking {
            View::perspective_near(&app.camera, rect, walk_near, 80_000.0)
        } else {
            let g = doc.world.height.sample(app.camera.pos[0], app.camera.pos[2]);
            View::perspective(&app.camera, rect, (app.camera.pos[1] - g).max(0.5))
        }
    };
    let ctx = ui.ctx().clone();
    let typing = ctx.wants_keyboard_input();
    if walking {
        let mut exit_walk = false;
        let scripted = app.autoscript.is_some();
        let sea = app.doc.as_ref().map(|doc| {
            let resolved = dz_core::world_preview::ResolvedMapConfig::of(&doc.world.meta);
            let (_, show_water, sea_waves, _) = frame_map_config(app, &resolved, false);
            dz_core::walk::SeaState {
                enabled: show_water,
                sea: doc.world.meta.sea_level,
                tide: tide(app, &ctx),
                waves: sea_waves,
                time: ctx.input(|i| i.time) as f32,
            }
        }).unwrap_or(dz_core::walk::SeaState { enabled: false, sea: 0.0, tide: 0.0, waves: 0.0, time: 0.0 });
        if let (Some(doc), Some(walk)) = (&app.doc, &mut app.walk) {
            let mut r = app.renderer.lock().unwrap();
            exit_walk = crate::walk_mode::tick_walk(
                walk,
                &ctx,
                &resp,
                &doc.world,
                sea,
                &app.db,
                &mut r,
                &mut app.camera,
                &app.hidden_objects,
                &app.settings.keys,
                scripted,
            );
        }
        if exit_walk {
            app.stop_walk();
        }
    } else {
        camera_input(app, &ctx, &resp, &v, top, typing);
    }
    let walking = !top && app.walk.is_some();
    let walk_near = if app.walk.as_ref().is_some_and(|w| w.ctrl.first_person) { 0.04 } else { 0.08 };
    let v = {
        let Some(doc) = &app.doc else { return };
        if top {
            View::top(app.top_center, app.top_mpp, rect)
        } else if walking {
            View::perspective_near(&app.camera, rect, walk_near, 80_000.0)
        } else {
            let g = doc.world.height.sample(app.camera.pos[0], app.camera.pos[2]);
            View::perspective(&app.camera, rect, (app.camera.pos[1] - g).max(0.5))
        }
    };
    let mut hover = resp.hover_pos().and_then(|m| {
        let d = app.doc.as_ref()?;
        let (o, dir) = v.ray(m);
        pick_terrain(&d.world.height, o, dir, v.ortho)
    });
    if !walking && !app.walk_drop_drag {
        tool_input(app, &ctx, &resp, &v, hover);
    }
    // Re-pick only if an active sculpt stroke may have altered terrain heights under the cursor.
    if app.stroke.is_some() {
        hover = resp.hover_pos().and_then(|m| {
            let d = app.doc.as_ref()?;
            let (o, dir) = v.ray(m);
            pick_terrain(&d.world.height, o, dir, v.ortho)
        });
    }
    if resp.hovered() {
        app.cursor_ground = hover;
    }
    if let Some(h) = hover {
        if resp.hovered() && !walking {
            let d = app.doc.as_ref().unwrap();
            let slope = d.world.height.slope(h[0], h[2]);
            let layer = d.world.mask.sample(h[0], h[2], d.world.meta.size_m()) as usize;
            let name = d.world.layers.get(layer).map(|l| l.name.as_str()).unwrap_or("-");
            app.status = tf("X {0}  Z {1}  height {2} m  slope {3}°  surface {4}", &[&format!("{:.1}", h[0]), &format!("{:.1}", h[2]), &format!("{:.2}", h[1]), &format!("{slope:.1}"), name]);
        }
    }
    // High resolution satellite window around the middle of the top view, or round the camera: not
    // ahead of it, or every turn of the camera would send a new window to the card.
    if let Some(doc) = &app.doc {
        if let Some(s) = doc.world.satellite.as_ref().filter(|s| !s.data.is_empty()) {
            let side = doc.world.meta.size_m();
            let c = if top { app.top_center } else { [app.camera.pos[0], app.camera.pos[2]] };
            let (dx, dz) = (c[0] - app.detail_center[0], c[1] - app.detail_center[1]);
            if dx * dx + dz * dz > (side * 0.03).max(350.0).powi(2) && app.stroke.is_none() {
                app.detail_center = c;
                app.renderer.lock().unwrap().set_detail(s, c[0], c[1], side);
            }
        }
    }
    let mut objects = prepare_objects(app, &v, top);
    // The picture of a saved project has no brush, grid or boxes of what is selected. The frame it
    // is taken of has none either, which is too short to notice.
    let picture = app.view_picture.as_mut().filter(|_| !top).and_then(|p| p.take_frame());
    if picture.is_some() {
        objects.boxes = Default::default();
    } else if walking {
        objects.boxes = Default::default();
        append_walk_objects(app, &mut objects);
    } else {
        append_place_preview(app, &ctx, &v, &resp, hover, &mut objects);
    }
    let Some(doc) = &app.doc else { return };
    let quality = app.settings.terrain_quality;
    let patches = doc.lod.select(&v, quality);
    let ranges = doc.lod.ranges(quality);
    let meta = &doc.world.meta;
    let resolved = dz_core::world_preview::ResolvedMapConfig::of(meta);
    let (surface_range, show_water, sea_waves, map_config) = frame_map_config(app, &resolved, top);
    let land_grid = if top && app.settings.top_config_grid {
        resolved.grid_step_for_mpp(v.mpp)
    } else if app.show_land_grid {
        meta.land_cell()
    } else {
        0.0
    };
    let hole_grid = if !walking && app.mode == Mode::Landscape && app.hole_tool && app.hole_show_grid {
        doc.world.height.cell
    } else {
        0.0
    };
    let frame = Frame {
        view: v,
        viewport_key: top as u8,
        patches: Arc::new(patches),
        ranges,
        shading: if top { app.shading2 } else { app.shading3 }.drawn(),
        wireframe: !top && app.shading3 == Shading::Wireframe,
        brush: if picture.is_some() || walking || app.walk_drop_drag { None } else { brush_of(app, hover) },
        grid: if picture.is_some() { [0.0; 4] } else { [land_grid, if app.show_tile_grid { meta.tile_step() } else { 0.0 }, if app.show_contours { app.contour_interval } else { 0.0 }, hole_grid] },
        sea: meta.sea_level,
        height_range: doc.height_range,
        objects,
        show_water,
        surface_range,
        parallax: app.settings.surface_parallax.max(0.0) / 100.0,
        blend_sharp: app.settings.surface_blend.clamp(0.0, 1.0), game: app.settings.game_surfaces, pixels: app.settings.surface_pixels,
        sea_waves,
        tide: tide(app, &ctx),
        world: meta.size_m(),
        tile: 10.0 / meta.land_cell(),
        lighting: frame_lighting(app),
        time: ctx.input(|i| i.time) as f32,
        dt: ctx.input(|i| i.unstable_dt).clamp(0.001, 0.25),
        shadows: (!top && app.show_shadows && app.settings.lighting.elevation > 1.0).then(|| {
            sun_cascades(&v, app.settings.lighting.sun_direction(), app.settings.lighting.shadow_range, app.settings.shadow_map)
        }),
        ao: if top || (if top { app.shading2 } else { app.shading3 }).drawn() != Shading::Lit { 0 } else { app.settings.ambient_occlusion },
        smoothing: app.settings.edge_smoothing,
        bloom: !top && app.settings.bloom,
        godrays: !top && app.settings.godrays,
        auto_exposure: !top && app.settings.auto_exposure,
        project_roads: app.settings.project_roads,
        map_config,
        loot_heat: app.mode == Mode::Mission && app.mission.dist_overlay && app.mission.dist_heatmap && app.mission.dist_report.is_some(),
        picture,
    };
    // The sea moves on its own, also when nothing else makes the window redraw.
    if !top && show_water && (sea_waves > 0.0 || app.settings.tide_cycle) && doc.height_range[0] < meta.sea_level + resolved.max_tide + sea_waves {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
    }
    ui.painter_at(rect).add(render::callback(app.renderer.clone(), frame));
    refresh_tile_debug(app, hover);
    if walking {
        let mut exit_walk = false;
        if let Some(walk) = &mut app.walk {
            exit_walk = crate::walk_mode::draw_walk_hud(walk, ui, &v, &app.settings.keys);
        }
        if exit_walk {
            app.stop_walk();
        }
        return;
    }
    draw_overlays(app, ui, &v, &resp, hover);
    fence_openings(app, &ui.painter_at(rect), &v, &ctx, &resp);
    // Drag-to-spawn character drop preview from the Walk toolbar button.
    if app.walk_drop_drag {
        let pointer = ctx.pointer_latest_pos();
        let over = pointer.is_some_and(|p| rect.contains(p));
        let painter = ui.painter_at(rect);
        painter.rect_stroke(
            rect.shrink(1.0),
            0.0,
            Stroke::new(if over { 3.0_f32 } else { 1.5 }, if over { theme::pal().accent } else { crate::palette::tint(theme::pal().accent, 150) }),
            egui::StrokeKind::Inside,
        );
        let drop_pos = pointer.filter(|_| over).and_then(|m| {
            let d = app.doc.as_ref()?;
            let (o, dir) = v.ray(m);
            let ground = pick_terrain(&d.world.height, o, dir, v.ortho);
            let reach = ground.map(|p| dot(sub(p, o), dir)).unwrap_or(2000.0);
            let none = std::collections::BTreeSet::new();
            let hit = raycast_objects(app, o, dir, reach, &none)
                .map(|(_, p)| p)
                .or(ground)?;
            Some([hit[0], hit[1].max(d.world.meta.sea_level), hit[2]])
        });
        if let Some(at) = drop_pos {
            crate::walk_mode::draw_drop_preview(ui, &v, at);
            if !ctx.input(|i| i.pointer.primary_down()) {
                app.walk_drop_drag = false;
                app.start_walk_at(at, app.camera.yaw);
            }
        }
        ctx.request_repaint();
    }
    if egui::DragAndDrop::has_any_payload(&ctx) {
        let painter = ui.painter_at(rect);
        let over = resp.contains_pointer();
        painter.rect_stroke(rect.shrink(1.0), 0.0, Stroke::new(if over { 3.0_f32 } else { 1.5 }, if over { theme::pal().accent } else { crate::palette::tint(theme::pal().accent, 150) }), egui::StrokeKind::Inside);
        let at = ctx.pointer_latest_pos().filter(|_| over).and_then(|m| {
            let ground = if resp.hover_pos() == Some(m) {
                hover
            } else {
                let d = app.doc.as_ref()?;
                let (o, dir) = v.ray(m);
                pick_terrain(&d.world.height, o, dir, v.ortho)
            };
            place_target(app, &v, m, ground).0
        });
        if let Some(at) = at {
            crate::asset_browser::drop_preview(app, &painter, &v, at);
            drop_target_hint(app, &painter, &v, ctx.pointer_latest_pos().unwrap_or_default(), at);
        }
        ctx.request_repaint();
    }
    let hud_rect = hud_rect_for(app, &ctx, rect);
    let clean_view = app.fullscreen && app.fullscreen_clean;
    if !clean_view && hud_rect.width() > 60.0 && hud_rect.height() > 40.0 {
        view_header(app, ui, hud_rect, top);
    }
    // How far a turn has gone, and its step while it goes by steps.
    if let (Some(d), Some(m)) = (app.drag.as_ref().filter(|d| d.started && d.handle == Handle::Spin), ctx.pointer_latest_pos()) {
        if let Some((id, b)) = d.before.first() {
            let now = app.doc.as_ref().and_then(|doc| doc.world.objects.get(*id)).map_or(b.yaw, |o| o.yaw);
            let turned = ((now - b.yaw + 540.0).rem_euclid(360.0)) - 180.0;
            let mut text = if d.stepped { tf("{0}°  ·  step {1}° (wheel)", &[&format!("{turned:.1}"), &format!("{}", app.settings.angle_step)]) } else { format!("{turned:.1}°") };
            if d.spin_axis != (1, false) {
                let name = ["X", "Y", "Z"][d.spin_axis.0 as usize];
                let seen = d.virt.map_or(m, |v| v.0);
                let mut deg = (seen - d.start).x * 0.5;
                if d.stepped { deg = (deg / app.settings.angle_step.max(0.1)).round() * app.settings.angle_step.max(0.1); }
                let about = if d.spin_axis.1 { tf("about the object's {0}", &[name]) } else { tf("about {0}", &[name]) };
                text = format!("{deg:.1}°  {about}");
            } else if app.whole.is_none() {
                text += &format!("   {}", t("X Y Z: other axis"));
            }
            ui.painter_at(rect).text(m + vec2(16.0, -16.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(13.0), Color32::WHITE);
        }
    }
    // Interactive Base Point markers (`Shift+B`).
    draw_snap_base_pick_overlay(app, &ui.painter_at(rect), &v);
    // Tab cycles through competing snap candidates while dragging, placing, or base-point moving.
    if !typing && (app.drag.is_some() || app.mode == Mode::Place || app.snap_base_pick.is_some()) && app.snap_session.candidate_count() > 1 {
        if ctx.input(|i| i.key_pressed(Key::Tab)) {
            app.snap_session.cycle_next();
            ctx.request_repaint();
        }
    }
    // 3D snap markers, face highlight, connection line and HUD badge while a snap holds.
    if let Some((cand, pass)) = app.snap_hit {
        if pass + 1 >= ctx.cumulative_pass_nr() {
            draw_snap_overlay(&ui.painter_at(rect), &v, &cand, app.snap_session.active_index(), app.snap_session.candidate_count());
        } else {
            app.snap_hit = None;
        }
    }
    // The turn of the object about to be placed, while Shift and a drag turn it.
    if app.mode != Mode::Place || app.place.brush || app.place.eraser.on {
        app.place_turn = None;
        app.place_slow = None;
    }
    // A small mark at the cursor while the object follows it slowly.
    if let (Some(_), Some(m)) = (app.place_slow.filter(|_| app.place_turn.is_none()), ctx.pointer_latest_pos()) {
        ui.painter_at(rect).circle_stroke(m, 4.0, Stroke::new(1.0_f32, Color32::from_white_alpha(140)));
    }
    // Shown under the ghost, which stays put while the cursor moves away from it.
    if let Some(m) = app.place_turn.map(|t| t.at).filter(|at| rect.contains(*at)) {
        let k = &app.settings.keys;
        let text = tf("Turn {0}°  ·  {1}: slowly  ·  {2}: by steps  ·  click: place  ·  Esc: cancel", &[&format!("{:.1}", app.place.yaw), k.hold(Hold::Precise).name(), k.hold(Hold::AngleSnap).name()]);
        ui.painter_at(rect).text(m + vec2(0.0, 28.0), egui::Align2::CENTER_TOP, text, egui::FontId::proportional(13.0), Color32::WHITE);
    }
    if top {
        camera_marker(app, &ui.painter_at(rect), &v);
    } else if app.settings.minimap && !clean_view {
        minimap(app, ui, hud_rect);
    } else if clean_view {
        app.minimap_hover = false;
    }
    let mut open_radial_at: Option<egui::Pos2> = None;
    if resp.secondary_clicked() {
        app.game_pick = None;
        if let Some(m) = ctx.input(|i| i.pointer.interact_pos()) {
            app.context_ground = if resp.hover_pos() == Some(m) {
                hover
            } else {
                app.doc.as_ref().and_then(|d| {
                    let (o, dir) = v.ray(m);
                    pick_terrain(&d.world.height, o, dir, v.ortho)
                })
            };
            let picked = pick_object(app, &v, m);
            // On a map of the game its objects cannot be picked, but can be hidden.
            if picked.is_none() && app.ground_locked() {
                app.game_pick = pick_game_object(app, &v, m);
            }
            if let Some(id) = picked {
                if !app.selection.contains(&id) {
                    app.leave_browser();
                    app.selection.clear();
                    app.selection.insert(id);
                    app.selected_generator = None;
                    app.selected_modifiers.clear();
                    app.whole = None;
                    app.selection_rev += 1;
                }
            }
            if app.settings.radial_context_menu {
                open_radial_at = Some(m);
            }
        }
    }
    let shown_model = app.selected_model();
    let mut reveal = None;
    let mut make_prefab = false;
    let mut make_preset = false;
    let mut make_forest = false;
    let mut replace_variant: Option<String> = None;
    let areas = if app.mode == Mode::Shapes { app.selected_areas() } else { 0 };
    let mut select_inside = None;
    let mut hide_game = None;
    let game_pick = app.game_pick.and_then(|id| {
        let w = &app.doc.as_ref()?.world;
        let o = w.objects.get(id)?;
        Some((id, w.objects.model_path(o).to_string(), w.object_layer(o).is_some_and(|l| l.hidden)))
    });
    if app.settings.radial_context_menu {
        if let Some(at) = open_radial_at {
            let variants = shown_model.as_deref().map(|m| app.db.variants_in(&app.assets, m)).unwrap_or_default();
            let now = ctx.input(|i| i.time);
            let target = app.context_ground.or(hover);
            let (layers, current_layer) = app.doc.as_ref().map_or((Vec::new(), None), |d| {
                let ls: Vec<(u16, String)> = d
                    .world
                    .object_layers
                    .iter()
                    .enumerate()
                    .filter(|(_, l)| !l.deleted)
                    .map(|(i, l)| (i as u16, l.name.clone()))
                    .collect();
                let cur = app.selection.iter().next().and_then(|id| d.world.objects.get(*id)).map(|o| o.layer());
                (ls, cur)
            });
            app.radial_menu.open_at(
                at,
                now,
                crate::radial_menu::RadialContext {
                    selected_model: shown_model.clone(),
                    variants,
                    target_ground: target,
                    game_pick: game_pick.clone(),
                    areas,
                    can_place_model: app.place.model.is_some(),
                    can_paste: app.last_copy.is_some() || !app.selection.is_empty(),
                    ground_locked: app.ground_locked(),
                    layers,
                    current_layer,
                },
            );
        }
        if app.radial_menu.open && rect.contains(app.radial_menu.center) {
            if let Some(act) = crate::radial_menu::show(&ctx, rect, &mut app.radial_menu, &mut app.thumbs, app.settings.radial_menu_scale) {
                use crate::radial_menu::RadialAction as A;
                match act {
                    A::ReplaceVariant(path) => {
                        let is_nolc_upgrade = shown_model
                            .as_deref()
                            .and_then(|m| app.db.free_variant(m))
                            .is_some_and(|free| free.eq_ignore_ascii_case(&path));
                        if is_nolc_upgrade {
                            app.use_free_variants();
                        } else {
                            replace_variant = Some(path);
                        }
                    }
                    A::ReplaceRandomVariant(mut pool) => {
                        if !pool.is_empty() {
                            if app.selection.len() <= 1 {
                                app.row_seed = app.row_seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                                let idx = (app.row_seed >> 33) as usize % pool.len();
                                replace_variant = Some(pool.swap_remove(idx));
                            } else {
                                if let Some(cur) = &shown_model {
                                    pool.push(cur.clone());
                                }
                                app.replace_selection(&pool);
                            }
                        }
                    }
                    A::CreatePrefab => make_prefab = true,
                    A::CreatePreset => make_preset = true,
                    A::CreateForestPreset => make_forest = true,
                    A::ShowInBrowser(m) => reveal = Some(m),
                    A::PickModel(m) => {
                        app.place.model = Some(m);
                        app.mode = Mode::Place;
                    }
                    A::SelectSameModel(m) => app.select_same_model(&m),
                    A::AlignToGround => app.align_selection_to_ground(),
                    A::Duplicate => app.duplicate_selection(),
                    A::ResetTiltAndScale => app.reset_selection_tilt_and_scale(),
                    A::MoveToLayer(id) => app.layer_action(crate::app::LayerAction::MoveSelection(id)),
                    A::DeleteSelection => app.delete_selection(),
                    A::LevelGroundUnder => {
                        let f = app.place.pad_falloff;
                        app.add_pads_for_selection(f);
                    }
                    A::PaintSurfaceUnder => crate::maskmods::stamp_under_selection(app),
                    A::SetPlayerStart(h) => {
                        if let Some(d) = app.doc.as_mut() {
                            d.world.meta.spawn = [h[0], h[2]];
                            d.history.revision += 1;
                        }
                    }
                    A::PlaceSelectedModel(h) => {
                        if let Some(m) = app.place.model.clone() {
                            place_model(app, &m, h[0], h[2]);
                        }
                    }
                    A::PasteHere(h) => {
                        app.cursor_ground = Some(h);
                        app.paste_at_cursor(app.last_copy.is_some());
                    }
                    A::MoveCamera(h) => {
                        app.camera.pos = [h[0], h[1] + 25.0, h[2]];
                        app.top_center = [h[0], h[2]];
                    }
                    A::HideGameObject(id, hide) => hide_game = Some((id, hide)),
                    A::SelectInside(add) => select_inside = Some(add),
                }
            }
        }
    } else {
        if app.radial_menu.open {
            app.radial_menu.close();
        }
        resp.context_menu(|ui| { ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
            if let Some((id, model, hidden)) = &game_pick {
                ui.label(egui::RichText::new(model.rsplit('\\').next().unwrap_or(model)).weak()).on_hover_text(model.as_str());
                let (icon, label, tip) = if *hidden {
                    (crate::icons::EYE, t("Show on the server again"), t("The server leaves this object of the game where it is again."))
                } else {
                    (crate::icons::EYE_SLASH, t("Hide on the server"), t("The server hides this object of the game, with the DayZ Editor Loader (Build > Server objects). It goes to the layer of hidden objects of the game."))
                };
                if ui.button(crate::icons::with(icon, &label)).on_hover_text(tip).clicked() {
                    hide_game = Some((*id, !*hidden));
                    ui.close_menu();
                }
                ui.separator();
            }
            if areas > 0 {
                if ui.button(crate::icons::with(crate::icons::SELECTION_ALL, &t("Select objects inside"))).on_hover_text(t("Selects the objects inside the selected areas and opens the Select tool. Hold Shift to add them to what is already selected.")).clicked() {
                    select_inside = Some(ui.input(|i| i.modifiers.shift));
                    ui.close_menu();
                }
                ui.separator();
            }
            if let Some(m) = &shown_model {
                if ui.button(crate::icons::with(crate::icons::PACKAGE, &t("Create prefab from the selection"))).clicked() {
                    make_prefab = true;
                    ui.close_menu();
                }
                if ui.button(crate::icons::with(crate::icons::SQUARES_FOUR, &t("Create preset from the selection"))).clicked() {
                    make_preset = true;
                    ui.close_menu();
                }
                if ui.button(crate::icons::with(crate::icons::TREE_EVERGREEN, &t("Create forest preset from the selection"))).clicked() {
                    make_forest = true;
                    ui.close_menu();
                }
                if ui.button(crate::icons::with(crate::icons::FOLDER_OPEN, &t("Show in asset browser"))).on_hover_text(m.as_str()).clicked() {
                    reveal = Some(m.clone());
                    ui.close_menu();
                }
                ui.separator();
            }
            let target = app.context_ground.or(hover);
            if ui.button(t("Set player start here")).clicked() {
                if let (Some(h), Some(d)) = (target, app.doc.as_mut()) {
                    d.world.meta.spawn = [h[0], h[2]];
                    d.history.revision += 1;
                }
                ui.close_menu();
            }
            if ui.button(t("Place selected model here")).clicked() {
                if let (Some(h), Some(m)) = (target, app.place.model.clone()) {
                    place_model(app, &m, h[0], h[2]);
                }
                ui.close_menu();
            }
            if ui.button(t("Move camera here")).clicked() {
                if let Some(h) = target {
                    app.camera.pos = [h[0], h[1] + 25.0, h[2]];
                    app.top_center = [h[0], h[2]];
                }
                ui.close_menu();
            }
        });
    }
    if let Some(path) = replace_variant {
        app.replace_selection(&[path]);
    }
    if let Some(m) = reveal {
        app.show_in_browser(&m);
    }
    if let Some((id, hide)) = hide_game {
        app.hide_game_objects(&[id], hide);
    }
    if make_prefab {
        app.create_prefab();
    }
    if make_preset {
        app.create_preset();
    }
    if make_forest {
        app.create_forest_preset();
    }
    if let Some(add) = select_inside {
        app.select_inside_shapes(add);
    }
}

/// The brush of the current tool, if it has one.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ActiveBrush {
    Sculpt,
    Paint,
    Holes,
    Objects,
    Forest,
    Clone,
    Uplift,
    /// The object eraser of the Place tab.
    Eraser,
    /// The selection brush of the Select tab.
    Select,
}

pub fn active_brush(app: &App) -> Option<ActiveBrush> {
    match app.mode {
        Mode::Landscape if app.hole_tool || app.ground_locked() => Some(ActiveBrush::Holes),
        Mode::Landscape => Some(ActiveBrush::Sculpt),
        Mode::Place if app.place.eraser.on => Some(ActiveBrush::Eraser),
        Mode::Paint => Some(ActiveBrush::Paint),
        Mode::Select if app.settings.select_brush => Some(ActiveBrush::Select),
        Mode::Place if app.place.brush => Some(ActiveBrush::Objects),
        Mode::Forest => Some(ActiveBrush::Forest),
        Mode::Satellite => Some(ActiveBrush::Clone),
        Mode::Generate if crate::library_ui::landform_ui::painted(app).is_some() => Some(ActiveBrush::Uplift),
        _ => None,
    }
}

/// Changes the brush of the current tool: its size and strength by factors, its edge noise by
/// a step. Every brush takes the same keys and wheel.
pub fn adjust_brush(app: &mut App, size: f32, strength: f32, noise: f32) {
    match active_brush(app) {
        Some(ActiveBrush::Sculpt) => {
            app.sculpt.radius = (app.sculpt.radius * size).clamp(2.0, 3000.0);
            app.sculpt.strength = (app.sculpt.strength * strength).clamp(0.5, 200.0);
            app.sculpt.noise = (app.sculpt.noise + noise).clamp(0.0, 1.0);
        }
        Some(ActiveBrush::Paint) => {
            app.paint.radius = (app.paint.radius * size).clamp(0.5, 2000.0);
            app.paint.scatter = (app.paint.scatter + noise).clamp(0.0, 0.8);
        }
        Some(ActiveBrush::Holes) => app.hole_radius = (app.hole_radius * size).clamp(0.5, 200.0),
        Some(ActiveBrush::Objects) => {
            app.place.brush_radius = (app.place.brush_radius * size).clamp(1.0, 300.0);
            // A stronger brush places objects closer together.
            app.place.brush_spacing = (app.place.brush_spacing / strength).clamp(0.5, 100.0);
        }
        Some(ActiveBrush::Forest) => {
            app.forest_tool.radius = (app.forest_tool.radius * size).clamp(1.0, 300.0);
            app.forest_tool.spacing = (app.forest_tool.spacing / strength).clamp(0.5, 100.0);
        }
        Some(ActiveBrush::Clone) => {
            app.sat.radius = (app.sat.radius * size).clamp(0.5, 500.0);
            app.sat.opacity = (app.sat.opacity * strength).clamp(0.02, 1.0);
            app.sat.hardness = (app.sat.hardness - noise).clamp(0.0, 1.0);
        }
        Some(ActiveBrush::Uplift) => {
            let b = &mut app.landform.brush;
            b.radius = (b.radius * size).clamp(20.0, 5000.0);
            b.strength = (b.strength * strength).clamp(0.05, 1.0);
            b.softness = (b.softness - noise).clamp(0.0, 1.0);
        }
        Some(ActiveBrush::Eraser) => {
            let e = &mut app.place.eraser;
            e.radius = (e.radius * size).clamp(0.5, 500.0);
            e.share = (e.share * strength).clamp(0.02, 1.0);
        }
        Some(ActiveBrush::Select) => {
            app.settings.select_brush_radius = (app.settings.select_brush_radius * size).clamp(0.5, 500.0);
        }
        None => {}
    }
}

/// True when the wheel belongs to the brush, because one of its wheel modifiers is held.
pub fn brush_wheel(app: &App, m: egui::Modifiers) -> bool {
    let k = &app.settings.keys;
    active_brush(app).is_some() && [Hold::WheelSize, Hold::WheelStrength, Hold::WheelNoise].iter().any(|h| k.held(*h, m))
}

/// The keys that work with a project open and in the start window.
fn program_shortcuts(app: &mut App, k: &dyn Fn(Action) -> bool) {
    if k(Action::Open) { app.pick_and_open(); }
    if k(Action::NewProject) { app.dialog = crate::panels::new_project_dialog(&app.settings); }
    if k(Action::Settings) { app.dialog = crate::app::Dialog::Settings; }
    if k(Action::Shortcuts) { app.dialog = crate::app::Dialog::Shortcuts; }
    if k(Action::Commands) { crate::commands::open(app, ""); }
}

/// The keys of the start window, where no project is open.
pub fn start_shortcuts(app: &mut App, ctx: &egui::Context) {
    crate::panels::HINTS.store(app.settings.show_hints, std::sync::atomic::Ordering::Relaxed);
    app.modifiers_now = ctx.input(|i| i.modifiers);
    app.view_hovered = false;
    if ctx.wants_keyboard_input() || app.key_capture.is_some() {
        return;
    }
    let (asked, keys) = (app.asked_action.take(), app.settings.keys.clone());
    program_shortcuts(app, &|a| asked == Some(a) || keys.pressed(ctx, a));
}

fn shortcuts(app: &mut App, ctx: &egui::Context) {
    crate::drawing::keep_up(app);
    // Experimental features turned off take their tools with them.
    if !app.mode_enabled(app.mode) { app.mode = Mode::Select; }
    if app.mode == Mode::Landscape && app.ground_locked() { app.hole_tool = true; }
    if !app.settings.experimental { app.mission.open = false; }
    crate::panels::HINTS.store(app.settings.show_hints, std::sync::atomic::Ordering::Relaxed);
    if ctx.wants_keyboard_input() || app.key_capture.is_some() || app.team.merging() || app.walk.is_some() {
        return;
    }
    let looking = ctx.input(|i| i.pointer.secondary_down());
    // A generated road has no objects; it stays picked while the Select tool is in use.
    let net_road = app.mode == Mode::Select && matches!(app.whole, Some(SelectedWhole::NetRoad(_)));
    if app.selection.is_empty() && !net_road { app.whole = None; }
    if let Some(d) = &app.doc {
        if app.holes_seen != d.world.holes_rev {
            app.holes_seen = d.world.holes_rev;
            app.renderer.lock().unwrap().set_holes(&d.world);
        }
    }
    let keys = app.settings.keys.clone();
    // An action chosen in the list of all commands runs as if its key was pressed.
    let asked = app.asked_action.take();
    let k = |a: Action| asked == Some(a) || keys.pressed(ctx, a);
    // These work everywhere, also while flying.
    line_angle_step_input(app, ctx);
    if k(Action::Undo) && !app.loot_proto.open { app.undo(); }
    if k(Action::Redo) && !app.loot_proto.open { app.redo(); }
    if k(Action::Save) { app.request_save(None, false); }
    if k(Action::SaveAs) { app.save_as(); }
    program_shortcuts(app, &k);
    if k(Action::Build) && app.doc.is_some() && app.task.is_none() { app.build(false); }
    if k(Action::Play) && app.doc.is_some() && app.task.is_none() { app.build(true); }
    if k(Action::WalkMode) && app.doc.is_some() { app.start_walk_near_camera(); }
    if k(Action::WalkQuickPreview) && app.doc.is_some() { app.start_walk_at_player_start(); }
    if k(Action::GoTo) && app.doc.is_some() { crate::goto::open(app); }
    if k(Action::FindObjects) && app.doc.is_some() { crate::find_ui::open(app, None); }
    if k(Action::SearchAssets) {
        app.bottom = crate::app::BottomTab::Content;
        app.focus_search = true;
    }
    if looking {
        // The fly keys are read by the camera.
        return;
    }
    if k(Action::Duplicate) { app.duplicate_selection(); }
    if matches!(app.mode, Mode::Select | Mode::Place) {
        if k(Action::JoinNeighbour) { app.join_selection_to_neighbour(); }
        if k(Action::CopyAhead) { app.copy_selection_along(true); }
        if k(Action::CopyBehind) { app.copy_selection_along(false); }
        if k(Action::DropOnSurface) { drop_selection_on_surface(app); }
    }
    if k(Action::HideSelected) { app.hide_selection(); }
    if k(Action::ShowHidden) { app.show_hidden_objects(); }
    if k(Action::IsolateSelection) { app.isolate_selection(); }
    app.remember_selection();
    if matches!(app.mode, Mode::Select | Mode::Place) && app.view_hovered_last {
        if k(Action::PasteHere) { app.paste_at_cursor(false); }
        if k(Action::PasteLast) { app.paste_at_cursor(true); }
    }
    // The road tool deletes the selected point of a route itself, and the shape tools their own.
    let route_point = app.mode == Mode::Lines && app.line.action == LineAction::Edit && app.line.selected_point.is_some();
    if !matches!(app.mode, Mode::Shapes | Mode::KeyPoints | Mode::Mission) && !route_point && k(Action::Delete) {
        if !app.selection.is_empty() || !app.selected_modifiers.is_empty() || app.whole.is_some() {
            app.delete_selection();
        } else if !app.shape.selection.is_empty() {
            app.delete_shape_part();
        }
    }
    if k(Action::Focus) { focus_selection(app); }
    if k(Action::ToggleHints) {
        app.settings.show_hints = !app.settings.show_hints;
        app.settings.save();
    }
    let laying = app.line.action == LineAction::Road && app.line.draw == RoadDraw::Parts;
    let changing = app.line.action == LineAction::Edit && app.road_parts.target.is_some_and(|t| app.line.selected_route == Some(t.0));
    if app.mode == Mode::Lines && (laying || changing) {
        if k(Action::RoadPieceAdd) { crate::road_draw::add_piece(app); }
        if k(Action::RoadPieceSide) { app.road_parts.left = !app.road_parts.left; }
        for (a, step) in [(Action::RoadPiecePrev, -1), (Action::RoadPieceNext, 1)] {
            if k(a) { crate::road_draw::cycle_piece(app, step); }
        }
    }
    if k(Action::Underground) { app.toggle_underground(); }
    if k(Action::CameraBelow) { app.camera_under = !app.camera_under; }
    if k(Action::ToggleGrass) { app.show_grass = !app.show_grass; }
    if k(Action::ToggleObjects) { app.show_objects = !app.show_objects; }
    if k(Action::ToggleShapes) {
        // Shapes, road lines and the markers of terrain modifiers go together: hidden while any shows, shown when all are off.
        let show = !(app.show_shapes || app.show_lines || app.show_road_markers || app.show_modifier_markers);
        app.show_shapes = show;
        app.show_lines = show;
        app.show_road_markers = show;
        app.show_modifier_markers = show;
    }
    // Only checked in the Select tool, so Esc reaches the other tools (it cancels a line).
    if app.mode == Mode::Select && k(Action::Deselect) {
        app.selection.clear();
        app.selected_modifiers.clear();
        app.selection_rev += 1;
    }
    if k(Action::SelectAll) {
        if app.mode == Mode::Shapes {
            if let Some(d) = &app.doc {
                app.shape.selection = d.world.shape_layers.iter().enumerate().filter(|(_, l)| l.visible).flat_map(|(li, l)| (0..l.shapes.len()).map(move |si| (li, si))).collect();
            }
        } else if let Some(d) = &app.doc {
            app.selection = d.world.objects.iter().filter(|(id, o)| d.world.object_interactive(o) && !app.hidden_objects.contains(id)).map(|(id, _)| id).collect();
            app.selection_rev += 1;
        }
    }
    for (a, m) in [(Action::ModeSelect, Mode::Select), (Action::ModeSculpt, Mode::Landscape), (Action::ModePaint, Mode::Paint), (Action::ModePlace, Mode::Place), (Action::ModeForest, Mode::Forest), (Action::ModeRoads, Mode::Lines), (Action::ModeShapes, Mode::Shapes), (Action::ModeKeyPoints, Mode::KeyPoints), (Action::ModeSatellite, Mode::Satellite), (Action::ModeMission, Mode::Mission)] {
        if k(a) && app.mode_enabled(m) { app.mode = m; }
    }
    for (a, g) in [(Action::GizmoMove, Gizmo::Move), (Action::GizmoRotate, Gizmo::Rotate), (Action::GizmoScale, Gizmo::Scale), (Action::GizmoCopy, Gizmo::Copy)] {
        if k(a) { app.gizmo = g; }
    }
    if k(Action::GizmoSpace) { app.gizmo_local = !app.gizmo_local; }
    if k(Action::ObjectEraser) {
        // The eraser lives in the Place tab: the key goes there with it on, or turns it off.
        let on = !(app.mode == Mode::Place && app.place.eraser.on);
        if app.mode_enabled(Mode::Place) {
            if on { app.mode = Mode::Place; }
            app.place.eraser.on = on;
            app.info(if on { t("Object eraser on") } else { t("Object eraser off") });
        }
    }
    if k(Action::TogglePlaceOnSurface) { app.place.snap_surface = !app.place.snap_surface; }
    if k(Action::ToggleSnapFaces) {
        app.settings.snap_faces = !app.settings.snap_faces;
        app.settings.snap.align_rotation = app.settings.snap_faces;
        app.settings.save();
        app.info(if app.settings.snap_faces { t("Snap by faces") } else { t("Snap by corners") });
    }
    if k(Action::ToggleObjectSnap) {
        app.settings.object_snap = !app.settings.object_snap;
        app.settings.save();
        app.info(if app.settings.object_snap { t("Snap to objects on") } else { t("Snap to objects off") });
    }
    if k(Action::SnapBasePoint) {
        app.start_snap_base_pick();
    }
    for (a, v) in [(Action::View3d, ViewMode::Perspective), (Action::View2d, ViewMode::Top), (Action::ViewSplit, ViewMode::Split)] {
        if k(a) { app.view_mode = v; }
    }
    if k(Action::BrushSmaller) { adjust_brush(app, 0.8, 1.0, 0.0); }
    if k(Action::BrushBigger) { adjust_brush(app, 1.25, 1.0, 0.0); }
    if k(Action::BrushWeaker) { adjust_brush(app, 1.0, 0.8, 0.0); }
    if k(Action::BrushStronger) { adjust_brush(app, 1.0, 1.25, 0.0); }
    // Holding a modifier turns the wheel into a brush control. egui reports Shift+wheel as
    // sideways scrolling and Ctrl+wheel as zoom, so all of them are added up.
    if active_brush(app).is_some() {
        let (scroll, zoom, mods) = ctx.input(|i| (i.smooth_scroll_delta.x + i.smooth_scroll_delta.y, i.zoom_delta(), i.modifiers));
        let delta = if mods.ctrl || mods.command { scroll + (zoom - 1.0) * 400.0 } else { scroll };
        // Only over a view: the wheel over a panel scrolls the panel.
        if delta != 0.0 && app.view_hovered {
            let f = (delta * 0.003).exp();
            let size = if keys.held(Hold::WheelSize, mods) { f } else { 1.0 };
            let strength = if keys.held(Hold::WheelStrength, mods) { f } else { 1.0 };
            let noise = if keys.held(Hold::WheelNoise, mods) { delta * 0.0012 } else { 0.0 };
            if size != 1.0 || strength != 1.0 || noise != 0.0 {
                adjust_brush(app, size, strength, noise);
            }
        }
    }
}

pub fn central(app: &mut App, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    app.modifiers_now = ctx.input(|i| i.modifiers);
    app.view_hovered_last = app.view_hovered;
    if app.task.is_some() {
        if let Some(p) = app.shot_during_task.take() {
            app.pending_shot(p, &ctx);
        }
    }
    app.keep_road_parts_whole();
    shortcuts(app, &ctx);
    app.keep_road_parts_whole();
    // The views of this frame say again whether the pointer is over one of them.
    app.view_hovered = false;
    if app.doc.is_none() {
        return;
    }
    crate::mission_ui::prepare(app, &ctx);
    let rect = ui.available_rect_before_wrap();
    if app.settings.top_follow && app.view_mode == ViewMode::Split {
        app.top_center = [app.camera.pos[0], app.camera.pos[2]];
    }
    match app.view_mode {
        ViewMode::Perspective => draw_view(app, ui, rect, false),
        ViewMode::Top => draw_view(app, ui, rect, true),
        ViewMode::Split => {
            let (first, second) = split_view(app, ui, rect);
            let (persp, top) = if app.settings.split_swapped { (second, first) } else { (first, second) };
            draw_view(app, ui, persp, false);
            draw_view(app, ui, top, true);
        }
    }
    let error = app.renderer.lock().unwrap().error.clone();
    if let Some(e) = error {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, e, egui::FontId::monospace(11.0), theme::pal().error);
    }
}

/// Where the 3D camera stands and what it looks at, drawn on the top view.
fn camera_marker(app: &App, painter: &egui::Painter, v: &View) {
    let Some(doc) = &app.doc else { return };
    let p = app.camera.pos;
    let Some(c) = v.project([p[0], doc.world.height.sample(p[0], p[2]), p[2]]) else { return };
    let f = app.camera.forward();
    let heading = f[0].atan2(f[2]);
    let reach = 70.0;
    let half = app.camera.fov * 0.5 * (v.rect.width() / v.rect.height().max(1.0)).clamp(1.0, 2.0);
    let ray = |a: f32| c + vec2(a.sin(), -a.cos()) * reach;
    let (l, r) = (ray(heading - half), ray(heading + half));
    let col = Color32::from_rgb(255, 210, 60);
    painter.add(egui::Shape::convex_polygon(vec![c, l, r], Color32::from_rgba_unmultiplied(255, 210, 60, 30), Stroke::NONE));
    painter.line_segment([c, l], Stroke::new(1.5_f32, col));
    painter.line_segment([c, r], Stroke::new(1.5_f32, col));
    painter.circle(c, 5.0, col, Stroke::new(1.5_f32, Color32::BLACK));
}

/// A small map of the terrain in the corner of the 3D view, drawn as the top view draws, with
/// the camera in its middle wherever the edge of the map allows. A click or drag takes the
/// camera there; the wheel zooms about the camera, the right or middle button drags the map, the buttons zoom or show the whole map,
/// and the grip in the top right corner makes it bigger or smaller.
fn minimap(app: &mut App, ui: &mut egui::Ui, view: Rect) {
    let most = (view.width() - 80.0).min(view.height() - 60.0);
    if most < 100.0 {
        app.minimap_hover = false;
        return;
    }
    let side = app.settings.minimap_size.clamp(100.0, most);
    let rect = Rect::from_min_size(pos2(view.left() + 10.0, view.bottom() - side - 10.0), vec2(side, side));
    let Some(doc) = &app.doc else { return };
    let size = doc.world.meta.size_m();
    let cam = app.camera.pos;
    let ground_here = doc.world.height.sample(cam[0], cam[2]);
    let r = ui.interact(rect, ui.id().with("minimap"), Sense::click_and_drag());
    app.minimap_hover = r.hovered() || r.dragged();
    // Zoom by the wheel, keeping the point under the pointer where it is.
    let zoom_at = |app: &mut App, factor: f32, at: Option<Pos2>| {
        let span = size / app.minimap_zoom;
        let c = app.minimap_center;
        let p = at.map(|m| [c[0] - span * 0.5 + (m.x - rect.left()) / rect.width() * span, c[1] + span * 0.5 - (m.y - rect.top()) / rect.height() * span]).unwrap_or(c);
        let zoom = (app.minimap_zoom * factor).clamp(1.0, 256.0);
        let k = app.minimap_zoom / zoom;
        app.minimap_zoom = zoom;
        app.minimap_center = [p[0] + (c[0] - p[0]) * k, p[1] + (c[1] - p[1]) * k];
    };
    if app.minimap_center[0].is_nan() {
        app.minimap_center = [size * 0.5, size * 0.5];
    }
    // The wheel zooms about the camera, which the map keeps in its middle.
    if r.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y + i.smooth_scroll_delta.x);
        if scroll != 0.0 {
            let at = if app.minimap_panned { r.hover_pos() } else { None };
            zoom_at(app, (scroll * 0.004).exp(), at);
        }
    }
    let span = size / app.minimap_zoom;
    let half = span * 0.5;
    let inside = |c: [f32; 2]| [c[0].clamp(half, size - half), c[1].clamp(half, size - half)];
    if r.dragged_by(egui::PointerButton::Secondary) || r.dragged_by(egui::PointerButton::Middle) {
        // Moved by hand, the map stays where it is put until the camera moves again.
        let d = r.drag_delta();
        app.minimap_center[0] -= d.x / rect.width() * span;
        app.minimap_center[1] += d.y / rect.height() * span;
        app.minimap_panned = true;
    } else {
        if app.minimap_camera != cam {
            app.minimap_panned = false;
        }
        if !app.minimap_panned {
            // The camera in the middle, or as near it as the edge of the map allows; the map
            // glides there rather than jumping, the faster the further it is.
            let target = inside([cam[0], cam[2]]);
            let c = inside(app.minimap_center);
            let dt = ui.input(|i| i.stable_dt).clamp(0.0, 0.1);
            let k = 1.0 - (-dt * 9.0).exp();
            let next = [c[0] + (target[0] - c[0]) * k, c[1] + (target[1] - c[1]) * k];
            let left = (target[0] - next[0]).hypot(target[1] - next[1]);
            // Close enough to be on the spot: settle, so the map stops asking for frames.
            app.minimap_center = if left < span * 0.0005 { target } else { next };
            if left >= span * 0.0005 {
                ui.ctx().request_repaint();
            }
        }
    }
    app.minimap_camera = cam;
    app.minimap_center = inside(app.minimap_center);
    let (x0, z1) = (app.minimap_center[0] - half, app.minimap_center[1] + half);

    // The terrain, its surfaces and the objects, as the top view shows them.
    let painter = ui.painter_at(view);
    painter.rect_filled(rect.expand(2.0), 3.0, Color32::from_black_alpha(160));
    let v = View::top(app.minimap_center, span / side, rect);
    let objects = prepare_objects_for(app, &v, true, 2);
    let ctx = ui.ctx().clone();
    if let Some(doc) = &app.doc {
        let quality = app.settings.terrain_quality;
        let meta = &doc.world.meta;
        let resolved = dz_core::world_preview::ResolvedMapConfig::of(meta);
        let (surface_range, show_water, sea_waves, map_config) = frame_map_config(app, &resolved, true);
        let frame = Frame {
            view: v,
            viewport_key: 2,
            patches: Arc::new(doc.lod.select(&v, quality)),
            ranges: doc.lod.ranges(quality),
            shading: app.shading2.drawn(),
            wireframe: false,
            brush: None,
            grid: [0.0; 4],
            sea: meta.sea_level,
            height_range: doc.height_range,
            objects,
            show_water,
            surface_range,
            parallax: 0.0,
            blend_sharp: app.settings.surface_blend.clamp(0.0, 1.0), game: app.settings.game_surfaces, pixels: app.settings.surface_pixels,
            sea_waves,
            tide: tide(app, &ctx),
            world: meta.size_m(),
            tile: 10.0 / meta.land_cell(),
            lighting: frame_lighting(app),
            time: ctx.input(|i| i.time) as f32,
            dt: ctx.input(|i| i.unstable_dt).clamp(0.001, 0.25),
            shadows: None,
            ao: 0,
            smoothing: app.settings.edge_smoothing,
            bloom: false,
            godrays: false,
            auto_exposure: false,
            project_roads: app.settings.project_roads,
            map_config,
            loot_heat: app.mode == Mode::Mission && app.mission.dist_overlay && app.mission.dist_heatmap && app.mission.dist_report.is_some(),
            picture: None,
        };
        ui.painter_at(rect).add(render::callback(app.renderer.clone(), frame));
    }

    let to_map = |x: f32, z: f32| pos2(rect.left() + (x - x0) / span * rect.width(), rect.top() + (z1 - z) / span * rect.height());
    let clip = painter.with_clip_rect(rect);
    let c = to_map(cam[0], cam[2]);
    let f = app.camera.forward();
    let heading = f[0].atan2(f[2]);
    let fov = app.camera.fov * 0.5;
    let reach = side * 0.18;
    let ray = |a: f32| c + vec2(a.sin(), -a.cos()) * reach;
    let col = Color32::from_rgb(255, 210, 60);
    clip.add(egui::Shape::convex_polygon(vec![c, ray(heading - fov), ray(heading + fov)], Color32::from_rgba_unmultiplied(255, 210, 60, 50), Stroke::new(1.0_f32, col)));
    clip.circle(c, 3.5, col, Stroke::new(1.0_f32, Color32::BLACK));
    painter.rect_stroke(rect, 3.0, Stroke::new(1.0_f32, Color32::from_gray(120)), egui::StrokeKind::Outside);
    if app.minimap_zoom > 1.01 {
        let text = if span >= 1000.0 { format!("{:.1} km", span / 1000.0) } else { format!("{span:.0} m") };
        painter.text(rect.left_bottom() + vec2(4.0, -3.0), egui::Align2::LEFT_BOTTOM, text, egui::FontId::proportional(10.0), Color32::WHITE);
    }

    // The grip in the top right corner: dragged up and right the map grows.
    let grip = Rect::from_min_size(pos2(rect.right() - 14.0, rect.top()), vec2(14.0, 14.0));
    let gr = ui.interact(grip, ui.id().with("minimap_grip"), Sense::drag()).on_hover_text(t("Drag to make the minimap bigger or smaller."));
    if gr.hovered() || gr.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeNeSw);
    }
    if gr.dragged() {
        let d = gr.drag_delta();
        app.settings.minimap_size = (app.settings.minimap_size + (d.x - d.y) * 0.5 * 2.0_f32.sqrt()).clamp(100.0, most);
    }
    if gr.drag_stopped() {
        app.settings.save();
    }
    let lit = gr.hovered() || gr.dragged();
    let gc = if lit { theme::pal().accent } else { Color32::from_gray(200) };
    for k in 0..3 {
        let o = 3.0 + k as f32 * 4.0;
        painter.line_segment([pos2(grip.right() - o, grip.top() + 1.0), pos2(grip.right() - 1.0, grip.top() + o)], Stroke::new(1.2_f32, gc));
    }
    app.minimap_hover |= lit;

    // Zoom buttons down the right side, over the map.
    let mut zoom_by = None;
    let mut reset = false;
    for (k, (label, tip)) in [("+", t("Zoom in")), ("\u{2212}", t("Zoom out")), ("\u{27F2}", t("The whole map"))].into_iter().enumerate() {
        let b = Rect::from_min_size(pos2(rect.right() - 20.0, rect.top() + 18.0 + k as f32 * 20.0), vec2(18.0, 18.0));
        let br = ui.interact(b, ui.id().with(("minimap_button", k)), Sense::click()).on_hover_text(tip);
        painter.rect_filled(b, 3.0, if br.hovered() { theme::pal().accent } else { Color32::from_black_alpha(170) });
        painter.text(b.center(), egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(13.0), Color32::WHITE);
        if br.clicked() {
            match k {
                0 => zoom_by = Some(2.0),
                1 => zoom_by = Some(0.5),
                _ => reset = true,
            }
        }
        app.minimap_hover |= br.hovered();
    }
    if let Some(f) = zoom_by {
        zoom_at(app, f, None);
        return;
    }
    if reset {
        app.minimap_zoom = 1.0;
        app.minimap_center = [size * 0.5, size * 0.5];
        app.minimap_panned = false;
        return;
    }
    if gr.dragged() || gr.hovered() {
        return;
    }
    let r = r.on_hover_text(t("Click or drag to take the camera there; the wheel zooms, the right button moves the map."));
    if (r.clicked() || r.dragged_by(egui::PointerButton::Primary)) && !app.minimap_hover_buttons(rect, r.interact_pointer_pos()) {
        if let Some(m) = r.interact_pointer_pos() {
            let x = (x0 + (m.x - rect.left()) / rect.width() * span).clamp(0.0, size);
            let z = (z1 - (m.y - rect.top()) / rect.height() * span).clamp(0.0, size);
            // The camera keeps its height over the ground.
            let over = cam[1] - ground_here;
            let Some(doc) = &app.doc else { return };
            let ground = doc.world.height.sample(x, z);
            app.camera.pos = [x, ground + over.max(2.0), z];
            app.top_center = [x, z];
        }
    }
}

impl App {
    /// True when the pointer is on the zoom buttons of the minimap rather than on the map.
    fn minimap_hover_buttons(&self, rect: Rect, at: Option<Pos2>) -> bool {
        at.is_some_and(|p| p.x >= rect.right() - 22.0 && p.y <= rect.top() + 80.0)
    }
}

/// The two halves of the split view and the bar between them, which is dragged to share
/// the room out differently and double-clicked to share it evenly.
fn split_view(app: &mut App, ui: &mut egui::Ui, rect: Rect) -> (Rect, Rect) {
    const BAR: f32 = 6.0;
    let stacked = app.settings.split_stacked;
    let ratio = app.settings.split_ratio.clamp(0.15, 0.85);
    let (first, bar, second) = if stacked {
        let at = rect.top() + rect.height() * ratio;
        (Rect::from_min_max(rect.min, pos2(rect.right(), at - BAR * 0.5)), Rect::from_min_max(pos2(rect.left(), at - BAR * 0.5), pos2(rect.right(), at + BAR * 0.5)), Rect::from_min_max(pos2(rect.left(), at + BAR * 0.5), rect.max))
    } else {
        let at = rect.left() + rect.width() * ratio;
        (Rect::from_min_max(rect.min, pos2(at - BAR * 0.5, rect.bottom())), Rect::from_min_max(pos2(at - BAR * 0.5, rect.top()), pos2(at + BAR * 0.5, rect.bottom())), Rect::from_min_max(pos2(at + BAR * 0.5, rect.top()), rect.max))
    };
    let r = ui.interact(bar, ui.id().with("split_bar"), Sense::click_and_drag());
    if r.hovered() || r.dragged() {
        ui.ctx().set_cursor_icon(if stacked { egui::CursorIcon::ResizeVertical } else { egui::CursorIcon::ResizeHorizontal });
    }
    if r.dragged() {
        if let Some(p) = r.interact_pointer_pos() {
            app.settings.split_ratio = if stacked { (p.y - rect.top()) / rect.height().max(1.0) } else { (p.x - rect.left()) / rect.width().max(1.0) }.clamp(0.15, 0.85);
        }
    }
    if r.drag_stopped() {
        app.settings.save();
    }
    if r.double_clicked() {
        app.settings.split_ratio = 0.5;
        app.settings.save();
    }
    let lit = r.hovered() || r.dragged();
    ui.painter().rect_filled(bar, 0.0, if lit { theme::pal().accent } else { theme::pal().gap });
    (first, second)
}

/// Runs the commands of `DZWE_AUTO`, separated by `;`, used for automated checks.
pub fn run_script(app: &mut App, ctx: &egui::Context) {
    // `spin`: the camera turns by so many degrees a frame, for the frames given.
    if let Some(s) = app.autoscript.as_mut().filter(|s| s.spin.0 > 0) {
        s.spin.0 -= 1;
        app.camera.yaw += s.spin.1.to_radians();
        ctx.request_repaint();
        return;
    }
    if app.autoscript.is_none() {
        return;
    }
    ctx.request_repaint();
    if app.task.is_some() || !app.gen_queue.is_empty() {
        return;
    }
    let script = app.autoscript.as_mut().unwrap();
    if script.wait > 0 {
        script.wait -= 1;
        return;
    }
    if script.steps.is_empty() {
        app.autoscript = None;
        return;
    }
    let step = script.steps.remove(0);
    let mut parts = step.trim().splitn(2, ' ');
    let (cmd, arg) = (parts.next().unwrap_or(""), parts.next().unwrap_or("").trim().to_string());
    let nums: Vec<f32> = arg.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    match cmd {
        "wait" => app.autoscript.as_mut().unwrap().wait = arg.parse().unwrap_or(10),
        "walk" => {
            if nums.len() >= 2 {
                let y = app.doc.as_ref().map_or(0.0, |d| d.world.height.sample(nums[0], nums[1]).max(d.world.meta.sea_level));
                let yaw = nums.get(2).copied().unwrap_or(0.0).to_radians();
                app.start_walk_at([nums[0], y, nums[1]], yaw);
            } else {
                app.start_walk_at_player_start();
            }
        }
        "walk_fp" => {
            if let Some(w) = &mut app.walk {
                w.ctrl.first_person = !w.ctrl.first_person;
            }
        }
        "walk_door" => {
            // Position character facing the nearest building door and swing it open for automated UI checks.
            if let (Some(doc), Some(w)) = (&app.doc, &mut app.walk) {
                let mut best: Option<(f32, u32, usize, [f32; 3], [f32; 3])> = None;
                for (oid, o) in doc.world.objects.iter() {
                    let path = doc.world.objects.model_path(o);
                    if !path.contains("house") && !path.contains("building") && !path.contains("barn") {
                        continue;
                    }
                    let d2 = (o.x - w.ctrl.pos[0]).powi(2) + (o.z - w.ctrl.pos[2]).powi(2);
                    if d2 > 60.0 * 60.0 {
                        continue;
                    }
                    let coll = w.coll_cache.get(path, &app.db);
                    if coll.doors.is_empty() {
                        continue;
                    }
                    let info = app.db.get(path);
                    let (axes, at) = dz_core::walk::obj_world_transform(o, &info, &doc.world);
                    let door = &coll.doors[0];
                    let wp = [
                        at[0] + axes[0][0] * door.action_pos[0] + axes[1][0] * door.action_pos[1] + axes[2][0] * door.action_pos[2],
                        at[1] + axes[0][1] * door.action_pos[0] + axes[1][1] * door.action_pos[1] + axes[2][1] * door.action_pos[2],
                        at[2] + axes[0][2] * door.action_pos[0] + axes[1][2] * door.action_pos[1] + axes[2][2] * door.action_pos[2],
                    ];
                    let dist = (wp[0] - w.ctrl.pos[0]).hypot(wp[2] - w.ctrl.pos[2]);
                    if best.is_none_or(|b| dist < b.0) {
                        best = Some((dist, oid, 0, wp, [o.x, at[1], o.z]));
                    }
                }
                if let Some((_, oid, di, dp, bcenter)) = best {
                    // Stand 2.4 m outside the door facing the building door.
                    let dx = dp[0] - bcenter[0];
                    let dz = dp[2] - bcenter[2];
                    let l = dx.hypot(dz).max(0.01);
                    let sx = dp[0] + (dx / l) * 2.4;
                    let sz = dp[2] + (dz / l) * 2.4;
                    let sy = doc.world.height.sample(sx, sz);
                    let yaw = (-dx).atan2(-dz);
                    w.ctrl.pos = [sx, sy, sz];
                    w.ctrl.yaw = yaw;
                    w.ctrl.cam_yaw = yaw;
                    w.ctrl.cam_pitch = -0.05;
                    w.ctrl.doors.insert((oid, di), dz_core::walk::DoorState { phase: 1.0, target: 1.0 });
                }
            }
        }
        "walk_stop" => app.stop_walk(),
        "open" => app.open_project(arg.into()),
        "closeproject" => app.close_project(),
        // A page of the start window: projects, new or news.
        "launcher" => app.launcher.page = match arg.as_str() { "new" => crate::launcher::Page::New, "news" => crate::launcher::Page::News, _ => crate::launcher::Page::Projects },
        // The window takes the size of what it shows, as it does outside scripts.
        "windowfollows" => app.launcher.window.follows = true,
        // Scripts lose unsaved changes without a word; from here on they are asked about.
        "asks" => app.autoscript.as_mut().unwrap().asks = true,
        // The list of all commands with a text typed, or the first command that fits it run.
        "commands" => crate::commands::open(app, &arg),
        "command" => crate::commands::run_first(app, &arg),
        // The window that finds objects, and everything it finds selected.
        "find" => crate::find_ui::open(app, Some(arg)),
        // findroad m: only objects up to m metres from a road.
        "findroad" => app.find.query.ground.road_dist = nums.first().map(|m| [0.0, *m]),
        "findselect" => {
            crate::find_ui::select(app, crate::app::Pick::Replace, None);
            eprintln!("FOUND {}", app.selection.len());
        }
        "importscan" => app.scan_for_import(arg.into()),
        // The project's own surfaces and the layers that get none.
        "surfinfo" => {
            if let Some(d) = &app.doc {
                for s in &d.world.meta.config.surfaces {
                    eprintln!("SURFACE {} files={} base={} replaces={} sounds={} props={} clutter={:?}", s.class(), s.files, s.base, s.replaces, s.sounds, s.props.len(), s.clutter.as_ref().map(|c| c.len()));
                }
                eprintln!("SURFACE missing {:?}", dz_core::import::layers_without_surface(&d.world, &app.settings.tools.work_drive));
            }
        }
        "importgo" => {
            if let crate::app::Dialog::Import(d) = std::mem::replace(&mut app.dialog, crate::app::Dialog::None) {
                app.run_import(d.plan);
            }
        }
        "layers" => {
            if let Some(d) = &app.doc {
                let n = d.world.objects.layer_counts(d.world.object_layers.len());
                for (i, l) in d.world.object_layers.iter().enumerate() {
                    eprintln!("LAYER {i} {:?} objects={} visible={} editable={} export={} deleted={}", l.name, n[i], l.visible, l.editable, l.export, l.deleted);
                }
                eprintln!("LAYERS total={} selection={} active={}", d.world.objects.len(), app.selection.len(), d.world.active_layer);
            }
        }
        "shapes" => {
            if let Some(d) = &app.doc {
                for l in &d.world.shape_layers {
                    eprintln!("SHAPES {:?} visible={} shapes={} points={}", l.name, l.visible, l.shapes.len(), l.shapes.iter().map(|s| s.points.len()).sum::<usize>());
                }
                eprintln!("SHAPES total={} selected={:?} vertices={:?}", d.world.shape_layers.len(), app.shape.selection, app.shape.vertices);
            }
        }
        "shapetool" => {
            app.shape.tool = match arg.as_str() {
                "polygon" => ShapeTool::Polygon,
                "polyline" => ShapeTool::Polyline,
                "point" => ShapeTool::Point,
                _ => ShapeTool::Edit,
            };
        }
        "shapeexport" => app.write_shapes(std::path::Path::new(&arg)),
        "shapeimport" => app.load_shape_files(vec![arg.into()]),
        "grassunder" => app.grass_under_objects = arg == "1",
        "mission" => crate::mission_ui::script(app, &arg),
        "lootproto" => crate::loot_proto_ui::script(app, &arg),
        "layer" => {
            use crate::app::LayerAction as A;
            let mut it = arg.split_whitespace();
            let what = it.next().unwrap_or("");
            let l: u16 = it.next().and_then(|v| v.parse().ok()).unwrap_or(0);
            match what {
                "visible" => app.layer_action(A::Visible(l)),
                "editable" => app.layer_action(A::Editable(l)),
                "solo" => app.layer_action(A::Solo(l)),
                "active" => app.layer_action(A::Active(l)),
                "select" => app.layer_action(A::Select(l)),
                "move" => app.layer_action(A::MoveSelection(l)),
                "editall" => app.layer_action(A::EditAll),
                "showall" => app.layer_action(A::ShowAll),
                "new" => app.layer_action(A::New),
                "delete" => app.layer_action(A::Delete(l)),
                "deleteall" => app.layer_action(A::DeleteWithObjects(l)),
                _ => eprintln!("unknown layer command {what}"),
            }
        }
        "wrp" => app.import_wrp_file(std::path::PathBuf::from(arg)),
        // gameworld chernarusplus: a new project on that world of the game.
        "gameworld" => {
            match crate::panels::game_worlds(app).into_iter().find(|g| g.world.eq_ignore_ascii_case(&arg)) {
                Some(g) => app.open_game_world(g),
                None => eprintln!("no game world {arg}"),
            }
        }
        // `flat [POINTS CELL]`: a flat map, of 1 km unless said otherwise.
        "flat" => {
            let (points, cell) = (nums.first().map_or(256, |n| *n as u32), nums.get(1).copied().unwrap_or(4.0));
            let w = dz_core::world::World::new(dz_core::world::WorldMeta::new("Flat", points, cell), 20.0);
            app.open_world(w, None);
        }
        // `bumpy`: as `flat`, with gentle slopes and bumps, to see how things lie on uneven ground.
        "bumpy" => {
            let mut w = dz_core::world::World::new(dz_core::world::WorldMeta::new("Bumpy", 256, 4.0), 20.0);
            let (cols, cell) = (w.base.cols, w.base.cell);
            for (k, h) in w.base.data.iter_mut().enumerate() {
                let (x, z) = ((k % cols) as f32 * cell, (k / cols) as f32 * cell);
                *h = 20.0 + 0.03 * x + 1.5 * (x / 23.0).sin() * (z / 17.0).cos();
            }
            w.recompose(None);
            app.open_world(w, None);
        }
        "demo" => {
            let mut w = dz_core::world::World::new(dz_core::world::WorldMeta::new("Demo", 2048, 5.0), 60.0);
            let params = gen::TerrainParams { kind: gen::TerrainKind::Island, ..Default::default() };
            app.spawn("demo", move |job| {
                gen::generate_terrain(&mut w.base, &params, job);
                w.recompose(None);
                let rules = gen::default_paint_rules(&w);
                w.mask.data = gen::auto_paint(&w, &rules, 1, None, &Default::default(), job);
                Ok(Box::new(move |a: &mut App| a.open_world(w, None)) as Finish)
            });
        }
        "mode" => {
            app.mode = match arg.as_str() {
                "sculpt" => Mode::Landscape,
                "paint" => Mode::Paint,
                "satellite" => Mode::Satellite,
                "place" => Mode::Place,
                "forest" => Mode::Forest,
                "lines" => Mode::Lines,
                "shapes" => Mode::Shapes,
                "keypoints" => Mode::KeyPoints,
                "mission" => Mode::Mission,
                "gen" => Mode::Generate,
                _ => Mode::Select,
            }
        }
        "view" => {
            app.view_mode = match arg.as_str() {
                "top" => ViewMode::Top,
                "split" => ViewMode::Split,
                _ => ViewMode::Perspective,
            }
        }
        // `terrainsize 1024`: another resolution of the terrain, as in Sculpt.
        "terrainsize" => app.resize_terrain(arg.parse().unwrap_or(1024), true),
        // `terrainlevel -5`: the whole terrain up or down, as in Sculpt.
        "terrainlevel" => app.shift_terrain(arg.parse().unwrap_or(0.0)),
        // `tiledebug 1`: the Paint tool outlines the texture tile under the brush.
        "tiledebug" => app.paint.tile_debug = arg == "1",
        "shadows" => app.show_shadows = arg == "1",
        "shade" => {
            let s = Shading::ALL.into_iter().find(|s| s.name().eq_ignore_ascii_case(&arg)).unwrap_or(Shading::Lit);
            app.shading3 = s;
            app.shading2 = s;
        }
        "cam" if nums.len() >= 5 => {
            let ground = if nums.get(5) == Some(&1.0) { app.doc.as_ref().map(|d| d.world.height.sample(nums[0], nums[2])).unwrap_or(0.0) } else { 0.0 };
            app.camera.pos = [nums[0], nums[1] + ground, nums[2]];
            app.camera.yaw = nums[3].to_radians();
            app.camera.pitch = nums[4].to_radians();
        }
        "top" if nums.len() >= 3 => {
            app.top_center = [nums[0], nums[1]];
            app.top_mpp = nums[2];
        }
        "light" if nums.len() >= 2 => {
            app.settings.lighting.azimuth = nums[0];
            app.settings.lighting.elevation = nums[1];
        }
        // spin n d: turns the camera by d degrees in each of the next n frames.
        "spin" if nums.len() == 2 => app.autoscript.as_mut().unwrap().spin = (nums[0] as u32, nums[1]),
        "smooth" if nums.len() == 1 => app.settings.edge_smoothing = nums[0] as u32,
        "shadowmap" if nums.len() == 1 => app.settings.shadow_map = nums[0] as u32,
        // The share of cloud in the sky, 0 to 1.
        // ao n: ambient occlusion, as in the settings (0 off, 8 low, 12 medium, 20 high).
        "ao" if nums.len() == 1 => app.settings.ambient_occlusion = nums[0] as u32,
        "overcast" if nums.len() == 1 => app.overcast = nums[0],
        "shadowrange" if nums.len() == 1 => app.settings.lighting.shadow_range = nums[0],
        "gamelight" if nums.len() == 1 => app.settings.game_lighting = nums[0] > 0.5,
        "bloom" if nums.len() == 1 => app.settings.bloom = nums[0] > 0.5,
        "godrays" if nums.len() == 1 => app.settings.godrays = nums[0] > 0.5,
        "autoexp" if nums.len() == 1 => app.settings.auto_exposure = nums[0] > 0.5,
        "projroads" if nums.len() == 1 => app.settings.project_roads = nums[0] > 0.5,
        "time" if nums.len() == 1 => {
            app.time_of_day = nums[0].rem_euclid(24.0);
            let (lat, day) = resolved_config(app).map(|r| (r.latitude, r.start_day)).unwrap_or((50.0, 237));
            let shadow_range = app.settings.lighting.shadow_range;
            let exposure = app.settings.lighting.exposure;
            let mut nl = crate::settings::Lighting::at(app.time_of_day, app.overcast, lat, day);
            nl.shadow_range = shadow_range;
            nl.exposure = exposure;
            app.settings.lighting = nl;
        }
        "lang" => app.sync_language(&arg),
        // theme name: dark, light, midnight, olive, windows or custom; accent r g b.
        "theme" => {
            app.settings.theme.choose(&arg, crate::palette::windows_look());
            theme::apply(ctx, app.settings.ui_scale, &app.settings.theme);
        }
        "accent" if nums.len() == 3 => {
            app.settings.theme.accent_from = "own".into();
            app.settings.theme.accent = [nums[0] as u8, nums[1] as u8, nums[2] as u8];
            theme::apply(ctx, app.settings.ui_scale, &app.settings.theme);
        }
        "bottom" => app.bottom = if arg == "output" { crate::app::BottomTab::Output } else if arg == "build" { crate::app::BottomTab::Build } else { crate::app::BottomTab::Content },
        // erode x z seconds [radius]: a hydraulic erosion stroke held there; thermal with "slide".
        "erode" | "slide" if nums.len() >= 3 => {
            let tool = if cmd == "erode" { SculptTool::HydraulicErosion } else { SculptTool::ThermalErosion };
            let brush = Brush { radius: nums.get(3).copied().unwrap_or(300.0), falloff: 0.5, strength: 10.0 };
            let w = &mut app.doc.as_mut().unwrap().world;
            let mut s = SculptStroke::begin(tool, brush, w, nums[0], nums[1]);
            let started = std::time::Instant::now();
            let dabs = (nums[2] * 30.0) as usize;
            let mut area: Option<dz_core::terrain::Rect> = None;
            for _ in 0..dabs {
                if let Some(r) = s.apply(w, nums[0], nums[1], 1.0 / 30.0) { area = Some(area.map_or(r, |a| a.union(r))); }
            }
            eprintln!("ERODE {cmd} dabs={dabs} ms per dab={:.2}", started.elapsed().as_secs_f32() * 1000.0 / dabs.max(1) as f32);
            if let (Some(r), Some(c)) = (area, s.finish()) {
                app.doc.as_mut().unwrap().history.push("sculpt", c);
                app.height_changed(r);
            }
        }
        // brushground {"slope":[0,10]}: the conditions of the surface, satellite and forest brushes.
        "brushground" => match serde_json::from_str::<dz_core::analysis::Conditions>(&arg) {
            Ok(c) => (app.paint.conditions, app.sat.conditions, app.forest_tool.gen.conditions) = (c.clone(), c.clone(), c),
            Err(e) => eprintln!("BRUSHGROUND {e}"),
        },
        // paintstroke layer radius x z [x z ...]: a stroke of the surface brush.
        "paintstroke" if nums.len() >= 4 => {
            (app.mode, app.paint.layer, app.paint.radius) = (Mode::Paint, nums[0] as usize, nums[1]);
            let started = std::time::Instant::now();
            begin_paint_or_sculpt(app, [nums[2], 0.0, nums[3]], false, false);
            let ready = started.elapsed();
            for p in nums[2..].chunks_exact(2) {
                paint_dab(app, p[0], p[1], 1.0 / 30.0);
            }
            finish_strokes(app);
            eprintln!("PAINTSTROKE start={ready:?} all={:?} status={}", started.elapsed(), app.status);
        }
        // sculpttool rain|slide: the erosion brush chosen in the Sculpt tab.
        "sculpttool" => app.sculpt.tool = if arg == "slide" { SculptTool::ThermalErosion } else { SculptTool::HydraulicErosion },
        "sculpt" if nums.len() >= 2 => {
            let brush = Brush { radius: 200.0, falloff: 0.7, strength: 30.0 };
            let w = &mut app.doc.as_mut().unwrap().world;
            let mut s = SculptStroke::begin(SculptTool::Raise, brush, w, nums[0], nums[1]);
            let r = s.apply(w, nums[0], nums[1], 1.0);
            if let (Some(r), Some(c)) = (r, s.finish()) {
                app.doc.as_mut().unwrap().history.push("sculpt", c);
                app.height_changed(r);
            }
        }
        "shot" => {
            app.pending_shot(arg, ctx);
        }
        // satpicked n: the mask from n colours found in the satellite.
        "satpicked" => {
            if let Some(d) = app.doc.as_ref() {
                if let Some(sat) = &d.world.satellite {
                    let n = nums.first().map(|v| *v as usize).unwrap_or(4);
                    let small = sat.resized(320, 320);
                    app.sat.classify = dz_core::satgen::SatClassify::picked(&small, n, &d.world.layers);
                    for p in &app.sat.classify.picked {
                        eprintln!("PICKED {:?} -> {:?}", p.colour, p.surface.map(|i| d.world.layers[i].name.clone()));
                    }
                    app.sat.classify_whole = true;
                    crate::satellite::classify_to_mask(app);
                }
            }
        }
        // osmroads n: builds the first n OpenStreetMap roads of the project, as a new map of a
        // real place does.
        "osmroads" => {
            let n = nums.first().map(|v| *v as usize).unwrap_or(5);
            let r = dz_core::real_terrain::OsmRoads::for_families(&app.road_families);
            let lines = app.doc.as_ref().map(|d| dz_core::real_terrain::osm_road_lines(&d.world.shape_layers, 4.0, 30.0)).unwrap_or_default();
            for (k, line) in lines.into_iter().filter(|(k, _)| r.families[*k].is_some()).take(n) {
                eprintln!("ROAD {} with {} points", r.families[k].clone().unwrap_or_default(), line.len());
                app.route_queue.push_back((r.families[k].clone().unwrap_or_default(), line));
            }
        }
        // The lines of the Output Log, for automatic checks.
        "printlog" => {
            for l in &app.log {
                eprintln!("LOG {} {}", l.level, l.text);
            }
        }
        // realcreate [size preset] [metres per pixel]: what "Download and create" does in the
        // New project window for a real place.
        "realcreate" => {
            let mut dialog = std::mem::replace(&mut app.dialog, crate::app::Dialog::None);
            if let crate::app::Dialog::NewProject(p) = &mut dialog {
                if let Some(s) = nums.first() { p.preset = *s as usize; }
                if let Some(m) = nums.get(1) { p.place.mpp = *m; }
                p.place.roads_on = false;
                crate::real_terrain_ui::create(app, p);
            }
        }
        // The New project window for a real place, optionally at "lat lon [source]".
        "realplace" => {
            app.dialog = crate::panels::real_place_dialog(&app.settings);
            // Scripts make their maps without files, not among the projects of the user.
            if let crate::app::Dialog::NewProject(p) = &mut app.dialog { p.folder.clear(); }
            if let (crate::app::Dialog::NewProject(p), [lat, lon, rest @ ..]) = (&mut app.dialog, &nums[..]) {
                (p.place.lat, p.place.lon) = (*lat as f64, *lon as f64);
                if let Some(s) = rest.first() { p.place.source = *s as usize; }
            }
        }
        // Runs every generator of the project, one after another.
        "rungens" => {
            if let Some(d) = &app.doc {
                app.gen_queue = d.world.generators.iter().map(|g| g.id).collect();
            }
        }
        // The window of its own the view is in.
        "shotview" => {
            app.shot_path_set(arg);
            ctx.send_viewport_cmd_to(egui::ViewportId::from_hash_of("dzwe_view"), egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        // A plain satellite image with a grid, to try the satellite tools on.
        "satnew" => {
            if let Some(d) = app.doc.as_mut() {
                let n = nums.first().map(|v| *v as usize).unwrap_or(2048);
                let mut img = dz_core::terrain::RgbImage::new(n, n, [96, 118, 72]);
                for y in 0..n {
                    for x in 0..n {
                        let o = (y * n + x) * 3;
                        let shade = ((x / 8 + y / 8) % 2) as u8 * 10 + ((x * 31 + y * 17) % 7) as u8;
                        let line = x % 64 == 0 || y % 64 == 0;
                        img.data[o..o + 3].copy_from_slice(&if line { [60, 70, 50] } else { [96 + shade, 118 + shade, 72 + shade] });
                    }
                }
                d.world.satellite = Some(img);
                d.world.sat_image_replaced();
                app.renderer.lock().unwrap().set_satellite(d.world.satellite.as_ref());
                app.detail_center = [f32::MIN, f32::MIN];
            }
        }
        // `prefabmake`: a prefab of the selection; `prefabplace x z`: the last prefab placed there.
        "prefabmake" => { app.create_prefab(); }
        "prefabplace" if nums.len() >= 2 => {
            let id = nums.get(2).map(|v| *v as u64).or_else(|| app.library.prefabs.last().map(|p| p.id));
            if let Some(id) = id {
                let ids = app.place_prefab(id, nums[0], nums[1]);
                eprintln!("PREFAB placed {} objects", ids.len());
            }
        }
        "lassomode" => app.settings.lasso = arg == "1",
        "brushselect" => app.settings.select_brush = arg == "1",
        "eraser" => app.place.eraser.on = arg == "1",
        // `erasergame 1`: on a map of the game the eraser hides the game's objects instead.
        "erasergame" => app.place.eraser.game = arg == "1",
        // `importdayz <file>`: imports a DayZ Editor or Object Spawner file.
        "importdayz" => app.import_dayz_files(vec![std::path::PathBuf::from(arg)]),
        // `layeropen <index>`: lists the objects of an object layer in the Outliner.
        "outlinerfilter" => app.outliner_filter = arg,
        "layeropen" => { if let Some(l) = nums.first() { app.layer_open.insert(*l as u16); } }
        // `layerinfo`: the object layers, their objects and how many the game's hidden layer holds.
        "layerinfo" => {
            if let Some(d) = &app.doc {
                for (i, l) in d.world.object_layers.iter().enumerate() {
                    let n = d.world.objects.iter().filter(|(_, o)| o.layer() == i as u16).count();
                    eprintln!("LAYER {i} {:?} game={} hidden={} visible={} objects={n}", l.name, l.game, l.hidden, l.visible);
                }
            }
        }
        "objpos" => {
            if let Some(d) = &app.doc {
                eprintln!("OBJCOUNT {}", d.world.objects.len());
                for (id, o) in d.world.objects.iter().take(8) { eprintln!("OBJPOS {id} {:.2} {:.2} yaw {:.1} pitch {:.2} roll {:.2} scale {:.2}", o.x, o.z, o.yaw, o.pitch, o.roll, o.scale); }
            }
        }
        "shapepts" => eprintln!("SHAPEPTS {:?}", app.shape.points),
        "caminfo" => eprintln!("CAMINFO pos={:?} minimap zoom={:.2} center={:?}", app.camera.pos, app.minimap_zoom, app.minimap_center),
        "cfgscene" => {
            let (p, f) = (app.camera.pos, app.camera.forward());
            if let Some(d) = app.doc.as_mut() {
                let g = d.world.height.sample(p[0], p[2]);
                let n = d.world.meta.config.scenes.len() + 1;
                d.world.meta.config.scenes.push(dz_core::world::CharacterScene { name: format!("loc{n}"), position: [p[0], p[2], p[1] - g], target: [p[0] + f[0] * 60.0, p[2] + f[2] * 60.0, p[1] + f[1] * 60.0], fov: 0.6, ..Default::default() });
                d.world.meta.config.start_time = "6:30".into();
            }
        }
        "mapconfig" => app.dialog = crate::app::Dialog::MapConfig,
        "aligntoground" => app.settings.align_to_ground = arg == "1",
        "shottask" => app.shot_during_task = Some(arg),
        "selcount" => eprintln!("SELCOUNT {}", app.selection.len()),
        "fullscreen" => crate::panels::set_fullscreen(app, ctx, arg == "1"),
        "cleanview" => crate::panels::set_fullscreen_clean(app, arg == "1"),
        "edge" => {
            if arg == "none" || arg == "-1" {
                app.edge_open = [false; 4];
            } else if let Ok(k) = arg.parse::<usize>() {
                if k < 4 { app.edge_open[k] = true; }
            }
        }
        "detach" => app.detached = arg == "1",
        "selall" => {
            if let Some(d) = &app.doc {
                app.selection = d.world.objects.iter().map(|(id, _)| id).collect();
                app.selection_rev += 1;
            }
        }
        "libdemo" => crate::asset_browser::library_demo(app, &arg),
        "satbake" => {
            app.sat.bake_selection = false;
            app.sat.bake_plants = nums.first().is_some_and(|v| *v > 0.0);
            app.sat.bake_roads = nums.get(1).is_some_and(|v| *v > 0.0);
            app.sat.bake_water = nums.get(2).is_some_and(|v| *v > 0.0);
            app.sat.bake_above_ground = nums.get(3).is_none_or(|v| *v > 0.0);
            crate::satellite::bake(app);
        }
        // Source point in metres, then the ends of a stroke in metres.
        "satclone" if nums.len() >= 6 => {
            if let Some((w, size)) = app.doc.as_ref().and_then(|d| d.world.satellite.as_ref().map(|s| (s.width as f32, d.world.meta.size_m()))) {
                crate::satellite::set_source(app, [nums[0] / size * w, (1.0 - nums[1] / size) * w]);
                crate::satellite::begin_stroke(app, nums[2], nums[3], false);
                crate::satellite::continue_stroke(app, nums[4], nums[5]);
                crate::satellite::finish_stroke(app);
            }
        }
        // Brightness, saturation and warmth of the adjust brush, then the ends of a stroke in metres.
        "satadjust" if nums.len() >= 7 => {
            app.sat.brush = crate::satellite::SatBrush::Adjust;
            app.sat.adjust = dz_core::satmod::Adjust { brightness: nums[0], saturation: nums[1], warmth: nums[2], ..Default::default() };
            crate::satellite::begin_stroke(app, nums[3], nums[4], false);
            crate::satellite::continue_stroke(app, nums[5], nums[6]);
            crate::satellite::finish_stroke(app);
        }
        // Colour r g b and blend (0 tint, 1 plain, 2 multiply, 3 screen), then a stroke in metres.
        "satcolour" if nums.len() >= 8 => {
            app.sat.brush = crate::satellite::SatBrush::Colour;
            app.sat.colour = [nums[0] as u8, nums[1] as u8, nums[2] as u8];
            app.sat.blend = [dz_core::satmod::BlendMode::Tint, dz_core::satmod::BlendMode::Normal, dz_core::satmod::BlendMode::Multiply, dz_core::satmod::BlendMode::Screen][(nums[3] as usize).min(3)];
            crate::satellite::begin_stroke(app, nums[4], nums[5], false);
            crate::satellite::continue_stroke(app, nums[6], nums[7]);
            crate::satellite::finish_stroke(app);
        }
        // The current brush over all shapes of layer n, with the soft edge and line width given.
        "satfill" if nums.len() >= 3 => {
            app.sat.fill_layer = Some(nums[0] as usize);
            (app.sat.feather, app.sat.line_width) = (nums[1], nums[2]);
            crate::satellite::fill_shapes(app);
        }
        // A correction over the whole image (first number -1) or the shapes of layer n, with
        // brightness, saturation and warmth; `satcorrectset b s w` changes the chosen one.
        "check" => crate::map_check::run(app, None),
        // checkfix 0: drops all hanging objects the check found; 1: removes the plants in the way.
        "checkfix" => crate::map_check::fix_all(app, nums.first().is_some_and(|v| *v > 0.0)),
        // moddel <index>: asks to delete a terrain modifier.
        "moddel" => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.modifiers.get(nums.first().map_or(0, |v| *v as usize))).map(|m| m.id) {
                crate::deleting::request(app, crate::deleting::Target::Modifiers(vec![id]));
            }
        }
        // stamp <form> x z: lays a terrain stamp of a form that comes with the editor.
        "stamp" if nums.len() >= 3 => {
            if let Some(f) = dz_core::terrain_stamps::StampForm::ALL.get(nums[0] as usize) {
                app.stamps.armed = Some(crate::stamps_ui::StampPick::Form(*f));
                crate::stamps_ui::lay(app, nums[1], nums[2]);
                app.stamps.armed = None;
            }
        }
        // measure x z x z ...: the measuring tool with these points.
        "measure" => app.measure = crate::app::Measure { active: true, points: nums.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]).collect() },
        // tod hour overcast: the lighting of that hour.
        "tod" if nums.len() >= 2 => {
            let (lat, day) = resolved_config(app).map_or((50.0, 237), |r| (r.latitude, r.start_day));
            (app.time_of_day, app.overcast) = (nums[0], nums[1]);
            app.settings.lighting = crate::settings::Lighting::at(nums[0], nums[1], lat, day);
        }
        // courses [wetness] [shortest m]
        "courses" => {
            if let Some(v) = nums.first() { app.shape.course_wetness = *v; }
            if let Some(v) = nums.get(1) { app.shape.course_length = *v; }
            app.find_water_courses();
        }
        // satgen [shape layer, -1 for the whole map] [hill shading] [patches] [1 for textures, 2 for Chernarus]
        "satgen" => {
            app.sat.gen_whole = nums.first().is_none_or(|v| *v < 0.0);
            app.sat.fill_layer = nums.first().filter(|v| **v >= 0.0).map(|v| *v as usize);
            if let Some(v) = nums.get(1) { app.sat.gen.hillshade = *v; }
            if let Some(v) = nums.get(2) { app.sat.gen.variation = *v; }
            match nums.get(3) {
                Some(v) if *v >= 4.0 => app.sat.gen.set_style(dz_core::satgen::SatGenStyle::Sakhal),
                Some(v) if *v >= 3.0 => app.sat.gen.set_style(dz_core::satgen::SatGenStyle::Livonia),
                Some(v) if *v >= 2.0 => app.sat.gen.set_style(dz_core::satgen::SatGenStyle::Chernarus),
                Some(v) if *v > 0.0 => app.sat.gen.set_style(dz_core::satgen::SatGenStyle::Textures),
                _ => {}
            }
            crate::satellite::generate_from_mask(app);
        }
        // satclassify brightness contrast class layer [class layer ...]
        "satclassify" if nums.len() >= 4 => {
            let c = &mut app.sat.classify;
            c.adjust = dz_core::satmod::Adjust { brightness: nums[0], contrast: nums[1], legacy: true, ..Default::default() };
            c.surfaces = [None; 8];
            c.mode = dz_core::satgen::ClassifyMode::Colours;
            for pair in nums[2..].chunks(2) {
                if let [class, layer] = pair { c.surfaces[(*class as usize) & 7] = Some(*layer as usize); }
            }
            app.sat.classify_whole = true;
            crate::satellite::classify_to_mask(app);
        }
        "satcorrect" if nums.len() >= 4 => {
            app.sat.correct_whole = nums[0] < 0.0;
            app.sat.fill_layer = (nums[0] >= 0.0).then_some(nums[0] as usize);
            crate::satellite::add_correction(app);
            crate::satellite::set_correction(app, dz_core::satmod::Adjust { brightness: nums[1], saturation: nums[2], warmth: nums[3], ..Default::default() });
        }
        "satcorrectset" if nums.len() >= 3 => {
            let t0 = std::time::Instant::now();
            crate::satellite::set_correction(app, dz_core::satmod::Adjust { brightness: nums[0], saturation: nums[1], warmth: nums[2], ..Default::default() });
            eprintln!("CORRECT took {:?}", t0.elapsed());
        }
        "satradius" if !nums.is_empty() => app.sat.radius = nums[0],
        "satdel" => {
            let touched = app.doc.as_mut().and_then(|d| {
                let id = d.world.sat.modifiers.get(nums.first().map(|v| *v as usize).unwrap_or(0))?.id;
                d.world.sat_remove(id)
            });
            if let Some(r) = touched {
                app.satellite_changed(r);
            }
            eprintln!("GENSTATS satmods={}", app.doc.as_ref().map_or(0, |d| d.world.sat.modifiers.len()));
        }
        // Stamps surface `n` under every object, buildings by their footprint.
        // `maskroads n [geometry margin]`: surface n under the road parts only.
        "maskroads" => {
            app.mask_tool.surface = nums.first().map(|v| *v as usize).unwrap_or(0);
            (app.mask_tool.selection_only, app.mask_tool.buildings, app.mask_tool.plants, app.mask_tool.roads) = (false, false, false, true);
            app.mask_tool.stamp.size_m = nums.get(2).copied().unwrap_or(1.0);
            if nums.get(1).is_some_and(|v| *v > 0.0) {
                app.mask_tool.stamp.shape = dz_core::maskmod::StampShape::Geometry;
            }
            crate::maskmods::stamp_under_objects(app);
        }
        // `selground N [size]`: surface N under the selected objects, as the Details paint it;
        // `unpad` takes the terrain modifiers under them away.
        "selground" => {
            app.mask_details.tool.surface = nums.first().map(|v| *v as usize).unwrap_or(usize::MAX);
            if let Some(s) = nums.get(1) { app.mask_details.tool.stamp.size_m = *s; }
            crate::maskmods::stamp_under_selection(app);
            if let Some(d) = &app.doc {
                eprintln!("SELGROUND {:?} undo={:?}", d.world.mask_mods.modifiers.iter().map(|m| (m.name.clone(), m.tiles.len())).collect::<Vec<_>>(), d.history.undo_label());
            }
        }
        "padinfo" => {
            if let Some(d) = &app.doc { eprintln!("PADINFO under={} of={} total={} undo={:?}", app.selected_pads(), app.selection.len(), d.world.modifiers.len(), d.history.undo_label()); }
        }
        "unpad" => app.remove_selected_pads(),
        "maskunder" => {
            app.mask_tool.surface = nums.first().map(|v| *v as usize).unwrap_or(0);
            app.mask_tool.selection_only = false;
            app.mask_tool.buildings = true;
            app.mask_tool.roads |= nums.get(3).is_some_and(|v| *v > 0.0);
            if nums.get(1).is_some_and(|v| *v > 0.0) {
                app.mask_tool.stamp.shape = dz_core::maskmod::StampShape::Geometry;
                app.mask_tool.stamp.size_m = nums.get(2).copied().unwrap_or(1.0);
            }
            crate::maskmods::stamp_under_objects(app);
            eprintln!("GENSTATS maskmods={}", app.doc.as_ref().map_or(0, |d| d.world.mask_mods.modifiers.len()));
        }
        // How many mask pixels hold surface n.
        "maskcount" => {
            if let (Some(d), Some(n)) = (&app.doc, nums.first()) {
                eprintln!("MASKCOUNT {} {}", *n as u8, d.world.mask.data.iter().filter(|v| **v == *n as u8).count());
            }
        }
        "maskstat" => {
            if let Some(d) = &app.doc {
                for m in &d.world.mask_mods.modifiers {
                    eprintln!("GENSTATS maskmod {:?} {:?} tiles={} enabled={}", m.name, m.kind, m.tiles.len(), m.enabled);
                }
                eprintln!("GENSTATS maskmods={}", d.world.mask_mods.modifiers.len());
            }
        }
        // A rectangle as a shape, and the last generator pointed at it.
        "genshape" if nums.len() >= 4 => {
            if let Some(d) = app.doc.as_mut() {
                if d.world.shape_layers.is_empty() {
                    d.world.shape_layers.push(dz_core::shapes::ShapeLayer { name: "test".into(), visible: true, shapes: Vec::new() });
                }
                let l = &mut d.world.shape_layers[0];
                l.shapes.push(dz_core::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: dz_core::shapes::ShapeKind::Polygon, points: vec![[nums[0], nums[1]], [nums[2], nums[1]], [nums[2], nums[3]], [nums[0], nums[3]]], attributes: Vec::new() });
                let target = dz_core::library::GenTarget::Shape { layer: l.name.clone(), index: l.shapes.len() - 1 };
                if let Some(g) = d.world.generators.last_mut() {
                    g.target = target;
                }
            }
        }
        // `genpolyline x z x z ...`: a line of the first shape layer, selected.
        "genpolyline" if nums.len() >= 4 => {
            if let Some(d) = app.doc.as_mut() {
                if d.world.shape_layers.is_empty() {
                    d.world.shape_layers.push(dz_core::shapes::ShapeLayer { name: "test".into(), visible: true, shapes: Vec::new() });
                }
                let l = &mut d.world.shape_layers[0];
                l.shapes.push(dz_core::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: dz_core::shapes::ShapeKind::Polyline, points: nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect(), attributes: Vec::new() });
                // Selected, so that a generator added next (`genadd`) takes it.
                app.shape.selection.clear();
                app.shape.selection.insert((0, l.shapes.len() - 1));
            }
        }
        "genterrain" => {
            if let Some(dz_core::library::GeneratorKind::Terrain(p)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                if let Some(k) = gen::TerrainKind::ALL.into_iter().find(|k| k.name().to_ascii_lowercase().starts_with(&arg.to_ascii_lowercase())) {
                    p.kind = k;
                }
                p.base = 260.0;
                p.amplitude = 380.0;
                p.feature = 900.0;
            }
        }
        "maskdel" => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.mask_mods.modifiers.first().map(|m| m.id)) {
                crate::maskmods::remove(app, id, "test");
            }
        }
        // put x z yaw model [metres over the ground]
        "put" if nums.len() >= 3 => {
            let elevation = arg.split_whitespace().nth(4).and_then(|v| v.parse().ok()).unwrap_or(0.0);
            if let Some(d) = app.doc.as_mut() {
                let path = arg.split_whitespace().nth(3).unwrap_or("").to_string();
                let model = d.world.objects.intern(&path);
                d.world.objects.insert(dz_core::objects::Obj { x: nums[0], z: nums[1], elevation, yaw: nums[2].to_radians(), pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
            }
        }
        "mouse" if nums.len() >= 2 => app.synthetic.push(egui::Event::PointerMoved(pos2(nums[0], nums[1]))),
        "press" | "release" if nums.len() >= 2 => {
            let button = if nums.len() >= 3 && nums[2] == 1.0 { PointerButton::Secondary } else { PointerButton::Primary };
            app.synthetic.push(egui::Event::PointerButton { pos: pos2(nums[0], nums[1]), button, pressed: cmd == "press", modifiers: egui::Modifiers::NONE });
        }
        "key" => {
            // `key <logical> [physical]`, with the modifiers set by `mods`.
            let mut names = arg.split_whitespace();
            if let Some(key) = names.next().and_then(Key::from_name) {
                let physical_key = names.next().and_then(Key::from_name);
                let modifiers = app.synthetic_modifiers;
                app.synthetic.push(egui::Event::Key { key, physical_key, pressed: true, repeat: false, modifiers });
                app.synthetic.push(egui::Event::Key { key, physical_key, pressed: false, repeat: false, modifiers });
            }
        }
        "wheel" if !nums.is_empty() => app.synthetic.push(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, nums[0]), modifiers: app.synthetic_modifiers }),
        // `brushpic <file>`: the paint and sculpt brushes use this picture, read where it is.
        "brushpic" => match crate::brushes::load(std::path::Path::new(&arg)) {
            Ok(b) => {
                app.paint.picture = Some(b.name.clone());
                app.sculpt.picture = Some(b.name.clone());
                app.brushes.push(b);
            }
            Err(e) => eprintln!("BRUSHPIC {e}"),
        },
        "spray" => {
            let d = nums.first().copied().unwrap_or(0.0);
            app.paint.spray = d > 0.0;
            app.sculpt.spray = d > 0.0;
            app.paint.spray_density = d.max(0.01);
            app.sculpt.spray_density = d.max(0.01);
        }
        "fold" => {
            app.outliner_unfolded = arg != "0";
            app.outliner_fold = Some(app.outliner_unfolded);
        }
        "relief" if nums.len() >= 2 => {
            app.settings.surface_parallax = nums[0];
            app.settings.surface_blend = nums[1];
        }
        "brushinfo" => eprintln!("BRUSH sculpt={:.2}/{:.2} paint={:.2} holes={:.2} place={:.2}/{:.2} sat={:.2}/{:.2}", app.sculpt.radius, app.sculpt.strength, app.paint.radius, app.hole_radius, app.place.brush_radius, app.place.brush_spacing, app.sat.radius, app.sat.opacity),
        "mods" => {
            app.synthetic_modifiers = egui::Modifiers { shift: arg.contains("shift"), ctrl: arg.contains("ctrl"), command: arg.contains("ctrl"), alt: arg == "alt", ..Default::default() };
        }
        // Whether a menu or a list is open: `menuopen <note>`.
        "menuopen" => eprintln!("MENUOPEN {arg} {}", ctx.memory(|m| m.areas().visible_layer_ids().iter().filter(|l| l.order == egui::Order::Foreground).count())),
        "mmove" if nums.len() >= 2 => app.synthetic.push(egui::Event::PointerMoved(pos2(nums[0], nums[1]))),
        "mbutton" if nums.len() >= 2 => {
            // "mbutton l 1 x y": which button (l, r or m), pressed or released, where.
            let button = if arg.starts_with('r') { PointerButton::Secondary } else if arg.starts_with('m') { PointerButton::Middle } else { PointerButton::Primary };
            let at = pos2(nums[1], nums[2]);
            app.synthetic.push(egui::Event::PointerMoved(at));
            app.synthetic.push(egui::Event::PointerButton { pos: at, button, pressed: nums[0] != 0.0, modifiers: app.synthetic_modifiers });
        }
        // `maximize`: the window fills the screen, as for the pictures of the docs.
        "maximize" => ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true)),
        "winsize" if nums.len() >= 2 => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(nums[0], nums[1]))),
        // How clicks lay a road: points, live or parts; `roadpiece <name part>` picks a piece.
        "roaddraw" => {
            app.mode = Mode::Lines;
            app.line.action = LineAction::Road;
            app.line.draw = match arg.as_str() { "live" => RoadDraw::Live, "parts" => RoadDraw::Parts, _ => RoadDraw::Points };
        }
        "roadpiece" => {
            if let Some(c) = crate::road_draw::choices(&app.road_catalog, &app.line.family).into_iter().find(|c| c.path.to_lowercase().contains(&arg.to_lowercase())) { app.road_parts.next = Some(c.path); }
        }
        "roadstate" => {
            eprintln!("ROADSTATE points={} live={:?} parts={} open={}", app.line.points.len(), app.live.shown.as_ref().map(|(k, r)| (k.len(), r.as_ref().map(|p| p.len()).map_err(|e| e.clone()))), app.road_parts.parts.len(), app.road_parts.open.is_some());
            if let Some(d) = &app.doc { eprintln!("ROADSTATE routes={} objects={}", d.world.routes.len(), d.world.objects.len()); }
        }
        // Only the last object selected, as a plain click on it with whole selection off.
        "selone" => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.objects.iter().map(|(id, _)| id).last()) {
                app.selection = [id].into_iter().collect();
                app.leave_world_details();
                app.selection_rev += 1;
            }
        }
        "settilt" if nums.len() >= 4 => {
            if let (Some(id), Some(d)) = (app.selection.iter().next().copied(), app.doc.as_mut()) {
                if let Some(mut o) = d.world.objects.get(id).copied() {
                    (o.yaw, o.pitch, o.roll, o.scale) = (nums[0], nums[1], nums[2], nums[3]);
                    d.world.objects.update(id, o);
                }
            }
        }
        "replacesel" => app.replace_selection(&arg.split_whitespace().map(str::to_string).collect::<Vec<_>>()),
        "objinfo" => {
            if let Some(d) = &app.doc {
                for id in &app.selection {
                    if let Some(o) = d.world.objects.get(*id) {
                        eprintln!("OBJINFO {} x={:.2} z={:.2} elev={:.3} yaw={:.2} pitch={:.2} roll={:.2} scale={:.2} layer={} flags={} undo={:?}", d.world.objects.model_path(o), o.x, o.z, o.elevation, o.yaw, o.pitch, o.roll, o.scale, o.layer(), o.flags & 0xffff, d.history.undo_label());
                    }
                }
            }
        }
        "selinfo" => {
            if let Some(d) = &app.doc {
                let first = app.selection.iter().next().and_then(|i| d.world.objects.get(*i));
                eprintln!("GENSTATS selection n={} whole={:?} first={:?}", app.selection.len(), app.whole, first.map(|o| (d.world.objects.model_path(o).rsplit('\\').next().unwrap_or("").to_string(), o.yaw, o.scale)));
            }
        }
        "model" => app.place.model = Some(arg),
        // `forest <preset>`: the Place brush plants that forest; `forest` alone stops it.
        "forest" => if arg.is_empty() { app.forest_tool.gen.preset.clear() } else { crate::library_ui::use_forest(app, &arg) },
        "objsnap" => app.settings.object_snap = arg != "0",
        "snapfaces" => { app.settings.snap_faces = arg != "0"; app.settings.snap.align_rotation = app.settings.snap_faces; },
        // `placeyaw 30`: objects are placed turned 30 degrees, as after a turn by hand.
        "placeyaw" if !nums.is_empty() => (app.place.turned, app.place.yaw) = (true, nums[0]),
        "bodydrag" => app.settings.drag_by_body = arg != "0",
        // `forestedge width per_ha jagged blend`: the forest brush gives its forest an edge; `forestedge 0` none.
        "forestedge" => {
            let e = &mut app.forest_tool.gen.project.edges;
            e.enabled = nums.len() >= 4;
            if e.enabled {
                (e.band_width_m, e.density_per_ha, e.jagged_m, e.blend_inside_m) = (nums[0] as f64, nums[1], nums[2] as f64, nums[3] as f64);
            }
        }
        // `forestrings [{"preset":"...","width_m":20}]`: rings behind the edge of the forest brush.
        "forestrings" => match serde_json::from_str(&arg) {
            Ok(r) => app.forest_tool.gen.rings = r,
            Err(e) => eprintln!("FORESTRINGS {e}"),
        },
        // `forestgen`: the last generator takes the settings of the forest brush.
        "forestgen" => {
            let gen = app.forest_tool.gen.clone();
            if let Some(dz_core::library::GeneratorKind::Forest(f)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) { **f = gen; }
        }
        "edgepreset" => app.forest_tool.gen.edge_presets = if arg.is_empty() { Vec::new() } else { vec![(arg, 1.0)] },
        "maxslope" if !nums.is_empty() => {
            app.place.brush_max_slope = nums[0];
            app.forest_tool.gen.project.max_slope_deg = (nums[0] < 90.0).then_some(nums[0] as f64);
        }
        "forestscale" if nums.len() >= 2 => (app.forest_tool.gen.project.scale_min, app.forest_tool.gen.project.scale_max) = (nums[0], nums[1]),
        // `clearings strength size`: clearings in the forest of the brush.
        "clearings" if nums.len() >= 2 => (app.forest_tool.gen.project.clearing_strength, app.forest_tool.gen.project.clearing_scale_m) = (nums[0] as f64, nums[1] as f64),
        // `undergrowth [per_ha] preset`: a further preset of the forest brush, with its density.
        "undergrowth" => {
            let (per_ha, preset) = arg.split_once(' ').and_then(|(n, p)| Some((n.parse().ok()?, p.to_string()))).unwrap_or((0.0, arg.clone()));
            app.forest_tool.gen.layers = if preset.is_empty() { Vec::new() } else { vec![dz_core::library::ForestLayer { preset, density_per_ha: per_ha, ..Default::default() }] };
        }
        // `forestground 3`: the forest brush paints surface layer 3 under its trees; `forestground` alone stops.
        "forestground" => {
            let name = nums.first().and_then(|i| app.doc.as_ref()?.world.layers.get(*i as usize)).map(|l| l.name.clone());
            app.forest_tool.gen.ground.enabled = name.is_some();
            app.forest_tool.gen.ground.surface = name.unwrap_or_default();
        }
        // `objhash x z r`: how many objects stand within r of (x, z), and a sum of where and what they are.
        "objhash" if nums.len() >= 3 => {
            if let Some(d) = &app.doc {
                let (mut n, mut h) = (0u32, 0u64);
                d.world.objects.for_each_in(nums[0] - nums[2], nums[1] - nums[2], nums[0] + nums[2], nums[1] + nums[2], |_, o| {
                    if (o.x - nums[0]).hypot(o.z - nums[1]) <= nums[2] {
                        n += 1;
                        h = h.wrapping_add(u64::from(o.x.to_bits()) ^ u64::from(o.z.to_bits()).rotate_left(21) ^ u64::from(o.model).rotate_left(42));
                    }
                });
                eprintln!("OBJHASH n={n} h={h:x}");
            }
        }
        "biomes" => crate::library_ui::biomes_ui::script(app, &arg),
        "landform" => crate::library_ui::landform_ui::script(app, &arg),
        "planner" => crate::library_ui::planner_ui::script(app, &arg),
        "places" => crate::library_ui::places_ui::script(app, &arg),
        "roads" => crate::library_ui::road_plan_ui::script(app, &arg),
        "rails" => crate::library_ui::rail_plan_ui::script(app, &arg),
        "maskmods" => eprintln!("MASKMODS {}", app.doc.as_ref().map_or(0, |d| d.world.mask_mods.modifiers.len())),
        "avoidroads" if !nums.is_empty() => app.forest_tool.gen.avoid_roads = (nums[0] >= 0.0).then_some(nums[0]),
        "placestate" => {
            let n = app.doc.as_ref().map_or(0, |d| d.world.objects.len());
            eprintln!("PLACESTATE cursor={:?} yaw={:.2} turned={} random={} forest={:?} brush={} density={:.2} spacing={:.2} objects={n} undo={:?}", app.cursor_ground, app.place.yaw, app.place.turned, app.place.random_yaw, app.forest_tool.preset(), app.place.brush, app.forest_tool.density, app.forest_tool.spacing, app.doc.as_ref().and_then(|d| d.history.undo_label()));
        }
        // The scale range of the Place tool: `placescale 0.8 1.4`.
        "placescale" if nums.len() >= 2 => (app.place.scale_min, app.place.scale_max) = (nums[0], nums[1]),
        "undo" => app.undo(),
        // Goes to the step of that number in the history, 0 for before the first.
        "historygo" => app.go_to_step(nums.first().map_or(0, |v| *v as usize)),
        "historytab" => crate::layout::show_history(app),
        "perftab" => crate::layout::show_performance(app),
        "history" => if let Some(d) = &app.doc {
            let (done, all) = d.history.steps();
            eprintln!("HISTORY done={done} of={all} {:?}", (0..all).filter_map(|i| d.history.step(i)).map(|s| s.0).collect::<Vec<_>>());
        },
        "redo" => app.redo(),
        "undoinfo" => eprintln!("UNDOINFO shape={} line={} parts={} labels={:?}", app.shape.points.len(), app.line.points.len(), app.road_parts.parts.len(), crate::drawing::labels(app)),
        "pad" => { let f = app.place.pad_falloff; app.add_pads_for_selection(f); }
        "gen" => match arg.as_str() {
            "road" => { app.mode = Mode::Lines; app.line.action = LineAction::Road; }
            "paint" => app.paint.layer = 3,
            _ => {}
        },
        "goto" if nums.len() >= 2 => {
            if let Some(d) = &app.doc {
                let trees: Vec<_> = d.world.objects.iter().filter(|(_, o)| d.world.objects.model_path(o).contains("\\tree\\")).map(|(_, o)| *o).collect();
                if let Some(o) = trees.get(nums[0] as usize) {
                    let g = d.world.height.sample(o.x, o.z);
                    app.camera.pos = [o.x - nums[1], g + nums[1] * 0.25 + 3.0, o.z - nums[1]];
                    app.camera.look_at([o.x, g + 8.0, o.z]);
                    eprintln!("GOTO {}", d.world.objects.model_path(o));
                }
            }
        }
        "perf" => {
            if arg == "start" {
                app.perf = Some(Vec::new());
            } else if let Some(mut v) = app.perf.take() {
                v.sort_by(|a, b| a.total_cmp(b));
                let n = v.len().max(1);
                eprintln!("PERF {arg}: frames={} avg={:.2}ms p50={:.2} p95={:.2} p99={:.2} max={:.2}", v.len(), v.iter().sum::<f32>() / n as f32, v[n / 2], v[n * 95 / 100], v[n * 99 / 100], v[n - 1]);
            }
        }
        "save" => { app.save(Some(arg.into())); }
        "build" => app.build(false),
        "browse" => {
            app.filter = arg;
            app.focus_search = true;
        }
        // Satellite colours across a line of the map, "satpx x z0 z1".
        "satpx" if nums.len() >= 3 => {
            if let Some(d) = &app.doc {
                if let Some(img) = &d.world.satellite {
                    let size = d.world.meta.size_m();
                    let mut z = nums[1];
                    while z <= nums[2] {
                        let (px, py) = ((nums[0] / size * img.width as f32) as usize, ((size - z) / size * img.height as f32) as usize);
                        let o = (py.min(img.height - 1) * img.width + px.min(img.width - 1)) * 3;
                        eprintln!("SATPX z={z:.1} rgb={:?}", &img.data[o..o + 3]);
                        z += 1.0;
                    }
                }
                if let Some(r) = d.world.routes.first() {
                    let near = r.centerline.iter().min_by(|a, b| (a[0] - nums[0]).abs().total_cmp(&(b[0] - nums[0]).abs()));
                    eprintln!("SATPX centre {near:?}");
                }
            }
        }
        // Asks to delete the first terrain modifier, mask modifier, generator, route or generated road.
        "askdelete" => {
            use crate::deleting::Target;
            let target = app.doc.as_ref().and_then(|d| match arg.as_str() {
                "mask" => d.world.mask_mods.modifiers.first().map(|m| Target::MaskModifier(m.id)),
                "generator" => d.world.generators.first().map(|g| Target::Generator(g.id)),
                "route" => d.world.routes.first().map(|r| Target::Route(r.id)),
                "net" => d.world.road_net.edges.first().map(|e| Target::NetRoad(vec![e.id])),
                _ => d.world.modifiers.first().map(|m| Target::Modifiers(vec![m.id])),
            });
            if let Some(t) = target { crate::deleting::request(app, t); }
            eprintln!("GENSTATS modifiers={} objects={}", app.doc.as_ref().map_or(0, |d| d.world.modifiers.len()), app.doc.as_ref().map_or(0, |d| d.world.objects.len()));
        }
        "browser" | "browsersel" | "browseradd" | "browserdrop" | "browsertemplates" | "browsertpladd" | "browserlink" | "browserproxy" => crate::asset_browser::script(app, cmd, &arg),
        "log" => {
            for l in &app.log { eprintln!("LOG {}", l.text); }
        }
        // The whole of route `n` selected, as a click on one of its parts does with whole selection on.
        "selroute" => {
            if let Some(r) = app.doc.as_ref().and_then(|d| d.world.routes.get(nums.first().map(|v| *v as usize).unwrap_or(0))) {
                app.selection = r.objects.iter().copied().collect();
                app.whole = Some(SelectedWhole::Route(r.id));
                app.selection_rev += 1;
            }
        }
        "selgen" => {
            if let Some(g) = app.doc.as_ref().and_then(|d| d.world.generators.get(nums.first().map(|v| *v as usize).unwrap_or(0))) {
                app.selection = app.doc.as_ref().map(|d| dz_core::owned::own(&d.world, g.id).objects.into_iter().collect()).unwrap_or_default();
                app.whole = Some(SelectedWhole::Generator(g.id));
                app.selected_generator = Some(g.id);
                app.selection_rev += 1;
            }
        }
        "geninfo" => {
            if let Some(d) = &app.doc {
                for g in &d.world.generators {
                    eprintln!("GENINFO {} objects={} target={:?} modifier={:?}", g.name, g.objects.len(), g.target, g.modifier);
                }
                eprintln!("GENINFO shapes={:?} undo={:?}", d.world.shape_layers.iter().map(|l| l.shapes.len()).collect::<Vec<_>>(), d.history.undo_label());
            }
        }
        "dup" => app.duplicate_selection(),
        // The first object whose model holds the text.
        "selmodel" => {
            let part = arg.trim().to_ascii_lowercase();
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.objects.iter().find(|(_, o)| d.world.objects.model_path(o).to_ascii_lowercase().contains(&part)).map(|(id, _)| id)) {
                app.selection = [id].into_iter().collect();
                app.selection_rev += 1;
            }
        }
        "copyalong" => app.copy_selection_along(arg.trim() != "0"),
        // A row: ahead (1) or behind (0), how many, turned by degrees.
        "copyrow" if nums.len() >= 3 => app.copy_selection_row(nums[0] != 0.0, nums[1] as usize, nums[2]),
        "gizmocopy" => app.gizmo = crate::app::Gizmo::Copy,
        "resetscale" => app.reset_selection_scale(),
        "joinnext" => app.join_selection_to_neighbour(),
        "rowgap" if !nums.is_empty() => app.settings.row_gap = nums[0],
        "linkinfo" => match app.selection_link() {
            Some((m, t, _)) => eprintln!("LINK mine={m:?} theirs={t:?} gap={:.3}", (m[0] - t[0]).hypot(m[1] - t[1])),
            None => eprintln!("LINK none"),
        },
        // Takes the direction of the first other object whose model holds the text.
        "copydir" => {
            let part = arg.trim().to_ascii_lowercase();
            let source = app.doc.as_ref().and_then(|d| d.world.objects.iter().find(|(id, o)| !app.selection.contains(id) && d.world.objects.model_path(o).to_ascii_lowercase().contains(&part)).map(|(id, _)| id));
            if let Some(id) = source { app.copy_direction_from(id); }
        }
        // Moves the selection by (dx, dz) as a drag of the gizmo does.
        "dragsel" if nums.len() >= 2 => {
            if let Some(d) = app.doc.as_mut() {
                let before: Vec<(u32, Obj)> = app.selection.iter().filter_map(|id| Some((*id, *d.world.objects.get(*id)?))).collect();
                for (id, b) in &before {
                    let mut o = *b;
                    o.x += nums[0];
                    o.z += nums[1];
                    d.world.objects.update(*id, o);
                    d.world.sync_attached(*id);
                }
                let pivot = before.first().map(|(_, o)| [o.x, 0.0, o.z]).unwrap_or([0.0; 3]);
                app.drag = Some(ObjectDrag { toggle: None, started: true, handle: Handle::Plane, before, pivot, start: pos2(0.0, 0.0), axis: (vec2(0.0, 0.0), [0.0; 3], 0.0), grab_offset: [0.0, 0.0] , virt: None, click: None, stepped: false, mods: egui::Modifiers::NONE, spin_axis: (1, false), row: (0, 0.0) });
                let _ = end_object_drag(app);
            }
        }
        "routeinfo" => {
            if let Some(d) = &app.doc {
                for r in &d.world.routes {
                    let m = r.modifier.and_then(|id| d.world.modifiers.iter().find(|m| m.id == id)).map(|m| match &m.shape { dz_core::world::ModShape::Line { points, .. } => points.first().copied().unwrap_or_default(), _ => [m.x, m.z] });
                    // How far the parts are from the line, which a move must keep together.
                    let off = r.objects.iter().filter_map(|id| d.world.objects.get(*id)).map(|o| r.centerline.windows(2).map(|w| {
                        let (a, b) = (w[0], w[1]);
                        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                        let t = (((o.x - a[0]) * dx + (o.z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
                        (o.x - a[0] - dx * t).hypot(o.z - a[1] - dz * t)
                    }).fold(f32::MAX, f32::min)).fold(0.0f32, f32::max);
                    eprintln!("ROUTEINFO {} objects={} first={:?} modifier_first={:?} parts_off_line={off:.2}", r.name, r.objects.len(), r.centerline.first(), m);
                }
                eprintln!("ROUTEINFO modifiers={} objects={} undo={:?}", d.world.modifiers.len(), d.world.objects.len(), d.history.undo_label());
            }
        }
        "routefamily" => app.line.family = arg,
        "routecenter" => {
            if let Some(mid) = app.doc.as_ref().and_then(|d| d.world.routes.first()).map(|r| r.centerline[r.centerline.len() / 2]) {
                app.top_center = mid;
                app.top_mpp = 0.25;
            }
        }
        "placeat" if nums.len() >= 2 => {
            if let Some(m) = app.place.model.clone() { place_model(app, &m, nums[0], nums[1]); }
            // A third number: the elevation over the ground, to sink or raise it.
            if let (Some(e), Some(d)) = (nums.get(2), app.doc.as_mut()) {
                if let Some(id) = d.world.objects.iter().map(|(id, _)| id).max() {
                    let mut o = *d.world.objects.get(id).unwrap();
                    o.elevation = *e;
                    d.world.objects.update(id, o);
                }
            }
        }
        "modifiers" => {
            if let Some(d) = &app.doc {
                eprintln!("MODIFIERS total={} ids={:?} height0={}", d.world.modifiers.len(), d.world.routes.iter().map(|r| r.modifier).collect::<Vec<_>>(), d.world.height.sample(2350.0, 6400.0));
            }
        }
        "railgrade" => app.line.rail_routing.max_grade = nums.first().copied().unwrap_or(3.0) as f64,
        "routemode" => app.line.route = arg != "fit",
        "routetool" => app.line.action = LineAction::Edit,
        "proxies" => app.show_proxies = arg == "1",
        "experimental" => app.settings.experimental = arg == "1",
        // Generated roads: `netsys generated|classic` switches the Roads panel, `net <type> x z x z ...`
        // lays a road through the points, joining nodes already within 2 m.
        // Kits: `kit new|newtunnel|newtrack|<library file>` opens the kit window, `kitpart <role>
        // <file>` gives it a part, `kitsave` saves it to the library, `kitimport <file>` adds a
        // kit file to the library; `bridgepick <kind>` shows a kind of bridge, tunnel or track in
        // the content browser, `netkit <kind>` makes the first generated road a bridge or tunnel
        // of it, or lays the first railway of it (a kit of the library as `kit:<file>`, a
        // built-in tunnel as `tunnel:<kind>`, the editor's own track as `track:`).
        "kit" => match arg.as_str() {
            "new" => crate::kits_ui::open_window(app, None, "bridge"),
            "newtunnel" => crate::kits_ui::open_window(app, None, "tunnel"),
            "newtrack" => crate::kits_ui::open_window(app, None, "track"),
            "newunderground" => crate::kits_ui::open_window(app, None, "underground"),
            file => crate::kits_ui::open_window(app, Some(file), "bridge"),
        },
        "kitimport" => crate::kits_ui::import_files(app, &[std::path::PathBuf::from(&arg)]),
        "kitpart" => {
            if let Some((role, file)) = arg.split_once(' ') {
                crate::kits_ui::set_part(app, role, file);
            }
        }
        "kitsave" => crate::kits_ui::save(app),
        "bridgepick" => {
            let category = match crate::kits_ui::kind_of(app, &arg) {
                "tunnel" => crate::asset_browser::TUNNELS,
                "track" => crate::asset_browser::TRACKS,
                "underground" => crate::asset_browser::UNDERGROUND,
                "sign" => crate::asset_browser::SIGNS,
                _ => crate::asset_browser::BRIDGES,
            };
            app.browser.go(crate::asset_browser::Source::Category(crate::asset_browser::Group::BuiltInPresets, category));
            app.browser.selected = vec![crate::asset_browser::Pick::Bridge(arg.clone())];
        }
        "netkit" => {
            // A track kit is laid on every railway, a bridge or tunnel on the first road.
            let track = crate::kits_ui::kind_of(app, &arg) == "track";
            let edges: Vec<u64> = app.doc.as_ref().map(|d| d.world.road_net.edges.iter().filter(|e| !track || dz_core::road_net::rail::is_rail(&e.family)).map(|e| e.id).take(if track { usize::MAX } else { 1 }).collect()).unwrap_or_default();
            app.line.action = LineAction::Edit;
            for id in edges {
                app.net.selected_edge = Some(id);
                crate::kits_ui::use_for_selected(app, &arg);
            }
        }
        "netsys" => app.net.system = if arg == "generated" { crate::road_net_ui::RoadSystem::Generated } else { crate::road_net_ui::RoadSystem::Classic },
        "net" => {
            if let Some(doc) = &mut app.doc {
                let family = arg.split_whitespace().next().unwrap_or("asf2").to_string();
                let net = &mut doc.world.road_net;
                let mut last = None;
                for p in nums.chunks_exact(2) {
                    let id = net.nearest_node([p[0], p[1]], 2.0).unwrap_or_else(|| net.add_node([p[0], p[1]]));
                    if let Some(l) = last {
                        net.connect(l, id, &family);
                    }
                    last = Some(id);
                }
                eprintln!("NET nodes={} edges={}", net.nodes.len(), net.edges.len());
            }
        }
        // `netroute <type> x z x z ...` lays one by points as Enter does, across the terrain when
        // `netacross 1`; `netgrade x z {json}` shapes the terrain under the road nearest to (x, z).
        "netacross" => app.line.route = arg == "1",
        // `motorway 1|0 [{json}]`: whether new roads are motorways, and how they are made.
        "motorway" => {
            app.line.motorway = arg.starts_with('1');
            if let Some(m) = arg.find('{').and_then(|k| serde_json::from_str(&arg[k..]).ok()) {
                app.line.motorway_make = m;
            }
        }
        "netslips" => app.net.interchange = arg.starts_with('1'),
        "netroute" => {
            app.net.family = arg.split_whitespace().next().unwrap_or("asf2").to_string();
            app.net.by_points = true;
            app.line.points = nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            crate::road_net_ui::finish(app);
        }
        "netgrade" if nums.len() >= 2 => {
            if let Some(doc) = &mut app.doc {
                let near = |e: &dz_core::road_net::EdgeShape| e.centre().iter().map(|p| (p[0] - nums[0]).hypot(p[1] - nums[1])).fold(f32::MAX, f32::min);
                let edge = app.net.layout.edges.iter().min_by(|a, b| near(a).total_cmp(&near(b))).map(|e| e.edge);
                let mut g = dz_core::road_net::bed::RoadGrade::default();
                if let Some(v) = arg.find('{').and_then(|k| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&arg[k..]).ok()) {
                    let num = |k: &str, or: f32| v.get(k).and_then(|x| x.as_f64()).map_or(or, |x| x as f32);
                    (g.width, g.grading.raise, g.grading.max_grade) = (num("width", g.width), num("raise", 0.0), num("max_grade", 0.0));
                }
                if let Some(e) = edge {
                    doc.world.road_net.set_grade(e, Some(g));
                }
            }
        }
        // `netcorner x z r`: the corner radius of the junction at (x, z).
        "netcorner" if nums.len() >= 3 => {
            if let Some(doc) = &mut app.doc {
                let net = &mut doc.world.road_net;
                if let Some(n) = net.nearest_node([nums[0], nums[1]], 2.0).and_then(|id| net.node_mut(id)) {
                    n.corner = nums[2];
                }
            }
        }
        // `netraise x z m [x z m ...]`: raises the nodes there, as their handle does; `netwhole x z`
        // selects the whole road nearest (x, z).
        "netraise" => {
            if let Some(doc) = &mut app.doc {
                for p in nums.chunks_exact(3) {
                    if let Some(n) = doc.world.road_net.nearest_node([p[0], p[1]], 2.0) {
                        doc.world.road_net.raise_nodes(&[n], p[2], Default::default());
                    }
                }
            }
        }
        "netclear" => {
            if let Some(d) = &mut app.doc { d.world.road_net = Default::default(); }
        }
        "netwhole" if nums.len() >= 2 => {
            let near = |e: &dz_core::road_net::EdgeShape| e.centre().iter().map(|p| (p[0] - nums[0]).hypot(p[1] - nums[1])).fold(f32::MAX, f32::min);
            let edge = app.net.layout.edges.iter().min_by(|a, b| near(a).total_cmp(&near(b))).map(|e| e.edge);
            if let (Some(e), Some(doc)) = (edge, &app.doc) {
                app.net.select_whole(&doc.world.road_net, e);
            }
        }
        // `netselect x z [ox oz]`: selects the node at (x, z), and the road from it towards (ox, oz).
        "netselect" if nums.len() >= 2 => {
            if let Some(doc) = &app.doc {
                let net = &doc.world.road_net;
                if let Some(node) = net.nearest_node([nums[0], nums[1]], 2.0) {
                    app.net.selected = Some(node);
                    if nums.len() >= 4 {
                        let pos = |id: u64| net.node(id).map_or([f32::MAX; 2], |n| n.pos);
                        let toward = |e: &dz_core::road_net::NetEdge| { let o = pos(if e.a == node { e.b } else { e.a }); (o[0] - nums[2]).hypot(o[1] - nums[3]) };
                        app.net.selected_edge = net.edges.iter().filter(|e| e.a == node || e.b == node).min_by(|a, b| toward(a).total_cmp(&toward(b))).map(|e| e.id);
                    }
                }
            }
        }
        // `netbridge x z {json}`: the road nearest (x, z) runs on a bridge with those settings;
        // `nettunnel` the same through a tunnel. Without settings it lies on the ground again.
        "netbridge" | "nettunnel" if nums.len() >= 2 => {
            if let Some(doc) = &mut app.doc {
                let near = |e: &dz_core::road_net::EdgeShape| e.centre().iter().map(|p| (p[0] - nums[0]).hypot(p[1] - nums[1])).fold(f32::MAX, f32::min);
                let id = app.net.layout.edges.iter().min_by(|a, b| near(a).total_cmp(&near(b))).map(|e| e.edge);
                let json = arg.find('{').map(|k| &arg[k..]);
                let net = &mut doc.world.road_net;
                if let Some(e) = net.edges.iter_mut().find(|e| Some(e.id) == id) {
                    (e.bridge, e.tunnel) = (None, None);
                    match json {
                        Some(j) if cmd == "netbridge" => e.bridge = serde_json::from_str(j).map_err(|e| eprintln!("{e}")).ok(),
                        Some(j) => e.tunnel = serde_json::from_str(j).map_err(|e| eprintln!("{e}")).ok(),
                        _ => {}
                    }
                }
            }
        }
        // `netsign x z ox oz <model file in dz\structures\signs\traffic> [back out]`: a sign where the
        // road towards (ox, oz) comes to the node at (x, z).
        "netsign" if nums.len() >= 4 => {
            if let Some(doc) = &mut app.doc {
                let net = &mut doc.world.road_net;
                let file = arg.split_whitespace().find(|w| w.parse::<f32>().is_err()).unwrap_or("sign_stop_new").to_string();
                if let Some(node) = net.nearest_node([nums[0], nums[1]], 2.0) {
                    let pos = |id: u64| net.node(id).map_or([f32::MAX; 2], |n| n.pos);
                    let toward = |e: &dz_core::road_net::NetEdge| { let o = pos(if e.a == node { e.b } else { e.a }); (o[0] - nums[2]).hypot(o[1] - nums[3]) };
                    if let Some(e) = net.edges.iter().filter(|e| e.a == node || e.b == node).min_by(|a, b| toward(a).total_cmp(&toward(b))).map(|e| e.id) {
                        let mut sign = dz_core::road_net::RoadSign::new(&dz_core::road_net::signs::preset_model(&file));
                        if let Some(b) = nums.get(4) { sign.back = *b; }
                        if let Some(o) = nums.get(5) { sign.out = *o; }
                        let mut signs = net.signs(e, node);
                        signs.push(sign);
                        net.set_signs(e, node, signs);
                    }
                }
            }
        }
        // `netpaint ax az bx bz <kind or picture> along across angle width length`: a marking on the
        // road between the nodes at (ax, az) and (bx, bz).
        "netpaint" if nums.len() >= 9 => {
            if let Some(doc) = &mut app.doc {
                let mut kind = arg.split_whitespace().find(|w| w.parse::<f32>().is_err()).unwrap_or("arrow_straight").to_string();
                // A picture file is taken into the project, as the panel takes it.
                if std::path::Path::new(&kind).is_file() {
                    if let Ok(k) = dz_core::pictures::import(&mut doc.world.pictures, std::path::Path::new(&kind)) {
                        kind = k;
                    }
                }
                let net = &mut doc.world.road_net;
                let (a, b) = (net.nearest_node([nums[0], nums[1]], 2.0), net.nearest_node([nums[2], nums[3]], 2.0));
                if let Some(e) = net.edges.iter_mut().find(|e| Some(e.a) == a && Some(e.b) == b || Some(e.a) == b && Some(e.b) == a) {
                    e.marks.push(dz_core::road_net::RoadMark { kind, along: nums[4], across: nums[5], angle: nums[6], width: nums[7], length: nums[8] });
                }
            }
        }
        // `netmark x z ox oz stop|triangles|blocks|none [offset angle shift length thick]`: the line where the road towards
        // (ox, oz) enters the node at (x, z), and where it lies.
        "netmark" if nums.len() >= 4 => {
            if let Some(doc) = &mut app.doc {
                use dz_core::road_net::Marking;
                let kind = match arg.split_whitespace().find(|w| w.parse::<f32>().is_err()).unwrap_or("") { "stop" => Marking::Stop, "triangles" => Marking::GiveWayTriangles, "blocks" => Marking::GiveWayBlocks, _ => Marking::None };
                let net = &mut doc.world.road_net;
                if let Some(node) = net.nearest_node([nums[0], nums[1]], 2.0) {
                    let pos = |id: u64| net.node(id).map_or([f32::MAX; 2], |n| n.pos);
                    let toward = |e: &dz_core::road_net::NetEdge| { let o = pos(if e.a == node { e.b } else { e.a }); (o[0] - nums[2]).hypot(o[1] - nums[3]) };
                    let edge = net.edges.iter().filter(|e| e.a == node || e.b == node).min_by(|a, b| toward(a).total_cmp(&toward(b))).map(|e| e.id);
                    if let Some(e) = edge {
                        net.set_marking(e, node, kind);
                        // Then the distance from the edge and the angle, when given.
                        let mut place = net.mark_place(e, node);
                        if let Some(o) = nums.get(4) { place.offset = *o; }
                        if let Some(a) = nums.get(5) { place.angle = *a; }
                        // And the shift along it, its length and thickness.
                        if let Some(s) = nums.get(6) { place.shift = *s; }
                        if let Some(l) = nums.get(7) { place.length = *l; }
                        if let Some(t) = nums.get(8) { place.thick = *t; }
                        net.set_mark_place(e, node, place);
                    }
                }
            }
        }
        // Text typed into the focused field.
        "type" => app.synthetic.push(egui::Event::Text(arg)),
        // Puts words into the search of the Details; without any it is cleared.
        "detailsearch" => app.details_filter = arg,
        // Team work: `team` opens its window, `teamname n`, `teamstart folder`, `teamsend`,
        // `teammerge` reads the oldest waiting changes and `teammergego` merges them.
        "team" => {
            app.team.open = true;
            crate::team_ui::refresh(app);
        }
        "teamname" => app.settings.team_name = arg,
        // Team work in memory only, for checks: who works here, who made modifier n, and the
        // owner of the selected object's layer (unlocked for this person).
        "teamme" => if let Some(d) = app.doc.as_mut() { d.world.team_me = arg.clone(); d.world.note_authors(); },
        "setauthor" => {
            let (n, name) = arg.split_once(' ').unwrap_or((arg.as_str(), ""));
            if let Some(d) = app.doc.as_mut() {
                // `g0` is the first generator, `0` the first terrain modifier.
                let id = match n.strip_prefix('g') {
                    Some(g) => g.parse::<usize>().ok().and_then(|n| d.world.generators.get(n)).map(|g| g.id),
                    None => n.parse::<usize>().ok().and_then(|n| d.world.modifiers.get(n)).map(|m| m.id),
                };
                if let Some(id) = id { d.world.set_author(id, name); }
            }
        }
        "layerowner" => {
            if let (Some(id), Some(d)) = (app.selection.iter().next().copied(), app.doc.as_mut()) {
                if let Some(l) = d.world.objects.get(id).map(|o| o.layer() as usize) {
                    if let Some(layer) = d.world.object_layers.get_mut(l) { layer.owner = arg.clone(); let n = layer.name.clone(); d.world.team_unlocked.insert(n); }
                }
            }
        }
        "gendelete" => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.generators.get(nums.first().map_or(0, |v| *v as usize))).map(|g| g.id) {
                crate::deleting::request(app, crate::deleting::Target::Generator(id));
            }
        }
        "logtail" => {
            for l in app.log.iter().rev().take(4) { eprintln!("LOG {}", l.text); }
            if let Some(d) = &app.doc { eprintln!("TEAM me={} pushed={} seen={} sel={}", d.world.team_me, d.history.pushed, app.team_seen, app.selection.len()); }
        }
        "teamstart" => crate::team_ui::start(app, arg),
        "teamsend" => crate::team_ui::send(app),
        "teammerge" => {
            crate::team_ui::refresh(app);
            if let Some((f, _)) = crate::team_ui::first_waiting(app) {
                crate::team_ui::begin_merge(app, f);
            }
        }
        "teammergeall" => {
            crate::team_ui::refresh(app);
            crate::team_ui::begin_merge_all(app);
        }
        "teammergego" => crate::team_ui::finish_merge(app),
        // `teamgive name` gives the selected objects to a layer of `name`.
        "teamgive" => crate::team_ui::give_selection(app, arg),
        // `camproxy n`: the camera 2.5 m from proxy n of the first object, a little above it,
        // looking at it.
        "camproxy" => {
            let n = nums.first().map(|v| *v as usize).unwrap_or(0);
            let found = app.doc.as_ref().and_then(|d| {
                let (_, o) = d.world.objects.iter().next()?;
                let path = d.world.objects.models[o.model as usize].path.clone();
                Some((*o, path))
            });
            if let Some((o, path)) = found {
                let (ctx, db) = (app.ctx.clone(), app.db.clone());
                if let Some(list) = app.proxies.get(&path, &db, &ctx) {
                    if let Some(p) = list.get(n) {
                        let world = &app.doc.as_ref().unwrap().world;
                        let info = db.get(&path);
                        let (m, y) = placed_matrix(&o, &info, &world.height, ObjectStore::origin_y(&o, &world.height));
                        let (_, at) = crate::proxies::place(&m, [o.x, y, o.z], p);
                        eprintln!("PROXY {n} {} at {:?}", app.proxies.models[p.model as usize], at);
                        // From the side of the building's middle, where the room is.
                        let (dx, dz) = (o.x - at[0], o.z - at[2]);
                        let l = dx.hypot(dz).max(0.01);
                        let (dx, dz) = (dx / l, dz / l);
                        app.camera.pos = [at[0] + dx * 2.2, at[1] + 1.4, at[2] + dz * 2.2];
                        app.camera.yaw = (-dx).atan2(-dz);
                        app.camera.pitch = -28f32.to_radians();
                    }
                }
            }
        }
        // Clicks lengthen the selected route at its "start" or "end".
        "routeextend" => app.line.extend = match arg.as_str() { "start" => Some(true), "end" => Some(false), _ => None },
        "routepts" => {
            if let Some(d) = &app.doc {
                for r in &d.world.routes {
                    let f = |p: &[f32; 2]| format!("({:.0},{:.0})", p[0], p[1]);
                    eprintln!("ROUTEPTS {:?} points={} fitted={} center {}..{}", r.name, r.points.iter().map(f).collect::<Vec<_>>().join(" "), r.fitted.iter().map(f).collect::<Vec<_>>().join(" "), r.centerline.first().map(f).unwrap_or_default(), r.centerline.last().map(f).unwrap_or_default());
                }
            }
        }
        "routes" => {
            if let Some(d) = &app.doc {
                for r in &d.world.routes {
                    eprintln!("ROUTE {:?} family={} points={} center={} objects={} terrain={} alive={}", r.name, r.family, r.points.len(), r.centerline.len(), r.objects.len(), r.terrain_route, r.objects.iter().filter(|i| d.world.objects.get(**i).is_some()).count());
                }
                eprintln!("ROUTES total={} objects={} selected={:?} point={:?}", d.world.routes.len(), d.world.objects.len(), app.line.selected_route, app.line.selected_point);
            }
        }
        "routemove" if nums.len() >= 4 => {
            let (r, p) = (nums[0] as usize, nums[1] as usize);
            if let Some(route) = app.doc.as_mut().and_then(|d| d.world.routes.get_mut(r)) {
                let before = route.points.clone();
                route.points[p] = [nums[2], nums[3]];
                app.refit_route(r, before);
            }
        }
        // `routejoin <route> <0 start|1 end> <route> <0|1>` joins two roads at those ends.
        "routejoin" if nums.len() >= 4 => crate::joining::join_routes(app, nums[0] as usize, nums[1] > 0.0, nums[2] as usize, nums[3] > 0.0),
        "routejoinarm" => { app.mode = Mode::Lines; app.line.action = LineAction::Edit; app.line.selected_route = nums.first().map(|v| *v as usize); app.line.join_armed = true; }
        "routedelete" => app.delete_route(nums.first().map(|v| *v as usize).unwrap_or(0)),
        "routeroad" if nums.len() >= 4 => {
            app.mode = Mode::Lines;
            app.line.action = LineAction::Road;
            app.line.points = nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            finish_line(app);
        }
        "genadd" => {
            let index: usize = arg.split_whitespace().next().and_then(|v| v.parse().ok()).unwrap_or(0);
            if let Some(id) = app.built_in.get(index).map(|g| g.id) {
                let drop = nums.get(1..3).map(|p| crate::library_ui::Dropped { shape: None, route: None, at: [p[0], p[1]] });
                crate::library_ui::add_instance(app, id, drop);
            }
        }
        "gens" => {
            if let Some(d) = &app.doc {
                for g in &d.world.generators {
                    let models: std::collections::HashSet<u32> = g.objects.iter().filter_map(|i| d.world.objects.get(*i)).map(|o| o.model).collect();
                    eprintln!("GEN {} {:?} kind={} target={:?} objects={} alive={} models={}", g.id, g.name, g.kind.type_name(), g.target, g.objects.len(), g.objects.iter().filter(|i| d.world.objects.get(**i).is_some()).count(), models.len());
                    // The water it keeps: the middle and size of each pond or lake.
                    for p in &g.ponds {
                        let n = p.points.len().max(1) as f32;
                        let (x, z) = p.points.iter().fold((0.0, 0.0), |a, q| (a.0 + q[0] / n, a.1 + q[1] / n));
                        let span = p.points.iter().map(|q| (q[0] - x).hypot(q[1] - z)).fold(0.0, f32::max);
                        eprintln!("POND {} {x:.0} {z:.0} {span:.0}", g.id);
                    }
                }
                eprintln!("GENS total={} objects={}", d.world.generators.len(), d.world.objects.len());
            }
        }
        "genfill" => {
            let name = dz_core::gen::forest_preset_names().into_iter().nth(nums.first().map_or(1, |v| *v as usize)).unwrap_or_default();
            if let Some(dz_core::library::GeneratorKind::Forest(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) { x.layers = vec![dz_core::library::ForestLayer { preset: name, density_per_ha: nums.get(1).copied().unwrap_or(0.0), ..Default::default() }]; }
        }
        // `exportto FOLDER`: only the configs; `exportall FOLDER`: the whole map.
        "exportto" | "exportall" => {
            if let Some(d) = &app.doc {
                let all = cmd == "exportall";
                let opts = dz_core::export::ExportOptions { root: std::path::PathBuf::from(arg.trim()), layers: all, world: all, config: true, source: false, rebuild_roads: false };
                match dz_core::export::run(&d.world, &app.db, &opts, &dz_core::Job::default()) {
                    Ok(r) => eprintln!("GENSTATS export tiles={} rvmats={}", r.tiles, r.rvmats),
                    Err(e) => eprintln!("GENSTATS export failed {e:#}"),
                }
            }
        }
        "keypoints" => {
            if let Some(d) = &app.doc {
                eprintln!("GENSTATS keypoints {} {:?}", d.world.keypoints.len(), d.world.keypoints.first());
            }
        }
        // `townsigns [INDEX]`, `townsigns off`: signs with the names of places;
        // `townsigns models [INDEX]`: only their models; `townsigns drop`: the unused ones go;
        // `townsigns style ID`; `signkit STYLE` and `signkit save NAME`: the window of styles.
        "townsigns" if arg.trim().starts_with("models") => app.make_sign_models(arg.trim()[6..].trim().parse().ok()),
        "townsigns" if arg.trim().starts_with("style ") => crate::sign_ui::choose(app, arg.trim()[6..].trim()),
        "townsigns" if arg.trim() == "drop" => app.drop_sign_models(),
        "signkit" => match arg.trim().strip_prefix("save ") {
            Some(name) => crate::sign_ui::save_as(app, name),
            None => crate::sign_ui::open_window(app, None, arg.trim()),
        },
        "townsigns" if arg.trim() == "off" => app.remove_town_signs(None),
        "townsigns" => app.make_town_signs(arg.trim().parse().ok()),
        "keypointadd" if nums.len() >= 2 => app.add_keypoint(nums[0], nums[1]),
        "saveto" => { app.save(Some(std::path::PathBuf::from(arg.trim()))); }
        "mapid" => { if let Some(d) = app.doc.as_mut() { d.world.meta.map_id = arg.trim().to_string(); } }
        "backupnow" => app.start_backup(true),
        "showset" if arg.starts_with("shapes") => app.show_shapes = nums.first().is_some_and(|v| *v > 0.0),
        "showset" if arg.starts_with("lines") => app.show_lines = nums.first().is_some_and(|v| *v > 0.0),
        "showset" if arg.starts_with("objects") => app.show_objects = nums.first().is_some_and(|v| *v > 0.0),
        "showset" if arg.starts_with("grass") => app.show_grass = nums.first().is_some_and(|v| *v > 0.0),
        "showset" if arg.starts_with("modmarkers") => app.show_modifier_markers = nums.first().is_some_and(|v| *v > 0.0),
        "showset" if arg.starts_with("roadmarkers") => app.show_road_markers = nums.first().is_some_and(|v| *v > 0.0),
        "riverjoin" => {
            if let Some(dz_core::library::GeneratorKind::River(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) { x.join_offset = nums[0]; }
        }
        "gencount" => {
            if let Some(d) = &app.doc {
                if let Some(g) = d.world.generators.last() {
                    let mut c = std::collections::BTreeMap::<String, usize>::new();
                    for o in g.objects.iter().filter_map(|i| d.world.objects.get(*i)) { *c.entry(d.world.objects.model_path(o).rsplit('\\').next().unwrap_or("").to_string()).or_default() += 1; }
                    eprintln!("GENSTATS models {c:?} removed={} objects_total={} modifier={:?}", g.removed.len(), d.world.objects.len(), g.modifier);
                    for o in g.objects.iter().take(14).filter_map(|i| d.world.objects.get(*i)) { eprintln!("GENSTATS obj {} at {} {} y {} yaw {} pitch {} s {}", d.world.objects.model_path(o).rsplit('\\').next().unwrap_or(""), o.x, o.z, o.elevation, o.yaw, o.pitch, o.scale); }
                }
            }
        }
        // `groundexport <hole> <margin> <folder>`: writes the ground round hole number `hole`
        // (from 1) into `folder`, as the Holes tool does.
        "groundexport" if nums.len() >= 2 => {
            let folder = arg.splitn(3, ' ').nth(2).unwrap_or("").trim().to_string();
            let cells = app.doc.as_ref().and_then(|d| dz_core::holes::groups(&d.world.holes).get((nums[0] as usize).saturating_sub(1)).cloned());
            app.ground_parts.margin = nums[1];
            match cells {
                Some(cells) => {
                    crate::ground_ui::export_into(app, &cells, folder.into());
                    if let Some(p) = app.doc.as_ref().and_then(|d| d.world.ground_parts.last()) { eprintln!("GROUND {} origin {:?} area {:?} status {}", p.name, p.origin, p.area, app.status); }
                }
                None => eprintln!("GROUND no hole {}", nums[0]),
            }
        }
        // `groundput <part> <model>`: puts `model` in the place of exported ground `part` (from 1).
        "groundput" if !nums.is_empty() => {
            let model = arg.split_whitespace().nth(1).unwrap_or("").to_string();
            let part = app.doc.as_mut().and_then(|d| d.world.ground_parts.get_mut((nums[0] as usize).saturating_sub(1))).map(|p| {
                p.model = model;
                p.clone()
            });
            if let Some(p) = part {
                crate::ground_ui::put_in_place(app, &p);
                eprintln!("GROUNDPUT {} at {:?} selected {:?}", p.model, p.origin, app.selection);
            }
        }
        // Runs generator nums[0] again, or the last one with `last`.
        // No generator selected, so commands that work on the selected one take the whole map's.
        "gennone" => app.selected_generator = None,
        // `gensel 0`: selects the generator at that place in the list.
        "gensel" => app.selected_generator = app.doc.as_ref().and_then(|d| d.world.generators.get(nums.first().map_or(0, |v| *v as usize))).map(|g| g.id),
        "genrun" => {
            let last = app.doc.as_ref().map_or(0, |d| d.world.generators.len().saturating_sub(1));
            // Several numbers run as if clicked one after another: those after the first wait.
            // Between them `cancel` presses Cancel, and `sleep:800` lets the task run meanwhile.
            for word in if arg.is_empty() { "0" } else { arg.as_str() }.split_whitespace() {
                if word == "cancel" { app.cancel_task(); continue; }
                if let Some(ms) = word.strip_prefix("sleep:").and_then(|v| v.parse().ok()) {
                    std::thread::sleep(std::time::Duration::from_millis(ms));
                    continue;
                }
                let index = if word == "last" { last } else { word.parse().unwrap_or(0) };
                if let Some(id) = app.doc.as_ref().and_then(|d| d.world.generators.get(index)).map(|g| g.id) {
                    crate::library_ui::run_generator(app, id);
                }
            }
            eprintln!("GENQUEUE running={:?} waiting={:?}", app.task.as_ref().map(|t| t.title.clone()), app.gen_queue);
        }
        // genfields <style> {settings}: the last generator, which must be Fields.
        "genfields" => {
            let (style, set) = arg.split_once(' ').unwrap_or((&arg, "{}"));
            if let Some(dz_core::library::GeneratorKind::Fields(f)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                f.set_style(style.parse().unwrap_or(0));
                if let (Ok(mut now), Ok(serde_json::Value::Object(new))) = (serde_json::to_value(&*f), serde_json::from_str(set)) {
                    for (k, v) in new { now[k] = v; }
                    if let Ok(v) = serde_json::from_value(now) { *f = v; }
                }
            }
        }
        "genforest" => {
            let project: Option<forest_core::preset::ForestProject> = std::fs::read(&arg).ok().and_then(|b| serde_json::from_slice(&b).ok());
            if let (Some(p), Some(d)) = (project, app.doc.as_mut()) {
                if let Some(dz_core::library::GeneratorKind::Forest(f)) = d.world.generators.last_mut().map(|g| &mut g.kind) { f.project = p; }
            }
        }
        "shapeadd" if nums.len() >= 6 => {
            app.shape.tool = ShapeTool::Polygon;
            app.shape.points = nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            app.finish_shape();
            app.shape.tool = ShapeTool::Edit;
        }
        "lineadd" if nums.len() >= 4 => {
            app.shape.tool = ShapeTool::Polyline;
            app.shape.points = nums.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
            app.finish_shape();
            app.shape.tool = ShapeTool::Edit;
        }
        "routewater" => {
            // A short road over the narrowest water found, for trying out bridges.
            let Some(d) = &app.doc else { return };
            let (w, h, cell) = (d.world.base.cols, d.world.base.rows, d.world.base.cell);
            let at = |i: usize, j: usize| d.world.base.at(i, j);
            let bank = (20.0 / cell).ceil() as usize;
            let mut found = None;
            'scan: for j in (bank * 4..h - bank * 4).step_by(4) {
                let mut i = bank * 4;
                while i < w - bank * 4 {
                    if at(i, j) > 2.0 && at(i + 1, j) <= 0.0 {
                        let mut k = i + 1;
                        while k < w - 1 && at(k, j) <= 0.0 { k += 1; }
                        let span = (k - i) as f32 * cell;
                        if (25.0..=90.0).contains(&span) && k + bank * 3 < w && at(k + bank * 2, j) > 2.0 && at(i - bank * 2, j) > 2.0 && at(i - bank * 2, j) < 25.0 && at(k + bank * 2, j) < 25.0 {
                            found = Some(((i - bank * 3) as f32 * cell, j as f32 * cell, (k + bank * 3) as f32 * cell));
                            break 'scan;
                        }
                        i = k;
                    }
                    i += 1;
                }
            }
            eprintln!("WATER {found:?}");
            if let Some((a, z, b)) = found {
                app.mode = Mode::Lines;
                app.line.action = LineAction::Road;
                app.line.points = vec![[a, z], [b, z]];
                finish_line(app);
            }
        }
        "routebridge" => app.line.routing.bridge_over_forbidden = arg == "1",
        "genstats" => {
            if let Some(d) = &app.doc {
                if let Some(g) = d.world.generators.last() {
                    let road = d.world.routes.last().map(|r| r.centerline.clone()).unwrap_or_default();
                    let dist = |x: f32, z: f32| road.windows(2).map(|s| {
                        let (ax, az, bx, bz) = (s[0][0], s[0][1], s[1][0], s[1][1]);
                        let l = (bx - ax).powi(2) + (bz - az).powi(2);
                        let t = (((x - ax) * (bx - ax) + (z - az) * (bz - az)) / l.max(1e-6)).clamp(0.0, 1.0);
                        ((x - ax - t * (bx - ax)).powi(2) + (z - az - t * (bz - az)).powi(2)).sqrt()
                    }).fold(f32::MAX, f32::min);
                    let mut near = f32::MAX;
                    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                    for o in g.objects.iter().filter_map(|i| d.world.objects.get(*i)) {
                        near = near.min(dist(o.x, o.z));
                        b = [b[0].min(o.x), b[1].min(o.z), b[2].max(o.x), b[3].max(o.z)];
                    }
                    eprintln!("GENSTATS {} n={} road_min={near} bounds={b:?}", g.name, g.objects.len());
                }
            }
        }
        "genset" => {
            use dz_core::library::GeneratorKind as K;
            let models: Vec<(String, f32)> = arg.split(',').map(|m| (m.to_string(), 1.0)).collect();
            if let Some(g) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()) {
                match &mut g.kind {
                    K::Area(x) => x.objects.models = models,
                    K::Line(x) => x.objects.models = models,
                    K::Fence(x) => { x.model = models[0].0.clone(); x.start_model = models[0].0.clone(); x.flip_end = true; x.end_model = models[0].0.clone(); }
                    K::Scatter(x) => x.models = models,
                    // `levees`: earth banks along the river.
                    K::River(x) => x.levees.on = arg.trim() == "levees",
                    // What the dam is built of: earth, stone or concrete.
                    K::Dam(x) if arg.trim() == "kirov" => {
                        x.kind = dz_core::dams::DamKind::Hydro;
                        x.hydro.body = dz_core::hydro_dam::DamBody::Kirov;
                    }
                    K::Dam(x) => x.kind = dz_core::dams::DamKind::ALL.into_iter().find(|k| k.name().to_ascii_lowercase().starts_with(arg.trim())).unwrap_or_default(),
                    // `{"fill":0.7,"min_ha":1}`: settings of the lakes, as JSON.
                    K::Lakes(x) => {
                        if let (Ok(mut now), Ok(serde_json::Value::Object(new))) = (serde_json::to_value(&*x), serde_json::from_str::<serde_json::Value>(&arg)) {
                            for (k, v) in new { now[k] = v; }
                            if let Ok(v) = serde_json::from_value(now) { *x = v; }
                        }
                    }
                    // `{"icicles":true}`: any of its settings, as JSON.
                    K::Snow(x) if arg.trim().starts_with('{') => {
                        if let (Ok(mut now), Ok(serde_json::Value::Object(new))) = (serde_json::to_value(&*x), serde_json::from_str::<serde_json::Value>(&arg)) {
                            for (k, v) in new { now[k] = v; }
                            if let Ok(v) = serde_json::from_value(now) { *x = v; }
                        }
                    }
                    // Its texture, material, normal map and shine; or the snow of Sakhal.
                    K::Snow(x) => {
                        x.sakhal = arg == "sakhal";
                        let mut own = models.iter().map(|m| m.0.clone()).filter(|_| !x.sakhal);
                        for field in [&mut x.texture, &mut x.material, &mut x.finish.normal, &mut x.finish.shine] {
                            *field = own.next().unwrap_or_default();
                        }
                    }
                    K::Ivy(x) => {
                        if let (Ok(mut now), Ok(serde_json::Value::Object(new))) = (serde_json::to_value(&*x), serde_json::from_str::<serde_json::Value>(&arg)) {
                            for (k, v) in new { now[k] = v; }
                            if let Ok(v) = serde_json::from_value(now) { *x = v; }
                        }
                    }
                    _ => {}
                }
            }
        }
        // A wicket of model `arg` at nums[0] metres, and gates where roads cross, on the last fence.
        "fencegate" => {
            if let Some(dz_core::library::GeneratorKind::Fence(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                let model = arg.split_whitespace().nth(1).unwrap_or("").to_string();
                x.openings.push(dz_core::library::FenceOpening { at: nums.first().copied().unwrap_or(10.0), model: model.clone(), ..Default::default() });
                x.road_gate = Some(dz_core::library::FenceOpening { gate: true, two_leaves: true, left: model.clone(), right: model, width: 8.0, ..Default::default() });
            }
        }
        // Postboxes and bins at nums[0] of the wickets and gates of the last fence.
        "fenceprops" => {
            if let Some(dz_core::library::GeneratorKind::Fence(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                x.gate_object_share = nums.first().copied().unwrap_or(1.0);
            }
        }
        // Ends the stretches of the last fence with shorter pieces, of model `arg` if given.
        "fenceshort" => {
            if let Some(dz_core::library::GeneratorKind::Fence(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                x.fill_with_shorter = true;
                x.short_piece = arg.clone();
            }
        }
        // An empty gap, or a damaged stretch of model `arg` (or the damaged pieces found), at
        // nums[0] metres and nums[1] long, on the last fence.
        "fencehole" | "fencedamage" => {
            if let Some(dz_core::library::GeneratorKind::Fence(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                use dz_core::library::OpeningKind;
                let kind = if cmd == "fencehole" { OpeningKind::Gap } else { OpeningKind::Damaged };
                let damaged_model = arg.split_whitespace().nth(2).unwrap_or("").to_string();
                x.openings.push(dz_core::library::FenceOpening { kind, at: nums.first().copied().unwrap_or(10.0), width: nums.get(1).copied().unwrap_or(0.0), damaged_model, ..Default::default() });
            }
        }
        "genobjs" => {
            if let Some(d) = &app.doc {
                if let Some(g) = d.world.generators.last() {
                    for id in &g.objects { if let Some(o) = d.world.objects.get(*id) { eprintln!("GOBJ {:.2} {:.2} {:.1} {}", o.x, o.z, o.yaw, d.world.objects.model_path(o)); } }
                }
            }
        }
        // Sets the surfaces a texture tile may hold and tells how many tiles hold more.
        "tilelimit" => {
            if let Some(d) = app.doc.as_mut() {
                if let Some(n) = nums.first() { d.world.meta.max_tile_surfaces = *n as u8; }
                eprintln!("GENSTATS tiles_over={} limit={}", dz_core::mask_limit::scan(&d.world).len(), d.world.meta.max_tile_surfaces);
            }
        }
        // "padfollow 1|0" on the selection; "lift d" raises the selection by d metres.
        "padfollow" => { let ids: Vec<u32> = app.selection.iter().copied().collect(); app.set_pad_follow(&ids, nums.first().is_some_and(|v| *v > 0.0)); }
        "lift" if !nums.is_empty() => {
            if let Some(d) = app.doc.as_mut() {
                let ids: Vec<u32> = app.selection.iter().copied().collect();
                for id in ids {
                    if let Some(mut o) = d.world.objects.get(id).copied() { o.elevation += nums[0]; d.world.objects.update(id, o); d.world.sync_attached(id); }
                }
            }
            app.whole_height_changed();
        }
        // Opens the export window, or with a folder writes every part into it.
        "exportfiles" => {
            if let Some(part) = arg.strip_prefix("only:") {
                use crate::exporting::Part;
                let p = match part { "asc" => Part::Heightmap, "sat" => Part::Satellite, "mask" => Part::Mask, "cfg" => Part::Layers, "shp" => Part::Shapes, _ => Part::Objects };
                crate::exporting::open(app, Some(p));
            } else if arg.is_empty() {
                crate::exporting::open(app, None);
            } else {
                let mut s = crate::exporting::ExportSettings { folder: arg.to_string(), shapes_on: true, ..Default::default() };
                s.heightmap.cell = 16.0;
                s.mask.image.size = 1024;
                s.satellite.image.tiles = 2;
                s.objects.split_by_layer = true;
                app.settings.export = s;
                crate::exporting::run(app, None);
            }
        }
        // Where a line from (x0, z) eastward first comes up out of the sea.
        "coast" if nums.len() >= 2 => {
            if let Some(d) = &app.doc {
                let w = &d.world;
                let x = (0..20000).map(|k| nums[0] + k as f32).find(|x| w.height.sample(*x, nums[1]) > w.meta.sea_level);
                eprintln!("COAST z={} x={:?} sea={}", nums[1], x, w.meta.sea_level);
            }
        }
        "about" => app.dialog = crate::app::Dialog::About,
        "settings" => crate::panels::open_settings(app, ctx, &arg),
        "occlusion" => app.settings.occlusion = arg != "0",
        "minizoom" => { app.minimap_zoom = nums.first().copied().unwrap_or(1.0).max(1.0); app.minimap_panned = false; }
        "viewstats" => {
            let d = &app.view3.draw;
            eprintln!("MEM {arg} {}", app.renderer.lock().unwrap().memory_report());
            let shadow_cnt: usize = d.shadow_cascades.iter().map(|c| c.len() / 16).sum();
            eprintln!("VIEWSTATS {arg} occlusion={} frame_ms={:.1} models={} impostors={} shadow={} occluded={} occluders={} gpu_mb={}", app.settings.occlusion, app.frame_ms, d.instances.len() / 16, d.impostors.len() / 8, shadow_cnt, app.view3.occluded, app.view3.occluders, app.renderer.lock().unwrap().gpu_bytes() >> 20);
        }
        // The camera `arg2` metres from the first object whose model path holds `arg1`.
        "gotomodel" => {
            let mut words = arg.split_whitespace();
            let (part, dist) = (words.next().unwrap_or("").to_ascii_lowercase(), words.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(40.0));
            if let Some(d) = &app.doc {
                if let Some(o) = d.world.objects.iter().map(|(_, o)| *o).find(|o| d.world.objects.model_path(o).to_ascii_lowercase().contains(&part)) {
                    let g = d.world.height.sample(o.x, o.z);
                    app.camera.pos = [o.x - dist, g + 2.0, o.z - dist];
                    app.camera.look_at([o.x, g + 3.0, o.z]);
                    eprintln!("GOTO {}", d.world.objects.model_path(&o));
                }
            }
        }
        "reveal" => app.show_in_browser(&arg),
        "padstat" => {
            if let Some(d) = &app.doc {
                for id in &app.selection {
                    if let Some(o) = d.world.objects.get(*id) {
                        let m = d.world.modifiers.iter().find(|m| m.attached == Some(*id));
                        eprintln!("GENSTATS pad object_y={:.2} ground={:.2} base={:.2} absolute={} follow={:?} target={:?}", dz_core::objects::ObjectStore::origin_y(o, &d.world.height), d.world.height.sample(o.x, o.z), d.world.base.sample(o.x, o.z), o.flags & dz_core::objects::FLAG_ABSOLUTE != 0, m.map(|m| m.follow), m.and_then(|m| m.target));
                    }
                }
            }
        }
        // Selects the last generator and waits for a click placing its opening n.
        "pickopening" => {
            if let Some(id) = app.doc.as_ref().and_then(|d| d.world.generators.last()).map(|g| g.id) {
                app.selected_generator = Some(id);
                app.pick_opening = Some((id, nums.first().map(|v| *v as usize).unwrap_or(0)));
            }
        }
        "fencegap" => {
            if let Some(dz_core::library::GeneratorKind::Fence(x)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) { x.spacing = nums[0]; }
        }
        "wholeobj" => {
            // What a click on the first object of a route or generator selects.
            if let Some(d) = &app.doc {
                let target = if arg == "route" { d.world.routes.last().and_then(|r| r.objects.first().copied()) } else { d.world.generators.last().and_then(|g| g.objects.first().copied()) };
                let owner = target.and_then(|id| owner_of(&d.world, id));
                if let Some((w, ids)) = owner {
                    eprintln!("GENSTATS whole {w:?} n={}", ids.len());
                    app.selection = ids.into_iter().collect();
                    app.selected_generator = if let SelectedWhole::Generator(id) = w { Some(id) } else { None };
                    app.whole = Some(w);
                    app.selection_rev += 1;
                }
            }
        }
        "deletesel" => app.delete_selection(),
        "underflag" => app.toggle_underground(),
        "undercount" => {
            if let Some(d) = &app.doc {
                eprintln!("GENSTATS underground={}", d.world.objects.iter().filter(|(_, o)| o.flags & dz_core::objects::FLAG_UNDERGROUND != 0).count());
            }
        }
        "holetool" => {
            app.mode = Mode::Landscape;
            app.hole_tool = true;
        }
        "holepaint" if nums.len() >= 2 => {
            app.hole_radius = nums.get(2).copied().unwrap_or(8.0);
            paint_holes(app, nums[0], nums[1], false);
            if let Some(before) = app.hole_before.take() {
                if let Some(d) = &mut app.doc { d.history.push(t("Terrain holes"), Change::Holes(before)); eprintln!("GENSTATS holes={}", d.world.holes.len()); }
            }
        }
        "contours" => { app.show_contours = true; app.contour_interval = nums.first().copied().unwrap_or(10.0); }
        "camunder" => app.camera_under = true,
        "gradecfg" if nums.len() >= 4 => {
            if let Some(i) = app.doc.as_ref().map(|d| d.world.routes.len() - 1) {
                // As the panel does: the routes before the change, for one undo step.
                let before = app.doc.as_ref().map(|d| d.world.routes.clone()).unwrap_or_default();
                app.begin_grading_edit(before);
                if let Some(r) = app.doc.as_mut().map(|d| &mut d.world.routes[i]) {
                    r.grading.embankment = nums[0] != 0.0;
                    r.grading.raise = nums[1];
                    r.grading.ditch_depth = nums[2];
                    r.grading.max_grade = nums[3];
                }
                app.route_grading_changed(i);
            }
        }
        "gradeinfo" => {
            if let Some(d) = &app.doc {
                if let Some(r) = d.world.routes.last() {
                    let p = r.centerline.get(r.centerline.len() / 2).copied().unwrap_or([0.0, 0.0]);
                    eprintln!("GRADEINFO raise={} embankment={} height_mid={:.2} modifiers={} undo={:?}", r.grading.raise, r.grading.embankment, d.world.height.sample(p[0], p[1]), d.world.modifiers.len(), d.history.undo_label());
                }
            }
        }
        "profile" if nums.len() >= 2 => {
            if let Some(d) = &app.doc {
                let h: Vec<String> = (0..12).map(|k| format!("{:.2}", d.world.height.sample(nums[0], nums[1] + k as f32 * 4.0))).collect();
                eprintln!("GENSTATS profile {}", h.join(" "));
            }
        }
        "railcut" if nums.len() >= 2 => {
            app.line.rail_routing.max_cut = nums[0] as f64;
            app.line.rail_routing.max_fill = nums[1] as f64;
        }
        "routecheck" => {
            if let Some(d) = &app.doc {
                if let Some(r) = d.world.routes.last() {
                    let w = &d.world;
                    let (mut miss, mut cut, mut fill) = (0.0f32, 0.0f32, 0.0f32);
                    for p in &r.profile {
                        miss = miss.max((w.height.sample(p[0], p[1]) - p[2]).abs());
                        cut = cut.max(w.base.sample(p[0], p[1]) - p[2]);
                        fill = fill.max(p[2] - w.base.sample(p[0], p[1]));
                    }
                    let mut gap = 0.0f32;
                    for o in r.objects.iter().filter_map(|i| w.objects.get(*i)) {
                        gap = gap.max((ObjectStore::origin_y(o, &w.height) - w.height.sample(o.x, o.z)).abs());
                    }
                    eprintln!("GENSTATS check {:?} profile={} grade={} decks={} ground_miss={miss:.2} cut={cut:.2} fill={fill:.2} objects={} object_gap={gap:.2}", r.name, r.profile.len(), r.grade, r.decks.len(), r.objects.len());
                    if let Some(p) = r.profile.get(r.profile.len() / 2) { eprintln!("GENSTATS mid {:?}", p); }
                }
            }
        }
        // Makes route n look like one imported or built before routes kept their pieces.
        "routeforget" => {
            if let Some(r) = app.doc.as_mut().and_then(|d| d.world.routes.get_mut(nums.first().map(|v| *v as usize).unwrap_or(0))) { r.parts.clear(); r.fitted.clear(); }
        }
        "routeobjs" => {
            if let Some(d) = &app.doc {
                if let Some(r) = d.world.routes.get(nums.first().map(|v| *v as usize).unwrap_or(0)) {
                    for id in &r.objects { if let Some(o) = d.world.objects.get(*id) { eprintln!("ROBJ {id} {:.3} {:.3} {:.2} {}", o.x, o.z, o.yaw, d.world.objects.model_path(o)); } }
                }
            }
        }
        "routesel" => { app.line.selected_route = nums.first().map(|v| *v as usize); app.mode = Mode::Lines; app.line.action = LineAction::Edit; }
        "routepush" if nums.len() >= 3 => {
            if let Some(route) = app.doc.as_mut().and_then(|d| d.world.routes.get_mut(nums[0] as usize)) { route.points.push([nums[1], nums[2]]); }
        }
        "routefit" => {
            let r = nums.first().map(|v| *v as usize).unwrap_or(0);
            if let Some(before) = app.doc.as_ref().and_then(|d| d.world.routes.get(r)).map(|x| x.points.clone()) { app.refit_route(r, before); }
        }
        "routedecks" => {
            if let Some(d) = &app.doc {
                for r in &d.world.routes {
                    for k in &r.decks {
                        eprintln!("DECK {:?} from={:?} to={:?} height={}", r.name, k.from, k.to, k.height);
                    }
                }
            }
        }
        "genline" if !nums.is_empty() => {
            use dz_core::library::{GeneratorKind as K, LineMode};
            if let Some(g) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()) {
                let line = match &mut g.kind { K::Fence(x) => Some(&mut x.line), K::PowerLine(x) => Some(&mut x.line), K::River(x) => Some(&mut x.line), _ => None };
                if let Some(l) = line { l.offset = nums[0]; l.mode = if nums.get(1) == Some(&1.0) { LineMode::Bezier } else { LineMode::Polyline }; }
            }
        }
        "genmodels" => {
            if let Some(dz_core::library::GeneratorKind::Scatter(s)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                s.models = arg.split(',').map(|m| (m.to_string(), 1.0)).collect();
            }
        }
        "genpower" => {
            if let (Some(dz_core::library::GeneratorKind::PowerLine(p)), Ok(text)) = (app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind), std::fs::read(&arg)) {
                match dz_core::library::parse_powerlines(&String::from_utf8_lossy(&text), "test") { Ok(x) => *p = x, Err(e) => eprintln!("POWER {e}") }
            }
        }
        "genskip" => {
            let picked = arg.split_whitespace().next().unwrap_or("").to_string();
            let picked = picked.strip_prefix('#').and_then(|i| i.parse::<usize>().ok()).and_then(|i| app.doc.as_ref()?.world.layers.get(i).map(|l| l.name.clone())).unwrap_or(picked);
            let picked = if picked == "@" { app.doc.as_ref().and_then(|d| {
                let (m, size) = (&d.world.mask, d.world.meta.size_m());
                let (c, r) = ((nums[2] / size * m.width as f32) as usize, ((1.0 - nums[3] / size) * m.height as f32) as usize);
                d.world.layers.get(m.data[r * m.width + c] as usize).map(|l| l.name.clone())
            }).unwrap_or_default() } else { picked };
            eprintln!("GENSTATS skip {picked}");
            if let Some(dz_core::library::GeneratorKind::Forest(f)) = app.doc.as_mut().and_then(|d| d.world.generators.last_mut()).map(|g| &mut g.kind) {
                f.skip_surfaces = vec![(picked, 10.0)];
                f.avoid_roads = nums.first().filter(|v| **v > 0.0).copied();
                f.avoid_buildings = nums.get(1).filter(|v| **v > 0.0).copied();
            }
        }
        "brushat" if nums.len() >= 2 => {
            app.place.brush = true;
            brush_objects(app, nums[0], nums[1], nums.get(2) == Some(&1.0));
            finish_place_stroke(app);
        }
        "report" => {
            let d = app.doc.as_ref();
            if let (Some(d), Some(id)) = (d, app.selection.iter().next()) {
                if let Some(o) = d.world.objects.get(*id) {
                    eprintln!("PICKED {}", d.world.objects.model_path(o));
                }
            }
            eprintln!("REPORT objects={} modifiers={} selection={} undo={:?} status={}", d.map(|d| d.world.objects.len()).unwrap_or(0), d.map(|d| d.world.modifiers.len()).unwrap_or(0), app.selection.len(), d.and_then(|d| d.history.undo_label().map(str::to_string)), app.status);
        }
        "quit" => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        _ => {}
    }
}

#[cfg(test)]
mod picking_tests {
    use super::*;

    #[test]
    fn markers_of_roads_and_of_the_rest_are_switched_on_their_own() {
        // Modifier 1 is of a road, 2 is not.
        let shown = |roads, others| { let m = ModifierMarkers::new(roads, others, [1].into_iter()); (m.shown(1), m.shown(2)) };
        for (roads, others) in [(true, true), (true, false), (false, true), (false, false)] {
            assert_eq!(shown(roads, others), (roads, others));
        }
    }

    fn obj(x: f32, z: f32, yaw: f32, pitch: f32, roll: f32) -> Obj {
        Obj { x, z, elevation: 0.0, yaw, pitch, roll, scale: 1.0, model: 0, flags: 0 }
    }

    /// A ramp rising 1 m in 4 m eastwards from x = 200, flat before it.
    fn ramp() -> dz_core::terrain::Heightmap {
        let mut h = dz_core::terrain::Heightmap::new(128, 128, 4.0, 0.0);
        for j in 0..128 { for i in 50..128 { h.set(i, j, (i - 50) as f32); } }
        h
    }

    /// A rock turned by hand keeps its rotation when moved over flat ground, while sticking
    /// to the ground.
    #[test]
    fn a_rock_turned_by_hand_keeps_its_rotation_on_flat_ground() {
        let h = dz_core::terrain::Heightmap::new(64, 64, 4.0, 10.0);
        let b = obj(50.0, 50.0, 30.0, 40.0, -70.0);
        let (yaw, pitch, roll) = stick_to_ground(&h, &b, [80.0, 90.0], 0.0);
        assert!((yaw - 30.0).abs() < 0.01 && (pitch - 40.0).abs() < 0.01 && (roll + 70.0).abs() < 0.01, "{yaw} {pitch} {roll}");
    }

    /// Moved onto a slope, a level object takes the slope, and one turned by hand turns only
    /// by as much as the ground does.
    #[test]
    fn sticking_follows_the_slope_without_losing_a_turn() {
        let h = ramp();
        let level = obj(100.0, 100.0, 0.0, 0.0, 0.0);
        let (_, p, r) = stick_to_ground(&h, &level, [300.0, 100.0], 0.0);
        let (sp, sr) = gen::slope_angles(&h, 300.0, 100.0, 0.0);
        assert!((p - sp).abs() < 0.01 && (r - sr).abs() < 0.01 && r.abs() > 5.0, "{p} {r}");
        let rock = obj(100.0, 100.0, 0.0, 60.0, 0.0);
        let (yaw, pitch, roll) = stick_to_ground(&h, &rock, [300.0, 100.0], 0.0);
        // The whole orientation turned by just the change of the ground's slope (0 to 26.6°),
        // whatever angles it is written with.
        let (m, m0) = (rotation(yaw, pitch, roll, 1.0), rotation(0.0, 60.0, 0.0, 1.0));
        let trace: f32 = (0..3).map(|i| m[i][0] * m0[i][0] + m[i][1] * m0[i][1] + m[i][2] * m0[i][2]).sum();
        let turned = ((trace - 1.0) * 0.5).clamp(-1.0, 1.0).acos().to_degrees();
        let slope = 0.25f32.atan().to_degrees();
        assert!((turned - slope).abs() < 1.0, "turned by {turned}, slope {slope} ({yaw} {pitch} {roll})");
    }

    /// A turn of a tilted rock while stuck to the ground keeps it tilted.
    #[test]
    fn turning_a_tilted_rock_keeps_its_tilt() {
        let h = dz_core::terrain::Heightmap::new(64, 64, 4.0, 10.0);
        let b = obj(50.0, 50.0, 0.0, 35.0, 0.0);
        let (yaw, pitch, _) = stick_to_ground(&h, &b, [50.0, 50.0], 90.0);
        assert!((yaw.rem_euclid(360.0) - 90.0).abs() < 0.5 && (pitch - 35.0).abs() < 0.5, "{yaw} {pitch}");
    }

    #[test]
    fn points_snap_to_whole_angle_steps() {
        // Almost east, 20 m away: east at the same length.
        let p = snap_direction([0.0, 0.0], [20.0, 1.5], 15.0);
        assert!((p[0] - 20.056).abs() < 0.01 && p[1].abs() < 1e-3, "{p:?}");
        // 50 degrees goes to 45.
        let q = snap_direction([10.0, 10.0], [10.0 + 50f32.to_radians().sin() * 8.0, 10.0 + 50f32.to_radians().cos() * 8.0], 15.0);
        let a = (q[0] - 10.0).atan2(q[1] - 10.0).to_degrees();
        assert!((a - 45.0).abs() < 1e-3, "{a}");
        assert_eq!(snap_direction([1.0, 1.0], [1.0, 1.0], 15.0), [1.0, 1.0]);
    }

    #[test]
    fn grass_footprint_follows_the_geometry_not_the_box() {
        // An L of thin walls 10 m long and 3 m high, and a roof 4 m up over a corner.
        let mut pos = Vec::new();
        let mut tri = Vec::new();
        let mut quad = |a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3]| {
            let n = pos.len() as u32;
            pos.extend([a, b, c, d]);
            tri.extend([n, n + 1, n + 2, n, n + 2, n + 3]);
        };
        quad([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 3.0, 0.0], [0.0, 3.0, 0.0]);
        quad([0.0, 0.0, 0.0], [0.0, 0.0, 10.0], [0.0, 3.0, 10.0], [0.0, 3.0, 0.0]);
        quad([6.0, 4.0, 6.0], [10.0, 4.0, 6.0], [10.0, 4.0, 10.0], [6.0, 4.0, 10.0]);
        let f = Footprint::of(&pos, &tri);
        assert!(f.low_at(5.0, 0.1) <= 0.0 && f.low_at(0.1, 5.0) <= 0.0, "under the walls");
        assert!(f.low_at(5.0, 5.0).is_infinite(), "inside the L, where the box would have been");
        assert_eq!(f.low_at(8.0, 8.0), 4.0, "under the roof it is high above the ground");
    }

    #[test]
    fn terrain_is_only_found_from_above() {
        let h = Heightmap::new(64, 64, 4.0, 10.0);
        let down = [0.0, -1.0, 0.0];
        let hit = pick_terrain(&h, [100.0, 30.0, 100.0], down, false).unwrap();
        assert!((hit[1] - 10.0).abs() < 0.01);
        assert!(pick_terrain(&h, [100.0, 5.0, 100.0], down, false).is_none());
        assert!(pick_terrain(&h, [100.0, 5.0, 100.0], [0.0, 1.0, 0.0], false).is_none());
    }

    #[test]
    fn box_selection_and_delete_work_on_multiple_terrain_modifiers() {
        let mut app = App::new(egui::Context::default());
        // Replace on empty ground picks all modifiers in the box.
        apply_box_selection(&mut app, BoxOp::Replace, Vec::new(), vec![10, 20]);
        assert_eq!(app.selected_modifiers.iter().copied().collect::<Vec<_>>(), vec![10, 20]);
        assert!(app.selection.is_empty());

        // Shift-box while modifiers are selected adds more modifiers without mixing in nearby objects.
        apply_box_selection(&mut app, BoxOp::Add, vec![1, 2], vec![30]);
        assert_eq!(app.selected_modifiers.iter().copied().collect::<Vec<_>>(), vec![10, 20, 30]);
        assert!(app.selection.is_empty());

        // Ctrl-box removes modifiers from the selection.
        apply_box_selection(&mut app, BoxOp::Remove, Vec::new(), vec![20]);
        assert_eq!(app.selected_modifiers.iter().copied().collect::<Vec<_>>(), vec![10, 30]);

        // Deleting selected modifiers opens a multi-modifier plan and removes them all on execute.
        let mut w = dz_core::world::World::new(dz_core::world::WorldMeta::new("T", 64, 4.0), 10.0);
        let mk = |id: u64, x: f32| dz_core::world::TerrainModifier {
            id,
            name: format!("Mod {id}"),
            enabled: true,
            x,
            z: 100.0,
            yaw: 0.0,
            shape: dz_core::world::ModShape::Circle { radius: 10.0 },
            mode: dz_core::world::ModMode::Flatten,
            target: None,
            amount: 0.0,
            falloff: 5.0,
            attached: None,
            follow: false,
        };
        w.modifiers.extend([mk(10, 40.0), mk(20, 80.0), mk(30, 120.0)]);
        app.open_world(w, None);
        app.selected_modifiers = [10, 30].into_iter().collect();
        app.delete_selection();
        let crate::app::Dialog::Delete(plan) = std::mem::replace(&mut app.dialog, crate::app::Dialog::None) else {
            panic!("expected delete dialog for selected terrain modifiers");
        };
        assert_eq!(plan.target, crate::deleting::Target::Modifiers(vec![10, 30]));
        crate::deleting::execute(&mut app, &plan);
        let remaining: Vec<u64> = app.doc.as_ref().unwrap().world.modifiers.iter().map(|m| m.id).collect();
        assert_eq!(remaining, vec![20]);
        assert!(app.selected_modifiers.is_empty());
    }

    #[test]
    fn pick_mesh_raycast_any_respects_distance_and_clip_y() {
        // Vertical wall quad at z = 0, x in [-2, 2], y in [0, 3].
        let wall = PickMesh {
            positions: vec![
                [-2.0, 0.0, 0.0],
                [2.0, 0.0, 0.0],
                [2.0, 3.0, 0.0],
                [-2.0, 3.0, 0.0],
            ],
            triangles: vec![0, 1, 2, 0, 2, 3],
            footprint: Footprint { x0: -2.0, z0: 0.0, cell: 1.0, w: 1, h: 1, low: vec![0.0] },
            snap: Default::default(),
        };
        let eye = [0.0, 1.0, -5.0];
        let dir = [0.0, 0.0, 1.0];
        // Point behind the wall (at z = +2, dist = 7) is occluded by wall at t = 5.
        assert!(wall.raycast_any(eye, dir, 6.9, None));
        // Point in front of the wall (at z = -1, dist = 4) is not occluded.
        assert!(!wall.raycast_any(eye, dir, 3.9, None));
        // When clip_y cuts below the ray's hit height (y = 1.0 > 0.5), the wall is clipped away.
        assert!(!wall.raycast_any(eye, dir, 6.9, Some(0.5)));
        // When clip_y is above the hit height (y = 1.0 <= 2.0), the wall still occludes.
        assert!(wall.raycast_any(eye, dir, 6.9, Some(2.0)));
    }
}
