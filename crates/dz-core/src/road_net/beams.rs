//! Detailed precast concrete T-girder highway viaduct generator: bulb-T beams with flared top
//! haunches and end/intermediate cross-diaphragms, cantilevered deck edge cornices with drip lips,
//! mid-bay drainage scuppers, flush steel expansion joints, elastomeric/steel bearing pads on
//! pedestals, twin-column octagonal concrete portal piers (or single hammerhead pier on narrow
//! roads) with stepped footings, and flared wing-wall concrete abutments.

use super::bridge::Site;
use super::structure::{
    cylinder, material, obar, obox, steps, up, v_add, Builder, Skin, KERB,
};
use super::truss::{self, abutments, expansion_joints, scuppers, ABUT_GAP, PIER_GAP};

/// Height of the elastomeric/steel pot bearing pad beneath each concrete T-girder.
const PAD_H: f64 = 0.14;
/// Height of the raised concrete bearing pedestal beneath each pad.
const PED_H: f64 = 0.12;

/// Girder depth below deck slab, scaled modestly for wide viaducts.
pub(super) fn girder_depth(kind_under: f64, half: f64) -> f64 {
    (kind_under + (half - 4.5).max(0.0) * 0.06).clamp(0.90, 1.25)
}

/// Lateral offsets of the precast bulb-T girders across the bridge deck.
fn girder_offsets(half: f64) -> Vec<f64> {
    if half >= 5.2 {
        vec![-0.80, -0.40, 0.0, 0.40, 0.80]
    } else if half >= 3.6 {
        vec![-0.78, -0.26, 0.26, 0.78]
    } else {
        vec![-0.68, 0.0, 0.68]
    }
    .into_iter()
    .map(|k| k * half)
    .collect()
}

/// Builds the complete concrete T-girder viaduct.
pub(super) fn build(out: &mut Builder, s: &Site, supports: &[f64], main_skins: &truss::Skins) {
    let g_depth = girder_depth(s.kind.under, s.half);
    let total_depth = s.kind.slab + g_depth;
    let offsets = girder_offsets(s.half);
    let panels = out.skin(material("concrete_panels", ""));

    // Reuse flared wing-wall concrete abutments (with bridge seat lowered to exact pad/pedestal level!).
    let abut_depth = total_depth - truss::BEARING_H - truss::PEDESTAL_H + PAD_H + PED_H;
    abutments(out, s, supports, abut_depth, main_skins);

    // Portal / hammerhead concrete piers with bearing pedestals and elastomeric pads.
    portal_piers(out, s, supports, total_depth, &offsets, main_skins);

    // Cantilevered deck edge cornice with sloped haunch & drip lip, plus expansion joints.
    deck_cornice(out, s, main_skins);
    expansion_joints(out, s, supports, (s.half - 0.14).max(1.0), main_skins);

    // Span-by-span precast bulb-T concrete girders & diaphragms.
    let slab = s.kind.slab;
    for (idx, w) in supports.windows(2).enumerate() {
        if w[1] - w[0] < 2.5 {
            continue;
        }
        let gap_a = if idx == 0 { ABUT_GAP } else { PIER_GAP * 0.6 };
        let gap_b = if idx + 2 == supports.len() { ABUT_GAP } else { PIER_GAP * 0.6 };
        let s0 = w[0] + gap_a;
        let s1 = w[1] - gap_b;
        let span_len = s1 - s0;
        if span_len < 2.0 {
            continue;
        }

        let ts = steps(s0, s1, 3.0);
        // 1. Precast concrete bulb-T girders (wide bottom bulb, recessed web, flared top flange).
        for &d in &offsets {
            for k in ts.windows(2) {
                let mid = (k[0] + k[1]) * 0.5;
                let sd = s.side_at(mid);
                let bulb_h = 0.22;
                let top_fl_h = 0.14;
                let web_h = (g_depth - bulb_h - top_fl_h).max(0.18);
                // Bottom bulb flange.
                obar(out, mid, panels, v_add(s.deck(k[0], d), [0.0, -slab - g_depth + bulb_h * 0.5, 0.0]), v_add(s.deck(k[1], d), [0.0, -slab - g_depth + bulb_h * 0.5, 0.0]), sd, 0.44, bulb_h, false, false);
                // Vertical web.
                obar(out, mid, panels, v_add(s.deck(k[0], d), [0.0, -slab - top_fl_h - web_h * 0.5, 0.0]), v_add(s.deck(k[1], d), [0.0, -slab - top_fl_h - web_h * 0.5, 0.0]), sd, 0.20, web_h, true, false);
                // Flared top haunch flange meeting deck soffit cleanly.
                obar(out, mid, main_skins.concrete, v_add(s.deck(k[0], d), [0.0, -slab - top_fl_h * 0.5, 0.0]), v_add(s.deck(k[1], d), [0.0, -slab - top_fl_h * 0.5, 0.0]), sd, 0.52, top_fl_h, true, false);
            }
        }

        // 2. Solid transverse end diaphragms + intermediate cross-diaphragms tying T-beams together.
        let d_min = offsets[0];
        let d_max = offsets[offsets.len() - 1];
        let diaph_n = (span_len / 6.0).round().max(1.0) as usize;
        for di in 0..=diaph_n {
            let dt = s0 + span_len * di as f64 / diaph_n as f64;
            let is_end = di == 0 || di == diaph_n;
            let fw = s.fwd_at(dt);
            let thick = if is_end { 0.36 } else { 0.24 };
            let h = g_depth - 0.14;
            let p_l = v_add(s.deck(dt, d_min), [0.0, -slab - h * 0.5 - 0.02, 0.0]);
            let p_r = v_add(s.deck(dt, d_max), [0.0, -slab - h * 0.5 - 0.02, 0.0]);
            obar(out, dt, panels, p_l, p_r, fw, thick, h, true, !is_end);
        }

        // 3. Elastomeric/steel bearing pads + concrete pedestals directly beneath every T-girder!
        for bt in [s0 + 0.26, s1 - 0.26] {
            let fw = s.fwd_at(bt);
            let sd = s.side_at(bt);
            for &d in &offsets {
                let g_bot = s.deck(bt, d)[1] - total_depth;
                let pad_c = up(s.point(bt, d), g_bot - PAD_H * 0.5);
                let ped_c = up(s.point(bt, d), g_bot - PAD_H - PED_H * 0.5);
                // Dark steel/elastomeric bearing pad.
                obox(out, bt, main_skins.hardware, pad_c, fw, [0.0, 1.0, 0.0], sd, 0.24, PAD_H * 0.5, 0.28, 0, false);
                // Concrete bearing pedestal rising above the pier cap / abutment seat.
                obox(out, bt, main_skins.concrete, ped_c, fw, [0.0, 1.0, 0.0], sd, 0.30, PED_H * 0.5, 0.34, 1, false);
            }
        }

        // 4. Mid-bay drainage scuppers & vertical downspouts.
        scuppers(out, s, &ts, g_depth, main_skins);
    }
}

/// Overhanging cantilevered concrete deck edge cornice with underside drip lip.
fn deck_cornice(out: &mut Builder, s: &Site, skins: &truss::Skins) {
    let slab = s.kind.slab;
    let (a, z) = s.open;
    if z - a < 0.5 {
        return;
    }
    let ts = steps(a - 0.2, z + 0.2, 2.5);
    for side in [1.0, -1.0] {
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            // Outer fascia cornice beam overhanging slightly past deck edge.
            let p0 = v_add(s.deck(w[0], side * (s.half + 0.12)), [0.0, (KERB - slab * 0.65) * 0.5, 0.0]);
            let p1 = v_add(s.deck(w[1], side * (s.half + 0.12)), [0.0, (KERB - slab * 0.65) * 0.5, 0.0]);
            obar(out, mid, skins.concrete, p0, p1, sd, 0.26, slab * 0.72 + KERB, true, false);
            // Underside haunch strip tapering cleanly back toward deck soffit.
            let h0 = v_add(s.deck(w[0], side * (s.half - 0.08)), [0.0, -slab - 0.03, 0.0]);
            let h1 = v_add(s.deck(w[1], side * (s.half - 0.08)), [0.0, -slab - 0.03, 0.0]);
            obar(out, mid, skins.concrete, h0, h1, sd, 0.42, 0.08, true, true);
            // Crisp dark drip molding beneath outer cornice edge (`detail: true`).
            let d0 = v_add(s.deck(w[0], side * (s.half + 0.19)), [0.0, -slab * 0.66 - 0.02, 0.0]);
            let d1 = v_add(s.deck(w[1], side * (s.half + 0.19)), [0.0, -slab * 0.66 - 0.02, 0.0]);
            obar(out, mid, skins.concrete_old, d0, d1, sd, 0.06, 0.04, true, true);
        }
    }
}

/// Concrete portal piers (twin octagonal columns on wider decks, single chamfered column on narrow
/// decks) with cantilevered hammerhead pier caps, intermediate tie beams, and stepped footings.
fn portal_piers(out: &mut Builder, s: &Site, supports: &[f64], total_depth: f64, _offsets: &[f64], skins: &truss::Skins) {
    let Some(inner) = supports.get(1..supports.len().saturating_sub(1)) else { return };
    let cap_half_t = 0.78;
    let cap_half_d = s.half + 0.24;

    for &t in inner {
        let seat_y = s.run.level(t) - total_depth - PAD_H - PED_H;
        let foot = s.low(t) - 1.5;
        if seat_y - foot < 0.6 {
            continue;
        }
        let fw = s.fwd_at(t);
        let sd = s.side_at(t);
        let cap_bot = seat_y - 0.72;

        // 1. Cantilevered hammerhead pier cap + chamfered drip collar.
        let cap = s.block((t - cap_half_t, t + cap_half_t), (-cap_half_d, cap_half_d), |_| cap_bot, |x| s.run.level(x) - total_depth - PAD_H - PED_H + 0.01);
        out.solid(t, skins.concrete, &cap, 0, false);
        out.hull(t, cap);
        let lip = s.block((t - cap_half_t - 0.06, t + cap_half_t + 0.06), (-cap_half_d - 0.06, cap_half_d + 0.06), |_| seat_y - 0.14, |_| seat_y + 0.01);
        out.solid(t, skins.concrete, &lip, 1, true);

        // 2. Twin octagonal columns on wide bridges, or single stout octagonal column on narrow ones.
        let cols: Vec<f64> = if s.half >= 3.4 {
            vec![-s.half * 0.56, s.half * 0.56]
        } else {
            vec![0.0]
        };
        let col_r = if cols.len() == 2 { 0.56 } else { 0.72 };
        let plinth_top = (s.low(t) + 0.95).min(cap_bot - 0.5);
        let col_bot = if plinth_top > foot + 0.4 { plinth_top - 0.05 } else { foot };

        // Tapered haunch bracket linking each column smoothly up into the hammerhead cap.
        for &cd in &cols {
            let p_bot = up(s.point(t, cd), col_bot);
            let p_top = up(s.point(t, cd), cap_bot + 0.04);
            cylinder(out, t, skins.concrete, p_bot, p_top, col_r, 8, false, false);
            let col_hull = s.block((t - col_r * 0.85, t + col_r * 0.85), (cd - col_r * 0.85, cd + col_r * 0.85), |_| foot, |_| cap_bot);
            out.hull(t, col_hull);

            // Capital collar flaring into cap underside (`detail: true`).
            let haunch_c = up(s.point(t, cd), cap_bot - 0.18);
            obox(out, t, skins.concrete, haunch_c, fw, [0.0, 1.0, 0.0], sd, cap_half_t * 0.88, 0.20, col_r * 1.18, 0b001000, true);
        }

        // Intermediate portal tie beam connecting twin columns when pier is tall.
        if cols.len() == 2 && cap_bot - col_bot > 5.0 {
            let tie_y = (cap_bot + col_bot) * 0.5;
            let p_l = up(s.point(t, cols[0]), tie_y);
            let p_r = up(s.point(t, cols[1]), tie_y);
            obar(out, t, skins.concrete, p_l, p_r, fw, 0.62, 0.58, true, false);
        }

        // 3. Stepped weathered concrete riverbed footing plinth uniting the columns.
        if plinth_top > foot + 0.4 {
            let p_half_d = if cols.len() == 2 { s.half * 0.80 } else { col_r + 0.45 };
            let plinth = s.block((t - 1.05, t + 1.05), (-p_half_d, p_half_d), |_| foot, |_| plinth_top);
            out.solid(t, skins.concrete_old, &plinth, 1, false);
            let cap_step = s.block((t - 1.11, t + 1.11), (-p_half_d - 0.06, p_half_d + 0.06), |_| plinth_top - 0.14, |_| plinth_top + 0.02);
            out.solid(t, skins.concrete_old, &cap_step, 1, true);
        }
        let _: Skin = skins.concrete;
    }
}

#[cfg(test)]
mod tests {
    use super::super::bridge::Bridge;
    use super::super::structure::Ground;
    use super::super::{layout, pieces as all, styles, RoadNet};
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};

    #[test]
    fn concrete_beam_bridge_has_lods_and_handles_narrow_and_wide() {
        for family in ["asf3", "asf1"] {
            let mut h = Heightmap::new(96, 96, 4.0, 40.0);
            for j in 0..96 {
                for i in 0..96 {
                    let depth = (1.0 - ((i as f32 * 4.0 - 192.0) / 30.0).powi(2)).max(0.0) * 10.0;
                    h.set(i, j, 40.0 - depth);
                }
            }
            let mut n = RoadNet::default();
            let a = n.add_node([148.0, 192.0]);
            let b = n.add_node([236.0, 192.0]);
            let e = n.connect(a, b, family).unwrap();
            n.set_built(e, Some(Bridge::new("beams")), None);
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
            assert!(!pieces.is_empty(), "{family}");
            for p in &pieces {
                let m = Model::read(&p.model.write()).unwrap();
                let l1 = m.lod(1.0).unwrap();
                let l4 = m.lod(4.0).unwrap();
                assert!(l1.faces.len() > l4.faces.len() && l1.faces.len() < 15_000, "{family}");
                assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty(), "{family}");
                assert!(m.lod(LOD_ROADWAY).unwrap().faces.iter().all(|f| m.lod(LOD_ROADWAY).unwrap().normals[f.vertices[0].normal as usize][1] < -0.5));
            }
        }
    }
}
