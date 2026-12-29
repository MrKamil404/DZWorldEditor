//! 3D snapping solver with axis constraints, height filtering, separate rotation alignment,
//! and multi-candidate ranking for hysteresis and Tab-cycling.
//!
//! Performance: all rotation matrices and world bounds are precomputed once per object per frame,
//! vertices/edges are spatially culled against the overlap AABB before pairwise checks, at most
//! one candidate is emitted per target feature, and multi-corner bonuses run only on the top 16
//! deduplicated candidates using pre-transformed world vertices.

use super::features::SnapGeometry;
use super::{MoveConstraint, SnapBase, SnapCandidate, SnapConfig, SnapKind};

/// An object with its world-space transform and precomputed snapping geometry.
pub struct PlacedSnapObj<'a> {
    pub id: u32,
    /// World position of the model's ground origin `(x, y, z)`.
    pub pos: [f32; 3],
    /// Clockwise yaw in degrees (as DayZ / `Obj::yaw`).
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub scale: f32,
    pub geom: &'a SnapGeometry,
}

impl<'a> PlacedSnapObj<'a> {
    #[inline]
    fn rot_matrix(&self) -> [[f32; 3]; 3] {
        crate::objects::rotation(self.yaw, self.pitch, self.roll, self.scale)
    }

    #[inline]
    pub fn to_world(&self, p: [f32; 3]) -> [f32; 3] {
        let r = self.rot_matrix();
        [
            self.pos[0] + p[0] * r[0][0] + p[1] * r[1][0] + p[2] * r[2][0],
            self.pos[1] + p[0] * r[0][1] + p[1] * r[1][1] + p[2] * r[2][1],
            self.pos[2] + p[0] * r[0][2] + p[1] * r[1][2] + p[2] * r[2][2],
        ]
    }

    #[inline]
    pub fn dir_to_world(&self, d: [f32; 3]) -> [f32; 3] {
        let r = crate::objects::rotation(self.yaw, self.pitch, self.roll, 1.0);
        let v = [
            d[0] * r[0][0] + d[1] * r[1][0] + d[2] * r[2][0],
            d[0] * r[0][1] + d[1] * r[1][1] + d[2] * r[2][1],
            d[0] * r[0][2] + d[1] * r[1][2] + d[2] * r[2][2],
        ];
        let l = len3(v);
        if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] }
    }

    /// Approximate world-space AABB `(min, max)` computed from the 8 local bounding corners.
    pub fn world_bounds(&self) -> ([f32; 3], [f32; 3]) {
        let p = PreparedObj::from_placed(self);
        (p.wmin, p.wmax)
    }
}

/// Pre-transformed rotation matrices and world bounds for fast zero-trig inner loops.
struct PreparedObj<'a> {
    id: u32,
    pos: [f32; 3],
    rot: [[f32; 3]; 3],
    rot_dir: [[f32; 3]; 3],
    wmin: [f32; 3],
    wmax: [f32; 3],
    geom: &'a SnapGeometry,
}

impl<'a> PreparedObj<'a> {
    fn from_placed(o: &'a PlacedSnapObj<'a>) -> Self {
        let rot = crate::objects::rotation(o.yaw, o.pitch, o.roll, o.scale);
        let rot_dir = if (o.scale - 1.0).abs() < 1e-5 {
            rot
        } else {
            crate::objects::rotation(o.yaw, o.pitch, o.roll, 1.0)
        };
        let (mn, mx) = (o.geom.min, o.geom.max);
        let (mut wmin, mut wmax) = ([f32::MAX; 3], [f32::MIN; 3]);
        for x in [mn[0], mx[0]] {
            for y in [mn[1], mx[1]] {
                for z in [mn[2], mx[2]] {
                    let wp = [
                        o.pos[0] + x * rot[0][0] + y * rot[1][0] + z * rot[2][0],
                        o.pos[1] + x * rot[0][1] + y * rot[1][1] + z * rot[2][1],
                        o.pos[2] + x * rot[0][2] + y * rot[1][2] + z * rot[2][2],
                    ];
                    for c in 0..3 {
                        wmin[c] = wmin[c].min(wp[c]);
                        wmax[c] = wmax[c].max(wp[c]);
                    }
                }
            }
        }
        Self { id: o.id, pos: o.pos, rot, rot_dir, wmin, wmax, geom: o.geom }
    }

    #[inline]
    fn to_world(&self, p: [f32; 3]) -> [f32; 3] {
        let r = &self.rot;
        [
            self.pos[0] + p[0] * r[0][0] + p[1] * r[1][0] + p[2] * r[2][0],
            self.pos[1] + p[0] * r[0][1] + p[1] * r[1][1] + p[2] * r[2][1],
            self.pos[2] + p[0] * r[0][2] + p[1] * r[1][2] + p[2] * r[2][2],
        ]
    }

    #[inline]
    fn dir_to_world(&self, d: [f32; 3]) -> [f32; 3] {
        let r = &self.rot_dir;
        let v = [
            d[0] * r[0][0] + d[1] * r[1][0] + d[2] * r[2][0],
            d[0] * r[0][1] + d[1] * r[1][1] + d[2] * r[2][1],
            d[0] * r[0][2] + d[1] * r[1][2] + d[2] * r[2][2],
        ];
        let l = len3(v);
        if l > 1e-6 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] }
    }
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

/// Closest point to `p` on the 3D segment `[a, b]`, plus parameter `t` in `[0, 1]`.
#[inline]
fn closest_on_seg3(p: [f32; 3], a: [f32; 3], b: [f32; 3]) -> ([f32; 3], f32) {
    let ab = sub3(b, a);
    let l2 = dot3(ab, ab);
    if l2 < 1e-10 {
        return (a, 0.0);
    }
    let t = (dot3(sub3(p, a), ab) / l2).clamp(0.0, 1.0);
    (add3(a, mul3(ab, t)), t)
}

/// Stable 64-bit hash identifying a snap target feature for hysteresis across frames.
#[inline]
fn feature_key(obj_id: u32, kind: SnapKind, idx: usize) -> u64 {
    ((obj_id as u64) << 24) | ((kind as u64) << 16) | (idx as u64 & 0xFFFF)
}

/// Maximum angle (degrees) a face snap will rotate an object when `align_rotation` is enabled.
const MAX_FACE_TURN_DEG: f32 = 45.0;

/// Computes the top snapping candidates (sorted best-first) for `moving` against `others`.
pub fn solve_snap(
    moving: &[PlacedSnapObj<'_>],
    others: &[PlacedSnapObj<'_>],
    constraint: MoveConstraint,
    config: &SnapConfig,
    reach: f32,
) -> Vec<SnapCandidate> {
    solve_snap_with_base(moving, others, constraint, config, reach, None)
}

/// Same as [`solve_snap`], with an optional interactive `base_override` world-space point on the
/// moving object(s) (used by Interactive Base Point `Shift+B`).
pub fn solve_snap_with_base(
    moving: &[PlacedSnapObj<'_>],
    others: &[PlacedSnapObj<'_>],
    constraint: MoveConstraint,
    config: &SnapConfig,
    reach: f32,
    base_override: Option<[f32; 3]>,
) -> Vec<SnapCandidate> {
    if moving.is_empty() || others.is_empty() || reach <= 0.0 {
        return Vec::new();
    }

    // Precompute rotation matrices and world AABBs once for all moving objects.
    let prep_moving: Vec<PreparedObj<'_>> = moving.iter().map(PreparedObj::from_placed).collect();
    let (mut mov_min, mut mov_max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for m in &prep_moving {
        for c in 0..3 {
            mov_min[c] = mov_min[c].min(m.wmin[c]);
            mov_max[c] = mov_max[c].max(m.wmax[c]);
        }
    }
    let mov_center = mul3(add3(mov_min, mov_max), 0.5);

    // Gather source points of the moving object(s) once (cap for huge multi-selections).
    let mut src_pts: Vec<[f32; 3]> = Vec::new();
    if let Some(bp) = base_override {
        src_pts.push(bp);
    } else {
        match config.base {
            SnapBase::Origin => src_pts.push(prep_moving[0].pos),
            SnapBase::Center => src_pts.push(mov_center),
            SnapBase::Closest => {
                // For large multi-selections, use outer 8 corners of each object to stay fast.
                let use_box_only = prep_moving.len() > 8;
                for m in &prep_moving {
                    if use_box_only {
                        let (a, b) = (m.wmin, m.wmax);
                        for x in [a[0], b[0]] {
                            for y in [a[1], b[1]] {
                                for z in [a[2], b[2]] {
                                    src_pts.push([x, y, z]);
                                }
                            }
                        }
                    } else {
                        for &v in &m.geom.vertices {
                            src_pts.push(m.to_world(v));
                        }
                    }
                    if src_pts.len() >= 128 {
                        break;
                    }
                }
            }
        }
    }
    if src_pts.is_empty() {
        src_pts.push(prep_moving[0].pos);
    }

    let mut candidates: Vec<SnapCandidate> = Vec::with_capacity(64);
    let max_reach = reach * 1.5;
    let is_axis = matches!(constraint, MoveConstraint::Axis { .. });
    let filter_y = match constraint {
        MoveConstraint::Axis { dir, .. } => dir[1].abs() < 0.5,
        MoveConstraint::PlaneXZ | MoveConstraint::Free3D => true,
    };
    let y_pad = reach.max(0.75);

    // Collect pre-transformed nearby target vertices for the final top-16 multi-corner bonus.
    let mut near_target_verts: Vec<[f32; 3]> = Vec::new();
    let mut local_src: Vec<[f32; 3]> = Vec::with_capacity(src_pts.len());

    for other_raw in others {
        let other = PreparedObj::from_placed(other_raw);
        let (o_min, o_max) = (other.wmin, other.wmax);
        if filter_y && (o_max[1] < mov_min[1] - y_pad || o_min[1] > mov_max[1] + y_pad) {
            continue;
        }
        if !is_axis
            && (o_max[0] < mov_min[0] - max_reach
                || o_min[0] > mov_max[0] + max_reach
                || o_max[2] < mov_min[2] - max_reach
                || o_min[2] > mov_max[2] + max_reach)
        {
            continue;
        }

        // Filter `src_pts` to only those within `max_reach` of this neighbour's AABB.
        local_src.clear();
        if is_axis {
            local_src.extend_from_slice(&src_pts);
        } else {
            for &sp in &src_pts {
                if sp[0] >= o_min[0] - max_reach
                    && sp[0] <= o_max[0] + max_reach
                    && sp[2] >= o_min[2] - max_reach
                    && sp[2] <= o_max[2] + max_reach
                {
                    local_src.push(sp);
                }
            }
        }
        if local_src.is_empty() {
            continue;
        }

        // --- 1. Vertex-to-Vertex (3D) — at most 1 best candidate per target vertex ---
        if config.targets.vertices {
            for (vi, &lv) in other.geom.vertices.iter().enumerate() {
                let tp = other.to_world(lv);
                if !is_axis
                    && (tp[0] < mov_min[0] - reach
                        || tp[0] > mov_max[0] + reach
                        || tp[2] < mov_min[2] - reach
                        || tp[2] > mov_max[2] + reach)
                {
                    continue;
                }
                if near_target_verts.len() < 256 {
                    near_target_verts.push(tp);
                }
                let mut best_for_v: Option<([f32; 3], f32, [f32; 3])> = None;
                for &sp in &local_src {
                    if let Some((shift, _, score)) = evaluate_point_pair(sp, tp, constraint, reach, 0.0) {
                        if best_for_v.is_none_or(|b| score < b.1) {
                            best_for_v = Some((shift, score, sp));
                        }
                    }
                }
                if let Some((shift, score, sp)) = best_for_v {
                    candidates.push(SnapCandidate {
                        shift,
                        turn_yaw: 0.0,
                        score,
                        kind: SnapKind::Vertex,
                        source_pt: add3(sp, shift),
                        target_pt: tp,
                        edge: None,
                        face_quad: None,
                        face_normal: None,
                        target_id: feature_key(other.id, SnapKind::Vertex, vi),
                    });
                }
            }
        }

        // --- 2. Edge & Midpoint (3D) — at most 1 best midpoint & 1 best edge hit per edge ---
        if config.targets.edges {
            for (ei, le) in other.geom.edges.iter().enumerate() {
                let wa = other.to_world(le.a);
                let wb = other.to_world(le.b);
                if !is_axis {
                    let ex0 = wa[0].min(wb[0]);
                    let ex1 = wa[0].max(wb[0]);
                    let ez0 = wa[2].min(wb[2]);
                    let ez1 = wa[2].max(wb[2]);
                    if ex1 < mov_min[0] - reach || ex0 > mov_max[0] + reach || ez1 < mov_min[2] - reach || ez0 > mov_max[2] + reach {
                        continue;
                    }
                }
                let wm = mul3(add3(wa, wb), 0.5);
                let mut best_mid: Option<([f32; 3], f32, [f32; 3])> = None;
                let mut best_edge: Option<([f32; 3], f32, [f32; 3], [f32; 3])> = None;
                for &sp in &local_src {
                    if let Some((shift, _, score)) = evaluate_point_pair(sp, wm, constraint, reach, reach * 0.12) {
                        if best_mid.is_none_or(|b| score < b.1) {
                            best_mid = Some((shift, score, sp));
                        }
                    }
                    let (cp, t) = closest_on_seg3(sp, wa, wb);
                    if t > 0.04 && t < 0.96 {
                        if let Some((shift, _, score)) = evaluate_point_pair(sp, cp, constraint, reach, reach * 0.30) {
                            if best_edge.is_none_or(|b| score < b.1) {
                                best_edge = Some((shift, score, sp, cp));
                            }
                        }
                    }
                }
                if let Some((shift, score, sp)) = best_mid {
                    candidates.push(SnapCandidate {
                        shift,
                        turn_yaw: 0.0,
                        score,
                        kind: SnapKind::Midpoint,
                        source_pt: add3(sp, shift),
                        target_pt: wm,
                        edge: Some([wa, wb]),
                        face_quad: None,
                        face_normal: None,
                        target_id: feature_key(other.id, SnapKind::Midpoint, ei),
                    });
                }
                if let Some((shift, score, sp, cp)) = best_edge {
                    candidates.push(SnapCandidate {
                        shift,
                        turn_yaw: 0.0,
                        score,
                        kind: SnapKind::Edge,
                        source_pt: add3(sp, shift),
                        target_pt: cp,
                        edge: Some([wa, wb]),
                        face_quad: None,
                        face_normal: None,
                        target_id: feature_key(other.id, SnapKind::Edge, ei),
                    });
                }
            }
        }

        // --- 3. Face / Wall Snap (3D) ---
        if config.targets.faces && !is_axis {
            evaluate_faces(&prep_moving, &other, &local_src, constraint, config, reach, &mut candidates);
        }

        // --- 4. DayZ End-to-End Sockets (walls, fences, barriers, tracks) ---
        if base_override.is_none() && (config.targets.vertices || config.targets.faces) && !is_axis {
            evaluate_sockets(&prep_moving, &other, config, reach, &mut candidates);
        }
    }

    // --- 5. Smart Guides (centre axes and wall-line extensions) ---
    if base_override.is_none() && config.targets.guides {
        super::guides::evaluate_guides(moving, others, constraint, reach, &mut candidates);
    }

    if candidates.is_empty() {
        return candidates;
    }

    // First sort & deduplicate down to top 16 BEFORE running the multi-corner bonus.
    candidates.sort_by(|a, b| a.score.total_cmp(&b.score));
    let mut top: Vec<SnapCandidate> = Vec::with_capacity(16);
    for c in candidates {
        let same = top.iter().any(|u| {
            len3(sub3(c.shift, u.shift)) < 0.02 && (c.turn_yaw - u.turn_yaw).abs() < 0.5
        });
        if !same {
            top.push(c);
            if top.len() >= 16 {
                break;
            }
        }
    }

    // Lightweight multi-corner bonus on top 16 candidates using already-transformed world vertices.
    if !is_axis && src_pts.len() >= 2 && top.len() > 1 && !near_target_verts.is_empty() {
        let tol2 = (reach * 0.06).max(0.015).powi(2);
        for c in &mut top {
            if !matches!(c.kind, SnapKind::Vertex | SnapKind::Edge | SnapKind::Midpoint) {
                continue;
            }
            let mut extra_hits = 0u32;
            for &sp in &src_pts {
                let mx = sp[0] + c.shift[0];
                let my = sp[1] + c.shift[1];
                let mz = sp[2] + c.shift[2];
                let hit = near_target_verts.iter().any(|tv| {
                    let dx = mx - tv[0];
                    let dz = mz - tv[2];
                    match constraint {
                        MoveConstraint::PlaneXZ => dx * dx + dz * dz <= tol2,
                        _ => {
                            let dy = my - tv[1];
                            dx * dx + dy * dy + dz * dz <= tol2
                        }
                    }
                });
                if hit {
                    extra_hits += 1;
                    if extra_hits >= 4 {
                        break;
                    }
                }
            }
            if extra_hits > 1 {
                c.score -= (extra_hits - 1) as f32 * reach * 0.28;
            }
        }
        top.sort_by(|a, b| a.score.total_cmp(&b.score));
    }

    top.truncate(8);
    top
}

/// Evaluates snapping `sp` onto `tp` under `constraint`, returning `(shift, dist, score)`.
#[inline]
fn evaluate_point_pair(
    sp: [f32; 3],
    tp: [f32; 3],
    constraint: MoveConstraint,
    reach: f32,
    penalty: f32,
) -> Option<([f32; 3], f32, f32)> {
    match constraint {
        MoveConstraint::PlaneXZ => {
            let dx = tp[0] - sp[0];
            let dz = tp[2] - sp[2];
            let d2 = dx * dx + dz * dz;
            if d2 > reach * reach {
                return None;
            }
            let d_xz = d2.sqrt();
            let dy = (tp[1] - sp[1]).abs();
            let score = d_xz + penalty + (dy * 0.15).min(reach * 0.35);
            Some(([dx, 0.0, dz], d_xz, score))
        }
        MoveConstraint::Free3D => {
            let d = sub3(tp, sp);
            let d2 = dot3(d, d);
            if d2 > reach * reach {
                return None;
            }
            let dist = d2.sqrt();
            Some((d, dist, dist + penalty))
        }
        MoveConstraint::Axis { dir, .. } => {
            let delta = sub3(tp, sp);
            let along = dot3(delta, dir);
            if along.abs() > reach {
                return None;
            }
            let perp = len3(sub3(delta, mul3(dir, along)));
            let shift = mul3(dir, along);
            let score = along.abs() + penalty + (perp * 0.02).min(reach * 0.4);
            Some((shift, along.abs(), score))
        }
    }
}

/// Evaluates face-to-face snapping (vertical walls in XZ, or general surfaces in 3D).
fn evaluate_faces(
    moving: &[PreparedObj<'_>],
    other: &PreparedObj<'_>,
    local_src: &[[f32; 3]],
    constraint: MoveConstraint,
    config: &SnapConfig,
    reach: f32,
    out: &mut Vec<SnapCandidate>,
) {
    let face_reach = reach * 1.4;
    let single = moving.len() == 1;
    let lead = &moving[0];

    for (fi, of) in other.geom.faces.iter().enumerate() {
        let on = other.dir_to_world(of.normal);
        if matches!(constraint, MoveConstraint::PlaneXZ) && on[1].abs() > 0.35 {
            continue;
        }
        let on_xz_len = on[0].hypot(on[2]);
        if on_xz_len <= 0.6 {
            continue;
        }
        let on_xz = [on[0] / on_xz_len, on[2] / on_xz_len];
        let ou_xz = [-on_xz[1], on_xz[0]];
        let oq = [
            other.to_world(of.quad[0]),
            other.to_world(of.quad[1]),
            other.to_world(of.quad[2]),
            other.to_world(of.quad[3]),
        ];
        let oc = other.to_world(of.center);

        let (mut span_min, mut span_max) = (f32::MAX, f32::MIN);
        for p in &oq {
            let t = (p[0] - oc[0]) * ou_xz[0] + (p[2] - oc[2]) * ou_xz[1];
            span_min = span_min.min(t);
            span_max = span_max.max(t);
        }

        if single && config.align_rotation {
            for mf in &lead.geom.faces {
                let mn = lead.dir_to_world(mf.normal);
                if mn[1].abs() > 0.35 {
                    continue;
                }
                let mn_len = mn[0].hypot(mn[2]);
                if mn_len < 0.6 {
                    continue;
                }
                let mn_xz = [mn[0] / mn_len, mn[2] / mn_len];
                let want = [-on_xz[0], -on_xz[1]];
                let cross = mn_xz[0] * want[1] - mn_xz[1] * want[0];
                let dot = mn_xz[0] * want[0] + mn_xz[1] * want[1];
                let angle_rad = cross.atan2(dot);
                let angle_deg = angle_rad.to_degrees();
                if angle_deg.abs() > MAX_FACE_TURN_DEG {
                    continue;
                }
                let mc = lead.to_world(mf.center);
                let (s, c) = angle_rad.sin_cos();
                let (rx, rz) = (mc[0] - lead.pos[0], mc[2] - lead.pos[2]);
                let mc_rot = [lead.pos[0] + rx * c - rz * s, mc[1], lead.pos[2] + rx * s + rz * c];

                let gap = (mc_rot[0] - oc[0]) * on_xz[0] + (mc_rot[2] - oc[2]) * on_xz[1];
                if gap.abs() > face_reach {
                    continue;
                }
                let mut m_min = f32::MAX;
                let mut m_max = f32::MIN;
                for q in &mf.quad {
                    let wp = lead.to_world(*q);
                    let (qx, qz) = (wp[0] - lead.pos[0], wp[2] - lead.pos[2]);
                    let rpx = lead.pos[0] + qx * c - qz * s;
                    let rpz = lead.pos[2] + qx * s + qz * c;
                    let t = (rpx - oc[0]) * ou_xz[0] + (rpz - oc[2]) * ou_xz[1];
                    m_min = m_min.min(t);
                    m_max = m_max.max(t);
                }
                if m_max < span_min - reach * 0.5 || m_min > span_max + reach * 0.5 {
                    continue;
                }
                let slide = [span_min - m_min, span_min - m_max, span_max - m_min, span_max - m_max]
                    .into_iter()
                    .filter(|v| v.abs() <= reach * 0.85)
                    .min_by(|a, b| a.abs().total_cmp(&b.abs()))
                    .unwrap_or(0.0);

                let shift = [
                    -gap * on_xz[0] + slide * ou_xz[0],
                    0.0,
                    -gap * on_xz[1] + slide * ou_xz[1],
                ];
                let hit_pt = add3(mc_rot, shift);
                let score = gap.abs() + (angle_deg.abs() / MAX_FACE_TURN_DEG) * reach * 0.45 + reach * 0.15;
                out.push(SnapCandidate {
                    shift,
                    turn_yaw: -angle_deg,
                    score,
                    kind: SnapKind::Face,
                    source_pt: hit_pt,
                    target_pt: hit_pt,
                    edge: None,
                    face_quad: Some(oq),
                    face_normal: Some(on),
                    target_id: feature_key(other.id, SnapKind::Face, fi),
                });
            }
        } else {
            let mut best_gap: Option<(f32, [f32; 3])> = None;
            for &wp in local_src {
                let along = (wp[0] - oc[0]) * ou_xz[0] + (wp[2] - oc[2]) * ou_xz[1];
                if along < span_min - reach * 0.25 || along > span_max + reach * 0.25 {
                    continue;
                }
                let gap = (wp[0] - oc[0]) * on_xz[0] + (wp[2] - oc[2]) * on_xz[1];
                if gap.abs() <= face_reach && best_gap.is_none_or(|b| gap.abs() < b.0.abs()) {
                    best_gap = Some((gap, wp));
                }
            }
            if let Some((gap, wp)) = best_gap {
                let shift = [-gap * on_xz[0], 0.0, -gap * on_xz[1]];
                let target_pt = add3(wp, shift);
                let score = gap.abs() + reach * 0.28;
                out.push(SnapCandidate {
                    shift,
                    turn_yaw: 0.0,
                    score,
                    kind: SnapKind::Face,
                    source_pt: target_pt,
                    target_pt,
                    edge: None,
                    face_quad: Some(oq),
                    face_normal: Some(on),
                    target_id: feature_key(other.id, SnapKind::Face, fi),
                });
            }
        }
    }
}

/// Evaluates end-to-end socket connections for elongated DayZ models (walls, fences, barriers).
fn evaluate_sockets(
    moving: &[PreparedObj<'_>],
    other: &PreparedObj<'_>,
    config: &SnapConfig,
    reach: f32,
    out: &mut Vec<SnapCandidate>,
) {
    if moving.len() != 1 || moving[0].geom.sockets.is_empty() || other.geom.sockets.is_empty() {
        return;
    }
    let lead = &moving[0];
    let sock_reach = reach * 1.5;
    for (oi, os) in other.geom.sockets.iter().enumerate() {
        let op = other.to_world(os.pos);
        let od = other.dir_to_world(os.dir);
        let odl = od[0].hypot(od[2]);
        if odl < 0.5 {
            continue;
        }
        let od_xz = [od[0] / odl, od[2] / odl];

        for (mi, ms) in lead.geom.sockets.iter().enumerate() {
            let mp = lead.to_world(ms.pos);
            let d_xz = (op[0] - mp[0]).hypot(op[2] - mp[2]);
            if d_xz > sock_reach {
                continue;
            }
            let mut turn_yaw = 0.0;
            let mut mp_after = mp;
            let mut aligned = false;
            if config.align_rotation {
                let md = lead.dir_to_world(ms.dir);
                let mdl = md[0].hypot(md[2]);
                if mdl > 0.5 {
                    let md_xz = [md[0] / mdl, md[2] / mdl];
                    let want_straight = [-od_xz[0], -od_xz[1]];
                    let cross = md_xz[0] * want_straight[1] - md_xz[1] * want_straight[0];
                    let dot = md_xz[0] * want_straight[0] + md_xz[1] * want_straight[1];
                    let mut angle_deg = cross.atan2(dot).to_degrees();
                    let snap_angle = if angle_deg.abs() <= 25.0 {
                        Some(angle_deg)
                    } else if (angle_deg - 90.0).abs() <= 15.0 {
                        Some(angle_deg - 90.0)
                    } else if (angle_deg + 90.0).abs() <= 15.0 {
                        Some(angle_deg + 90.0)
                    } else {
                        None
                    };
                    if let Some(a_deg) = snap_angle {
                        angle_deg = a_deg;
                        let a_rad = angle_deg.to_radians();
                        let (s, c) = a_rad.sin_cos();
                        let (rx, rz) = (mp[0] - lead.pos[0], mp[2] - lead.pos[2]);
                        mp_after = [lead.pos[0] + rx * c - rz * s, mp[1], lead.pos[2] + rx * s + rz * c];
                        turn_yaw = -angle_deg;
                        aligned = true;
                    }
                }
            }
            let shift = [op[0] - mp_after[0], 0.0, op[2] - mp_after[2]];
            let score = if aligned { d_xz * 0.65 - reach * 0.55 } else { d_xz - reach * 0.25 };
            out.push(SnapCandidate {
                shift,
                turn_yaw,
                score,
                kind: SnapKind::Vertex,
                source_pt: op,
                target_pt: op,
                edge: None,
                face_quad: None,
                face_normal: None,
                target_id: feature_key(other.id, SnapKind::Vertex, 1000 + oi * 4 + mi),
            });
        }
    }
}
