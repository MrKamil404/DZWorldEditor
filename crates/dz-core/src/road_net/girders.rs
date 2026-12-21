//! Detailed riveted steel plate-girder bridge generator: deep built-up I-girders with stepped
//! mid-span flange cover plates, web stiffeners and bolted web splice plates, transverse
//! X-braced cross-frame diaphragms, bottom lateral wind X-bracing, cantilevered steel deck fascia
//! C-channels with outrigger brackets, mid-bay drainage scuppers, flush expansion joints, and
//! shared cutwater concrete piers, flared wing-wall abutments, and fixed/expansion pin bearings.

use super::bridge::Site;
use super::structure::{
    gusset_poly, obar, obox, rivet_row, steps, v_add, v_mul, Builder, KERB,
};
use super::truss::{
    abutments, bearings_at, c_channel, expansion_joints, i_beam, piers, scuppers, Skins,
    ABUT_GAP, PIER_GAP,
};

/// Girder depth below the concrete deck slab, scaled slightly for wide multi-lane bridges.
pub(super) fn girder_depth(kind_under: f64, half: f64) -> f64 {
    (kind_under + (half - 4.5).max(0.0) * 0.08).clamp(1.10, 1.45)
}

/// Lateral offsets of the main plate girders across the bridge deck.
fn girder_offsets(half: f64) -> Vec<f64> {
    if half >= 5.2 {
        vec![-0.78, -0.26, 0.26, 0.78]
    } else {
        vec![-0.72, 0.0, 0.72]
    }
    .into_iter()
    .map(|k| k * half)
    .collect()
}

/// Builds the complete steel plate-girder bridge.
pub(super) fn build(out: &mut Builder, s: &Site, supports: &[f64], skins: &Skins) {
    let g_depth = girder_depth(s.kind.under, s.half);
    let total_depth = s.kind.slab + g_depth;
    let offsets = girder_offsets(s.half);

    // 1. Concrete abutments with flared wing walls, approach pilasters and bridge seats.
    abutments(out, s, supports, total_depth, skins);

    // 2. Cutwater-nosed concrete river piers with armored prows and stepped footings.
    piers(out, s, supports, total_depth, skins);

    // 3. Cantilevered steel edge fascia C-channel, drip lip, and deck expansion joints.
    deck_fascia(out, s, supports, skins);
    expansion_joints(out, s, supports, (s.half - 0.14).max(1.0), skins);

    // 4. Span-by-span riveted plate girders, diaphragms, lateral bracing, scuppers, bearings.
    for (idx, w) in supports.windows(2).enumerate() {
        if w[1] - w[0] < 3.0 {
            continue;
        }
        let gap_a = if idx == 0 { ABUT_GAP } else { PIER_GAP };
        let gap_b = if idx + 2 == supports.len() { ABUT_GAP } else { PIER_GAP };
        let s0 = w[0] + gap_a;
        let s1 = w[1] - gap_b;
        let span_len = s1 - s0;
        if span_len < 2.5 {
            continue;
        }

        let target_bay = 4.6;
        let n_bays = ((span_len / target_bay).round() as usize).max(2);
        let ts: Vec<f64> = (0..=n_bays).map(|k| s0 + span_len * k as f64 / n_bays as f64).collect();
        let slab = s.kind.slab;

        // Main riveted plate girders with stepped mid-span flange cover plates, stiffeners & splices.
        for &d in &offsets {
            let flange_w = 0.48;
            let flange_t = 0.052;
            let web_t = 0.054;
            for k in 0..n_bays {
                let mid = (ts[k] + ts[k + 1]) * 0.5;
                let sd = s.side_at(mid);
                let p0 = v_add(s.deck(ts[k], d), [0.0, -slab - g_depth * 0.5 - 0.004, 0.0]);
                let p1 = v_add(s.deck(ts[k + 1], d), [0.0, -slab - g_depth * 0.5 - 0.004, 0.0]);
                let open_ends = k > 0 && k + 1 < n_bays;
                i_beam(out, mid, skins.main, p0, p1, sd, flange_w, g_depth, flange_t, web_t, open_ends, false);
            }

            // Stepped thickened mid-span flange cover plates (middle ~55% of span where bending peaks!).
            if span_len >= 8.0 {
                let c0 = s0 + span_len * 0.22;
                let c1 = s1 - span_len * 0.22;
                for c_seg in steps(c0, c1, 4.0).windows(2) {
                    let mid = (c_seg[0] + c_seg[1]) * 0.5;
                    let sd = s.side_at(mid);
                    let pt_b0 = v_add(s.deck(c_seg[0], d), [0.0, -slab - g_depth - 0.022, 0.0]);
                    let pt_b1 = v_add(s.deck(c_seg[1], d), [0.0, -slab - g_depth - 0.022, 0.0]);
                    obar(out, mid, skins.main, pt_b0, pt_b1, sd, flange_w - 0.06, 0.032, false, true);
                }
            }

            // Heavy vertical bearing stiffeners at span ends + intermediate web stiffeners every ~2.3 m.
            let stiff_ts = steps(s0, s1, 2.3);
            for (si, &st) in stiff_ts.iter().enumerate() {
                let is_end = si == 0 || si + 1 == stiff_ts.len();
                let sd = s.side_at(st);
                let fw = s.fwd_at(st);
                let sw = if is_end { 0.048 } else { 0.032 };
                let sh = (g_depth - 2.0 * flange_t).max(0.1);
                let c = v_add(s.deck(st, d), [0.0, -slab - g_depth * 0.5, 0.0]);
                obox(out, st, skins.main, c, sd, [0.0, 1.0, 0.0], fw, flange_w * 0.46, sh * 0.5, sw * 0.5, 0b001100, !is_end);
                // Twin end bearing stiffener pair for real shear-carrying look at supports.
                if is_end {
                    let shift = if si == 0 { 0.14 } else { -0.14 };
                    let c2 = v_add(s.deck(st + shift, d), [0.0, -slab - g_depth * 0.5, 0.0]);
                    obox(out, st, skins.main, c2, sd, [0.0, 1.0, 0.0], fw, flange_w * 0.48, sh * 0.5, 0.026, 0b001100, false);
                }
            }

            // Riveted vertical web splice plates at third-points (`detail: true`).
            if span_len >= 12.0 {
                for frac in [0.33, 0.67] {
                    let st = s0 + span_len * frac;
                    let sd = s.side_at(st);
                    let fw = s.fwd_at(st);
                    let sp_h = (g_depth - 0.18).max(0.2);
                    for side in [-1.0, 1.0] {
                        let out_n = v_mul(sd, side);
                        let sc = v_add(s.deck(st, d), v_add(v_mul(out_n, web_t * 0.5 + 0.014), [0.0, -slab - g_depth * 0.5, 0.0]));
                        obox(out, st, skins.main, sc, sd, [0.0, 1.0, 0.0], fw, 0.014, sp_h * 0.5, 0.24, 0, true);
                        for rx in [-0.12, 0.12] {
                            let ra = v_add(sc, v_add(v_mul(fw, rx), v_add(v_mul(out_n, 0.014), [0.0, -sp_h * 0.38, 0.0])));
                            let rb = v_add(sc, v_add(v_mul(fw, rx), v_add(v_mul(out_n, 0.014), [0.0, sp_h * 0.38, 0.0])));
                            rivet_row(out, st, skins.main, ra, rb, out_n, 5, 0.026, 0.015);
                        }
                    }
                }
            }
        }

        // Transverse cross-frame X-diaphragms at every bay station + end cross-beams.
        for (k, &st) in ts.iter().enumerate() {
            let is_end = k == 0 || k == n_bays;
            let fw = s.fwd_at(st);
            let sd = s.side_at(st);
            if is_end {
                let p_l = v_add(s.deck(st, offsets[0]), [0.0, -slab - g_depth * 0.44, 0.0]);
                let p_r = v_add(s.deck(st, offsets[offsets.len() - 1]), [0.0, -slab - g_depth * 0.44, 0.0]);
                i_beam(out, st, skins.main, p_l, p_r, fw, 0.24, g_depth * 0.68, 0.032, 0.036, true, false);
            } else {
                let y_hi = -slab - 0.18;
                let y_lo = -slab - g_depth + 0.18;
                for pair in offsets.windows(2) {
                    let (d0, d1) = (pair[0], pair[1]);
                    obar(out, st, skins.main, v_add(s.deck(st, d0), [0.0, y_hi, 0.0]), v_add(s.deck(st, d1), [0.0, y_hi, 0.0]), fw, 0.10, 0.10, true, false);
                    obar(out, st, skins.main, v_add(s.deck(st, d0), [0.0, y_lo, 0.0]), v_add(s.deck(st, d1), [0.0, y_lo, 0.0]), fw, 0.10, 0.10, true, false);
                    obar(out, st, skins.main, v_add(s.deck(st, d0), [0.0, y_hi, 0.0]), v_add(s.deck(st, d1), [0.0, y_lo, 0.0]), fw, 0.075, 0.09, true, true);
                    obar(out, st + 0.06, skins.main, v_add(s.deck(st + 0.06, d1), [0.0, y_hi, 0.0]), v_add(s.deck(st + 0.06, d0), [0.0, y_lo, 0.0]), fw, 0.075, 0.09, true, true);
                }
            }

            // Cantilevered steel outrigger brackets under deck slab overhang on both outer girders!
            for side in [1.0, -1.0] {
                let d_in = side * offsets[offsets.len() - 1].abs();
                let d_out = side * (s.half - 0.02);
                if (d_out - d_in).abs() < 0.25 {
                    continue;
                }
                let p_low = v_add(s.deck(st, d_in), [0.0, -slab - g_depth * 0.62, 0.0]);
                let p_hi = v_add(s.deck(st, d_out), [0.0, -slab - 0.03, 0.0]);
                obar(out, st, skins.main, p_low, p_hi, fw, 0.12, 0.14, false, false);
                let g_orig = s.deck(st, 0.0);
                gusset_poly(
                    out,
                    st,
                    skins.main,
                    g_orig,
                    sd,
                    [0.0, 1.0, 0.0],
                    fw,
                    &[[d_in, -slab - g_depth * 0.62], [d_out, -slab - 0.02], [d_in, -slab - 0.02]],
                    0.028,
                    true,
                );
            }
        }

        // Bottom lateral wind X-bracing between outer girders in every bay!
        let y_wind = -slab - g_depth + 0.12;
        let (d_min, d_max) = (offsets[0], offsets[offsets.len() - 1]);
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let fw = s.fwd_at(mid);
            let a_l = v_add(s.deck(w[0], d_min), [0.0, y_wind, 0.0]);
            let a_r = v_add(s.deck(w[0], d_max), [0.0, y_wind, 0.0]);
            let b_l = v_add(s.deck(w[1], d_min), [0.0, y_wind, 0.0]);
            let b_r = v_add(s.deck(w[1], d_max), [0.0, y_wind, 0.0]);
            obar(out, mid, skins.main, a_l, b_r, [0.0, 1.0, 0.0], 0.085, 0.11, true, false);
            obar(out, mid, skins.main, v_add(a_r, [0.0, 0.04, 0.0]), v_add(b_l, [0.0, 0.04, 0.0]), [0.0, 1.0, 0.0], 0.085, 0.11, true, false);
            let xc = v_mul(v_add(v_add(a_l, a_r), v_add(b_l, b_r)), 0.25);
            gusset_poly(
                out,
                mid,
                skins.main,
                v_add(xc, [0.0, 0.02, 0.0]),
                fw,
                sd,
                [0.0, 1.0, 0.0],
                &[[0.44, 0.0], [0.0, 0.40], [-0.44, 0.0], [0.0, -0.40]],
                0.026,
                true,
            );
        }

        // Mid-bay drainage scuppers & vertical downspouts clear of cross-frames.
        scuppers(out, s, &ts, g_depth, skins);

        // Fixed & expansion steel pin/rocker bearings beneath every plate girder.
        bearings_at(out, s, &ts, total_depth, &offsets, skins);
    }
}

/// Continuous steel C-channel deck fascia wrapping slab sides & approach retaining edge cleanly.
fn deck_fascia(out: &mut Builder, s: &Site, supports: &[f64], skins: &Skins) {
    let length = s.run.length;
    let slab = s.kind.slab;
    let (a, z) = s.open;
    let ts = steps(0.0, length, 2.5);
    for side in [1.0, -1.0] {
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            if mid >= a - 0.1 && mid <= z + 0.1 {
                let sd = v_mul(s.side_at(mid), -side);
                let p0 = v_add(s.deck(w[0], side * (s.half + 0.01)), [0.0, (KERB - slab) * 0.5, 0.0]);
                let p1 = v_add(s.deck(w[1], side * (s.half + 0.01)), [0.0, (KERB - slab) * 0.5, 0.0]);
                c_channel(out, mid, skins.main, p0, p1, sd, 0.14, slab + KERB + 0.02, 0.036, true, false);
                let d0 = v_add(s.deck(w[0], side * (s.half + 0.06)), [0.0, -slab - 0.015, 0.0]);
                let d1 = v_add(s.deck(w[1], side * (s.half + 0.06)), [0.0, -slab - 0.015, 0.0]);
                obar(out, mid, skins.main, d0, d1, s.side_at(mid), 0.04, 0.03, true, true);
            }
        }
    }
    let _ = supports;
}

#[cfg(test)]
mod tests {
    use super::super::bridge::Bridge;
    use super::super::structure::Ground;
    use super::super::{layout, pieces as all, styles, RoadNet};
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};

    #[test]
    fn plate_girder_bridge_has_lods_bearings_and_handles_angles() {
        for yaw in [0.0f64, 37.0] {
            let mut h = Heightmap::new(96, 96, 4.0, 40.0);
            let (dx, dz) = (yaw.to_radians().cos() as f32, yaw.to_radians().sin() as f32);
            let (cx, cz) = (192.0f32, 192.0f32);
            for j in 0..96 {
                for i in 0..96 {
                    let along = (i as f32 * 4.0 - cx) * dx + (j as f32 * 4.0 - cz) * dz;
                    let depth = (1.0 - (along / 32.0).powi(2)).max(0.0) * 10.0;
                    h.set(i, j, 40.0 - depth);
                }
            }
            let mut n = RoadNet::default();
            let a = n.add_node([cx - dx * 44.0, cz - dz * 44.0]);
            let b = n.add_node([cx + dx * 44.0, cz + dz * 44.0]);
            let e = n.connect(a, b, "asf2").unwrap();
            n.set_built(e, Some(Bridge::new("girders")), None);
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
            assert!(!pieces.is_empty());
            for p in &pieces {
                let m = Model::read(&p.model.write()).unwrap();
                let l1 = m.lod(1.0).unwrap();
                let l4 = m.lod(4.0).unwrap();
                assert!(l1.faces.len() > l4.faces.len() && l1.faces.len() < 15_000);
                assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty());
                assert!(m.lod(LOD_ROADWAY).unwrap().faces.iter().all(|f| m.lod(LOD_ROADWAY).unwrap().normals[f.vertices[0].normal as usize][1] < -0.5));
            }
        }
    }
}
