//! Detailed heavy-timber trestle bridge generator: octagonal stripped-log pile bents (darkened
//! barked bases in water/soil), multi-tier double horizontal girts and opposing sway X-bracing,
//! longitudinal tower bracing between tall adjacent bents, triangular timber icebreaker fenders,
//! double-beam caps with steel U-straps and corbel bolsters, longitudinal stringers with mid-span
//! bridging and knee braces, stacked-log crib abutments with flared wing walls, raised wheel-guard
//! curbs on drainage riser blocks, staggered wheel-track runner boards, and bolted timber railings
//! with flared entry wings.
//!
//! Every member is oriented in the local bridge frame (`Site::fwd_at`, `Site::side_at`, `up`) so
//! bridges stay crisp at any compass angle, slope, hump, or curve. Fine parts (bolts, washers,
//! U-straps, riser blocks, crib tie-ends, stringer bridging, icebreaker armor) are marked
//! `detail = true` so they render in LOD 1.0 and are culled in LOD 4.0.

use super::bridge::Site;
use super::structure::{
    cylinder, material, obar, obox, rivet_row, steps, up, v_add, v_cross, v_dot, v_mul,
    v_unit, Builder, Skin, KERB, V,
};
use super::left;

/// Height of the corbel bolster blocks seated directly on each trestle cap beneath stringers.
const CORBEL_H: f64 = 0.24;
/// Height of the main heavy squared bent cap beam directly under the corbels.
const CAP_H: f64 = 0.34;
/// Width (along bridge) of the bent cap beam.
const CAP_W: f64 = 0.38;
/// Radius of the octagonal round timber pilings (~0.40 m diameter tree trunks).
const PILE_R: f64 = 0.20;
/// Total depth from the underside of the longitudinal stringers to the bottom of the bent cap.
const BENT_HEAD: f64 = CORBEL_H + CAP_H;

/// Materials used across the wooden bridge.
pub(super) struct Skins {
    pub main: Skin,
    pub bark: Skin,
    pub aged_planks: Skin,
    pub hardware: Skin,
}

impl Skins {
    pub(super) fn new(out: &mut Builder, main: Skin) -> Self {
        let bark = out.skin_files(
            "wood_bark_old",
            "dz\\structures\\data\\wood\\wood_bark_old_co.paa",
            "dz\\structures\\data\\wood\\wood_bark_old_nohq.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
            "dz\\structures\\data\\detailmaps\\woodold_dtsmdi.paa",
            2.0,
            [0.16; 3],
            30,
            (0.55, 0.25),
            false,
        );
        let aged_planks = out.skin_files(
            "wood_planks_old",
            "dz\\structures\\data\\wood\\bridge_wood_planks_co.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_nohq.paa",
            "dz\\structures\\data\\detailmaps\\concrete_rough_small_dt.paa",
            "dz\\structures\\data\\wood\\bridge_wood_planks_dtsmdi.paa",
            2.5,
            [0.20; 3],
            34,
            (0.58, 0.25),
            false,
        );
        let hardware = out.skin(material("steel_rust", ""));
        Self { main, bark, aged_planks, hardware }
    }
}

/// Builds the complete wooden trestle bridge superstructure, substructure, and optional railing.
pub(super) fn build(
    out: &mut Builder,
    s: &Site,
    supports: &[f64],
    rail: &str,
    bare: bool,
    skins: &Skins,
) {
    let stringer_depth = s.kind.under;
    let total_depth = s.kind.slab + stringer_depth;

    // 1. Stacked-log timber crib abutments with guide piles and flared wing walls.
    abutments(out, s, total_depth, skins);

    // 2. Deck edge fascia boards, projecting tie-beam ends, and longitudinal wheel-track runners.
    deck_trim(out, s, bare, skins);

    // 3. Raised wheel-guard curb beams on drainage riser blocks (kept clear of stone/concrete wall).
    if rail != "wall" {
        wheel_guards(out, s, skins);
    }

    // 4. Heavy timber railing with outside bolted posts, cap board, iron bolts, and flared wings.
    if rail == "planks" {
        railing(out, s, skins);
    }

    // 5. Longitudinal timber stringers, corbel bolsters, mid-span bridging, and knee braces.
    stringers(out, s, supports, skins);

    // 6. Multi-tiered octagonal pile bents, double girts, X-bracing, icebreakers & tower ties.
    bents(out, s, supports, total_depth, skins);
}

/// Horizontal pile positions across the deck width, scaled cleanly for narrow to wide bridges.
fn pile_offsets(half: f64) -> Vec<f64> {
    if half >= 5.0 {
        vec![-0.86, -0.43, 0.0, 0.43, 0.86]
    } else if half >= 3.4 {
        vec![-0.84, -0.28, 0.28, 0.84]
    } else {
        vec![-0.80, 0.0, 0.80]
    }
    .into_iter()
    .map(|k| k * half)
    .collect()
}

/// Longitudinal stringer offsets across the deck width.
fn stringer_offsets(half: f64) -> Vec<f64> {
    if half >= 5.0 {
        vec![-0.84, -0.56, -0.28, 0.0, 0.28, 0.56, 0.84]
    } else if half >= 3.6 {
        vec![-0.82, -0.41, 0.0, 0.41, 0.82]
    } else {
        vec![-0.78, -0.26, 0.26, 0.78]
    }
    .into_iter()
    .map(|k| k * half)
    .collect()
}

/// Deck outer fascia boards, overhanging cross-tie beam ends, and (when `bare` on a road bridge)
/// staggered longitudinal weathered-plank wheel-track runner boards that eliminate tiling grids.
fn deck_trim(out: &mut Builder, s: &Site, bare: bool, skins: &Skins) {
    let length = s.run.length;
    let slab = s.kind.slab;
    let ts = steps(0.0, length, 2.2);

    // 1. Heavy timber outer fascia plank wrapping slab edge & kerb seam cleanly (zero hollow gaps).
    for side in [1.0, -1.0] {
        let d_fascia = side * (s.half + 0.045);
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let p0 = v_add(s.deck(w[0], d_fascia), [0.0, (KERB - slab - 0.06) * 0.5, 0.0]);
            let p1 = v_add(s.deck(w[1], d_fascia), [0.0, (KERB - slab - 0.06) * 0.5, 0.0]);
            obar(out, mid, skins.aged_planks, p0, p1, sd, 0.09, slab + KERB + 0.08, true, false);
        }

        // Upper beveled plank drip lip capping the outer fascia edge (`detail: true`).
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let p0 = v_add(s.deck(w[0], side * (s.half + 0.09)), [0.0, KERB + 0.015, 0.0]);
            let p1 = v_add(s.deck(w[1], side * (s.half + 0.09)), [0.0, KERB + 0.015, 0.0]);
            obar(out, mid, skins.aged_planks, p0, p1, sd, 0.05, 0.04, true, true);
        }
    }

    // 2. Projecting transverse deck tie-beams / outrigger ends every ~2.2 m over the open span.
    let (a, z) = s.open;
    if z - a > 1.0 {
        for &t in &steps(a + 0.8, z - 0.8, 2.2) {
            let fw = s.fwd_at(t);
            let p_l = v_add(s.deck(t, -(s.half + 0.22)), [0.0, -slab - 0.065, 0.0]);
            let p_r = v_add(s.deck(t, s.half + 0.22), [0.0, -slab - 0.065, 0.0]);
            obar(out, t, skins.main, p_l, p_r, fw, 0.14, 0.13, false, true);
        }
    }

    // 3. Staggered twin longitudinal wheel-track runner boards (breaks up base plank tiling!).
    if bare && !s.has_rail {
        let track_c = (s.half * 0.34).clamp(0.82, 1.85);
        let track_w = (s.half * 0.22).clamp(0.60, 0.98);
        let boards_per_track = 3usize;
        let board_w = track_w / boards_per_track as f64;
        let run_ts = steps(0.0, length, 3.0);

        for side in [1.0, -1.0] {
            for b_i in 0..boards_per_track {
                let d_off = side * track_c + (b_i as f64 - 1.0) * board_w;
                let bw = board_w - 0.008;
                let uv_shift = (b_i as f64 * 1.13 + if side > 0.0 { 0.47 } else { 0.0 }) % 2.5;
                for (seg_i, w) in run_ts.windows(2).enumerate() {
                    let mid = (w[0] + w[1]) * 0.5;
                    let sd = s.side_at(mid);
                    let thick = 0.028;
                    let p0 = v_add(s.deck(w[0], d_off), [0.0, thick * 0.5, 0.0]);
                    let p1 = v_add(s.deck(w[1], d_off), [0.0, thick * 0.5, 0.0]);
                    // Shift UV along length per board & segment to avoid repetitive knots.
                    let t_uv = w[0] + uv_shift + (seg_i % 3) as f64 * 0.71;
                    let q = [
                        v_add(p0, v_add(v_mul(sd, -bw * 0.5), [0.0, thick * 0.5, 0.0])),
                        v_add(p1, v_add(v_mul(sd, -bw * 0.5), [0.0, thick * 0.5, 0.0])),
                        v_add(p1, v_add(v_mul(sd, bw * 0.5), [0.0, thick * 0.5, 0.0])),
                        v_add(p0, v_add(v_mul(sd, bw * 0.5), [0.0, thick * 0.5, 0.0])),
                    ];
                    out.face(mid, skins.aged_planks, &q, &[[t_uv, 0.0], [t_uv + (w[1] - w[0]), 0.0], [t_uv + (w[1] - w[0]), bw], [t_uv, bw]], [0.0, 1.0, 0.0], false);
                    // Side board edges so the runner planks show real thickness in low sunlight.
                    for e_sgn in [-1.0, 1.0] {
                        let e0 = v_add(s.deck(w[0], d_off), v_mul(sd, e_sgn * bw * 0.5));
                        let e1 = v_add(s.deck(w[1], d_off), v_mul(sd, e_sgn * bw * 0.5));
                        let edge = [e0, e1, v_add(e1, [0.0, thick, 0.0]), v_add(e0, [0.0, thick, 0.0])];
                        out.face(mid, skins.aged_planks, &edge, &[[t_uv, 0.0], [t_uv + (w[1] - w[0]), 0.0], [t_uv + (w[1] - w[0]), thick], [t_uv, thick]], v_mul(sd, e_sgn), true);
                    }
                    // Forged iron deck spikes / bolt heads near board ends (`detail: true`).
                    if seg_i > 0 {
                        let bolt_p = v_add(s.deck(w[0] + 0.08, d_off), [0.0, thick + 0.008, 0.0]);
                        obox(out, w[0], skins.hardware, bolt_p, sd, [0.0, 1.0, 0.0], s.fwd_at(w[0]), 0.018, 0.008, 0.018, 0b000100, true);
                    }
                }
            }
            // Beveled approach & exit ramp planks at the two ends of the bridge.
            for (t_end, dir) in [(0.0, 1.0), (length, -1.0)] {
                let sd = s.side_at(t_end);
                let hw = track_w * 0.5 - 0.005;
                let tip = t_end - dir * 0.35;
                let q = [
                    v_add(s.deck(tip, side * track_c - hw), [0.0, 0.004, 0.0]),
                    v_add(s.deck(t_end, side * track_c - hw), [0.0, 0.028, 0.0]),
                    v_add(s.deck(t_end, side * track_c + hw), [0.0, 0.028, 0.0]),
                    v_add(s.deck(tip, side * track_c + hw), [0.0, 0.004, 0.0]),
                ];
                out.face(t_end, skins.aged_planks, &q, &[[0.0, 0.0], [0.35, 0.0], [0.35, track_w], [0.0, track_w]], [0.0, 1.0, 0.0], true);
                let _ = sd;
            }
        }
    }
}

/// Heavy raised timber wheel-guard curb beams resting on drainage riser blocks along both deck
/// edges, bolted down with forged iron hex heads.
fn wheel_guards(out: &mut Builder, s: &Site, skins: &Skins) {
    let length = s.run.length;
    if length < 0.8 {
        return;
    }
    let ts = steps(0.0, length, 2.0);
    let riser_h = 0.085;
    let curb_h = 0.16;
    let curb_w = 0.22;

    for side in [1.0, -1.0] {
        let d_curb = side * (s.half - 0.14);
        // Continuous heavy timber wheel-guard beam.
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let y_c = KERB + riser_h + curb_h * 0.5;
            let p0 = v_add(s.deck(w[0], d_curb), [0.0, y_c, 0.0]);
            let p1 = v_add(s.deck(w[1], d_curb), [0.0, y_c, 0.0]);
            obar(out, mid, skins.aged_planks, p0, p1, sd, curb_w, curb_h, false, false);
        }
        // Drainage spacer riser blocks + forged iron tie-down bolts every ~2 m (`detail: true`).
        for &t in &ts {
            let t_clamped = t.clamp(0.20, (length - 0.20).max(0.20));
            let sd = s.side_at(t_clamped);
            let fw = s.fwd_at(t_clamped);
            let r_c = v_add(s.deck(t_clamped, d_curb), [0.0, KERB + riser_h * 0.5, 0.0]);
            obox(out, t_clamped, skins.main, r_c, sd, [0.0, 1.0, 0.0], fw, curb_w * 0.48, riser_h * 0.5, 0.16, 0b001100, true);
            // Forged iron washer + bolt head on top of the wheel-guard beam.
            let b_c = v_add(s.deck(t_clamped, d_curb), [0.0, KERB + riser_h + curb_h + 0.012, 0.0]);
            obox(out, t_clamped, skins.hardware, b_c, sd, [0.0, 1.0, 0.0], fw, 0.036, 0.012, 0.036, 0b000100, true);
        }
    }
}

/// Detailed heavy-timber guardrail: stout chamfered posts bolted onto the OUTSIDE face of the
/// fascia and wheel guard, overhanging cap handrail, twin inner rail planks with carriage bolts,
/// flared entry wing-rails with bollards, and continuous side collision hulls.
fn railing(out: &mut Builder, s: &Site, skins: &Skins) {
    let length = s.run.length;
    if length < 0.8 {
        return;
    }
    let ts = steps(0.0, length, 2.0);
    let post_w = 0.15;
    let rail_h_top = KERB + 1.08;

    for side in [1.0, -1.0] {
        let d_post = side * (s.half + 0.08);
        let d_rail_in = side * (s.half - 0.02);

        // 1. Heavy timber posts anchored down along the outer fascia face.
        for &t in &ts {
            let t_c = t.clamp(0.10, (length - 0.10).max(0.10));
            let sd = s.side_at(t_c);
            let fw = s.fwd_at(t_c);
            let bot = v_add(s.deck(t_c, d_post), [0.0, -s.kind.slab - 0.12, 0.0]);
            let top = v_add(s.deck(t_c, d_post), [0.0, rail_h_top, 0.0]);
            obar(out, t_c, skins.main, bot, top, sd, post_w, post_w, false, false);

            // Twin forged iron through-bolts mounting post to fascia & wheel-guard (`detail: true`).
            let out_n = v_mul(sd, side);
            for by in [-0.04, KERB + 0.30] {
                let bp = v_add(s.deck(t_c, d_post), v_add(v_mul(out_n, post_w * 0.5 + 0.012), [0.0, by, 0.0]));
                obox(out, t_c, skins.hardware, bp, sd, [0.0, 1.0, 0.0], fw, 0.014, 0.032, 0.032, 0, true);
            }
            // Carriage bolt heads securing inner side rails (`detail: true`).
            for ry in [KERB + 0.56, KERB + 0.86] {
                let bp = v_add(s.deck(t_c, d_rail_in), v_add(v_mul(out_n, -0.042), [0.0, ry, 0.0]));
                obox(out, t_c, skins.hardware, bp, sd, [0.0, 1.0, 0.0], fw, 0.012, 0.028, 0.028, 0, true);
            }
        }

        // 2. Overhanging top cap handrail + twin heavy inner side rail planks.
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let p_cap0 = v_add(s.deck(w[0], d_post - side * 0.02), [0.0, rail_h_top + 0.032, 0.0]);
            let p_cap1 = v_add(s.deck(w[1], d_post - side * 0.02), [0.0, rail_h_top + 0.032, 0.0]);
            obar(out, mid, skins.aged_planks, p_cap0, p_cap1, sd, 0.24, 0.064, false, false);

            for ry in [KERB + 0.56, KERB + 0.86] {
                let r0 = v_add(s.deck(w[0], d_rail_in), [0.0, ry, 0.0]);
                let r1 = v_add(s.deck(w[1], d_rail_in), [0.0, ry, 0.0]);
                obar(out, mid, skins.aged_planks, r0, r1, sd, 0.065, 0.16, true, false);
            }

            // Solid railing collision hull keeping vehicles and players safely on deck.
            let p = s.deck(w[0], d_rail_in);
            let q = s.deck(w[1], d_rail_in);
            let l = left(s.run.at(s.lay, mid).1);
            let o = |v: V, e: f64| v_add(v, [l[0] * e, 0.0, l[1] * e]);
            out.hull(
                mid,
                [
                    o(p, -0.08), o(q, -0.08), o(q, 0.08), o(p, 0.08),
                    o(v_add(p, [0.0, rail_h_top, 0.0]), -0.08),
                    o(v_add(q, [0.0, rail_h_top, 0.0]), -0.08),
                    o(v_add(q, [0.0, rail_h_top, 0.0]), 0.08),
                    o(v_add(p, [0.0, rail_h_top, 0.0]), 0.08),
                ],
            );
        }

        // 3. Flared timber entry wing-rails & stout bollards welcoming approaching traffic.
        for (t_end, dir) in [(0.0, -1.0), (length, 1.0)] {
            let sd = s.side_at(t_end);
            let fw = s.fwd_at(t_end);
            let flare_v = v_unit(v_add(v_mul(fw, dir * 0.90), v_mul(sd, side * 0.43)));
            let p_start = s.deck(t_end, d_post);
            let wing_end_xz = v_add(p_start, v_mul(flare_v, 1.65));
            let wing_g = s.ground.height([wing_end_xz[0], wing_end_xz[2]]);
            let b_bot = [wing_end_xz[0], wing_g - 0.55, wing_end_xz[2]];
            let b_top = [wing_end_xz[0], (p_start[1] + rail_h_top - 0.14).max(wing_g + 0.95), wing_end_xz[2]];
            obar(out, t_end, skins.main, b_bot, b_top, sd, 0.18, 0.18, false, false);
            // Iron cap band on top of entry bollard (`detail: true`).
            obox(out, t_end, skins.hardware, v_add(b_top, [0.0, -0.02, 0.0]), sd, [0.0, 1.0, 0.0], fw, 0.10, 0.02, 0.10, 1, true);

            for (ry0, ry1) in [(KERB + 0.56, -0.45), (KERB + 0.86, -0.14)] {
                let r0 = v_add(p_start, [0.0, ry0, 0.0]);
                let r1 = v_add(b_top, [0.0, ry1, 0.0]);
                obar(out, t_end, skins.aged_planks, r0, r1, [0.0, 1.0, 0.0], 0.15, 0.065, false, false);
            }
        }
    }
}

/// Longitudinal squared timber stringers, corbel bolster blocks seated on every bent cap, mid-span
/// transverse bridging diaphragms, and angled longitudinal knee braces from piles up to stringers.
fn stringers(out: &mut Builder, s: &Site, supports: &[f64], skins: &Skins) {
    let (a, z) = s.open;
    if z - a < 0.5 {
        return;
    }
    let slab = s.kind.slab;
    let under = s.kind.under;
    let ds = stringer_offsets(s.half);
    let str_w = 0.26;
    let ts = steps(a - 0.35, z + 0.35, 2.5);

    // 1. Heavy squared longitudinal timber stringers tucked flush under deck planks.
    for &d in &ds {
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = s.side_at(mid);
            let p0 = v_add(s.deck(w[0], d), [0.0, -slab - under * 0.5 - 0.004, 0.0]);
            let p1 = v_add(s.deck(w[1], d), [0.0, -slab - under * 0.5 - 0.004, 0.0]);
            obar(out, mid, skins.main, p0, p1, sd, str_w, under, false, false);
        }
    }

    // 2. Heavy timber corbel bolster blocks directly over each interior trestle cap + steel straps!
    for &t in supports.get(1..supports.len().saturating_sub(1)).unwrap_or(&[]) {
        let sd = s.side_at(t);
        let fw = s.fwd_at(t);
        let corbel_y = -slab - under - CORBEL_H * 0.5;
        for &d in &ds {
            let c_p0 = v_add(s.deck((t - 0.85).max(a), d), [0.0, corbel_y, 0.0]);
            let c_p1 = v_add(s.deck((t + 0.85).min(z), d), [0.0, corbel_y, 0.0]);
            obar(out, t, skins.main, c_p0, c_p1, sd, str_w + 0.04, CORBEL_H, false, false);

            // Rusted steel tie strap binding stringer to corbel & cap (`detail: true`).
            for sgn in [-1.0, 1.0] {
                let sc = v_add(s.deck(t, d), v_add(v_mul(sd, sgn * (str_w * 0.5 + 0.024)), [0.0, -slab - under - 0.04, 0.0]));
                obox(out, t, skins.hardware, sc, sd, [0.0, 1.0, 0.0], fw, 0.014, 0.24, 0.065, 0, true);
            }
        }
    }

    // 3. Mid-span transverse plank X-bridging between adjacent stringers (`detail: true`).
    for w in supports.windows(2) {
        if w[1] - w[0] < 3.0 {
            continue;
        }
        let mid = (w[0] + w[1]) * 0.5;
        let fw = s.fwd_at(mid);
        let y_top = -slab - 0.05;
        let y_bot = -slab - under + 0.05;
        for pair in ds.windows(2) {
            let (d0, d1) = (pair[0] + str_w * 0.45, pair[1] - str_w * 0.45);
            if d1 - d0 < 0.2 {
                continue;
            }
            obar(out, mid, skins.aged_planks, v_add(s.deck(mid, d0), [0.0, y_top, 0.0]), v_add(s.deck(mid, d1), [0.0, y_bot, 0.0]), fw, 0.055, 0.11, true, true);
            obar(out, mid + 0.06, skins.aged_planks, v_add(s.deck(mid + 0.06, d1), [0.0, y_top, 0.0]), v_add(s.deck(mid + 0.06, d0), [0.0, y_bot, 0.0]), fw, 0.055, 0.11, true, true);
        }
    }

    // 4. Longitudinal knee braces rising from bent caps up to outer & center stringers.
    let knee_ds: &[f64] = if s.half >= 3.4 { &[-0.84, 0.0, 0.84] } else { &[-0.78, 0.78] };
    for (idx, &t) in supports.iter().enumerate() {
        let is_start_abut = idx == 0;
        let is_end_abut = idx + 1 == supports.len();
        let top_y = s.run.level(t) - slab - under;
        let cap_bot = top_y - BENT_HEAD;
        if cap_bot - s.low(t) < 1.3 {
            continue;
        }
        let dirs: &[f64] = if is_start_abut { &[1.0] } else if is_end_abut { &[-1.0] } else { &[-1.0, 1.0] };
        for &dir in dirs {
            let t_end = (t + dir * 1.45).clamp(a + 0.1, z - 0.1);
            if (t_end - t).abs() < 0.75 {
                continue;
            }
            for &k_d in knee_ds {
                let d = k_d * s.half;
                let sd = s.side_at(t);
                let p_low = up(s.point(t + dir * 0.14, d), cap_bot - 0.92);
                let p_hi = v_add(s.deck(t_end, d), [0.0, -slab - under + 0.04, 0.0]);
                if p_low[1] > s.low(t) + 0.15 {
                    obar(out, (t + t_end) * 0.5, skins.main, p_low, p_hi, sd, 0.18, 0.20, false, false);
                }
            }
        }
    }
}

/// Multi-tiered octagonal round-log timber trestle bents with dark barked wet bases, double
/// horizontal sash girts, opposing sway X-bracing, rusted iron U-straps & washers, pointed
/// timber icebreaker fenders, and longitudinal tower bracing between tall adjacent bents.
fn bents(out: &mut Builder, s: &Site, supports: &[f64], total_depth: f64, skins: &Skins) {
    let Some(inner) = supports.get(1..supports.len().saturating_sub(1)) else { return };
    let legs = pile_offsets(s.half);
    let cap_half_d = s.half + 0.42;

    // Track tall bents to tie consecutive deep bents together with longitudinal tower bracing.
    let mut prev_tall: Option<(f64, f64, f64)> = None; // (t, cap_bot, ground_y)

    for &t in inner {
        let stringer_bot = s.run.level(t) - total_depth;
        let cap_mid_y = stringer_bot - CORBEL_H - CAP_H * 0.5;
        let cap_bot = stringer_bot - BENT_HEAD;
        let ground_y = s.low(t);
        let foot = ground_y - 1.5;
        let clear_h = cap_bot - ground_y;
        if cap_bot - foot < 0.25 {
            prev_tall = None;
            continue;
        }

        let fw = s.fwd_at(t);
        let sd = s.side_at(t);

        // 1. Heavy squared bent cap beam spanning across the piles.
        if let Some(c) = obar(
            out,
            t,
            skins.main,
            up(s.point(t, -cap_half_d), cap_mid_y),
            up(s.point(t, cap_half_d), cap_mid_y),
            fw,
            CAP_W,
            CAP_H,
            false,
            false,
        ) {
            out.hull(t, c);
        }

        // Pile position at height `y`: outer piles batter gracefully outward (`~0.11` slope).
        let pile_d_at = |d_top: f64, y: f64| {
            let frac = (d_top / s.half.max(1.0)).clamp(-1.0, 1.0);
            let batter = if frac.abs() > 0.6 { 0.11 * frac.signum() } else { 0.03 * frac };
            let drop = (cap_bot - y).max(0.0).min(12.0);
            d_top + batter * drop
        };

        // 2. Octagonal round log pilings (wet barked base below `ground_y + 1.4 m`, stripped timber above).
        let water_y = (ground_y + 1.45).min(cap_bot - 0.35);
        for &d_top in &legs {
            let p_top = up(s.point(t, d_top), cap_bot + 0.05);
            let p_foot = up(s.point(t, pile_d_at(d_top, foot)), foot);
            if water_y > foot + 0.3 && cap_bot - water_y > 0.35 {
                let p_mid = up(s.point(t, pile_d_at(d_top, water_y)), water_y);
                cylinder(out, t, skins.bark, p_foot, p_mid, PILE_R + 0.015, 8, false, false);
                cylinder(out, t, skins.main, p_mid, p_top, PILE_R, 8, false, false);
            } else {
                cylinder(out, t, skins.main, p_foot, p_top, PILE_R, 8, false, false);
            }

            // Solid convex collision hull per piling.
            if let Some(c) = obar_hull_only(p_top, p_foot, fw, PILE_R * 1.8, PILE_R * 1.8) {
                out.hull(t, c);
            }

            // Rusted steel U-strap tie plates clamping pile top to bent cap (`detail: true`).
            for f_sgn in [-1.0, 1.0] {
                let sc = v_add(up(s.point(t, d_top), cap_bot - 0.02), v_mul(fw, f_sgn * (CAP_W * 0.5 + 0.014)));
                obox(out, t, skins.hardware, sc, sd, [0.0, 1.0, 0.0], fw, 0.06, 0.24, 0.014, 0, true);
                rivet_row(
                    out,
                    t,
                    skins.hardware,
                    v_add(sc, [0.0, -0.14, 0.0]),
                    v_add(sc, [0.0, 0.14, 0.0]),
                    v_mul(fw, f_sgn),
                    3,
                    0.028,
                    0.014,
                );
            }
        }

        // 3. Tiered double horizontal sash girts + opposing diagonal sway X-bracing per story!
        let (d_l, d_r) = (legs[0], legs[legs.len() - 1]);
        if clear_h > 1.35 {
            let stories = ((clear_h / 3.6).round() as usize).clamp(1, 4);
            let top_br = cap_bot - 0.22;
            let bot_br = ground_y + 0.35;
            let f_off = PILE_R + 0.045;

            for st_i in 0..stories {
                let y_hi = top_br - (top_br - bot_br) * st_i as f64 / stories as f64;
                let y_lo = top_br - (top_br - bot_br) * (st_i + 1) as f64 / stories as f64;

                // Double horizontal sash girt timbers bolted on BOTH front & back faces of the bent!
                for g_y in [y_hi, y_lo] {
                    if g_y > cap_bot - 0.15 {
                        continue;
                    }
                    let gl = up(s.point(t, pile_d_at(d_l, g_y) - 0.18), g_y);
                    let gr = up(s.point(t, pile_d_at(d_r, g_y) + 0.18), g_y);
                    for f_sgn in [-1.0, 1.0] {
                        let off = v_mul(fw, f_sgn * f_off);
                        obar(out, t, skins.aged_planks, v_add(gl, off), v_add(gr, off), fw, 0.085, 0.22, false, false);
                    }
                    // Forged bolt heads + square washers where girt crosses each pile (`detail: true`).
                    for &d_top in &legs {
                        let pd = pile_d_at(d_top, g_y);
                        for f_sgn in [-1.0, 1.0] {
                            let bp = v_add(up(s.point(t, pd), g_y), v_mul(fw, f_sgn * (f_off + 0.052)));
                            obox(out, t, skins.hardware, bp, sd, [0.0, 1.0, 0.0], fw, 0.038, 0.038, 0.014, 0, true);
                        }
                    }
                }

                // Opposing sway X-brace timbers: diagonal 1 on front face, diagonal 2 on back face (zero z-fight!).
                if y_hi - y_lo > 0.7 {
                    let a_l = up(s.point(t, pile_d_at(d_l, y_hi)), y_hi);
                    let a_r = up(s.point(t, pile_d_at(d_r, y_hi)), y_hi);
                    let b_l = up(s.point(t, pile_d_at(d_l, y_lo)), y_lo);
                    let b_r = up(s.point(t, pile_d_at(d_r, y_lo)), y_lo);
                    let off_f = v_mul(fw, f_off);
                    let off_b = v_mul(fw, -f_off);
                    obar(out, t, skins.aged_planks, v_add(a_l, off_f), v_add(b_r, off_f), fw, 0.085, 0.21, true, false);
                    obar(out, t, skins.aged_planks, v_add(a_r, off_b), v_add(b_l, off_b), fw, 0.085, 0.21, true, false);
                }
            }
        }

        // 4. Upstream & downstream pointed timber icebreaker fender prow (for tall river bents!).
        if clear_h > 2.0 {
            let ice_top = (cap_bot - 0.85).min(ground_y + 3.4);
            let prow_reach = 1.55;
            for sgn in [-1.0, 1.0] {
                let outer_d_top = sgn * (d_r + 0.16);
                let base_d = pile_d_at(d_r, foot) * sgn;
                let tip_d = base_d + sgn * prow_reach;
                let p_tip_bot = up(s.point(t, tip_d), foot);
                let p_prow_top = up(s.point(t, outer_d_top), ice_top);
                // Heavy raked barked prow log rising out of the riverbed.
                cylinder(out, t, skins.bark, p_tip_bot, p_prow_top, 0.20, 8, true, false);
                // Armored rusted iron prow nosing strip (`detail: true`).
                let prow_out = v_mul(sd, sgn * 0.20);
                obar(out, t, skins.hardware, v_add(p_tip_bot, prow_out), v_add(p_prow_top, prow_out), fw, 0.10, 0.06, false, true);
                // Two horizontal fender tie logs locking the prow back into the outer piles.
                for y_f in [ground_y + 0.65, ice_top - 0.35] {
                    if y_f < ground_y + 0.2 || y_f > ice_top - 0.1 {
                        continue;
                    }
                    let u = ((y_f - foot) / (ice_top - foot).max(0.1)).clamp(0.0, 1.0);
                    let cur_d = tip_d + (outer_d_top - tip_d) * u;
                    let anchor_d = pile_d_at(d_r, y_f) * sgn;
                    for f_sgn in [-1.0, 1.0] {
                        let p0 = v_add(up(s.point(t, cur_d), y_f), v_mul(fw, f_sgn * 0.16));
                        let p1 = v_add(up(s.point(t, anchor_d - sgn * 0.15), y_f), v_mul(fw, f_sgn * 0.16));
                        obar(out, t, skins.bark, p0, p1, fw, 0.10, 0.20, false, false);
                    }
                }
            }
        }

        // 5. Longitudinal tower struts & diagonals tying consecutive tall bents together!
        if clear_h > 4.0 {
            if let Some((pt, pcap_bot, pg)) = prev_tall {
                if t - pt <= 10.5 && t - pt >= 3.5 {
                    let mid_t = (pt + t) * 0.5;
                    let m_sd = s.side_at(mid_t);
                    let y_hi = cap_bot.min(pcap_bot) - 0.55;
                    let y_lo = ground_y.max(pg) + 0.75;
                    if y_hi - y_lo > 1.8 {
                        let y_strut = (y_hi + y_lo) * 0.5;
                        for side in [1.0, -1.0] {
                            let d0_hi = side * pile_d_at(d_r, y_hi);
                            let d0_lo = side * pile_d_at(d_r, y_lo);
                            let d_str = side * pile_d_at(d_r, y_strut);
                            // Mid-height horizontal longitudinal girt strut.
                            obar(out, mid_t, skins.main, up(s.point(pt, d_str), y_strut), up(s.point(t, d_str), y_strut), m_sd, 0.15, 0.17, false, false);
                            // Rusted steel strap bolts tying strut ends onto both bents (`detail: true`).
                            for end_t in [pt, t] {
                                let bc = v_add(up(s.point(end_t, d_str), y_strut), v_mul(s.side_at(end_t), side * (PILE_R + 0.02)));
                                obox(out, end_t, skins.hardware, bc, s.fwd_at(end_t), [0.0, 1.0, 0.0], s.side_at(end_t), 0.14, 0.09, 0.014, 0, true);
                            }
                            // Opposing diagonal longitudinal tower brace (alternates side-by-side cleanly).
                            let p_a = up(s.point(pt, d0_hi), y_hi);
                            let p_b = up(s.point(t, d0_lo), y_lo);
                            let off = v_mul(m_sd, side * 0.14);
                            obar(out, mid_t, skins.aged_planks, v_add(p_a, off), v_add(p_b, off), m_sd, 0.08, 0.18, true, true);
                        }
                    }
                }
            }
            prev_tall = Some((t, cap_bot, ground_y));
        } else {
            prev_tall = None;
        }
    }
}

/// Computes the 8 corner vertices of an oriented bar without emitting faces (for collision hulls).
fn obar_hull_only(a: V, b: V, width_axis: V, w: f64, h: f64) -> Option<[V; 8]> {
    let (_, ax, ay, _, _) = super::structure::member_frame(a, b, width_axis)?;
    let (hx, hy) = (w * 0.5, h * 0.5);
    let pt = |p: V, sx: f64, sy: f64| v_add(p, v_add(v_mul(ax, sx * hx), v_mul(ay, sy * hy)));
    Some([
        pt(a, -1.0, -1.0), pt(b, -1.0, -1.0), pt(b, 1.0, -1.0), pt(a, 1.0, -1.0),
        pt(a, -1.0, 1.0), pt(b, -1.0, 1.0), pt(b, 1.0, 1.0), pt(a, 1.0, 1.0),
    ])
}

/// Stacked-log timber crib abutments with vertical driven guide piles, protruding cross-tie ends,
/// heavy bridge seat sill cap, and flared angled log wing walls tapering into the banks.
fn abutments(out: &mut Builder, s: &Site, total_depth: f64, skins: &Skins) {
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

        // Approach retaining walls closed all the way up to KERB (zero hollow gaps).
        for side in [1.0, -1.0] {
            let d = side * (s.half - 0.02);
            let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, d), [0.0, KERB, 0.0])).collect();
            let foot: Vec<V> = ts.iter().map(|&t| up(s.point(t, d), bottom(t).min(s.deck(t, d)[1] - s.kind.slab))).collect();
            for k in 1..ts.len() {
                let (t0, t1) = (ts[k - 1], ts[k]);
                let l = left(s.run.at(s.lay, t1).1);
                let uv = [[t0, -top[k - 1][1]], [t1, -top[k][1]], [t1, -foot[k][1]], [t0, -foot[k - 1][1]]];
                out.face((t0 + t1) * 0.5, skins.bark, &[top[k - 1], top[k], foot[k], foot[k - 1]], &uv, [side * l[0], 0.0, side * l[1]], false);
            }
        }
        for k in ts.windows(2) {
            let c = s.block((k[0], k[1]), (-s.half, s.half), bottom, |t| s.run.level(t) - 0.05);
            out.hull((k[0] + k[1]) * 0.5, c);
        }

        // At each abutment face: stacked-log crib bulkhead, sill cap, guide piles & flared wings.
        for (t, active, dir) in [(from, open_start, -1.0), (to, open_end, 1.0)] {
            if !active {
                continue;
            }
            let fw = s.fwd_at(t);
            let sd = s.side_at(t);
            let back_dir = v_mul(fw, -dir);
            let face_dir = v_mul(fw, dir);
            let foot_y = bottom(t) - 0.3;
            let sill_top = s.run.level(t) - total_depth;
            let sill_h = 0.32;
            let crib_top = sill_top - sill_h;
            let half_w = s.half + 0.36;

            // Heavy squared timber bridge-seat sill beam carrying all stringer ends.
            let sill_c = v_add(up(s.point(t, 0.0), sill_top - sill_h * 0.5), v_mul(face_dir, 0.05));
            obox(out, t, skins.main, sill_c, fw, [0.0, 1.0, 0.0], sd, 0.28, sill_h * 0.5, half_w, 0, false);

            // Solid core retaining backing hull + wall.
            let core_a = t + dir * 0.10;
            let core_b = t - dir * 0.52;
            let core = s.block((core_a.min(core_b), core_a.max(core_b)), (-half_w + 0.08, half_w - 0.08), |_| foot_y, |_| s.run.level(t) - s.kind.slab + 0.02);
            out.solid(t, skins.bark, &core, 0b10, false);
            out.hull(t, core);

            // Stacked horizontal dark-barked crib logs across the river face!
            let log_r = 0.14;
            let log_step = 0.27;
            let mut y = crib_top - log_r;
            let mut row_i = 0usize;
            while y > foot_y {
                let p_l = v_add(up(s.point(t, -half_w), y), v_mul(face_dir, 0.18));
                let p_r = v_add(up(s.point(t, half_w), y), v_mul(face_dir, 0.18));
                cylinder(out, t, skins.bark, p_l, p_r, log_r, 8, true, false);
                // Alternate protruding cross-tie log ends locking crib into the bank (`detail: true`).
                if row_i % 2 == 0 {
                    for &kd in &[-0.82, -0.28, 0.28, 0.82] {
                        let d = kd * s.half;
                        let te0 = v_add(up(s.point(t, d), y), v_mul(face_dir, 0.34));
                        let te1 = v_add(up(s.point(t, d), y), v_mul(back_dir, 0.35));
                        cylinder(out, t, skins.bark, te0, te1, log_r * 0.82, 8, true, true);
                    }
                }
                y -= log_step;
                row_i += 1;
            }

            // Vertical driven guide piles flanking the crib face + rusted iron cap bands.
            for &kd in &[-0.95, 0.0, 0.95] {
                let d = kd * half_w;
                let p_bot = v_add(up(s.point(t, d), foot_y), v_mul(face_dir, 0.32));
                let p_top = v_add(up(s.point(t, d), sill_top - 0.06), v_mul(face_dir, 0.32));
                cylinder(out, t, skins.main, p_bot, p_top, 0.17, 8, true, false);
                cylinder(out, t, skins.hardware, v_add(p_top, [0.0, -0.08, 0.0]), v_add(p_top, [0.0, 0.01, 0.0]), 0.182, 8, true, true);
            }

            // Flared angled stacked-log wing walls sweeping into the embankment slopes.
            for side in [1.0, -1.0] {
                let wing_len = (s.run.level(t) - s.low(t)).clamp(2.0, 4.6);
                let flare_dir = v_unit(v_add(v_mul(back_dir, 0.84), v_mul(sd, side * 0.54)));
                let w_start = v_add(up(s.point(t, side * (s.half + 0.08)), 0.0), v_mul(back_dir, 0.20));
                let w_end = v_add(w_start, v_mul(flare_dir, wing_len));
                let w_norm = v_unit(v_cross([0.0, 1.0, 0.0], flare_dir));
                let w_out = if v_dot(w_norm, v_mul(sd, side)) < 0.0 { v_mul(w_norm, -1.0) } else { w_norm };

                let top0 = s.run.level(t) + KERB + 0.34;
                let g_end = s.ground.height([w_end[0], w_end[2]]);
                let bot0 = foot_y;
                let bot1 = g_end - 0.9;
                let top1 = (g_end + 0.45).min(top0 - 0.7);
                let thick = 0.28;

                // Stacked horizontal logs forming the sloped timber wing wall.
                let mut wy = top0 - log_r;
                while wy > bot0.min(bot1) + 0.1 {
                    let frac = ((top0 - wy) / (top0 - top1).max(0.4)).clamp(0.0, 1.0);
                    let cur_len = (wing_len * (0.35 + 0.65 * frac)).min(wing_len);
                    let p0 = [w_start[0], wy, w_start[2]];
                    let p1 = v_add(w_start, v_mul(flare_dir, cur_len));
                    let p1 = [p1[0], wy, p1[2]];
                    let g_here = s.ground.height([p1[0], p1[2]]);
                    if wy > g_here - 0.6 {
                        obar(out, t, skins.bark, v_add(p0, v_mul(w_out, thick * 0.5)), v_add(p1, v_mul(w_out, thick * 0.5)), w_out, thick, 0.25, false, false);
                    }
                    wy -= 0.27;
                }

                // Vertical end stake pile anchoring the outer tip of the wing wall + iron cap band.
                let stake_b = [w_end[0], bot1, w_end[2]];
                let stake_t = [w_end[0], top1 + 0.18, w_end[2]];
                let stake_off = v_mul(w_out, 0.18);
                cylinder(out, t, skins.main, v_add(stake_b, stake_off), v_add(stake_t, stake_off), 0.14, 8, true, false);
                cylinder(out, t, skins.hardware, v_add(v_add(stake_t, stake_off), [0.0, -0.06, 0.0]), v_add(v_add(stake_t, stake_off), [0.0, 0.01, 0.0]), 0.15, 8, true, true);

                // Solid collision hull following the wing wall.
                let q0i = [w_start[0], top0, w_start[2]];
                let q1i = [w_end[0], top1, w_end[2]];
                let p0i = [w_start[0], bot0, w_start[2]];
                let p1i = [w_end[0], bot1, w_end[2]];
                out.hull(
                    t,
                    [
                        p0i, p1i, v_add(p1i, v_mul(w_out, thick)), v_add(p0i, v_mul(w_out, thick)),
                        q0i, q1i, v_add(q1i, v_mul(w_out, thick)), v_add(q0i, v_mul(w_out, thick)),
                    ],
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::bridge::Bridge;
    use super::super::structure::Ground;
    use super::super::{layout, pieces as all, styles, RoadNet};
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};

    fn wooden_over_river(span: f32, family: &str, len: f32, yaw_deg: f32, rise: f32, walk: f32, bare: bool) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(96, 96, 4.0, 30.0);
        let rad = (yaw_deg as f64).to_radians();
        let (dx, dz) = (rad.cos() as f32, rad.sin() as f32);
        let (cx, cz) = (192.0f32, 192.0f32);
        for j in 0..96 {
            for i in 0..96 {
                let x = i as f32 * 4.0 - cx;
                let z = j as f32 * 4.0 - cz;
                let along = x * dx + z * dz;
                let depth = (1.0 - (along / (len * 0.42)).powi(2)).max(0.0) * 9.0;
                h.set(i, j, 30.0 - depth);
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([cx - dx * len * 0.5, cz - dz * len * 0.5]);
        let b = n.add_node([cx + dx * len * 0.5, cz + dz * len * 0.5]);
        let e = n.connect(a, b, family).unwrap();
        n.set_built(e, Some(Bridge { span, rise, walk, bare, ..Bridge::new("timber") }), None);
        (n, h)
    }

    #[test]
    fn wooden_bridge_has_lods_valid_normals_and_reasonable_poly_budget() {
        let (n, h) = wooden_over_river(7.0, "grav", 48.0, 0.0, 0.0, 0.0, true);
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
        assert!(!pieces.is_empty());

        let mut total_lod1 = 0usize;
        let mut total_lod4 = 0usize;
        for p in &pieces {
            let m = Model::read(&p.model.write()).unwrap();
            assert_eq!(m.property("class").as_deref(), Some("road"));
            let lod1 = m.lod(1.0).unwrap();
            let lod4 = m.lod(4.0).unwrap();
            assert!(lod1.faces.len() > lod4.faces.len(), "LOD 1.0 must carry extra detail beyond LOD 4.0");
            assert!(lod1.faces.len() < 18_000, "chunk face count too high: {}", lod1.faces.len());
            total_lod1 += lod1.faces.len();
            total_lod4 += lod4.faces.len();
            for q in &lod1.points {
                assert!(q.0.iter().all(|v| v.is_finite()) && q.1 == 0);
            }
            assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty());
            let rw = m.lod(LOD_ROADWAY).unwrap();
            for f in &rw.faces {
                assert!(rw.normals[f.vertices[0].normal as usize][1] < -0.5);
            }
        }
        assert!(total_lod1 > 1000 && total_lod4 < total_lod1, "lod1={total_lod1} lod4={total_lod4}");
    }

    #[test]
    fn angled_wide_asphalt_and_rail_wooden_bridges_are_valid() {
        let cases = [
            ("angled_37", 7.0f32, "grav", 52.0f32, 37.0f32, 1.5f32, 0.0f32, true),
            ("wide_asf1_walk", 8.0, "asf1", 56.0, 0.0, 0.0, 1.0, false),
            ("narrow_mud", 6.0, "mud", 40.0, 90.0, 0.0, 0.0, true),
            ("railway", 6.0, "Rail_Track", 48.0, 0.0, 0.0, 0.0, true),
        ];
        for (name, span, family, len, yaw, rise, walk, bare) in cases {
            let (n, h) = wooden_over_river(span, family, len, yaw, rise, walk, bare);
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
            assert!(!pieces.is_empty(), "{name}");
            for p in &pieces {
                let m = Model::read(&p.model.write()).expect(name);
                for l in &m.lods {
                    assert!(l.points.iter().all(|(pt, fl)| *fl == 0 && pt.iter().all(|v| v.is_finite())), "{name}");
                }
                assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty(), "{name}");
            }
        }
    }

    #[test]
    fn timber_detail_textures_exist_on_work_drive() {
        let root = std::path::Path::new("P:/dz/structures/data");
        if !root.is_dir() {
            return;
        }
        for rel in [
            "wood/wood_bark_old_co.paa",
            "wood/wood_bark_old_nohq.paa",
            "wood/bridge_wood_planks_co.paa",
            "wood/bridge_wood_planks_nohq.paa",
            "wood/bridge_wood_planks_dtsmdi.paa",
            "detailmaps/concrete_rough_small_dt.paa",
            "detailmaps/woodold_dtsmdi.paa",
        ] {
            assert!(root.join(rel).is_file(), "missing {rel}");
        }
    }
}
