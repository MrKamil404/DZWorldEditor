//! Smart Guides: alignment lines to nearby objects' centres (X/Z axes) and wall-face extensions,
//! similar to Figma / SketchUp / modern level-design editors.

use super::solver::PlacedSnapObj;
use super::{MoveConstraint, SnapCandidate, SnapKind};

#[inline]
fn guide_key(obj_id: u32, axis_or_face: usize) -> u64 {
    ((obj_id as u64) << 24) | ((SnapKind::Guide as u64) << 16) | (axis_or_face as u64 & 0xFFFF)
}

/// Evaluates Smart Guide alignment candidates (centre X/Z axes and neighbour wall extensions)
/// for `moving` against `others`.
pub fn evaluate_guides(
    moving: &[PlacedSnapObj<'_>],
    others: &[PlacedSnapObj<'_>],
    constraint: MoveConstraint,
    reach: f32,
    out: &mut Vec<SnapCandidate>,
) {
    if !matches!(constraint, MoveConstraint::PlaneXZ | MoveConstraint::Free3D) || moving.is_empty() {
        return;
    }
    let guide_reach = reach * 0.65;
    if guide_reach <= 1e-4 {
        return;
    }

    // Combined centre of the moving object(s).
    let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
    for m in moving {
        let (a, b) = m.world_bounds();
        for c in 0..3 {
            mn[c] = mn[c].min(a[c]);
            mx[c] = mx[c].max(b[c]);
        }
    }
    let mc = [(mn[0] + mx[0]) * 0.5, (mn[1] + mx[1]) * 0.5, (mn[2] + mx[2]) * 0.5];
    let y_pad = reach.max(4.0);

    for other in others {
        let (omn, omx) = other.world_bounds();
        if omx[1] < mn[1] - y_pad || omn[1] > mx[1] + y_pad {
            continue;
        }
        let oc = [(omn[0] + omx[0]) * 0.5, (omn[1] + omx[1]) * 0.5, (omn[2] + omx[2]) * 0.5];
        let dist_xz = (mc[0] - oc[0]).hypot(mc[2] - oc[2]);
        // Only show alignment guides to reasonably nearby objects (0.5 m .. 40 m).
        if dist_xz < 0.5 || dist_xz > 40.0 {
            continue;
        }

        // 1. World X centre alignment (same X coordinate, separated along Z).
        let dx = oc[0] - mc[0];
        if dx.abs() <= guide_reach {
            let snapped_mc = [mc[0] + dx, mc[1], mc[2]];
            let score = dx.abs() + reach * 0.55 + (dist_xz * 0.005).min(reach * 0.2);
            out.push(SnapCandidate {
                shift: [dx, 0.0, 0.0],
                turn_yaw: 0.0,
                score,
                kind: SnapKind::Guide,
                source_pt: snapped_mc,
                target_pt: oc,
                edge: Some([oc, snapped_mc]),
                face_quad: None,
                face_normal: None,
                target_id: guide_key(other.id, 0),
            });
        }

        // 2. World Z centre alignment (same Z coordinate, separated along X).
        let dz = oc[2] - mc[2];
        if dz.abs() <= guide_reach {
            let snapped_mc = [mc[0], mc[1], mc[2] + dz];
            let score = dz.abs() + reach * 0.55 + (dist_xz * 0.005).min(reach * 0.2);
            out.push(SnapCandidate {
                shift: [0.0, 0.0, dz],
                turn_yaw: 0.0,
                score,
                kind: SnapKind::Guide,
                source_pt: snapped_mc,
                target_pt: oc,
                edge: Some([oc, snapped_mc]),
                face_quad: None,
                face_normal: None,
                target_id: guide_key(other.id, 1),
            });
        }

        // 3. Wall-face line extension guides (building frontage alignment).
        for (fi, of) in other.geom.faces.iter().take(6).enumerate() {
            let on = other.dir_to_world(of.normal);
            if on[1].abs() > 0.35 {
                continue;
            }
            let nl = on[0].hypot(on[2]);
            if nl < 0.6 {
                continue;
            }
            let n = [on[0] / nl, on[2] / nl];
            let fc = other.to_world(of.center);
            // Distance from moving centre to the infinite plane of the neighbour's wall.
            let signed_gap = (mc[0] - fc[0]) * n[0] + (mc[2] - fc[2]) * n[1];
            if signed_gap.abs() <= guide_reach {
                let shift = [-signed_gap * n[0], 0.0, -signed_gap * n[1]];
                let snapped_mc = [mc[0] + shift[0], mc[1], mc[2] + shift[2]];
                let score = signed_gap.abs() + reach * 0.60 + (dist_xz * 0.005).min(reach * 0.2);
                out.push(SnapCandidate {
                    shift,
                    turn_yaw: 0.0,
                    score,
                    kind: SnapKind::Guide,
                    source_pt: snapped_mc,
                    target_pt: fc,
                    edge: Some([fc, snapped_mc]),
                    face_quad: None,
                    face_normal: None,
                    target_id: guide_key(other.id, 16 + fi),
                });
            }
        }
    }
}
