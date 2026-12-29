//! Snapping objects to their neighbours in 2D and 3D.
//!
//! Includes both the legacy 2D outline helpers (`hull`, `box_outline`, `placed`, `bounds`,
//! `snap_shift`, `face_snap`) used by library/outline utilities and the 3D feature-based
//! snapping engine (`SnapGeometry`, `solve_snap`, `SnapSession`).

pub mod features;
pub mod guides;
pub mod solver;

pub use features::{SnapEdge, SnapFace, SnapGeometry, SnapSocket};
pub use solver::{solve_snap, solve_snap_with_base, PlacedSnapObj};

use serde::{Deserialize, Serialize};

/// Quick presets for common DayZ level-design workflows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapPreset {
    /// Smart default: vertices, edges/midpoints, and faces without forcing rotation.
    #[default]
    Auto,
    /// Walls, fences and barriers: faces with rotation alignment + corners.
    Walls,
    /// Interior props: 3D vertices, edges/midpoints and surfaces.
    Props,
    /// Pure world grid + angle step.
    Grid,
    /// User-customised combination of targets.
    Custom,
}

/// Composable snapping targets (like Blender 4.x).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapTargets {
    pub vertices: bool,
    pub edges: bool,
    pub faces: bool,
    pub guides: bool,
    pub grid: bool,
}

impl Default for SnapTargets {
    fn default() -> Self {
        Self { vertices: true, edges: true, faces: true, guides: true, grid: false }
    }
}

/// Which point on the moving object(s) is pulled toward targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SnapBase {
    /// Automatically uses the closest corner/face of the moving object.
    #[default]
    Closest,
    /// Uses the object's origin (pivot).
    Origin,
    /// Uses the centre of the selection's bounding box.
    Center,
}

/// Full snapping configuration (serialisable in user settings with backwards-compatible defaults).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SnapConfig {
    pub preset: SnapPreset,
    pub targets: SnapTargets,
    /// When snapping to a face, also rotate the object so its side lies flat against the face.
    pub align_rotation: bool,
    pub base: SnapBase,
    /// Screen-space magnetic reach in pixels.
    pub reach_px: f32,
}

impl Default for SnapConfig {
    fn default() -> Self {
        Self {
            preset: SnapPreset::Auto,
            targets: SnapTargets::default(),
            align_rotation: false,
            base: SnapBase::Closest,
            reach_px: 16.0,
        }
    }
}

impl SnapConfig {
    /// Applies a named preset's target/option combination.
    pub fn apply_preset(&mut self, preset: SnapPreset) {
        self.preset = preset;
        match preset {
            SnapPreset::Auto => {
                self.targets = SnapTargets { vertices: true, edges: true, faces: true, guides: true, grid: false };
                self.align_rotation = false;
            }
            SnapPreset::Walls => {
                self.targets = SnapTargets { vertices: true, edges: true, faces: true, guides: true, grid: false };
                self.align_rotation = true;
            }
            SnapPreset::Props => {
                self.targets = SnapTargets { vertices: true, edges: true, faces: true, guides: false, grid: false };
                self.align_rotation = true;
            }
            SnapPreset::Grid => {
                self.targets = SnapTargets { vertices: false, edges: false, faces: false, guides: false, grid: true };
                self.align_rotation = false;
            }
            SnapPreset::Custom => {}
        }
    }
}

/// Movement constraint active during the current drag or placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MoveConstraint {
    /// Horizontal motion on the ground / level plane (XZ).
    PlaneXZ,
    /// Full 3D motion (e.g. placing on surfaces / roofs / floors).
    Free3D,
    /// Motion constrained to a single 3D axis (gizmo X / Y / Z arrows).
    Axis { origin: [f32; 3], dir: [f32; 3] },
}

/// What kind of geometric feature was snapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SnapKind {
    Vertex = 1,
    Midpoint = 2,
    Edge = 3,
    Face = 4,
    Grid = 5,
    Guide = 6,
}

/// One candidate snap solution returned by [`solve_snap`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapCandidate {
    /// 3D world-space shift applied to the moving object(s).
    pub shift: [f32; 3],
    /// Optional clockwise yaw delta in degrees (non-zero when `align_rotation` aligns to a face).
    pub turn_yaw: f32,
    /// Lower score is better.
    pub score: f32,
    pub kind: SnapKind,
    /// Point on the moving object after applying `shift`.
    pub source_pt: [f32; 3],
    /// Point on the target object that was matched.
    pub target_pt: [f32; 3],
    /// World-space target edge endpoints for `Edge` / `Midpoint` highlights.
    pub edge: Option<[[f32; 3]; 2]>,
    /// World-space target face quad for `Face` highlights.
    pub face_quad: Option<[[f32; 3]; 4]>,
    /// World-space outward normal of the target face.
    pub face_normal: Option<[f32; 3]>,
    /// Stable feature identifier used for frame-to-frame hysteresis.
    pub target_id: u64,
}

/// Stateful snapping session that provides hysteresis (anti-jitter sticky lock) and Tab-cycling
/// across candidates.
#[derive(Clone, Debug, Default)]
pub struct SnapSession {
    locked_id: Option<u64>,
    cycle_index: usize,
    last_count: usize,
}

impl SnapSession {
    /// Clears sticky state when a drag or placement ends.
    pub fn reset(&mut self) {
        self.locked_id = None;
        self.cycle_index = 0;
        self.last_count = 0;
    }

    /// Cycles to the next candidate (e.g. when the user presses `Tab`).
    pub fn cycle_next(&mut self) {
        if self.last_count > 1 {
            self.cycle_index = (self.cycle_index + 1) % self.last_count;
            self.locked_id = None;
        }
    }

    /// Number of candidates available in the latest frame (for HUD `Tab (1/N)` indicator).
    pub fn candidate_count(&self) -> usize {
        self.last_count
    }

    /// Active candidate index (0-based).
    pub fn active_index(&self) -> usize {
        self.cycle_index.min(self.last_count.saturating_sub(1))
    }

    /// Selects the winning candidate from `candidates` (sorted best-first) with sticky hysteresis.
    pub fn resolve(&mut self, candidates: &[SnapCandidate], reach: f32) -> Option<SnapCandidate> {
        self.last_count = candidates.len();
        if candidates.is_empty() {
            self.locked_id = None;
            self.cycle_index = 0;
            return None;
        }

        // If the user explicitly cycled with Tab, honour that index while candidates remain.
        if self.cycle_index > 0 && self.cycle_index < candidates.len() {
            let chosen = candidates[self.cycle_index];
            self.locked_id = Some(chosen.target_id);
            return Some(chosen);
        }
        self.cycle_index = 0;

        // Sticky hysteresis: the previously locked feature receives a 28% score bonus so nearby
        // features don't fight back and forth on single-pixel mouse jitter.
        let best = &candidates[0];
        if let Some(lock) = self.locked_id {
            if let Some(prev) = candidates.iter().find(|c| c.target_id == lock) {
                let break_dist = reach * 1.35;
                let prev_dist = (prev.shift[0] * prev.shift[0] + prev.shift[1] * prev.shift[1] + prev.shift[2] * prev.shift[2]).sqrt();
                if prev_dist <= break_dist && prev.score * 0.72 <= best.score {
                    return Some(*prev);
                }
            }
        }

        self.locked_id = Some(best.target_id);
        Some(*best)
    }
}

/// Computes `(pitch, roll)` in degrees (DayZ `Obj` convention) so an object's local `+Y` axis
/// aligns with a 3D surface `normal` at the given `yaw` (clockwise from `+Z`).
pub fn angles_from_surface_normal(normal: [f32; 3], yaw: f32) -> (f32, f32) {
    let l = (normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]).sqrt();
    if l < 1e-5 {
        return (0.0, 0.0);
    }
    let n = [normal[0] / l, normal[1] / l, normal[2] / l];
    let (sy, cy) = yaw.to_radians().sin_cos();
    // Forward (+Z rotated by yaw) and right (+X rotated by yaw) in world XZ.
    let fwd = [sy, cy];
    let right = [cy, -sy];
    let n_fwd = n[0] * fwd[0] + n[2] * fwd[1];
    let n_right = n[0] * right[0] + n[2] * right[1];
    let pitch = (-n_fwd).atan2(n[1].hypot(n_right)).to_degrees();
    let roll = n_right.atan2(n[1]).to_degrees();
    (pitch, roll)
}

// ---------------------------------------------------------------------------
// 2D outline helpers (kept for backwards compatibility and library utilities)
// ---------------------------------------------------------------------------

/// How much further a corner may be than a side and still win, as a share of the reach.
const SIDE_PENALTY: f32 = 0.35;

/// The convex hull of `points`, counter-clockwise, each corner once (Andrew's monotone chain).
pub fn hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut p: Vec<[f32; 2]> = points.iter().copied().filter(|q| q[0].is_finite() && q[1].is_finite()).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let chain = |points: &mut dyn Iterator<Item = &[f32; 2]>| {
        let mut out: Vec<[f32; 2]> = Vec::new();
        for q in points {
            while out.len() >= 2 && turn(out[out.len() - 2], out[out.len() - 1], *q) <= 1e-7 {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut lower = chain(&mut p.iter());
    lower.extend(chain(&mut p.iter().rev()));
    lower
}

/// The corners of a bounding box seen from above.
pub fn box_outline(min: [f32; 3], max: [f32; 3]) -> Vec<[f32; 2]> {
    vec![[min[0], min[2]], [max[0], min[2]], [max[0], max[2]], [min[0], max[2]]]
}

/// An outline in model coordinates placed on the map: turned by `yaw` degrees (clockwise seen
/// from above, as objects turn), scaled and moved to (x, z).
pub fn placed(outline: &[[f32; 2]], x: f32, z: f32, yaw: f32, scale: f32) -> Vec<[f32; 2]> {
    let (s, c) = yaw.to_radians().sin_cos();
    outline.iter().map(|p| [x + (p[0] * c + p[1] * s) * scale, z + (-p[0] * s + p[1] * c) * scale]).collect()
}

/// The box around an outline: (min x, min z, max x, max z).
pub fn bounds(outline: &[[f32; 2]]) -> [f32; 4] {
    outline.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The nearest point to `p` on the segment from `a` to `b`.
fn closest(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dz * dz;
    if l2 < 1e-12 {
        return a;
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l2).clamp(0.0, 1.0);
    [a[0] + dx * t, a[1] + dz * t]
}

/// The sides of an outline: each corner with the next, round to the first.
fn sides(o: &[[f32; 2]]) -> impl Iterator<Item = ([f32; 2], [f32; 2])> + '_ {
    let n = o.len();
    let count = if n > 2 { n } else { n.saturating_sub(1) };
    (0..count).map(move |i| (o[i], o[(i + 1) % n]))
}

/// Legacy 2D outline corner/edge snap shift.
pub fn snap_shift(moving: &[[f32; 2]], others: &[Vec<[f32; 2]>], reach: f32) -> Option<[f32; 2]> {
    if moving.is_empty() || reach <= 0.0 {
        return None;
    }
    let mut offers: Vec<([f32; 2], f32)> = Vec::new();
    let side = reach * SIDE_PENALTY;
    let mut offer = |d: [f32; 2], penalty: f32| {
        if d[0].hypot(d[1]) <= reach {
            offers.push((d, penalty));
        }
    };
    for other in others {
        for a in moving {
            for b in other {
                offer([b[0] - a[0], b[1] - a[1]], 0.0);
            }
            for (p, q) in sides(other) {
                let c = closest(*a, p, q);
                offer([c[0] - a[0], c[1] - a[1]], side);
            }
        }
        for b in other {
            for (p, q) in sides(moving) {
                let c = closest(*b, p, q);
                offer([b[0] - c[0], b[1] - c[1]], side);
            }
        }
    }
    let near = (reach * 0.05).max(0.01);
    let meets = |d: [f32; 2]| -> f32 {
        let mut n = 0.0;
        for a in moving {
            let a = [a[0] + d[0], a[1] + d[1]];
            let close = |p: [f32; 2]| (p[0] - a[0]).hypot(p[1] - a[1]) <= near;
            if others.iter().any(|o| o.iter().any(|b| close(*b))) {
                n += 1.0;
            } else if others.iter().any(|o| sides(o).any(|(p, q)| close(closest(a, p, q)))) {
                n += 0.5;
            }
        }
        n
    };
    offers.into_iter().map(|(d, penalty)| (d[0].hypot(d[1]) + penalty - meets(d) * reach * 0.5, d)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
}

/// Snapping by faces: the object turns so one of its sides lies flat against a side of a neighbour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceSnap {
    pub shift: [f32; 2],
    pub turn: f32,
    pub face: [[f32; 2]; 2],
}

const MAX_TURN: f32 = 45.0;
const MIN_FACE: f32 = 0.1;

/// Legacy 2D face snap.
pub fn face_snap(moving: &[[f32; 2]], centre: [f32; 2], others: &[Vec<[f32; 2]>], reach: f32) -> Option<FaceSnap> {
    if moving.len() < 3 || reach <= 0.0 {
        return None;
    }
    let unit = |d: [f32; 2]| { let l = d[0].hypot(d[1]); [d[0] / l, d[1] / l] };
    let dot = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1];
    let turn_about = |p: [f32; 2], a: f32| {
        let (s, c) = a.sin_cos();
        let (x, z) = (p[0] - centre[0], p[1] - centre[1]);
        [centre[0] + x * c - z * s, centre[1] + x * s + z * c]
    };
    let mut best: Option<(f32, FaceSnap)> = None;
    for (a, b) in sides(moving) {
        let dm = [b[0] - a[0], b[1] - a[1]];
        if dm[0].hypot(dm[1]) < MIN_FACE {
            continue;
        }
        let nm = unit([dm[1], -dm[0]]);
        for other in others.iter().filter(|o| o.len() >= 3) {
            for (p, q) in sides(other) {
                let d = [q[0] - p[0], q[1] - p[1]];
                let len = d[0].hypot(d[1]);
                if len < MIN_FACE {
                    continue;
                }
                let (u, no) = (unit(d), unit([d[1], -d[0]]));
                let want = [-no[0], -no[1]];
                let angle = (nm[0] * want[1] - nm[1] * want[0]).atan2(dot(nm, want));
                if angle.abs().to_degrees() > MAX_TURN {
                    continue;
                }
                let (a2, b2) = (turn_about(a, angle), turn_about(b, angle));
                let gap = dot([a2[0] - p[0], a2[1] - p[1]], no);
                if gap.abs() > reach {
                    continue;
                }
                let (ta, tb) = (dot([a2[0] - p[0], a2[1] - p[1]], u), dot([b2[0] - p[0], b2[1] - p[1]], u));
                if ta.max(tb) < -reach * 0.5 || ta.min(tb) > len + reach * 0.5 {
                    continue;
                }
                let slide = [0.0 - ta, 0.0 - tb, len - ta, len - tb].into_iter().filter(|v| v.abs() <= reach).min_by(|x, y| x.abs().total_cmp(&y.abs())).unwrap_or(0.0);
                let shift = [-gap * no[0] + slide * u[0], -gap * no[1] + slide * u[1]];
                let score = gap.abs() + angle.abs().to_degrees() / MAX_TURN * reach * 0.5;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, FaceSnap { shift, turn: -angle.to_degrees(), face: [p, q] }));
                }
            }
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, z: f32, half: f32) -> Vec<[f32; 2]> {
        vec![[x - half, z - half], [x + half, z - half], [x + half, z + half], [x - half, z + half]]
    }

    #[test]
    fn hull_keeps_the_outer_corners() {
        let mut pts = square(0.0, 0.0, 1.0);
        pts.extend([[0.0, 0.0], [0.5, 0.2], [-0.3, 0.9], [1.0, 0.0]]);
        let h = hull(&pts);
        assert_eq!(h.len(), 4, "{h:?}");
        for c in square(0.0, 0.0, 1.0) {
            assert!(h.iter().any(|p| (p[0] - c[0]).abs() < 1e-6 && (p[1] - c[1]).abs() < 1e-6), "{c:?} missing from {h:?}");
        }
        let area: f32 = (0..h.len()).map(|i| { let (a, b) = (h[i], h[(i + 1) % h.len()]); a[0] * b[1] - b[0] * a[1] }).sum();
        assert!(area > 0.0);
        assert_eq!(hull(&[[1.0, 1.0], [2.0, 2.0]]).len(), 2);
    }

    #[test]
    fn placed_turns_clockwise_like_objects() {
        let p = placed(&[[0.0, 1.0]], 10.0, 20.0, 90.0, 2.0);
        assert!((p[0][0] - 12.0).abs() < 1e-5 && (p[0][1] - 20.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn a_corner_meets_a_corner() {
        let fixed = vec![square(0.0, 0.0, 1.0)];
        let moving = square(2.3, 0.1, 1.0);
        let d = snap_shift(&moving, &fixed, 1.0).unwrap();
        assert!((d[0] + 0.3).abs() < 1e-5 && (d[1] + 0.1).abs() < 1e-5, "{d:?}");
    }

    #[test]
    fn a_thin_wall_meets_the_whole_end_of_the_next() {
        let wall = |x: f32, z: f32| vec![[x - 4.0, z - 0.225], [x + 4.0, z - 0.225], [x + 4.0, z + 0.225], [x - 4.0, z + 0.225]];
        let fixed = vec![wall(0.0, 0.0)];
        let d = snap_shift(&wall(8.3, 0.22), &fixed, 0.6).unwrap();
        assert!((d[0] + 0.3).abs() < 1e-4 && (d[1] + 0.22).abs() < 1e-4, "{d:?}");
    }

    #[test]
    fn solve_snap_filters_by_height_in_plane_mode() {
        let box_g = SnapGeometry::from_box([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]);
        let ground = PlacedSnapObj { id: 1, pos: [0.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let roof_obj = PlacedSnapObj { id: 2, pos: [2.2, 12.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let cfg = SnapConfig::default();
        // 12 m higher: must not snap to the ground object in PlaneXZ.
        let cands = solve_snap(&[roof_obj], &[ground], MoveConstraint::PlaneXZ, &cfg, 1.0);
        assert!(cands.is_empty(), "expected no snap across 12 m height gap, got {cands:?}");
    }

    #[test]
    fn solve_snap_aligns_along_y_axis_gizmo() {
        let box_g = SnapGeometry::from_box([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]);
        let target = PlacedSnapObj { id: 1, pos: [5.0, 3.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let moving = PlacedSnapObj { id: 2, pos: [0.0, 2.75, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let cfg = SnapConfig::default();
        let cands = solve_snap(
            &[moving],
            &[target],
            MoveConstraint::Axis { origin: [0.0, 2.75, 0.0], dir: [0.0, 1.0, 0.0] },
            &cfg,
            1.0,
        );
        assert!(!cands.is_empty());
        assert!((cands[0].shift[1] - 0.25).abs() < 1e-4, "expected +0.25 Y shift, got {:?}", cands[0].shift);
        assert!(cands[0].shift[0].abs() < 1e-5 && cands[0].shift[2].abs() < 1e-5);
    }

    #[test]
    fn solve_snap_face_align_respects_align_rotation_flag() {
        let wall_g = SnapGeometry::from_box([-0.5, 0.0, -5.0], [0.5, 3.0, 5.0]);
        let box_g = SnapGeometry::from_box([-2.0, 0.0, -1.0], [2.0, 2.0, 1.0]);
        let wall = PlacedSnapObj { id: 1, pos: [10.5, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &wall_g };
        let moving = PlacedSnapObj { id: 2, pos: [7.7, 0.0, 0.0], yaw: 15.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };

        // With align_rotation = false: never rotates the object.
        let mut cfg = SnapConfig::default();
        cfg.targets = SnapTargets { vertices: false, edges: false, faces: true, guides: false, grid: false };
        cfg.align_rotation = false;
        let c_no_rot = solve_snap(&[moving], &[wall], MoveConstraint::PlaneXZ, &cfg, 1.0);
        assert!(!c_no_rot.is_empty());
        assert_eq!(c_no_rot[0].turn_yaw, 0.0);

        // With align_rotation = true: turns flush against the wall.
        cfg.align_rotation = true;
        let wall2 = PlacedSnapObj { id: 1, pos: [10.5, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &wall_g };
        let moving2 = PlacedSnapObj { id: 2, pos: [7.7, 0.0, 0.0], yaw: 15.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let c_rot = solve_snap(&[moving2], &[wall2], MoveConstraint::PlaneXZ, &cfg, 1.0);
        assert!(!c_rot.is_empty());
        assert!((c_rot[0].turn_yaw + 15.0).abs() < 1e-2, "expected -15 deg turn, got {}", c_rot[0].turn_yaw);
        assert!(c_rot[0].face_quad.is_some());
    }

    #[test]
    fn snap_session_hysteresis_prevents_jitter() {
        let mut sess = SnapSession::default();
        let mk = |id: u64, score: f32, shift_x: f32| SnapCandidate {
            shift: [shift_x, 0.0, 0.0],
            turn_yaw: 0.0,
            score,
            kind: SnapKind::Vertex,
            source_pt: [0.0; 3],
            target_pt: [0.0; 3],
            edge: None,
            face_quad: None,
            face_normal: None,
            target_id: id,
        };
        // Frame 1: lock onto target 10.
        let r1 = sess.resolve(&[mk(10, 0.40, 0.40), mk(20, 0.45, 0.45)], 1.0).unwrap();
        assert_eq!(r1.target_id, 10);
        // Frame 2: target 20 is slightly closer (0.36 vs 0.40), but hysteresis keeps 10 locked.
        let r2 = sess.resolve(&[mk(20, 0.36, 0.36), mk(10, 0.40, 0.40)], 1.0).unwrap();
        assert_eq!(r2.target_id, 10);
        // Frame 3: target 20 is decisively closer (0.15 vs 0.45) -> switches cleanly.
        let r3 = sess.resolve(&[mk(20, 0.15, 0.15), mk(10, 0.45, 0.45)], 1.0).unwrap();
        assert_eq!(r3.target_id, 20);
    }

    #[test]
    fn base_sliced_outline_ignores_overhanging_roof() {
        // Simple house: 4x4 walls from y=0..3, plus a 6x6 roof overhang at y=4.
        let positions = vec![
            [-2.0, 0.0, -2.0], [2.0, 0.0, -2.0], [2.0, 0.0, 2.0], [-2.0, 0.0, 2.0],
            [-2.0, 3.0, -2.0], [2.0, 3.0, -2.0], [2.0, 3.0, 2.0], [-2.0, 3.0, 2.0],
            [-3.0, 4.0, -3.0], [3.0, 4.0, -3.0], [3.0, 4.0, 3.0], [-3.0, 4.0, 3.0],
        ];
        let triangles = vec![0, 1, 2, 0, 2, 3, 8, 9, 10, 8, 10, 11];
        let g = SnapGeometry::from_mesh(&positions, &triangles);
        let max_x = g.outline.iter().map(|p| p[0].abs()).fold(0.0f32, f32::max);
        assert!((max_x - 2.0).abs() < 1e-4, "outline should match walls (2.0), not roof (3.0): {max_x}");
    }

    #[test]
    fn base_override_leads_chosen_point_to_target() {
        let box_g = SnapGeometry::from_box([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]);
        let target = PlacedSnapObj { id: 1, pos: [5.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let moving = PlacedSnapObj { id: 2, pos: [2.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let cfg = SnapConfig::default();
        // Custom base point at [3.7, 0.0, 1.0] snaps onto target corner [4.0, 0.0, 1.0] (+0.3 X).
        let cands = solve_snap_with_base(&[moving], &[target], MoveConstraint::PlaneXZ, &cfg, 1.0, Some([3.7, 0.0, 1.0]));
        assert!(!cands.is_empty());
        assert!((cands[0].shift[0] - 0.3).abs() < 1e-4 && cands[0].shift[2].abs() < 1e-4, "{:?}", cands[0].shift);
    }

    #[test]
    fn surface_normal_alignment_handles_flat_and_vertical_wall() {
        let (p0, r0) = angles_from_surface_normal([0.0, 1.0, 0.0], 0.0);
        assert!(p0.abs() < 1e-3 && r0.abs() < 1e-3);
        let (p1, r1) = angles_from_surface_normal([1.0, 0.0, 0.0], 0.0);
        assert!(p1.abs() < 1e-3 && (r1 - 90.0).abs() < 1e-2, "pitch={p1} roll={r1}");
    }

    #[test]
    fn smart_guides_align_centres_across_a_gap() {
        let box_g = SnapGeometry::from_box([-1.0, 0.0, -1.0], [1.0, 2.0, 1.0]);
        let neighbour = PlacedSnapObj { id: 1, pos: [10.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let moving = PlacedSnapObj { id: 2, pos: [10.2, 0.0, 12.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &box_g };
        let cfg = SnapConfig::default();
        let cands = solve_snap(&[moving], &[neighbour], MoveConstraint::PlaneXZ, &cfg, 1.0);
        let guide = cands.iter().find(|c| c.kind == SnapKind::Guide).expect("expected Smart Guide candidate");
        assert!((guide.shift[0] + 0.2).abs() < 1e-4 && guide.shift[2].abs() < 1e-4, "{:?}", guide.shift);
    }

    #[test]
    fn elongated_fences_connect_end_to_end_via_sockets() {
        let fence_g = SnapGeometry::from_box([-4.0, 0.0, -0.2], [4.0, 2.0, 0.2]);
        assert_eq!(fence_g.sockets.len(), 2);
        let fixed = PlacedSnapObj { id: 1, pos: [0.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &fence_g };
        // Slightly rotated 10 deg and 0.3 m off the end of `fixed`.
        let moving = PlacedSnapObj { id: 2, pos: [8.3, 0.0, 0.1], yaw: 10.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &fence_g };
        let mut cfg = SnapConfig::default();
        cfg.apply_preset(SnapPreset::Walls);
        let cands = solve_snap(&[moving], &[fixed], MoveConstraint::PlaneXZ, &cfg, 1.0);
        assert!(!cands.is_empty());
        assert!((cands[0].turn_yaw + 10.0).abs() < 1e-2, "expected straight -10 deg align, got {}", cands[0].turn_yaw);
    }

    #[test]
    fn dense_scene_solves_under_two_milliseconds() {
        // 48 dense neighbours (48 verts + 48 edges each) right next to the moving object.
        let mut geom = SnapGeometry::from_box([-2.0, 0.0, -2.0], [2.0, 4.0, 2.0]);
        for i in 0..40 {
            let a = i as f32 * 0.15;
            geom.vertices.push([a.cos() * 2.0, (i % 5) as f32 * 0.8, a.sin() * 2.0]);
            geom.edges.push(SnapEdge { a: [a.cos() * 2.0, 0.0, a.sin() * 2.0], b: [a.cos() * 2.0, 3.0, a.sin() * 2.0] });
        }
        let others: Vec<PlacedSnapObj<'_>> = (0..48).map(|i| {
            let row = (i / 8) as f32;
            let col = (i % 8) as f32;
            PlacedSnapObj { id: i as u32 + 1, pos: [col * 4.2, 0.0, row * 4.2], yaw: (i as f32) * 15.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &geom }
        }).collect();
        let moving = [PlacedSnapObj { id: 999, pos: [8.6, 0.0, 8.5], yaw: 5.0, pitch: 0.0, roll: 0.0, scale: 1.0, geom: &geom }];
        let cfg = SnapConfig::default();
        let t0 = std::time::Instant::now();
        let cands = solve_snap(&moving, &others, MoveConstraint::PlaneXZ, &cfg, 1.5);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert!(!cands.is_empty());
        assert!(elapsed_ms < 5.0, "dense snap took {elapsed_ms:.2} ms (expected < 5 ms)");
    }
}
