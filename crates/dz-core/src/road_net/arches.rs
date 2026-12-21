//! Detailed masonry stone arch viaduct generator: smooth stone barrel vaults with rough dark
//! stone intrados, projecting dressed-limestone voussoir arch rings with alternating relief blocks
//! and protruding keystones, continuous dressed-limestone string-course cornice ledges, wrought-iron
//! spandrel tie-rod anchor plates and rainwater spouts, heavy stone piers with pointed triangular
//! cutwaters (starlings), sloped limestone icebreaker hoods, impost capital moldings, pedestrian
//! refuge bay pilasters, and battered stone abutments with flared coping-capped wing walls.

use super::bridge::Site;
use super::structure::{
    material, obar, obox, steps, up, v_add, v_cross, v_dot, v_mul, v_unit, Builder, Skin, KERB, V,
};
use super::left;
use std::f64::consts::PI;

/// Half-thickness of the heavy masonry piers between adjacent arches.
const PIER_HALF: f64 = 0.85;

/// Materials used across the stone arch viaduct.
pub(super) struct Skins {
    pub main: Skin,
    pub trim: Skin,
    pub dark_stone: Skin,
    pub hardware: Skin,
}

impl Skins {
    pub(super) fn new(out: &mut Builder, main: Skin) -> Self {
        let trim = out.skin(material("limestone", ""));
        let dark_stone = out.skin(material("stone_rough", ""));
        let hardware = out.skin(material("steel_rust", ""));
        Self { main, trim, dark_stone, hardware }
    }
}

/// Builds the complete masonry stone arch viaduct.
pub(super) fn build(out: &mut Builder, s: &Site, supports: &[f64], skins: &Skins) {
    // 1. Battered masonry abutments with flared coping-capped wing walls.
    abutments(out, s, skins);

    // 2. Continuous dressed-limestone string-course cornice ledge along road level.
    string_course(out, s, skins);

    // 3. Stone arch spans with dark barrel vaults, voussoir rings, keystones & tie-rod plates.
    let (a, z) = s.open;
    if z - a < 1.0 {
        return;
    }
    let crown = s.kind.slab;
    for (i, w) in supports.windows(2).enumerate() {
        let from = w[0] + if i > 0 { PIER_HALF } else { 0.0 };
        let to = w[1] - if i + 2 < supports.len() { PIER_HALF } else { 0.0 };
        if to - from < 1.0 {
            continue;
        }
        arch_span(out, s, from, to, crown, skins);
    }

    // 4. Heavy stone piers with cutwater starlings, impost moldings, pilasters & refuge bays.
    piers(out, s, supports, crown, skins);
}

/// Continuous projecting dressed-limestone string-course cornice ledge separating spandrel masonry
/// from the parapet wall along both sides of the bridge.
fn string_course(out: &mut Builder, s: &Site, skins: &Skins) {
    let ts = steps(0.0, s.run.length, 2.5);
    for side in [1.0, -1.0] {
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let p0 = v_add(s.deck(w[0], side * (s.half + 0.08)), [0.0, KERB - 0.14, 0.0]);
            let p1 = v_add(s.deck(w[1], side * (s.half + 0.08)), [0.0, KERB - 0.14, 0.0]);
            obar(out, mid, skins.trim, p0, p1, sd, 0.22, 0.24, true, false);
            // Underside drip fillet molding (`detail: true`).
            let f0 = v_add(s.deck(w[0], side * (s.half + 0.03)), [0.0, KERB - 0.30, 0.0]);
            let f1 = v_add(s.deck(w[1], side * (s.half + 0.03)), [0.0, KERB - 0.30, 0.0]);
            obar(out, mid, skins.trim, f0, f1, sd, 0.12, 0.09, true, true);
        }
    }
}

/// One masonry stone arch span: barrel vault intrados, spandrel walls, stepped dressed-limestone
/// voussoir ring, tall protruding keystone, and wrought-iron spandrel tie-rod anchor plates.
fn arch_span(out: &mut Builder, s: &Site, from: f64, to: f64, crown: f64, skins: &Skins) {
    let span = to - from;
    let n = ((span / 0.55).ceil().clamp(14.0, 36.0) as usize).next_multiple_of(2);
    let mid = (from + to) * 0.5;
    let free = [from, mid, to]
        .map(|t| s.run.level(t) - crown - s.low(t))
        .into_iter()
        .fold(0.0, f64::max);
    let rise = (span * 0.42).min((free * 0.80).max(0.65));

    // Cosine spacing keeps steep arch springings smooth.
    let ts: Vec<f64> = (0..=n)
        .map(|k| mid - span * 0.5 * (PI * k as f64 / n as f64).cos())
        .collect();
    let under = |t: f64| {
        let x = ((t - mid) / (span * 0.5)).clamp(-1.0, 1.0);
        s.run.level(t) - crown - rise * (1.0 - (1.0 - x * x).max(0.0).sqrt())
    };
    let d = s.half - 0.02;
    let line = |dist: f64| -> Vec<V> { ts.iter().map(|&t| up(s.point(t, dist), under(t))).collect() };
    let (l, r) = (line(d), line(-d));

    let mut along = vec![0.0];
    for k in 1..ts.len() {
        along.push(along[k - 1] + (ts[k] - ts[k - 1]).hypot(under(ts[k]) - under(ts[k - 1])));
    }

    // 1. Stone barrel vault intrados in darker rough stone for rich shadowed depth!
    for k in 1..ts.len() {
        let x = (ts[k - 1] + ts[k]) * 0.5 - mid;
        let h = s.run.at(s.lay, ts[k]).1;
        let round = [-x.signum() * h[0] * 0.5, -1.0, -x.signum() * h[1] * 0.5];
        let uv = [
            [0.0, along[k - 1]],
            [0.0, along[k]],
            [2.0 * d, along[k]],
            [2.0 * d, along[k - 1]],
        ];
        out.face((ts[k - 1] + ts[k]) * 0.5, skins.dark_stone, &[l[k - 1], l[k], r[k], r[k - 1]], &uv, round, false);
    }

    // 2. Spandrel walls + thick 3D projecting dressed-limestone voussoir arch ring & keystone!
    let key_k = n / 2;
    for side in [1.0, -1.0] {
        let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, side * d), [0.0, KERB, 0.0])).collect();
        let low = if side > 0.0 { &l } else { &r };

        for k in 1..ts.len() {
            let t_mid = (ts[k - 1] + ts[k]) * 0.5;
            let o2 = left(s.run.at(s.lay, t_mid).1);
            let out_n = [side * o2[0], 0.0, side * o2[1]];
            let fw = s.fwd_at(t_mid);

            // Masonry spandrel wall face.
            out.face(
                t_mid,
                skins.main,
                &[top[k - 1], top[k], low[k], low[k - 1]],
                &[
                    [ts[k - 1], -top[k - 1][1]],
                    [ts[k], -top[k][1]],
                    [ts[k], -low[k][1]],
                    [ts[k - 1], -low[k - 1][1]],
                ],
                out_n,
                false,
            );

            // 3D dressed-limestone voussoir arch ring block standing proud of the wall!
            let is_keystone = k == key_k || k == key_k + 1;
            let ring_h = (if is_keystone { 0.64f64 } else { 0.48 }).min((top[k][1] - low[k][1]).min(top[k - 1][1] - low[k - 1][1]).max(0.22));
            let relief = if is_keystone {
                0.15
            } else if k % 2 == 0 {
                0.10
            } else {
                0.08
            };
            let p0 = low[k - 1];
            let p1 = low[k];
            let q0 = v_add(p0, [0.0, ring_h, 0.0]);
            let q1 = v_add(p1, [0.0, ring_h, 0.0]);
            let v_out = v_mul(out_n, relief);
            let f0 = v_add(p0, v_out);
            let f1 = v_add(p1, v_out);
            let g0 = v_add(q0, v_out);
            let g1 = v_add(q1, v_out);
            // Outer front face of voussoir (kept in LOD 4.0 for strong arch ring silhouette!).
            out.face(
                t_mid,
                skins.trim,
                &[f0, f1, g1, g0],
                &[[along[k - 1], 0.0], [along[k], 0.0], [along[k], ring_h], [along[k - 1], ring_h]],
                out_n,
                false,
            );
            // Soffit & top relief bevel lips (`detail: true`).
            out.face(t_mid, skins.trim, &[p0, p1, f1, f0], &[[along[k - 1], 0.0], [along[k], 0.0], [along[k], relief], [along[k - 1], relief]], [0.0, -1.0, 0.0], true);
            out.face(t_mid, skins.trim, &[q0, g0, g1, q1], &[[along[k - 1], 0.0], [along[k], 0.0], [along[k], relief], [along[k - 1], relief]], [0.0, 1.0, 0.0], true);
            // Keystone side cheeks.
            if is_keystone {
                let side_dir = if k == key_k { v_mul(fw, -1.0) } else { fw };
                let (ea, eb, ec, ed) = if k == key_k { (p0, f0, g0, q0) } else { (p1, f1, g1, q1) };
                out.face(t_mid, skins.trim, &[ea, eb, ec, ed], &[[0.0, 0.0], [relief, 0.0], [relief, ring_h], [0.0, ring_h]], side_dir, true);
            }
        }

        // 3. Wrought-iron spandrel tie-rod star/diamond anchor plates above arch haunches (`detail: true`).
        if span >= 6.0 && rise >= 1.8 {
            for frac in [0.16, 0.84] {
                let st = from + span * frac;
                let y_sp = s.run.level(st) - crown - 0.55;
                if y_sp > under(st) + 0.65 {
                    let sd = s.side_at(st);
                    let fw = s.fwd_at(st);
                    let pc = v_add(up(s.point(st, side * d), y_sp), v_mul(sd, side * 0.03));
                    obox(out, st, skins.hardware, pc, sd, [0.0, 1.0, 0.0], fw, 0.03, 0.14, 0.14, 0, true);
                    obox(out, st, skins.hardware, v_add(pc, v_mul(sd, side * 0.032)), sd, [0.0, 1.0, 0.0], fw, 0.025, 0.048, 0.048, 0, true);
                }
            }
        }
    }

    // Solid collision hulls over the arch vault.
    for k in (0..n).step_by(3) {
        let (t0, t1) = (ts[k], ts[(k + 3).min(n)]);
        let c = s.block((t0, t1), (-d, d), under, |t| s.run.level(t) - 0.05);
        out.hull((t0 + t1) * 0.5, c);
    }
}

/// Heavy masonry piers with pointed triangular stone cutwaters (starlings), sloped limestone
/// icebreaker hoods, stepped rough-stone riverbed footings, dressed-limestone impost capital
/// moldings, projecting spandrel pilasters, refuge bays, and rainwater spouts.
fn piers(out: &mut Builder, s: &Site, supports: &[f64], crown: f64, skins: &Skins) {
    let Some(inner) = supports.get(1..supports.len().saturating_sub(1)) else { return };
    let d = s.half - 0.02;

    for (idx, &t) in inner.iter().enumerate() {
        let foot = s.low(t) - 1.5;
        let deck_y = s.run.level(t);
        let fw = s.fwd_at(t);
        let sd = s.side_at(t);

        // Estimate arch springing impost height matching adjacent spans.
        let prev_span = supports[idx + 1] - supports[idx] - PIER_HALF;
        let next_span = supports[idx + 2] - supports[idx + 1] - PIER_HALF;
        let avg_span = ((prev_span + next_span) * 0.5).max(3.0);
        let free = deck_y - crown - s.low(t);
        let rise = (avg_span * 0.42).min((free * 0.80).max(0.65));
        let impost_y = (deck_y - crown - rise).max(foot + 0.8);

        // 1. Main masonry pier shaft + collision hull.
        let c = s.block((t - PIER_HALF, t + PIER_HALF), (-d, d), |_| foot, |x| s.run.level(x) - 0.02);
        out.hull(t, c);
        let mut vis_c = c;
        let corners = [(t - PIER_HALF, -d), (t + PIER_HALF, -d), (t + PIER_HALF, d), (t - PIER_HALF, d)];
        for (over, open) in [(KERB, 0b101011), (-crown, 0b010111)] {
            for (k, (x, e)) in corners.into_iter().enumerate() {
                vis_c[4 + k][1] = s.deck(x, e)[1] + over;
            }
            out.solid(t, skins.main, &vis_c, open, false);
        }

        // 2. Stepped rough-stone riverbed footing plinth.
        let plinth_top = (s.low(t) + 0.85).min(impost_y - 0.25);
        if plinth_top > foot + 0.4 {
            let p_block = s.block((t - PIER_HALF - 0.22, t + PIER_HALF + 0.22), (-d - 0.22, d + 0.22), |_| foot, |_| plinth_top);
            out.solid(t, skins.dark_stone, &p_block, 1, false);
            let step_lip = s.block((t - PIER_HALF - 0.26, t + PIER_HALF + 0.26), (-d - 0.26, d + 0.26), |_| plinth_top - 0.14, |_| plinth_top + 0.02);
            out.solid(t, skins.trim, &step_lip, 1, true);
        }

        // 3. Dressed-limestone impost capital molding where the arch rings spring.
        let imp = s.block((t - PIER_HALF - 0.16, t + PIER_HALF + 0.16), (-d - 0.18, d + 0.18), |_| impost_y - 0.26, |_| impost_y + 0.05);
        out.solid(t, skins.trim, &imp, 1, false);

        // 4. Pointed triangular stone cutwaters (starlings) + sloped limestone icebreaker hoods!
        let nose_len = 1.45;
        let cut_top = (impost_y - 0.06).max(foot + 1.0);
        let hood_top = (cut_top + 0.65).min(deck_y - crown - 0.15);
        for sgn in [-1.0, 1.0] {
            let base_d = sgn * d;
            let tip_d = sgn * (d + nose_len);
            let p_l = up(s.point(t - PIER_HALF, base_d), foot);
            let p_r = up(s.point(t + PIER_HALF, base_d), foot);
            let p_tip = up(s.point(t, tip_d), foot);
            let q_l = [p_l[0], cut_top, p_l[2]];
            let q_r = [p_r[0], cut_top, p_r[2]];
            let q_tip = [p_tip[0], cut_top, p_tip[2]];
            let out_l = v_unit(v_add(v_mul(fw, -1.0), v_mul(sd, sgn * PIER_HALF / nose_len)));
            let out_r = v_unit(v_add(fw, v_mul(sd, sgn * PIER_HALF / nose_len)));
            out.face(t, skins.dark_stone, &[p_l, p_tip, q_tip, q_l], &[[0.0, foot], [1.5, foot], [1.5, cut_top], [0.0, cut_top]], out_l, false);
            out.face(t, skins.dark_stone, &[p_tip, p_r, q_r, q_tip], &[[0.0, foot], [1.5, foot], [1.5, cut_top], [0.0, cut_top]], out_r, false);
            out.wedge(t, [p_l, p_tip, p_r], [q_l, q_tip, q_r]);

            // Sloped dressed-limestone icebreaker pyramidal hood cap!
            let apex = up(s.point(t, base_d), hood_top);
            out.face(t, skins.trim, &[q_l, q_tip, apex], &[[0.0, 0.0], [1.5, 0.0], [0.7, 0.85]], v_unit(v_add(out_l, [0.0, 1.0, 0.0])), false);
            out.face(t, skins.trim, &[q_tip, q_r, apex], &[[0.0, 0.0], [1.5, 0.0], [0.7, 0.85]], v_unit(v_add(out_r, [0.0, 1.0, 0.0])), false);

            // Shallow integrated masonry pier pilaster rising cleanly out of the sloped icebreaker
            // hood up to the underside of the string-course cornice (no floating gap or clash).
            let pil_bot = cut_top + 0.02;
            let pil_top = deck_y + KERB - 0.26;
            let inner_mask = (1 << 2) | if sgn > 0.0 { 1 << 4 } else { 1 << 5 };
            if pil_top > hood_top + 0.06 {
                let pc = up(s.point(t, sgn * (d + 0.01)), (pil_bot + pil_top) * 0.5);
                obox(out, t, skins.main, pc, fw, [0.0, 1.0, 0.0], sd, 0.56, (pil_top - pil_bot) * 0.5, 0.13, inner_mask, false);
                // Cornice wrap-around break slightly proud of the continuous string-course.
                let cc = up(s.point(t, sgn * (d + 0.09)), deck_y + KERB - 0.14);
                obox(out, t, skins.trim, cc, fw, [0.0, 1.0, 0.0], sd, 0.62, 0.135, 0.17, inner_mask & !(1 << 2), false);
                let fc = up(s.point(t, sgn * (d + 0.05)), deck_y + KERB - 0.315);
                obox(out, t, skins.trim, fc, fw, [0.0, 1.0, 0.0], sd, 0.59, 0.045, 0.13, inner_mask & !(1 << 2), true);
            }

            // Rainwater spout with backing collar set cleanly below the drip fillet in the spandrel.
            let y_sp = deck_y - 0.34;
            if rise >= 1.2 && y_sp > impost_y + 0.8 {
                let sp_t = t + PIER_HALF + 0.30;
                if sp_t + 0.12 < s.open.1 {
                    let sp_fw = s.fwd_at(sp_t);
                    let sp_sd = s.side_at(sp_t);
                    let collar = up(s.point(sp_t, sgn * (d + 0.02)), y_sp);
                    obox(out, sp_t, skins.hardware, collar, sp_fw, [0.0, 1.0, 0.0], sp_sd, 0.09, 0.09, 0.02, inner_mask & !(1 << 2), true);
                    let spout = up(s.point(sp_t, sgn * (d + 0.15)), y_sp);
                    obox(out, sp_t, skins.hardware, spout, sp_fw, [0.0, 1.0, 0.0], sp_sd, 0.055, 0.055, 0.15, inner_mask & !(1 << 2), true);
                }
            }
        }
    }
}

/// Battered masonry stone abutments with flared coping-capped wing walls and closed approach walls.
fn abutments(out: &mut Builder, s: &Site, skins: &Skins) {
    let length = s.run.length;
    let (a, z) = s.open;
    let whole = a >= length;
    let ranges = if whole {
        vec![(0.0, length, false, false)]
    } else {
        vec![(0.0, a, false, true), (z, length, true, false)]
    };

    for (from, to, open_start, open_end) in ranges {
        if to - from < 0.05 {
            continue;
        }
        let ts = steps(from, to, 2.0);
        let bottom = |t: f64| s.low(t) - 1.1;

        for side in [1.0, -1.0] {
            let d = side * (s.half - 0.02);
            let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, d), [0.0, KERB, 0.0])).collect();
            let foot: Vec<V> = ts.iter().map(|&t| up(s.point(t, d), bottom(t).min(s.deck(t, d)[1] - s.kind.slab))).collect();
            for k in 1..ts.len() {
                let (t0, t1) = (ts[k - 1], ts[k]);
                let l = left(s.run.at(s.lay, t1).1);
                let uv = [[t0, -top[k - 1][1]], [t1, -top[k][1]], [t1, -foot[k][1]], [t0, -foot[k - 1][1]]];
                out.face((t0 + t1) * 0.5, skins.main, &[top[k - 1], top[k], foot[k], foot[k - 1]], &uv, [side * l[0], 0.0, side * l[1]], false);
            }
        }
        for k in ts.windows(2) {
            let c = s.block((k[0], k[1]), (-s.half, s.half), bottom, |t| s.run.level(t) - 0.05);
            out.hull((k[0] + k[1]) * 0.5, c);
        }

        // End face + flared masonry wing walls with pale dressed-limestone coping stones.
        for (t, active, dir) in [(from, open_start, -1.0), (to, open_end, 1.0)] {
            if !active {
                continue;
            }
            let fw = s.fwd_at(t);
            let sd = s.side_at(t);
            let back_dir = v_mul(fw, -dir);
            let (l, r) = (s.half - 0.02, -(s.half - 0.02));
            let y_top = |d: f64| s.deck(t, d)[1] - s.kind.slab;
            let q = [
                up(s.point(t, l), y_top(l)),
                up(s.point(t, r), y_top(r)),
                up(s.point(t, r), bottom(t)),
                up(s.point(t, l), bottom(t)),
            ];
            out.face(t - dir * 0.01, skins.main, &q, &[[l, -y_top(l)], [r, -y_top(r)], [r, -bottom(t)], [l, -bottom(t)]], v_mul(fw, dir), false);

            // Corner limestone quoined pilasters framing the end arch springings (flush with parapet).
            for side in [1.0, -1.0] {
                let pc = up(s.point(t, side * (s.half + 0.10)), (bottom(t) + s.run.level(t) + KERB + 1.15) * 0.5);
                let ph = (s.run.level(t) + KERB + 1.15 - bottom(t)) * 0.5;
                obox(out, t, skins.main, pc, fw, [0.0, 1.0, 0.0], sd, 0.42, ph, 0.26, 1, false);
                let cap = up(s.point(t, side * (s.half + 0.10)), s.run.level(t) + KERB + 1.24);
                obox(out, t, skins.trim, cap, fw, [0.0, 1.0, 0.0], sd, 0.48, 0.10, 0.30, 1, true);

                // Flared angled stone wing wall sweeping back into the embankment slope.
                let wing_len = (s.run.level(t) - s.low(t)).clamp(2.2, 5.0);
                let flare_dir = v_unit(v_add(v_mul(back_dir, 0.82), v_mul(sd, side * 0.57)));
                let w_start = v_add(up(s.point(t, side * s.half), 0.0), v_mul(back_dir, 0.36));
                let w_end = v_add(w_start, v_mul(flare_dir, wing_len));
                let w_n = v_unit(v_cross([0.0, 1.0, 0.0], flare_dir));
                let w_out = if v_dot(w_n, v_mul(sd, side)) < 0.0 { v_mul(w_n, -1.0) } else { w_n };
                let thick = 0.48;
                let top0 = s.run.level(t) + KERB + 0.78;
                let top1 = (s.ground.height([w_end[0], w_end[2]]) + 0.35).min(top0 - 1.0);
                let bot0 = bottom(t);
                let bot1 = s.ground.height([w_end[0], w_end[2]]) - 1.1;

                let p0i = [w_start[0], bot0, w_start[2]];
                let p1i = [w_end[0], bot1, w_end[2]];
                let q0i = [w_start[0], top0, w_start[2]];
                let q1i = [w_end[0], top1, w_end[2]];
                let wing = [p0i, p1i, v_add(p1i, v_mul(w_out, thick)), v_add(p0i, v_mul(w_out, thick)), q0i, q1i, v_add(q1i, v_mul(w_out, thick)), v_add(q0i, v_mul(w_out, thick))];
                out.solid(t, skins.main, &wing, 1, false);
                out.hull(t, wing);
                // Dressed limestone coping cap crowning the wing wall.
                let co = v_mul(w_out, 0.06);
                let c0i = v_sub(q0i, co);
                let c1i = v_sub(q1i, co);
                let ch = [0.0, 0.14, 0.0];
                let cap = [c0i, c1i, v_add(q1i, v_add(v_mul(w_out, thick), co)), v_add(q0i, v_add(v_mul(w_out, thick), co)), v_add(c0i, ch), v_add(c1i, ch), v_add(v_add(q1i, v_add(v_mul(w_out, thick), co)), ch), v_add(v_add(q0i, v_add(v_mul(w_out, thick), co)), ch)];
                out.solid(t, skins.trim, &cap, 1, true);
            }
        }
    }
}

use super::structure::v_sub;

#[cfg(test)]
mod tests {
    use super::super::bridge::Bridge;
    use super::super::structure::Ground;
    use super::super::{layout, pieces as all, styles, RoadNet};
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};

    #[test]
    fn stone_arch_bridge_has_lods_valid_normals_and_handles_angles() {
        for yaw in [0.0f64, 32.0] {
            let mut h = Heightmap::new(96, 96, 4.0, 40.0);
            let (dx, dz) = (yaw.to_radians().cos() as f32, yaw.to_radians().sin() as f32);
            let (cx, cz) = (192.0f32, 192.0f32);
            for j in 0..96 {
                for i in 0..96 {
                    let along = (i as f32 * 4.0 - cx) * dx + (j as f32 * 4.0 - cz) * dz;
                    let depth = (1.0 - (along / 28.0).powi(2)).max(0.0) * 10.0;
                    h.set(i, j, 40.0 - depth);
                }
            }
            let mut n = RoadNet::default();
            let a = n.add_node([cx - dx * 40.0, cz - dz * 40.0]);
            let b = n.add_node([cx + dx * 40.0, cz + dz * 40.0]);
            let e = n.connect(a, b, "asf3").unwrap();
            n.set_built(e, Some(Bridge::new("arches")), None);
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
            assert!(!pieces.is_empty());
            for p in &pieces {
                let m = Model::read(&p.model.write()).unwrap();
                let l1 = m.lod(1.0).unwrap();
                let l4 = m.lod(4.0).unwrap();
                assert!(l1.faces.len() > l4.faces.len() && l1.faces.len() < 16_000);
                assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty());
                assert!(m.lod(LOD_ROADWAY).unwrap().faces.iter().all(|f| m.lod(LOD_ROADWAY).unwrap().normals[f.vertices[0].normal as usize][1] < -0.5));
            }
        }
    }
}
