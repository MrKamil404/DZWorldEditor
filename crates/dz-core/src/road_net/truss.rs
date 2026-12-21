//! Detailed riveted steel truss bridge generator: through trusses for normal spans and braced
//! pony trusses for short spans, with built-up I/H/box-laced sections, gusset plates, rivet
//! strips, overhead portal/sway/wind bracing, aligned floor cross-beams with stringers and bottom
//! lateral bracing, fixed/expansion pin bearings, cutwater-nosed piers, and flared wing-wall
//! abutments.
//!
//! Every member is oriented in the local bridge frame (`heading`, `left`, `up`) so bridges stay
//! crisp at any compass angle, slope, hump, or curve. Fine parts (gussets, rivets, lacing, bolts,
//! stiffeners, scuppers, ladder rungs) are marked `detail = true` so they appear in LOD 1.0 and
//! are culled automatically in LOD 4.0.

use super::bridge::Site;
use super::structure::{
    material, steps, up, v_add, v_cross, v_dot, v_len, v_mul, v_sub, v_unit, Builder, Skin, KERB, V,
};
use super::left;
use std::f64::consts::TAU;

/// Depth of the truss floor cross-beam below the concrete deck slab, scaled slightly for wide
/// bridges so girders and bearings always meet cleanly with zero gap.
pub(super) fn floor_depth(kind_under: f64, half: f64) -> f64 {
    (kind_under + (half - 4.5).max(0.0) * 0.08).clamp(0.72, 1.05)
}

/// Truss centerline distance from bridge centerline, keeping chords snugly flush with deck slab.
#[inline]
fn truss_offset(half: f64) -> f64 {
    (half - 0.22).max(1.2)
}

/// Vertical offset of the bottom chord centerline above deck road height (`level`).
const CHORD_BOT_Y: f64 = 0.22;
/// Top chord width (across bridge) and depth (in truss plane).
const TOP_CHORD_W: f64 = 0.50;
const TOP_CHORD_H: f64 = 0.42;
/// Bottom twin-channel chord width and depth.
const BOT_CHORD_W: f64 = 0.48;
const BOT_CHORD_H: f64 = 0.34;
/// Half-length of concrete pier cap along bridge (accommodates twin bearing shoes + margin).
const PIER_CAP_HALF: f64 = 0.96;
/// Half-length of structural span end clearance from abutment/pier center.
const ABUT_GAP: f64 = 0.08;
const PIER_GAP: f64 = 0.20;
/// Distance from structural span end to the center of its pin bearing shoe.
const BEARING_INSET: f64 = 0.26;
/// Vertical height of the visible steel pin/rocker bearing assembly below the cross-beam flange.
const BEARING_H: f64 = 0.34;
/// Concrete bearing pedestal height above the main cap / seat surface.
const PEDESTAL_H: f64 = 0.16;

/// Materials used across the steel truss bridge.
pub(super) struct Skins {
    pub main: Skin,
    pub concrete: Skin,
    pub concrete_old: Skin,
    pub hardware: Skin,
    pub tread: Skin,
}

impl Skins {
    pub(super) fn new(out: &mut Builder, main: Skin, concrete: Skin) -> Self {
        let concrete_old = out.skin(material("concrete_old", ""));
        let hardware = out.skin(material("steel_rust", ""));
        // Vanilla diamond steel treadplate (matches `dz\structures\rail\bridges\data\rails_bridge_tread.rvmat`).
        let tread = out.skin_files(
            "bridge_tread",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_tread_co.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_tread_nohq.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_dt.paa",
            "dz\\structures\\rail\\bridges\\data\\rails_bridge_tread_smdi.paa",
            1.5,
            [0.85; 3],
            80,
            (1.36, 1.08),
            false,
        );
        Self { main, concrete, concrete_old, hardware, tread }
    }
}

/// Builds the complete steel truss bridge superstructure and substructure.
pub(super) fn build(out: &mut Builder, s: &Site, supports: &[f64], rail: &str, skins: &Skins) {
    let f_depth = floor_depth(s.kind.under, s.half);
    let total_depth = s.kind.slab + f_depth;

    // 1. Concrete abutments with flared wing walls, bridge seats and approach pilasters.
    abutments(out, s, supports, total_depth, skins);

    // 2. Cutwater-nosed concrete piers with stepped footings and recessed side panels.
    piers(out, s, supports, total_depth, skins);

    // 3. Riveted steel deck fascia channel, drainage scuppers, expansion joints, tread strips.
    deck_fascia(out, s, supports, f_depth, rail, skins);

    // 4. Span-by-span superstructure: floor system, bearings, trusses, gussets, bracing.
    for (idx, w) in supports.windows(2).enumerate() {
        let raw_len = w[1] - w[0];
        if raw_len < 3.0 {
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

        let is_through = span_len >= 16.0;
        let target_panel = if is_through { 4.8 } else { 3.4 };
        let min_panels = if is_through { 4 } else { 2 };
        let n = ((span_len / target_panel).round() as usize).max(min_panels).next_multiple_of(2);
        let ts: Vec<f64> = (0..=n).map(|k| s0 + span_len * k as f64 / n as f64).collect();

        let truss_h = if is_through {
            let min_h = if s.has_rail { 6.9 } else { 6.1 };
            (span_len * 0.175).clamp(min_h, 7.8)
        } else {
            (span_len * 0.24).clamp(2.3, 3.0)
        };

        // Floor cross-beams aligned directly under every panel node, stringers, bottom X-bracing.
        floor_system(out, s, &ts, f_depth, is_through, skins);

        // Drainage scuppers tucked cleanly at mid-bays so pipes never collide with cross-beams.
        scuppers(out, s, &ts, f_depth, skins);

        // Fixed pin bearings on left abutment/pier end, expansion rocker bearings on far end.
        bearings(out, s, &ts, total_depth, skins);

        // Main truss walls (chords, verticals, diagonals, counter X-bars, gussets, rivets, guardrails).
        truss_walls(out, s, &ts, truss_h, is_through, rail, f_depth, skins);

        if is_through {
            // Overhead lattice portal frames, sway frames, knee braces, top lateral wind bracing.
            overhead_bracing(out, s, &ts, truss_h, skins);
        } else {
            // External pony-truss outrigger knee braces tying top chord/verticals to extended floor beams.
            pony_outriggers(out, s, &ts, truss_h, f_depth, skins);
        }
    }
}

/// Horizontal unit vector pointing left of the bridge heading at distance `t`.
fn side_at(s: &Site, t: f64) -> V {
    let l = left(s.run.at(s.lay, t).1);
    v_unit([l[0], 0.0, l[1]])
}

/// Horizontal unit vector pointing forward along the bridge heading at distance `t`.
fn fwd_at(s: &Site, t: f64) -> V {
    let h = s.run.at(s.lay, t).1;
    v_unit([h[0], 0.0, h[1]])
}

/// Emits an oriented rectangular box centered at `center` with orthonormal axes `(ax, ay, az)` and
/// half-extents `(hx, hy, hz)`.
/// `open` bitmask skips faces: 0 = -ax, 1 = +ax, 2 = -ay, 3 = +ay, 4 = -az, 5 = +az.
#[allow(clippy::too_many_arguments)]
fn obox(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    center: V,
    ax: V,
    ay: V,
    az: V,
    hx: f64,
    hy: f64,
    hz: f64,
    open: u32,
    detail: bool,
) {
    if hx < 1e-4 || hy < 1e-4 || hz < 1e-4 {
        return;
    }
    let pt = |sx: f64, sy: f64, sz: f64| {
        v_add(
            center,
            v_add(v_mul(ax, sx * hx), v_add(v_mul(ay, sy * hy), v_mul(az, sz * hz))),
        )
    };
    let (dx, dy, dz) = (hx * 2.0, hy * 2.0, hz * 2.0);
    // -ax, +ax, -ay, +ay, -az, +az
    let faces: [([V; 4], [f64; 2], V); 6] = [
        ([pt(-1.0, -1.0, -1.0), pt(-1.0, -1.0, 1.0), pt(-1.0, 1.0, 1.0), pt(-1.0, 1.0, -1.0)], [dz, dy], v_mul(ax, -1.0)),
        ([pt(1.0, -1.0, -1.0), pt(1.0, 1.0, -1.0), pt(1.0, 1.0, 1.0), pt(1.0, -1.0, 1.0)], [dy, dz], ax),
        ([pt(-1.0, -1.0, -1.0), pt(1.0, -1.0, -1.0), pt(1.0, -1.0, 1.0), pt(-1.0, -1.0, 1.0)], [dx, dz], v_mul(ay, -1.0)),
        ([pt(-1.0, 1.0, -1.0), pt(-1.0, 1.0, 1.0), pt(1.0, 1.0, 1.0), pt(1.0, 1.0, -1.0)], [dz, dx], ay),
        ([pt(-1.0, -1.0, -1.0), pt(-1.0, 1.0, -1.0), pt(1.0, 1.0, -1.0), pt(1.0, -1.0, -1.0)], [dy, dx], v_mul(az, -1.0)),
        ([pt(-1.0, -1.0, 1.0), pt(1.0, -1.0, 1.0), pt(1.0, 1.0, 1.0), pt(-1.0, 1.0, 1.0)], [dx, dy], az),
    ];
    for (k, (pts, [u_len, v_len], normal)) in faces.into_iter().enumerate() {
        if open >> k & 1 != 0 {
            continue;
        }
        let uv = [[t, 0.0], [t + u_len, 0.0], [t + u_len, v_len], [t, v_len]];
        out.face(t, skin, &pts, &uv, normal, detail);
    }
}

/// Computes an orthonormal frame along `a -> b` with `ax` aligned as closely as possible to
/// `flange_axis` (width direction), `az` along `a -> b`, and `ay = az × ax` (depth direction).
fn member_frame(a: V, b: V, flange_axis: V) -> Option<(V, V, V, V, f64)> {
    let diff = v_sub(b, a);
    let len = v_len(diff);
    if len < 1e-4 {
        return None;
    }
    let az = v_mul(diff, 1.0 / len);
    let proj = v_sub(flange_axis, v_mul(az, v_dot(flange_axis, az)));
    let ax = if v_len(proj) < 1e-3 {
        let alt = if az[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
        v_unit(v_sub(alt, v_mul(az, v_dot(alt, az))))
    } else {
        v_unit(proj)
    };
    let ay = v_unit(v_cross(az, ax));
    let mid = v_mul(v_add(a, b), 0.5);
    Some((mid, ax, ay, az, len))
}

/// Oriented rectangular bar from `a` to `b`, `w` along `width_axis`, `h` perpendicular to both.
#[allow(clippy::too_many_arguments)]
fn obar(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    width_axis: V,
    w: f64,
    h: f64,
    open_ends: bool,
    detail: bool,
) {
    let Some((mid, ax, ay, az, len)) = member_frame(a, b, width_axis) else { return };
    let open = if open_ends { 0b110000 } else { 0 };
    obox(out, t, skin, mid, ax, ay, az, w * 0.5, h * 0.5, len * 0.5, open, detail);
}

/// Built-up I-beam / H-beam from `a` to `b`.
/// `flange_axis` gives the direction across the flanges (width `flange_w`); `depth` spans
/// perpendicular to both `flange_axis` and `a -> b`.
#[allow(clippy::too_many_arguments)]
fn i_beam(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    flange_axis: V,
    flange_w: f64,
    depth: f64,
    flange_t: f64,
    web_t: f64,
    open_ends: bool,
    detail: bool,
) {
    let Some((mid, ax, ay, az, len)) = member_frame(a, b, flange_axis) else { return };
    let (hw, hd, hl) = (flange_w * 0.5, depth * 0.5, len * 0.5);
    let end_mask = if open_ends { 0b110000 } else { 0 };
    let ft = flange_t.min(depth * 0.4);
    let wt = web_t.min(flange_w * 0.9);
    // Top & bottom flanges
    let f_off = hd - ft * 0.5;
    obox(out, t, skin, v_add(mid, v_mul(ay, f_off)), ax, ay, az, hw, ft * 0.5, hl, end_mask, detail);
    obox(out, t, skin, v_add(mid, v_mul(ay, -f_off)), ax, ay, az, hw, ft * 0.5, hl, end_mask, detail);
    // Central web (skip top/bottom faces hidden inside flanges)
    let web_h = (depth - 2.0 * ft).max(0.01);
    obox(out, t, skin, mid, ax, ay, az, wt * 0.5, web_h * 0.5, hl, end_mask | 0b001100, detail);
}

/// Built-up C-channel from `a` to `b`.
/// `out_axis` points from the open side toward the solid web back; `depth` is perpendicular to
/// both `out_axis` and `a -> b`.
#[allow(clippy::too_many_arguments)]
fn c_channel(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    out_axis: V,
    flange_w: f64,
    depth: f64,
    thick: f64,
    open_ends: bool,
    detail: bool,
) {
    let Some((mid, ax, ay, az, len)) = member_frame(a, b, out_axis) else { return };
    let (hw, hd, hl) = (flange_w * 0.5, depth * 0.5, len * 0.5);
    let end_mask = if open_ends { 0b110000 } else { 0 };
    let th = thick.min(depth * 0.35).min(flange_w * 0.45);
    // Back web along +ax
    obox(out, t, skin, v_add(mid, v_mul(ax, hw - th * 0.5)), ax, ay, az, th * 0.5, hd, hl, end_mask, detail);
    // Upper and lower return flanges projecting toward -ax
    let fw = (flange_w - th).max(0.01);
    let fc = v_mul(ax, -th * 0.5);
    obox(out, t, skin, v_add(v_add(mid, fc), v_mul(ay, hd - th * 0.5)), ax, ay, az, fw * 0.5, th * 0.5, hl, end_mask | 0b000010, detail);
    obox(out, t, skin, v_add(v_add(mid, fc), v_mul(ay, -(hd - th * 0.5))), ax, ay, az, fw * 0.5, th * 0.5, hl, end_mask | 0b000010, detail);
}

/// Built-up open-bottom laced riveted box chord (top chord & inclined end posts).
/// Features an overhanging top cover plate, twin vertical side webs, inward bottom flange angles,
/// transverse batten tie plates, and zig-zag diagonal lacing bars underneath.
#[allow(clippy::too_many_arguments)]
fn box_laced_chord(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    side_axis: V,
    w: f64,
    h: f64,
    detail_lacing: bool,
) {
    let Some((mid, ax, mut ay, az, len)) = member_frame(a, b, side_axis) else { return };
    // Ensure `ay` points upward (cover plate on the outer/top side of the chord).
    if ay[1] < 0.0 {
        ay = v_mul(ay, -1.0);
    }
    let (hw, hh, hl) = (w * 0.5, h * 0.5, len * 0.5);
    let web_t = 0.050;
    let cover_t = 0.036;
    let flange_t = 0.034;
    let lip_w = 0.088;

    // Overhanging riveted top cover plate (2.5 cm drip lip past each web for crisp catchlights).
    let top_c = v_add(mid, v_mul(ay, hh - cover_t * 0.5));
    obox(out, t, skin, top_c, ax, ay, az, hw + 0.025, cover_t * 0.5, hl, 0, false);

    // Twin vertical side webs (skip top face hidden under cover plate).
    let web_h = (h - cover_t).max(0.05);
    let web_y = -cover_t * 0.5;
    for sgn in [-1.0, 1.0] {
        let wc = v_add(mid, v_add(v_mul(ax, sgn * (hw - web_t * 0.5)), v_mul(ay, web_y)));
        obox(out, t, skin, wc, ax, ay, az, web_t * 0.5, web_h * 0.5, hl, 0b001000, false);

        // Bottom inward flange angle lip along each web.
        let lc = v_add(
            mid,
            v_add(
                v_mul(ax, sgn * (hw - web_t - lip_w * 0.5)),
                v_mul(ay, -hh + flange_t * 0.5),
            ),
        );
        obox(out, t, skin, lc, ax, ay, az, lip_w * 0.5, flange_t * 0.5, hl, 0b110000, false);
    }

    // End transverse diaphragms closing the chord ends cleanly.
    for sgn in [-1.0, 1.0] {
        let dc = v_add(mid, v_add(v_mul(az, sgn * (hl - 0.04)), v_mul(ay, -cover_t * 0.5)));
        obox(out, t, skin, dc, ax, ay, az, hw - web_t, web_h * 0.5 - 0.01, 0.03, 0, true);
    }

    // Underside transverse batten plates + zig-zag diagonal lacing bars (`detail = true`).
    if !detail_lacing || len < 0.8 {
        return;
    }
    let y_lace = -hh - 0.008;
    let x_inner = (hw - web_t - lip_w * 0.45).max(0.08);
    let batten_n = (len / 1.4).round().max(1.0) as usize;
    for k in 0..=batten_n {
        let z_off = -hl + 0.30 + (len - 0.60).max(0.1) * (k as f64 / batten_n.max(1) as f64);
        if z_off.abs() > hl - 0.10 {
            continue;
        }
        let bc = v_add(mid, v_add(v_mul(az, z_off), v_mul(ay, y_lace)));
        obox(out, t, skin, bc, ax, ay, az, x_inner + 0.03, 0.012, 0.085, 0, true);
    }
    // Zig-zag diagonal lacing flat bars between the bottom flange lips.
    let lace_n = (len / 0.58).round().max(2.0) as usize;
    let usable = (len - 0.50).max(0.2);
    for k in 0..lace_n {
        let z0 = -usable * 0.5 + usable * k as f64 / lace_n as f64;
        let z1 = -usable * 0.5 + usable * (k + 1) as f64 / lace_n as f64;
        let s0 = if k % 2 == 0 { -1.0 } else { 1.0 };
        let s1 = -s0;
        let p0 = v_add(mid, v_add(v_mul(az, z0), v_add(v_mul(ax, s0 * x_inner), v_mul(ay, y_lace - 0.006))));
        let p1 = v_add(mid, v_add(v_mul(az, z1), v_add(v_mul(ax, s1 * x_inner), v_mul(ay, y_lace - 0.006))));
        obar(out, t, skin, p0, p1, ay, 0.014, 0.055, true, true);
    }
}

/// Built-up twin-channel tension bottom chord: two parallel vertical C-channels tied by periodic
/// top & bottom batten plates leaving a crisp recessed center trough.
#[allow(clippy::too_many_arguments)]
fn twin_channel_chord(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    side_axis: V,
    w: f64,
    h: f64,
    detail_battens: bool,
) {
    let Some((mid, ax, mut ay, az, len)) = member_frame(a, b, side_axis) else { return };
    if ay[1] < 0.0 {
        ay = v_mul(ay, -1.0);
    }
    let (hw, hh, hl) = (w * 0.5, h * 0.5, len * 0.5);
    let web_t = 0.052;
    let flange_t = 0.036;
    let lip_w = 0.088;

    for sgn in [-1.0, 1.0] {
        // Vertical outer web.
        let wc = v_add(mid, v_mul(ax, sgn * (hw - web_t * 0.5)));
        obox(out, t, skin, wc, ax, ay, az, web_t * 0.5, hh, hl, 0, false);
        // Top & bottom inward flange lips.
        for ysgn in [-1.0, 1.0] {
            let fc = v_add(
                mid,
                v_add(
                    v_mul(ax, sgn * (hw - web_t - lip_w * 0.5)),
                    v_mul(ay, ysgn * (hh - flange_t * 0.5)),
                ),
            );
            obox(out, t, skin, fc, ax, ay, az, lip_w * 0.5, flange_t * 0.5, hl, 0b110000, false);
        }
    }

    if !detail_battens || len < 0.8 {
        return;
    }
    let batten_n = (len / 1.35).round().max(1.0) as usize;
    let bw = (hw - web_t * 0.5).max(0.08);
    for k in 0..=batten_n {
        let z_off = -hl + 0.30 + (len - 0.60).max(0.1) * (k as f64 / batten_n.max(1) as f64);
        if z_off.abs() > hl - 0.10 {
            continue;
        }
        // Top and bottom tie batten plates across the open slot.
        for ysgn in [-1.0, 1.0] {
            let bc = v_add(mid, v_add(v_mul(az, z_off), v_mul(ay, ysgn * (hh + 0.008))));
            obox(out, t, skin, bc, ax, ay, az, bw, 0.012, 0.095, 0, true);
        }
    }
}

/// Emits a solid polygonal gusset plate (3 to 6 vertices in 2D `(along, up)` coords relative to
/// `origin`, extruded by `thick` along `side_axis`). Decomposes >4-gon polygons into triangles
/// from vertex 0 because `structure::add_face` caps faces at 4 vertices.
#[allow(clippy::too_many_arguments)]
fn gusset_poly(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    origin: V,
    along_axis: V,
    up_axis: V,
    side_axis: V,
    pts2: &[[f64; 2]],
    thick: f64,
    detail: bool,
) {
    if pts2.len() < 3 {
        return;
    }
    let h = thick * 0.5;
    let world = |p: [f64; 2], s_off: f64| {
        v_add(origin, v_add(v_mul(along_axis, p[0]), v_add(v_mul(up_axis, p[1]), v_mul(side_axis, s_off))))
    };
    let front: Vec<V> = pts2.iter().map(|&p| world(p, h)).collect();
    let back: Vec<V> = pts2.iter().map(|&p| world(p, -h)).collect();
    let uv2 = |p: [f64; 2]| [t + p[0], p[1]];
    // Cap faces (+side_axis and -side_axis).
    if pts2.len() == 4 {
        let uvs = [uv2(pts2[0]), uv2(pts2[1]), uv2(pts2[2]), uv2(pts2[3])];
        out.face(t, skin, &front, &uvs, side_axis, detail);
        out.face(t, skin, &back, &uvs, v_mul(side_axis, -1.0), detail);
    } else {
        for k in 1..pts2.len() - 1 {
            let tri_f = [front[0], front[k], front[k + 1]];
            let tri_b = [back[0], back[k], back[k + 1]];
            let uvs = [uv2(pts2[0]), uv2(pts2[k]), uv2(pts2[k + 1])];
            out.face(t, skin, &tri_f, &uvs, side_axis, detail);
            out.face(t, skin, &tri_b, &uvs, v_mul(side_axis, -1.0), detail);
        }
    }
    // Perimeter rim edge faces for crisp solid thickness from oblique angles.
    let mut cx = 0.0;
    let mut cy = 0.0;
    for p in pts2 {
        cx += p[0];
        cy += p[1];
    }
    cx /= pts2.len() as f64;
    cy /= pts2.len() as f64;
    let center = world([cx, cy], 0.0);
    for k in 0..pts2.len() {
        let j = (k + 1) % pts2.len();
        let edge_len = (pts2[j][0] - pts2[k][0]).hypot(pts2[j][1] - pts2[k][1]);
        if edge_len < 1e-4 {
            continue;
        }
        let quad = [front[k], front[j], back[j], back[k]];
        let fc = v_mul(v_add(v_add(quad[0], quad[1]), v_add(quad[2], quad[3])), 0.25);
        let uvs = [[t, 0.0], [t + edge_len, 0.0], [t + edge_len, thick], [t, thick]];
        out.face(t, skin, &quad, &uvs, v_sub(fc, center), detail);
    }
}

/// Emits a row of raised low-profile rivet/bolt heads along `a -> b` on a steel face whose outward
/// normal is `out_n`. Always `detail = true` (LOD 1.0 only).
#[allow(clippy::too_many_arguments)]
fn rivet_row(
    out: &mut Builder,
    t: f64,
    skin: Skin,
    a: V,
    b: V,
    out_n: V,
    count: usize,
    size: f64,
    protrude: f64,
) {
    if count == 0 {
        return;
    }
    let Some((_, ax, ay, az, _)) = member_frame(a, b, out_n) else { return };
    let hs = size * 0.5;
    let hp = protrude * 0.5;
    for i in 0..count {
        let u = if count == 1 { 0.5 } else { i as f64 / (count - 1) as f64 };
        let p = v_add(v_add(a, v_mul(v_sub(b, a), u)), v_mul(ax, hp));
        // Skip hidden back face glued onto the gusset plate.
        obox(out, t, skin, p, ax, ay, az, hp, hs, hs, 0b000001, true);
    }
}

/// Emits a small cluster of 4 hex/square anchor bolts on a horizontal plate top face at `center`.
#[allow(clippy::too_many_arguments)]
fn anchor_bolts(out: &mut Builder, t: f64, skin: Skin, center: V, ax: V, az: V, dx: f64, dz: f64, bolt_r: f64, bolt_h: f64) {
    let ay = [0.0, 1.0, 0.0];
    for sx in [-1.0, 1.0] {
        for sz in [-1.0, 1.0] {
            let p = v_add(center, v_add(v_mul(ax, sx * dx), v_add(v_mul(az, sz * dz), [0.0, bolt_h * 0.5, 0.0])));
            obox(out, t, skin, p, ax, ay, az, bolt_r, bolt_h * 0.5, bolt_r, 0b000100, true);
        }
    }
}

/// Horizontal cylindrical steel pin (8-sided prism) centered at `center`, axis along `axis`.
#[allow(clippy::too_many_arguments)]
fn steel_pin(out: &mut Builder, t: f64, skin: Skin, center: V, axis: V, radius: f64, length: f64, detail: bool) {
    const SIDES: usize = 8;
    let ax = v_unit(axis);
    let ref_up = if ax[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = v_unit(v_cross(ax, ref_up));
    let v = v_unit(v_cross(u, ax));
    let hl = length * 0.5;
    let ring = |s: f64| -> [V; SIDES] {
        std::array::from_fn(|k| {
            let ang = TAU * k as f64 / SIDES as f64;
            v_add(center, v_add(v_mul(ax, s * hl), v_add(v_mul(u, ang.cos() * radius), v_mul(v, ang.sin() * radius))))
        })
    };
    let (r0, r1) = (ring(-1.0), ring(1.0));
    let circ = TAU * radius;
    for k in 0..SIDES {
        let j = (k + 1) % SIDES;
        let q = [r0[k], r1[k], r1[j], r0[j]];
        let fc = v_mul(v_add(v_add(q[0], q[1]), v_add(q[2], q[3])), 0.25);
        let u0 = circ * k as f64 / SIDES as f64;
        let u1 = circ * (k + 1) as f64 / SIDES as f64;
        out.face(t, skin, &q, &[[u0, 0.0], [u0, length], [u1, length], [u1, 0.0]], v_sub(fc, center), detail);
    }
    // End caps as 2 quads each (8-gon split into 3 quads).
    for (r, dir) in [(r0, v_mul(ax, -1.0)), (r1, ax)] {
        for (a, b, c, d) in [(0, 1, 2, 3), (0, 3, 4, 5), (0, 5, 6, 7)] {
            let uvs = [[0.0, 0.0], [radius, 0.0], [radius, radius], [0.0, radius]];
            out.face(t, skin, &[r[a], r[b], r[c], r[d]], &uvs, dir, detail);
        }
    }
}

/// Concrete abutments with bridge seat, backwall, approach railing anchor pilasters, flared wing
/// walls with overhanging coping caps, and deep buried plinth footings.
fn abutments(out: &mut Builder, s: &Site, supports: &[f64], total_depth: f64, skins: &Skins) {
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

        // Approach embankment retaining side walls up to the top of the kerb (closes approach gap).
        for side in [1.0, -1.0] {
            let d = side * (s.half - 0.02);
            let top: Vec<V> = ts.iter().map(|&t| v_add(s.deck(t, d), [0.0, KERB, 0.0])).collect();
            let foot: Vec<V> = ts.iter().map(|&t| up(s.point(t, d), bottom(t).min(s.deck(t, d)[1] - s.kind.slab))).collect();
            for k in 1..ts.len() {
                let (t0, t1) = (ts[k - 1], ts[k]);
                let l = left(s.run.at(s.lay, t1).1);
                let uv = [[t0, -top[k - 1][1]], [t1, -top[k][1]], [t1, -foot[k][1]], [t0, -foot[k - 1][1]]];
                out.face((t0 + t1) * 0.5, skins.concrete, &[top[k - 1], top[k], foot[k], foot[k - 1]], &uv, [side * l[0], 0.0, side * l[1]], false);
            }
        }

        // Solid collision hulls along the approach fill.
        for k in ts.windows(2) {
            let c = s.block((k[0], k[1]), (-s.half, s.half), bottom, |t| s.run.level(t) - 0.05);
            out.hull((k[0] + k[1]) * 0.5, c);
        }

        // At each bridge abutment face: bridge seat, backwall, pilasters, flared wing walls, base.
        for (t, active, dir) in [(from, open_start, -1.0), (to, open_end, 1.0)] {
            if !active {
                continue;
            }
            let _ = supports;
            let foot_y = bottom(t) - 0.3;
            let seat_y = s.run.level(t) - total_depth - BEARING_H - PEDESTAL_H;
            let slab_y = s.run.level(t) - s.kind.slab;
            let fwd = fwd_at(s, t);
            let sd = side_at(s, t);
            let back_dir = v_mul(fwd, -dir); // points into the embankment away from the river/gap
            let face_dir = v_mul(fwd, dir); // points out toward the open span

            // Backwall behind the bearings closing the approach gap cleanly up to slab bottom.
            let bw_w = s.half + 0.16;
            let bw = s.block(
                (t - dir * 0.55).min(t + dir * 0.06).into_pair_with((t - dir * 0.55).max(t + dir * 0.06)),
                (-bw_w, bw_w),
                |_| seat_y - 0.05,
                |_| slab_y + 0.02,
            );
            out.solid(t, skins.concrete, &bw, 0, false);
            out.hull(t, bw);

            // Cantilevered bridge seat shelf projecting slightly toward the span to carry bearings.
            let seat_a = t + dir * 0.65;
            let seat_b = t - dir * 0.72;
            let seat = s.block(
                (seat_a.min(seat_b), seat_a.max(seat_b)),
                (-(s.half + 0.38), s.half + 0.38),
                |_| seat_y - 0.45,
                |_| seat_y,
            );
            out.solid(t, skins.concrete, &seat, 0, false);
            out.hull(t, seat);

            // Main abutment breast wall body below seat.
            let breast_a = t + dir * 0.42;
            let breast_b = t - dir * 0.85;
            let breast = s.block(
                (breast_a.min(breast_b), breast_a.max(breast_b)),
                (-(s.half + 0.24), s.half + 0.24),
                |_| foot_y,
                |_| seat_y - 0.42,
            );
            out.solid(t, skins.concrete, &breast, 0b10, false);
            out.hull(t, breast);

            // Stepped weathered concrete footing base into the bank.
            let base_top = (s.low(t) + 0.55).min(seat_y - 0.75);
            if base_top > foot_y + 0.25 {
                let fa = t + dir * 0.72;
                let fb = t - dir * 1.05;
                let footing = s.block((fa.min(fb), fa.max(fb)), (-(s.half + 0.50), s.half + 0.50), |_| foot_y, |_| base_top);
                out.solid(t, skins.concrete_old, &footing, 1, true);
            }

            // Flanking concrete railing anchor pilasters + angled flared wing walls.
            for side in [1.0, -1.0] {
                let pd = side * (s.half + 0.12);
                let p_a = t - dir * 0.44;
                let p_b = t + dir * 0.10;
                let pil = s.block((p_a.min(p_b), p_a.max(p_b)), (pd - 0.27, pd + 0.27), |_| seat_y - 0.42, |_| s.run.level(t) + KERB + 1.22);
                out.solid(t, skins.concrete, &pil, 1, false);
                let pil_cap = s.block((p_a.min(p_b) - 0.05, p_a.max(p_b) + 0.05), (pd - 0.33, pd + 0.33), |_| s.run.level(t) + KERB + 1.22, |_| s.run.level(t) + KERB + 1.34);
                out.solid(t, skins.concrete, &pil_cap, 1, true);

                // Flared wing wall sweeping outward at ~35° into the bank, tapering down cleanly.
                let wing_len = (s.run.level(t) - s.low(t)).clamp(2.2, 5.2);
                let flare_dir = v_unit(v_add(v_mul(back_dir, 0.82), v_mul(sd, side * 0.57)));
                let w_start = v_add(up(s.point(t, side * s.half), 0.0), v_mul(back_dir, 0.42));
                let w_end = v_add(w_start, v_mul(flare_dir, wing_len));
                let w_normal = v_unit(v_cross([0.0, 1.0, 0.0], flare_dir));
                let w_out = if v_dot(w_normal, v_mul(sd, side)) < 0.0 { v_mul(w_normal, -1.0) } else { w_normal };
                let thick = 0.46;
                let top0 = s.run.level(t) + KERB + 0.72;
                let top1 = (s.ground.height([w_end[0], w_end[2]]) + 0.35).min(top0 - 1.0);
                let bot0 = foot_y;
                let bot1 = s.ground.height([w_end[0], w_end[2]]) - 1.1;

                let p0i = [w_start[0], bot0, w_start[2]];
                let p0o = v_add(p0i, v_mul(w_out, thick));
                let p1i = [w_end[0], bot1, w_end[2]];
                let p1o = v_add(p1i, v_mul(w_out, thick));
                let q0i = [w_start[0], top0, w_start[2]];
                let q0o = v_add(q0i, v_mul(w_out, thick));
                let q1i = [w_end[0], top1, w_end[2]];
                let q1o = v_add(q1i, v_mul(w_out, thick));
                let wing = [p0i, p1i, p1o, p0o, q0i, q1i, q1o, q0o];
                out.solid(t, skins.concrete, &wing, 1, false);
                out.hull(t, wing);

                // Sloped concrete coping cap crowning the wing wall.
                let c_out = v_mul(w_out, 0.06);
                let c0i = v_sub(q0i, c_out);
                let c0o = v_add(q0o, c_out);
                let c1i = v_sub(q1i, c_out);
                let c1o = v_add(q1o, c_out);
                let cap_h = [0.0, 0.14, 0.0];
                let cap = [c0i, c1i, c1o, c0o, v_add(c0i, cap_h), v_add(c1i, cap_h), v_add(c1o, cap_h), v_add(c0o, cap_h)];
                out.solid(t, skins.concrete, &cap, 1, true);
                let _ = face_dir;
            }
        }
    }
}

trait PairExt {
    fn into_pair_with(self, other: f64) -> (f64, f64);
}
impl PairExt for f64 {
    fn into_pair_with(self, other: f64) -> (f64, f64) {
        (self, other)
    }
}

/// Cutwater-nosed concrete river piers with stepped `concrete_old` riverbed footings, armored steel
/// prow angles, chamfered shafts with recessed side panels, corbel collars, cantilevered bearing
/// caps, and subtle downstream inspection ladder rungs (LOD 1.0).
fn piers(out: &mut Builder, s: &Site, supports: &[f64], total_depth: f64, skins: &Skins) {
    let Some(inner) = supports.get(1..supports.len().saturating_sub(1)) else { return };

    for &t in inner {
        let foot = s.low(t) - 1.5;
        let seat_y = s.run.level(t) - total_depth - BEARING_H - PEDESTAL_H;
        if seat_y - foot < 0.6 {
            continue;
        }
        let fwd = fwd_at(s, t);
        let sd = side_at(s, t);
        let center_xz = up(s.point(t, 0.0), 0.0);

        let shaft_half_t = 0.66;
        let shaft_half_d = s.half * 0.72;
        let cap_half_d = s.half + 0.34;
        let nose_len = 1.42;

        // 1. Cantilevered bearing cap supporting both adjacent spans' independent bearing shoes.
        let cap_bot = seat_y - 0.56;
        let cap = s.block((t - PIER_CAP_HALF, t + PIER_CAP_HALF), (-cap_half_d, cap_half_d), |_| cap_bot, |x| s.run.level(x) - total_depth - BEARING_H - PEDESTAL_H + 0.01);
        out.solid(t, skins.concrete, &cap, 0, false);
        out.hull(t, cap);

        // Drip lip bevel strip framing the underside edge of the pier cap.
        let cap_lip = s.block((t - PIER_CAP_HALF - 0.05, t + PIER_CAP_HALF + 0.05), (-cap_half_d - 0.05, cap_half_d + 0.05), |_| seat_y - 0.14, |_| seat_y + 0.01);
        out.solid(t, skins.concrete, &cap_lip, 1, true);

        // 2. Tapered corbel haunch transitioning smoothly from shaft into wide cantilevered cap.
        let corbel_bot = (cap_bot - 0.52).max(foot + 0.4);
        let corbel = [
            up(s.point(t - shaft_half_t, -shaft_half_d), corbel_bot),
            up(s.point(t + shaft_half_t, -shaft_half_d), corbel_bot),
            up(s.point(t + shaft_half_t, shaft_half_d), corbel_bot),
            up(s.point(t - shaft_half_t, shaft_half_d), corbel_bot),
            up(s.point(t - PIER_CAP_HALF + 0.10, -cap_half_d + 0.08), cap_bot),
            up(s.point(t + PIER_CAP_HALF - 0.10, -cap_half_d + 0.08), cap_bot),
            up(s.point(t + PIER_CAP_HALF - 0.10, cap_half_d - 0.08), cap_bot),
            up(s.point(t - PIER_CAP_HALF + 0.10, cap_half_d - 0.08), cap_bot),
        ];
        out.solid(t, skins.concrete, &corbel, 0b11, false);
        out.hull(t, corbel);

        // 3. Main concrete shaft.
        let plinth_top = (s.low(t) + 1.15).min(corbel_bot - 0.35);
        let shaft_bot = if plinth_top > foot + 0.45 { plinth_top } else { foot };
        let shaft = s.block((t - shaft_half_t, t + shaft_half_t), (-shaft_half_d, shaft_half_d), |_| shaft_bot, |_| corbel_bot);
        out.solid(t, skins.concrete, &shaft, 0b11, false);
        out.hull(t, shaft);

        // Subtle recessed architectural framing pilasters on the shaft front/back faces (`detail: true`).
        let panel_h = corbel_bot - shaft_bot;
        if panel_h > 1.8 {
            for f_sgn in [-1.0, 1.0] {
                for d_sgn in [-1.0, 1.0] {
                    let pil_c = v_add(center_xz, v_add(v_mul(fwd, f_sgn * (shaft_half_t + 0.045)), v_add(v_mul(sd, d_sgn * (shaft_half_d * 0.72)), [0.0, (shaft_bot + corbel_bot) * 0.5, 0.0])));
                    obox(out, t, skins.concrete, pil_c, sd, [0.0, 1.0, 0.0], fwd, 0.22, panel_h * 0.44, 0.045, 0, true);
                }
            }
        }

        // 4. Pointed triangular cutwater noses (icebreakers) upstream & downstream!
        let cutwater_top = (corbel_bot - 0.12).max(shaft_bot + 0.3);
        let hood_top = (cutwater_top + 0.55).min(cap_bot - 0.04);
        for sgn in [-1.0, 1.0] {
            let base_d = sgn * shaft_half_d;
            let tip_d = sgn * (shaft_half_d + nose_len);
            let p_l = up(s.point(t - shaft_half_t, base_d), foot);
            let p_r = up(s.point(t + shaft_half_t, base_d), foot);
            let p_tip = up(s.point(t, tip_d), foot);
            let q_l = [p_l[0], cutwater_top, p_l[2]];
            let q_r = [p_r[0], cutwater_top, p_r[2]];
            let q_tip = [p_tip[0], cutwater_top, p_tip[2]];
            // Two angled prow faces + vertical hull wedge.
            let nose_out_l = v_unit(v_add(v_mul(fwd, -1.0), v_mul(sd, sgn * shaft_half_t / nose_len)));
            let nose_out_r = v_unit(v_add(fwd, v_mul(sd, sgn * shaft_half_t / nose_len)));
            out.face(t, skins.concrete, &[p_l, p_tip, q_tip, q_l], &[[0.0, foot], [1.4, foot], [1.4, cutwater_top], [0.0, cutwater_top]], nose_out_l, false);
            out.face(t, skins.concrete, &[p_tip, p_r, q_r, q_tip], &[[0.0, foot], [1.4, foot], [1.4, cutwater_top], [0.0, cutwater_top]], nose_out_r, false);
            out.wedge(t, [p_l, p_tip, p_r], [q_l, q_tip, q_r]);

            // Sloped pyramidal concrete icebreaker cap sloping back into the pier shaft.
            let apex = up(s.point(t, base_d), hood_top);
            out.face(t, skins.concrete_old, &[q_l, q_tip, apex], &[[0.0, 0.0], [1.3, 0.0], [0.6, 0.8]], v_unit(v_add(nose_out_l, [0.0, 1.1, 0.0])), false);
            out.face(t, skins.concrete_old, &[q_tip, q_r, apex], &[[0.0, 0.0], [1.3, 0.0], [0.6, 0.8]], v_unit(v_add(nose_out_r, [0.0, 1.1, 0.0])), false);

            // Armored steel angle-iron edge nosing protecting the icebreaker prow!
            let armor_bot = (s.low(t) - 0.3).max(foot);
            obar(out, t, skins.hardware, [p_tip[0], armor_bot, p_tip[2]], [q_tip[0], cutwater_top + 0.02, q_tip[2]], fwd, 0.14, 0.14, false, true);
            obar(out, t, skins.hardware, [q_tip[0], cutwater_top + 0.02, q_tip[2]], [apex[0], hood_top + 0.02, apex[2]], fwd, 0.13, 0.08, false, true);
        }

        // 5. Stepped darker weathered concrete riverbed footing plinth.
        if plinth_top > foot + 0.45 {
            let pf_t = shaft_half_t + 0.24;
            let pf_d = shaft_half_d + 0.24;
            let plinth = s.block((t - pf_t, t + pf_t), (-pf_d, pf_d), |_| foot, |_| plinth_top);
            out.solid(t, skins.concrete_old, &plinth, 1, false);
            // Sloped plinth collar lip.
            let lip = s.block((t - pf_t - 0.05, t + pf_t + 0.05), (-pf_d - 0.05, pf_d + 0.05), |_| plinth_top - 0.16, |_| plinth_top + 0.02);
            out.solid(t, skins.concrete_old, &lip, 1, true);
        }

        // 6. Subtle steel maintenance ladder rungs up the downstream shaft nose (`detail: true`).
        if corbel_bot - shaft_bot > 2.2 {
            let l_pos = up(s.point(t, shaft_half_d + 0.06), 0.0);
            let rung_bot = (s.low(t) + 0.8).max(shaft_bot + 0.4);
            let rung_top = corbel_bot - 0.25;
            if rung_top - rung_bot > 1.2 {
                for r_sgn in [-1.0, 1.0] {
                    let rail_p = v_add(l_pos, v_mul(fwd, r_sgn * 0.22));
                    obar(out, t, skins.hardware, [rail_p[0], rung_bot, rail_p[2]], [rail_p[0], rung_top, rail_p[2]], sd, 0.035, 0.035, false, true);
                }
                let n_rungs = ((rung_top - rung_bot) / 0.36).floor() as usize;
                for k in 0..=n_rungs {
                    let y = rung_bot + (rung_top - rung_bot) * k as f64 / n_rungs.max(1) as f64;
                    let p0 = v_add(v_add(l_pos, v_mul(fwd, -0.22)), [0.0, y, 0.0]);
                    let p1 = v_add(v_add(l_pos, v_mul(fwd, 0.22)), [0.0, y, 0.0]);
                    obar(out, t, skins.hardware, p0, p1, [0.0, 1.0, 0.0], 0.028, 0.028, true, true);
                }
            }
        }
    }
}

/// Riveted steel deck fascia C-channels, drip lips, drainage scuppers with downspouts, steel
/// diamond treadplate curb maintenance strips, and expansion joint plates at every support.
fn deck_fascia(out: &mut Builder, s: &Site, supports: &[f64], f_depth: f64, rail: &str, skins: &Skins) {
    let (a, z) = s.open;
    if z - a < 0.5 {
        return;
    }
    let slab = s.kind.slab;
    let ts = steps(a - 0.2, z + 0.2, 2.5);
    let _ = (f_depth, rail);

    // 1. Continuous steel edge C-channel fascia wrapping the concrete slab edge on both sides.
    for side in [1.0, -1.0] {
        let d_fascia = side * (s.half + 0.01);
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = v_mul(side_at(s, mid), -side); // points inward toward deck slab
            let p0 = v_add(s.deck(w[0], d_fascia), [0.0, (KERB - slab) * 0.5, 0.0]);
            let p1 = v_add(s.deck(w[1], d_fascia), [0.0, (KERB - slab) * 0.5, 0.0]);
            c_channel(out, mid, skins.main, p0, p1, sd, 0.14, slab + KERB + 0.02, 0.036, true, false);
        }

        // Raised drip lip / riveted trim strip along bottom edge of fascia (`detail: true`).
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = side_at(s, mid);
            let p0 = v_add(s.deck(w[0], side * (s.half + 0.06)), [0.0, -slab - 0.015, 0.0]);
            let p1 = v_add(s.deck(w[1], side * (s.half + 0.06)), [0.0, -slab - 0.015, 0.0]);
            obar(out, mid, skins.main, p0, p1, sd, 0.04, 0.03, true, true);
        }
    }

    // 2. Diamond treadplate maintenance strip laid flush on the inner curb edge (when not rail).
    if !s.has_rail {
        let tread_w = 0.46;
        let truss_in = truss_offset(s.half) - BOT_CHORD_W * 0.5;
        for side in [1.0, -1.0] {
            let d_outer = side * truss_in;
            let d_inner = side * (truss_in - tread_w);
            for w in ts.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                let q = [
                    v_add(s.deck(w[0], d_inner), [0.0, KERB + 0.012, 0.0]),
                    v_add(s.deck(w[1], d_inner), [0.0, KERB + 0.012, 0.0]),
                    v_add(s.deck(w[1], d_outer), [0.0, KERB + 0.012, 0.0]),
                    v_add(s.deck(w[0], d_outer), [0.0, KERB + 0.012, 0.0]),
                ];
                let uvs = [[w[0], 0.0], [w[1], 0.0], [w[1], tread_w], [w[0], tread_w]];
                out.face(mid, skins.tread, &q, &uvs, [0.0, 1.0, 0.0], true);
            }
        }
    }

    // 3. Flush steel finger/treadplate expansion joint plates across the roadway at every support.
    for &st in supports {
        let fw = fwd_at(s, st);
        let d_lim = truss_offset(s.half) - BOT_CHORD_W * 0.5;
        let (t0, t1) = (st - 0.22, st + 0.22);
        let q = [
            v_add(s.deck(t0, -d_lim), [0.0, 0.012, 0.0]),
            v_add(s.deck(t1, -d_lim), [0.0, 0.012, 0.0]),
            v_add(s.deck(t1, d_lim), [0.0, 0.012, 0.0]),
            v_add(s.deck(t0, d_lim), [0.0, 0.012, 0.0]),
        ];
        out.face(st, skins.tread, &q, &[[0.0, -d_lim], [0.44, -d_lim], [0.44, d_lim], [0.0, d_lim]], [0.0, 1.0, 0.0], false);
        // Twin dark steel expansion seam rails flanking the joint plate (`detail: true`).
        for off in [-0.23, 0.0, 0.23] {
            let p_l = v_add(s.deck(st + off, -d_lim), [0.0, 0.016, 0.0]);
            let p_r = v_add(s.deck(st + off, d_lim), [0.0, 0.016, 0.0]);
            obar(out, st, skins.hardware, p_l, p_r, fw, 0.032, 0.012, true, true);
        }
        // Curb-level extension seam bars right across to the outer fascia (`detail: true`).
        for side in [1.0, -1.0] {
            let d0 = side * d_lim;
            let d1 = side * s.half;
            let kc_l = v_add(s.deck(st, d0), [0.0, KERB + 0.016, 0.0]);
            let kc_r = v_add(s.deck(st, d1), [0.0, KERB + 0.016, 0.0]);
            obar(out, st, skins.hardware, kc_l, kc_r, fw, 0.06, 0.016, true, true);
        }
    }
}

/// Deck drainage scupper hoppers and vertical downspouts mounted at exact mid-bays so pipes drop
/// cleanly clear of the floor cross-beams below.
fn scuppers(out: &mut Builder, s: &Site, ts: &[f64], f_depth: f64, skins: &Skins) {
    let slab = s.kind.slab;
    for w in ts.windows(2) {
        if w[1] - w[0] < 2.8 {
            continue;
        }
        let st = (w[0] + w[1]) * 0.5;
        let sd = side_at(s, st);
        let fw = fwd_at(s, st);
        for side in [1.0, -1.0] {
            let p_top = v_add(s.deck(st, side * (s.half + 0.11)), [0.0, -0.05, 0.0]);
            // Collector hopper box projecting beside the steel fascia.
            obox(out, st, skins.hardware, p_top, sd, [0.0, 1.0, 0.0], fw, 0.09, 0.11, 0.15, 0, true);
            // Vertical downspout hanging below the bottom flange line so its mouth is visible.
            let pipe_top = v_add(p_top, [0.0, -0.10, 0.0]);
            let pipe_bot = v_add(p_top, v_add(v_mul(sd, side * 0.05), [0.0, -slab - f_depth - 0.18, 0.0]));
            obar(out, st, skins.hardware, pipe_top, pipe_bot, fw, 0.09, 0.09, false, true);
            // Mounting collar strap bracketing pipe back against the fascia bottom edge.
            let strap_c = v_add(s.deck(st, side * (s.half + 0.09)), [0.0, -slab - 0.12, 0.0]);
            obox(out, st, skins.main, strap_c, sd, [0.0, 1.0, 0.0], fw, 0.08, 0.025, 0.11, 0, true);
        }
    }
}

/// Deep I-beam floor cross-beams aligned directly beneath EVERY truss panel node, longitudinal
/// I-beam stringers with web stiffener ribs, and bottom lateral wind X-bracing with diamond
/// gusset plates.
fn floor_system(out: &mut Builder, s: &Site, ts: &[f64], f_depth: f64, is_through: bool, skins: &Skins) {
    let slab = s.kind.slab;
    let n = ts.len() - 1;
    let out_ext = if is_through { 0.36 } else { 0.62 };
    let beam_half = s.half + out_ext;
    let truss_d = truss_offset(s.half);
    let y_beam_c = -slab - f_depth * 0.5;
    let y_brace = -slab - f_depth + 0.08;

    // Longitudinal stringer positions scaled to bridge width.
    let stringer_ds: Vec<f64> = if s.half >= 5.2 {
        [-0.74, -0.37, 0.0, 0.37, 0.74].into_iter().map(|k| k * truss_d).collect()
    } else if s.half >= 3.6 {
        [-0.72, -0.24, 0.24, 0.72].into_iter().map(|k| k * truss_d).collect()
    } else {
        [-0.65, 0.0, 0.65].into_iter().map(|k| k * truss_d).collect()
    };

    // 1. Heavy riveted I-beam floor cross-beams at every truss panel node.
    for (k, &t) in ts.iter().enumerate() {
        let is_end = k == 0 || k == n;
        let fw = fwd_at(s, t);
        let sd = side_at(s, t);
        let flange_w = if is_end { 0.28 } else { 0.30 };
        let flange_t = if is_end { 0.048 } else { 0.038 };
        let web_t = if is_end { 0.056 } else { 0.044 };
        // End cross-beams stop flush near the fascia so pier pin bearings stay clearly visible
        // and leave a crisp expansion gap between adjacent spans.
        let this_beam_half = if is_end { s.half + 0.14 } else { beam_half };

        let p_l = v_add(s.deck(t, -this_beam_half), [0.0, y_beam_c, 0.0]);
        let p_r = v_add(s.deck(t, this_beam_half), [0.0, y_beam_c, 0.0]);
        i_beam(out, t, skins.main, p_l, p_r, fw, flange_w, f_depth, flange_t, web_t, false, false);

        // End vertical stiffener plates capping the cross-beam tips (`detail: true`).
        for side in [1.0, -1.0] {
            let tip_c = v_add(s.deck(t, side * (this_beam_half - 0.02)), [0.0, y_beam_c, 0.0]);
            obox(out, t, skins.main, tip_c, fw, [0.0, 1.0, 0.0], sd, flange_w * 0.52, f_depth * 0.5, 0.025, 0, true);

            // Angled web seating knee gusset linking extended cross-beam up into bottom chord!
            let k_in = side * truss_d;
            let k_out = side * (this_beam_half - 0.03);
            let k_origin = up(s.point(t, 0.0), s.deck(t, k_in)[1]);
            let pts = [
                [k_in, -slab - f_depth * 0.90],
                [k_out, -slab - f_depth * 0.55],
                [k_out, -slab + 0.02],
                [k_in, -slab + 0.06],
            ];
            gusset_poly(out, t, skins.main, k_origin, sd, [0.0, 1.0, 0.0], fw, &pts, 0.036, true);
        }

        // Intermediate vertical web stiffener ribs under each stringer line (`detail: true`).
        for &d in &stringer_ds {
            let sc = v_add(s.deck(t, d), [0.0, y_beam_c, 0.0]);
            obox(out, t, skins.main, sc, fw, [0.0, 1.0, 0.0], sd, flange_w * 0.48, f_depth * 0.44, 0.022, 0b001100, true);
        }
    }

    // 2. Longitudinal I-beam stringers spanning bay-to-bay tucked right under the deck slab.
    let str_depth = (f_depth - 0.24).clamp(0.38, 0.58);
    for &d in &stringer_ds {
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let sd = side_at(s, mid);
            let p0 = v_add(s.deck(w[0], d), [0.0, -slab - str_depth * 0.5 - 0.005, 0.0]);
            let p1 = v_add(s.deck(w[1], d), [0.0, -slab - str_depth * 0.5 - 0.005, 0.0]);
            i_beam(out, mid, skins.main, p0, p1, sd, 0.20, str_depth, 0.030, 0.034, true, false);
        }
    }

    // 3. Bottom lateral wind X-bracing between truss panel cross-beams (casts real shadow lattices!).
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let sd = side_at(s, mid);
        let fw = fwd_at(s, mid);
        let a_l = v_add(s.deck(w[0], -truss_d), [0.0, y_brace, 0.0]);
        let a_r = v_add(s.deck(w[0], truss_d), [0.0, y_brace, 0.0]);
        let b_l = v_add(s.deck(w[1], -truss_d), [0.0, y_brace, 0.0]);
        let b_r = v_add(s.deck(w[1], truss_d), [0.0, y_brace, 0.0]);
        // Slight vertical stagger avoids coplanar z-fighting at intersection!
        obar(out, mid, skins.main, a_l, b_r, [0.0, 1.0, 0.0], 0.08, 0.11, true, false);
        obar(out, mid, skins.main, v_add(a_r, [0.0, 0.04, 0.0]), v_add(b_l, [0.0, 0.04, 0.0]), [0.0, 1.0, 0.0], 0.08, 0.11, true, false);

        // Central riveted diamond gusset plate tying the X-bracing bars together (`detail: true`).
        let xc = v_mul(v_add(v_add(a_l, a_r), v_add(b_l, b_r)), 0.25);
        let gx = v_add(xc, [0.0, 0.02, 0.0]);
        gusset_poly(
            out,
            mid,
            skins.main,
            gx,
            fw,
            sd,
            [0.0, 1.0, 0.0],
            &[[0.46, 0.0], [0.0, 0.42], [-0.46, 0.0], [0.0, -0.42]],
            0.026,
            true,
        );
    }
}

/// Fixed pin bearings at span start and slightly taller expansion rocker bearings at span end.
fn bearings(out: &mut Builder, s: &Site, ts: &[f64], total_depth: f64, skins: &Skins) {
    let truss_d = truss_offset(s.half);
    let end_specs = [
        (ts[0] + BEARING_INSET, false),
        (ts[ts.len() - 1] - BEARING_INSET, true),
    ];

    for (bt, is_expansion) in end_specs {
        let fw = fwd_at(s, bt);
        let sd = side_at(s, bt);
        for side in [1.0, -1.0] {
            let d = side * truss_d;
            let beam_bot_y = s.deck(bt, d)[1] - total_depth;
            let bearing_bot_y = beam_bot_y - BEARING_H;
            let seat_y = bearing_bot_y - PEDESTAL_H;
            let cx = s.point(bt, d);
            let at_y = |y: f64| up(cx, y);

            // Concrete bearing pedestal rising above the pier cap / abutment seat, with a weathered base collar.
            obox(out, bt, skins.concrete, at_y(seat_y + PEDESTAL_H * 0.5), fw, [0.0, 1.0, 0.0], sd, 0.36, PEDESTAL_H * 0.5, 0.46, 1, false);
            obox(out, bt, skins.concrete_old, at_y(seat_y + 0.025), fw, [0.0, 1.0, 0.0], sd, 0.39, 0.025, 0.49, 1, true);

            // Thick rusted steel masonry base plate seated directly on the concrete pedestal.
            let base_plate_top = bearing_bot_y + 0.044;
            obox(out, bt, skins.hardware, at_y(bearing_bot_y + 0.022), fw, [0.0, 1.0, 0.0], sd, 0.28, 0.022, 0.36, 1, false);

            // Four corner hex anchor bolts + washers clamping the base plate into concrete!
            anchor_bolts(out, bt, skins.hardware, at_y(base_plate_top), fw, sd, 0.20, 0.26, 0.028, 0.048);

            // Twin gusseted cheek plates cradling the hinge pin (clearly visible below the cross-beam!).
            let pin_y = beam_bot_y - 0.14;
            let pin_c = at_y(pin_y);
            let cheek_base = base_plate_top - pin_y;
            let cheek_top = (beam_bot_y - 0.045) - pin_y;
            let cheek_pts = [
                [-0.22, cheek_base],
                [0.22, cheek_base],
                [0.10, cheek_top],
                [-0.10, cheek_top],
            ];
            for c_sgn in [-1.0, 1.0] {
                let c_orig = v_add(pin_c, v_mul(sd, c_sgn * 0.17));
                gusset_poly(out, bt, skins.hardware, c_orig, fw, [0.0, 1.0, 0.0], sd, &cheek_pts, 0.044, false);
            }

            // Expansion roller bars under the hinge cradle at the expansion end.
            if is_expansion {
                for r_off in [-0.11, 0.0, 0.11] {
                    let rp = v_add(at_y(base_plate_top + 0.036), v_mul(fw, r_off));
                    steel_pin(out, bt, skins.hardware, rp, sd, 0.036, 0.44, true);
                }
            }

            // Horizontal cylindrical steel hinge pin carrying the span load!
            steel_pin(out, bt, skins.hardware, pin_c, sd, 0.072, 0.50, false);

            // Upper sole plate bolted flush against the underside of the end cross-beam bottom flange!
            obox(out, bt, skins.main, at_y(beam_bot_y - 0.024), fw, [0.0, 1.0, 0.0], sd, 0.25, 0.024, 0.34, 0, false);
        }
    }
}

/// Main left and right truss planes: chords, verticals, diagonals, center counter X-bars, polygonal
/// gusset plates with rivet strips, inner steel safety crash guardrails, and collision hulls.
#[allow(clippy::too_many_arguments)]
fn truss_walls(
    out: &mut Builder,
    s: &Site,
    ts: &[f64],
    truss_h: f64,
    is_through: bool,
    rail: &str,
    _f_depth: f64,
    skins: &Skins,
) {
    let n = ts.len() - 1;
    let truss_d = truss_offset(s.half);
    let chord_top_w = if is_through { TOP_CHORD_W } else { 0.38 };
    let chord_top_h = if is_through { TOP_CHORD_H } else { 0.30 };
    let chord_bot_w = if is_through { BOT_CHORD_W } else { 0.38 };
    let chord_bot_h = if is_through { BOT_CHORD_H } else { 0.26 };

    for side in [1.0, -1.0] {
        let d = side * truss_d;
        let low = |k: usize| v_add(s.deck(ts[k], d), [0.0, CHORD_BOT_Y, 0.0]);
        let high = |k: usize| v_add(s.deck(ts[k], d), [0.0, CHORD_BOT_Y + truss_h, 0.0]);
        let node_top = |k: usize| if k == 0 || k == n { low(k) } else { high(k) };

        // 1. Top chord (built-up open-bottom laced box girder) & inclined end posts.
        for k in 0..n {
            let mid = (ts[k] + ts[k + 1]) * 0.5;
            let sd = side_at(s, mid);
            let p0 = node_top(k);
            let p1 = node_top(k + 1);
            box_laced_chord(out, mid, skins.main, p0, p1, sd, chord_top_w, chord_top_h, true);
        }

        // 2. Bottom chord (built-up twin-channel tension girder with batten tie plates).
        for k in 0..n {
            let mid = (ts[k] + ts[k + 1]) * 0.5;
            let sd = side_at(s, mid);
            twin_channel_chord(out, mid, skins.main, low(k), low(k + 1), sd, chord_bot_w, chord_bot_h, true);
        }

        // 3. Vertical H-beam posts (flanges perpendicular to side_at so recessed web shows from side!).
        for k in 1..n {
            let t = ts[k];
            let sd = side_at(s, t);
            let fw = fwd_at(s, t);
            let is_hip = k == 1 || k == n - 1;
            let (fl_w, dep) = if is_through {
                if is_hip { (0.30, 0.30) } else { (0.26, 0.26) }
            } else {
                (0.20, 0.20)
            };
            i_beam(out, t, skins.main, low(k), high(k), sd, fl_w, dep, 0.036, 0.042, true, false);

            // Web stiffener / batten tie bands along tall verticals (`detail: true`).
            if is_through {
                for frac in [0.28, 0.52, 0.76] {
                    let y = CHORD_BOT_Y + truss_h * frac;
                    let c = v_add(s.deck(t, d), [0.0, y, 0.0]);
                    obox(out, t, skins.main, c, sd, [0.0, 1.0, 0.0], fw, fl_w * 0.44, 0.065, dep * 0.42, 0, true);
                }
            }
        }

        // 4. Diagonals: symmetric Pratt through truss (with slim center X counter-diagonals!),
        //    or alternating Warren-with-verticals for short pony trusses.
        let half_n = n / 2;
        for k in 1..(n - 1) {
            let mid = (ts[k] + ts[k + 1]) * 0.5;
            let sd = side_at(s, mid);
            if is_through {
                // Classic symmetric Pratt: diagonals slope down toward mid-span.
                let (p0, p1) = if k < half_n {
                    (high(k), low(k + 1))
                } else {
                    (low(k), high(k + 1))
                };
                // Outer bays carry heavier shear, so slightly beefier sections near the ends.
                let dist_end = k.min(n - 1 - k);
                let (fw_d, dep_d) = if dist_end <= 1 { (0.24, 0.26) } else { (0.20, 0.22) };
                i_beam(out, mid, skins.main, p0, p1, sd, fw_d, dep_d, 0.034, 0.038, true, false);

                // Iconic slim twin tension counter-diagonal eye-bars forming an X in the 2 center bays!
                if n >= 6 && (k == half_n - 1 || k == half_n) {
                    let (c0, c1) = if k < half_n {
                        (low(k), high(k + 1))
                    } else {
                        (high(k), low(k + 1))
                    };
                    // Offset slightly outside/inside the primary I-beam web to eliminate z-fighting!
                    for s_off in [-1.0, 1.0] {
                        let off = v_mul(sd, s_off * 0.135);
                        obar(out, mid, skins.main, v_add(c0, off), v_add(c1, off), sd, 0.034, 0.095, true, false);
                    }
                    // Central riveted X-intersection collar plate (`detail: true`).
                    let xc = v_mul(v_add(v_add(p0, p1), v_add(c0, c1)), 0.25);
                    let fw = fwd_at(s, mid);
                    for s_off in [-1.0, 1.0] {
                        let oc = v_add(xc, v_mul(sd, s_off * 0.145));
                        gusset_poly(
                            out,
                            mid,
                            skins.main,
                            oc,
                            fw,
                            [0.0, 1.0, 0.0],
                            sd,
                            &[[0.26, 0.0], [0.0, 0.28], [-0.26, 0.0], [0.0, -0.28]],
                            0.024,
                            true,
                        );
                    }
                }
            } else {
                // Warren-with-verticals pony truss.
                let (p0, p1) = if k % 2 == 1 { (high(k), low(k + 1)) } else { (low(k), high(k + 1)) };
                i_beam(out, mid, skins.main, p0, p1, sd, 0.18, 0.20, 0.030, 0.034, true, false);
            }
        }

        // 5. Polygonal riveted gusset plates + flange splice plates + raised rivet rows at EVERY joint!
        let g_out_off = chord_bot_w * 0.5 + 0.016;
        let g_top_off = chord_top_w * 0.5 + 0.016;
        for k in 0..=n {
            let t = ts[k];
            let sd = side_at(s, t);
            let fw = fwd_at(s, t);
            let is_end = k == 0 || k == n;
            let s_dir = if k == 0 { 1.0 } else if k == n { -1.0 } else { 0.0 };

            // --- Bottom node gusset plate ---
            let b_origin = low(k);
            let b_pts: Vec<[f64; 2]> = if is_end {
                // Large trapezoidal bearing gusset uniting end post, bottom chord, and bearing seat!
                let x_back = -s_dir * 0.42;
                let x_front = s_dir * 1.15;
                vec![
                    [x_back, -chord_bot_h * 0.62],
                    [x_front, -chord_bot_h * 0.62],
                    [x_front, 0.34],
                    [s_dir * 0.72, 0.92],
                    [s_dir * 0.08, 0.74],
                    [x_back, 0.18],
                ]
            } else {
                let gw = if is_through { 0.80 } else { 0.54 };
                let gh = if is_through { 0.78 } else { 0.52 };
                vec![
                    [-gw, -chord_bot_h * 0.52],
                    [gw, -chord_bot_h * 0.52],
                    [gw * 0.86, gh * 0.42],
                    [gw * 0.32, gh],
                    [-gw * 0.32, gh],
                    [-gw * 0.86, gh * 0.42],
                ]
            };
            for s_sgn in [-1.0, 1.0] {
                let off_n = v_mul(sd, s_sgn);
                let orig = v_add(b_origin, v_mul(off_n, g_out_off));
                gusset_poly(out, t, skins.main, orig, fw, [0.0, 1.0, 0.0], sd, &b_pts, 0.032, true);

                // Raised rivet strip rows along gusset base & shoulders (`detail: true`).
                let row_out = v_mul(off_n, 0.017);
                let base_y = -chord_bot_h * 0.30;
                let (x0, x1) = if is_end {
                    ((-s_dir * 0.30).min(s_dir * 0.98), (-s_dir * 0.30).max(s_dir * 0.98))
                } else if is_through {
                    (-0.62, 0.62)
                } else {
                    (-0.40, 0.40)
                };
                rivet_row(
                    out,
                    t,
                    skins.main,
                    v_add(v_add(orig, row_out), v_add(v_mul(fw, x0), [0.0, base_y, 0.0])),
                    v_add(v_add(orig, row_out), v_add(v_mul(fw, x1), [0.0, base_y, 0.0])),
                    off_n,
                    if is_end { 6 } else { 5 },
                    0.030,
                    0.018,
                );
                rivet_row(
                    out,
                    t,
                    skins.main,
                    v_add(v_add(orig, row_out), v_add(v_mul(fw, x0 * 0.72), [0.0, base_y + 0.36, 0.0])),
                    v_add(v_add(orig, row_out), v_add(v_mul(fw, x1 * 0.72), [0.0, base_y + 0.36, 0.0])),
                    off_n,
                    if is_end { 5 } else { 4 },
                    0.028,
                    0.018,
                );
            }

            // Bottom chord flange splice strip directly beneath each interior node (`detail: true`).
            if !is_end {
                let sc = v_add(b_origin, [0.0, -chord_bot_h * 0.5 - 0.015, 0.0]);
                obox(out, t, skins.main, sc, sd, [0.0, 1.0, 0.0], fw, chord_bot_w * 0.54, 0.018, 0.46, 0, true);
            }

            // --- Top node gusset plate & miter cap plate (`k = 1..n-1`) ---
            if !is_end {
                let is_hip = k == 1 || k == n - 1;
                let t_origin = high(k);
                let t_pts: Vec<[f64; 2]> = if is_hip {
                    let h_dir = if k == 1 { 1.0 } else { -1.0 };
                    let gw = if is_through { 0.96 } else { 0.62 };
                    let gh = if is_through { 0.98 } else { 0.58 };
                    vec![
                        [-h_dir * gw * 0.85, -gh * 0.78],
                        [-h_dir * 0.25, -gh],
                        [h_dir * gw * 0.82, -gh * 0.86],
                        [h_dir * gw * 0.96, chord_top_h * 0.46],
                        [-h_dir * gw * 0.55, chord_top_h * 0.46],
                    ]
                } else {
                    let gw = if is_through { 0.76 } else { 0.52 };
                    let gh = if is_through { 0.76 } else { 0.48 };
                    vec![
                        [-gw, chord_top_h * 0.46],
                        [gw, chord_top_h * 0.46],
                        [gw * 0.88, -gh * 0.45],
                        [gw * 0.30, -gh],
                        [-gw * 0.30, -gh],
                        [-gw * 0.88, -gh * 0.45],
                    ]
                };
                for s_sgn in [-1.0, 1.0] {
                    let off_n = v_mul(sd, s_sgn);
                    let orig = v_add(t_origin, v_mul(off_n, g_top_off));
                    gusset_poly(out, t, skins.main, orig, fw, [0.0, 1.0, 0.0], sd, &t_pts, 0.032, true);

                    let row_out = v_mul(off_n, 0.017);
                    let ry = chord_top_h * 0.20;
                    rivet_row(
                        out,
                        t,
                        skins.main,
                        v_add(v_add(orig, row_out), v_add(v_mul(fw, -0.52), [0.0, ry, 0.0])),
                        v_add(v_add(orig, row_out), v_add(v_mul(fw, 0.52), [0.0, ry, 0.0])),
                        off_n,
                        5,
                        0.030,
                        0.018,
                    );
                    rivet_row(
                        out,
                        t,
                        skins.main,
                        v_add(v_add(orig, row_out), v_add(v_mul(fw, -0.44), [0.0, ry - 0.38, 0.0])),
                        v_add(v_add(orig, row_out), v_add(v_mul(fw, 0.44), [0.0, ry - 0.38, 0.0])),
                        off_n,
                        4,
                        0.028,
                        0.018,
                    );
                    if is_through {
                        // Vertical rivet line along the post-to-gusset splice (`detail: true`).
                        rivet_row(
                            out,
                            t,
                            skins.main,
                            v_add(v_add(orig, row_out), [0.0, ry - 0.56, 0.0]),
                            v_add(v_add(orig, row_out), [0.0, ry - 0.84, 0.0]),
                            off_n,
                            3,
                            0.026,
                            0.018,
                        );
                    }
                }

                // Overhanging riveted top chord splice cap sealing joint seams cleanly (`detail: true`).
                let cap_len = if is_hip { 0.62 } else { 0.52 };
                let cap_c = v_add(t_origin, [0.0, chord_top_h * 0.5 + 0.022, 0.0]);
                obox(out, t, skins.main, cap_c, sd, [0.0, 1.0, 0.0], fw, chord_top_w * 0.5 + 0.045, 0.022, cap_len, 0, true);
                if is_hip {
                    // Beveled sloped hood plate sealing the outer hip bend corner between end post and top chord.
                    let h_dir = if k == 1 { -1.0 } else { 1.0 };
                    let p_in = v_add(t_origin, v_add(v_mul(fw, h_dir * 0.22), [0.0, chord_top_h * 0.5 + 0.015, 0.0]));
                    let p_out = v_add(t_origin, v_add(v_mul(fw, h_dir * 0.58), [0.0, chord_top_h * 0.5 - 0.26, 0.0]));
                    obar(out, t, skins.main, p_in, p_out, sd, chord_top_w + 0.09, 0.044, false, true);
                }
            }
        }

        // 6. Internal steel safety crash guardrail bolted inside the truss posts (`rail != "none"`).
        let show_guard = rail != "none";
        if show_guard {
            let guard_d = side * (truss_d - chord_bot_w * 0.5 - 0.10);
            for w in ts.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                let sd = side_at(s, mid);
                let fw = fwd_at(s, mid);
                for (gy, gh) in [(KERB + 0.52, 0.18), (KERB + 0.96, 0.08)] {
                    let g0 = v_add(s.deck(w[0], guard_d), [0.0, gy, 0.0]);
                    let g1 = v_add(s.deck(w[1], guard_d), [0.0, gy, 0.0]);
                    c_channel(out, mid, skins.main, g0, g1, v_mul(sd, side), 0.06, gh, 0.018, true, false);
                }
                // Intermediate guardrail stanchion post mid-bay + bolted baseplate (`detail: true`).
                let mid_base = v_add(s.deck(mid, guard_d), [0.0, KERB, 0.0]);
                let mid_top = v_add(s.deck(mid, guard_d), [0.0, KERB + 1.02, 0.0]);
                obar(out, mid, skins.main, mid_base, mid_top, sd, 0.07, 0.07, true, true);
                obox(out, mid, skins.hardware, v_add(mid_base, [0.0, 0.015, 0.0]), sd, [0.0, 1.0, 0.0], fw, 0.09, 0.015, 0.10, 1, true);
            }
            // Bracket standoff arms tying guardrail into every vertical node.
            for &t in ts.iter().skip(1).take(n.saturating_sub(1)) {
                let fw = fwd_at(s, t);
                for gy in [KERB + 0.52, KERB + 0.96] {
                    let p_in = v_add(s.deck(t, guard_d), [0.0, gy, 0.0]);
                    let p_tr = v_add(s.deck(t, d), [0.0, gy, 0.0]);
                    obar(out, t, skins.main, p_in, p_tr, fw, 0.06, 0.08, true, true);
                }
            }
        }

        // 7. Side safety collision hulls (prevents players/vehicles from falling off deck).
        for k in 0..n {
            let mid = (ts[k] + ts[k + 1]) * 0.5;
            let l = left(s.run.at(s.lay, mid).1);
            let o = |p: V, e: f64| v_add(p, [l[0] * e, 0.0, l[1] * e]);
            let y = |p: V, h: f64| v_add(p, [0.0, h, 0.0]);
            let p = v_add(s.deck(ts[k], d), [0.0, KERB, 0.0]);
            let q = v_add(s.deck(ts[k + 1], d), [0.0, KERB, 0.0]);
            let hw = chord_bot_w * 0.5;
            out.hull(
                mid,
                [
                    o(p, -hw),
                    o(q, -hw),
                    o(q, hw),
                    o(p, hw),
                    o(y(p, 1.25), -hw),
                    o(y(q, 1.25), -hw),
                    o(y(q, 1.25), hw),
                    o(y(p, 1.25), hw),
                ],
            );
        }
    }
}

/// Overhead lateral wind X-bracing, lattice portal frames with knee braces and clearance plaques,
/// and interior sway frames for through-truss spans. Always preserves >= 4.85 m clear headroom on
/// roads (>= 5.6 m on railways) above the roadway deck.
fn overhead_bracing(out: &mut Builder, s: &Site, ts: &[f64], truss_h: f64, skins: &Skins) {
    let n = ts.len() - 1;
    let truss_d = truss_offset(s.half);
    let min_clear = if s.has_rail { 5.6 } else { 4.85 };
    let y_top = CHORD_BOT_Y + truss_h;
    let y_portal_top = y_top - 0.10;
    let y_portal_bot = (y_portal_top - 0.80).max(min_clear);
    let knee_in = (truss_d * 0.24).clamp(0.68, 1.35);

    // 1. Sloped lattice portal frames at both ends of the span (aligned with inclined end posts!).
    for (k_hip, k_end) in [(1usize, 0usize), (n - 1, n)] {
        let t_hip = ts[k_hip];
        let t_end = ts[k_end];
        let end_dir = if k_end == 0 { -1.0 } else { 1.0 };
        let sd = side_at(s, t_hip);
        let fw = fwd_at(s, t_hip);

        // Interpolate `t` along the inclined end post at a given height above deck.
        let end_post_at = |d: f64, y_rel: f64| -> V {
            let f = ((y_rel - CHORD_BOT_Y) / truss_h).clamp(0.0, 1.0);
            let t = t_end + (t_hip - t_end) * f;
            v_add(s.deck(t, d), [0.0, y_rel, 0.0])
        };

        let p_tl = end_post_at(-truss_d, y_portal_top);
        let p_tr = end_post_at(truss_d, y_portal_top);
        let p_bl = end_post_at(-truss_d, y_portal_bot);
        let p_br = end_post_at(truss_d, y_portal_bot);

        // Upper and lower portal girder chords.
        i_beam(out, t_hip, skins.main, p_tl, p_tr, fw, 0.24, 0.22, 0.032, 0.036, true, false);
        i_beam(out, t_hip, skins.main, p_bl, p_br, fw, 0.24, 0.22, 0.032, 0.036, true, false);

        // Lattice Warren X-webbing filling the portal beam!
        let p_len = v_len(v_sub(p_tr, p_tl));
        let web_n = (p_len / 1.15).round().max(4.0) as usize;
        let lerp_v = |a: V, b: V, u: f64| v_add(a, v_mul(v_sub(b, a), u));
        for j in 0..web_n {
            let u0 = j as f64 / web_n as f64;
            let u1 = (j + 1) as f64 / web_n as f64;
            let (a0, a1) = (lerp_v(p_tl, p_tr, u0), lerp_v(p_tl, p_tr, u1));
            let (b0, b1) = (lerp_v(p_bl, p_br, u0), lerp_v(p_bl, p_br, u1));
            obar(out, t_hip, skins.main, a0, b1, fw, 0.14, 0.075, true, false);
            obar(out, t_hip, skins.main, b0, a1, fw, 0.14, 0.075, true, true);
        }

        // Angled knee braces + triangular corner gusset plates!
        let knee_drop = (knee_in * 1.15).min((y_portal_bot - (min_clear - 0.72)).max(0.55));
        let y_knee_low = y_portal_bot - knee_drop;
        for side in [1.0, -1.0] {
            let outer_top = end_post_at(side * truss_d, y_portal_bot);
            let inner_top = end_post_at(side * (truss_d - knee_in), y_portal_bot);
            let post_bot = end_post_at(side * truss_d, y_knee_low);
            i_beam(out, t_hip, skins.main, inner_top, post_bot, fw, 0.18, 0.18, 0.028, 0.032, true, false);

            // Solid corner gusset plate tucked between portal bottom chord and knee brace.
            let t_mid = (t_hip + t_end) * 0.5;
            let g_n = v_unit(v_sub(outer_top, inner_top));
            let g_up = v_unit(v_sub(outer_top, post_bot));
            let p_face = v_unit(v_cross(g_n, g_up));
            gusset_poly(
                out,
                t_mid,
                skins.main,
                outer_top,
                v_mul(g_n, -1.0),
                v_mul(g_up, -1.0),
                p_face,
                &[[0.0, 0.0], [knee_in * 0.72, 0.0], [0.0, knee_drop * 0.72]],
                0.034,
                true,
            );
        }

        // Centered riveted portal heritage nameplate plaque with corner bolts facing traffic (`detail: true`).
        let plaque_c = v_add(lerp_v(p_tl, p_br, 0.5), v_mul(fw, end_dir * 0.14));
        obox(out, t_hip, skins.hardware, plaque_c, sd, [0.0, 1.0, 0.0], fw, 0.88, 0.25, 0.024, 0, true);
        let inner_c = v_add(plaque_c, v_mul(fw, end_dir * 0.018));
        obox(out, t_hip, skins.main, inner_c, sd, [0.0, 1.0, 0.0], fw, 0.78, 0.18, 0.014, 0, true);
        for sx in [-1.0, 1.0] {
            for sy in [-1.0, 1.0] {
                let bp = v_add(inner_c, v_add(v_mul(sd, sx * 0.70), v_add([0.0, sy * 0.13, 0.0], v_mul(fw, end_dir * 0.016))));
                obox(out, t_hip, skins.hardware, bp, sd, [0.0, 1.0, 0.0], fw, 0.024, 0.024, 0.014, 0, true);
            }
        }

        // Thin overhead collision hull across the portal girder so tall cargo cannot clip through it.
        let l = left(s.run.at(s.lay, t_hip).1);
        let top_h = (y_portal_top + 0.14) - y_portal_bot;
        let hw = 0.22;
        let p_a = v_add(p_bl, [0.0, -0.05, 0.0]);
        let p_b = v_add(p_br, [0.0, -0.05, 0.0]);
        let f_off = |p: V, e: f64| v_add(p, [fw[0] * e, 0.0, fw[2] * e]);
        let _ = l;
        out.hull(
            t_hip,
            [
                f_off(p_a, -hw),
                f_off(p_b, -hw),
                f_off(p_b, hw),
                f_off(p_a, hw),
                f_off(v_add(p_a, [0.0, top_h, 0.0]), -hw),
                f_off(v_add(p_b, [0.0, top_h, 0.0]), -hw),
                f_off(v_add(p_b, [0.0, top_h, 0.0]), hw),
                f_off(v_add(p_a, [0.0, top_h, 0.0]), hw),
            ],
        );
    }

    // 2. Interior sway frames at every interior upper node `k = 2..n-2`.
    let has_sub_sway = truss_h >= 6.6;
    for &t in ts.iter().take(n - 1).skip(2) {
        let fw = fwd_at(s, t);
        let sd = side_at(s, t);
        let top_l = v_add(s.deck(t, -truss_d), [0.0, y_top - 0.08, 0.0]);
        let top_r = v_add(s.deck(t, truss_d), [0.0, y_top - 0.08, 0.0]);
        i_beam(out, t, skins.main, top_l, top_r, fw, 0.22, 0.22, 0.030, 0.034, true, false);

        let sway_drop = if has_sub_sway { 0.72 } else { 0.0 };
        let y_sway_bot = (y_top - 0.14 - sway_drop).max(min_clear);
        if has_sub_sway && y_top - 0.14 - y_sway_bot > 0.35 {
            let bl = v_add(s.deck(t, -truss_d), [0.0, y_sway_bot, 0.0]);
            let br = v_add(s.deck(t, truss_d), [0.0, y_sway_bot, 0.0]);
            i_beam(out, t, skins.main, bl, br, fw, 0.18, 0.16, 0.024, 0.028, true, true);
            let web_n = (2.0 * truss_d / 1.4).round().max(4.0) as usize;
            let lerp_v = |a: V, b: V, u: f64| v_add(a, v_mul(v_sub(b, a), u));
            for j in 0..web_n {
                let u0 = j as f64 / web_n as f64;
                let u1 = (j + 1) as f64 / web_n as f64;
                obar(out, t, skins.main, lerp_v(top_l, top_r, u0), lerp_v(bl, br, u1), fw, 0.10, 0.06, true, true);
                obar(out, t, skins.main, lerp_v(bl, br, u0), lerp_v(top_l, top_r, u1), fw, 0.10, 0.06, true, true);
            }
        }

        // Sway knee braces tying overhead strut down into vertical posts.
        let k_y = if has_sub_sway { y_sway_bot } else { y_top - 0.14 };
        let k_drop = (knee_in * 0.95).min((k_y - (min_clear - 0.72)).max(0.45));
        for side in [1.0, -1.0] {
            let p_in = v_add(s.deck(t, side * (truss_d - knee_in * 0.85)), [0.0, k_y, 0.0]);
            let p_post = v_add(s.deck(t, side * truss_d), [0.0, k_y - k_drop, 0.0]);
            obar(out, t, skins.main, p_in, p_post, fw, 0.14, 0.14, true, false);
            // Corner gusset at vertical/strut intersection (`detail: true`).
            let corner = v_add(s.deck(t, side * truss_d), [0.0, k_y, 0.0]);
            gusset_poly(
                out,
                t,
                skins.main,
                corner,
                v_mul(sd, -side),
                [0.0, -1.0, 0.0],
                fw,
                &[[0.0, 0.0], [0.44, 0.0], [0.0, 0.44]],
                0.028,
                true,
            );
        }
    }

    // 3. Upper horizontal wind lateral X-bracing in every top-chord bay `k = 1..n-2`.
    let y_wind = y_top - 0.06;
    for k in 1..(n - 1) {
        let mid = (ts[k] + ts[k + 1]) * 0.5;
        let sd = side_at(s, mid);
        let fw = fwd_at(s, mid);
        let a_l = v_add(s.deck(ts[k], -truss_d), [0.0, y_wind, 0.0]);
        let a_r = v_add(s.deck(ts[k], truss_d), [0.0, y_wind, 0.0]);
        let b_l = v_add(s.deck(ts[k + 1], -truss_d), [0.0, y_wind, 0.0]);
        let b_r = v_add(s.deck(ts[k + 1], truss_d), [0.0, y_wind, 0.0]);
        // Slight vertical stagger avoids z-fighting at intersection!
        obar(out, mid, skins.main, a_l, b_r, [0.0, 1.0, 0.0], 0.10, 0.13, true, false);
        obar(out, mid, skins.main, v_add(a_r, [0.0, -0.05, 0.0]), v_add(b_l, [0.0, -0.05, 0.0]), [0.0, 1.0, 0.0], 0.10, 0.13, true, false);

        // Central diamond intersection gusset plate (`detail: true`).
        let xc = v_add(v_mul(v_add(v_add(a_l, a_r), v_add(b_l, b_r)), 0.25), [0.0, -0.025, 0.0]);
        gusset_poly(
            out,
            mid,
            skins.main,
            xc,
            fw,
            sd,
            [0.0, 1.0, 0.0],
            &[[0.46, 0.0], [0.0, 0.42], [-0.46, 0.0], [0.0, -0.42]],
            0.028,
            true,
        );
    }
}

/// External triangular knee-brace outriggers for short pony-truss spans (< 16 m), transferring
/// top-chord lateral buckling load down to the extended floor cross-beam tips.
fn pony_outriggers(out: &mut Builder, s: &Site, ts: &[f64], truss_h: f64, f_depth: f64, skins: &Skins) {
    let n = ts.len() - 1;
    let truss_d = truss_offset(s.half);
    let beam_tip_d = s.half + 0.56;
    let y_mid_post = CHORD_BOT_Y + truss_h * 0.72;
    let y_beam_top = -s.kind.slab + 0.02;

    for &t in ts.iter().take(n).skip(1) {
        let fw = fwd_at(s, t);
        let sd = side_at(s, t);
        for side in [1.0, -1.0] {
            let p_post = v_add(s.deck(t, side * (truss_d + 0.12)), [0.0, y_mid_post, 0.0]);
            let p_tip = v_add(s.deck(t, side * beam_tip_d), [0.0, y_beam_top, 0.0]);
            obar(out, t, skins.main, p_post, p_tip, fw, 0.12, 0.14, false, false);

            // Corner web stiffener gusset plate tying outrigger cleanly to deck edge (`detail: true`).
            let orig = up(s.point(t, 0.0), s.deck(t, side * truss_d)[1]);
            let pts = [
                [side * truss_d, y_beam_top - 0.02],
                [side * (beam_tip_d - 0.04), y_beam_top - 0.02],
                [side * truss_d, y_beam_top + 0.62],
            ];
            gusset_poly(out, t, skins.main, orig, sd, [0.0, 1.0, 0.0], fw, &pts, 0.032, true);
            let _ = f_depth;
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

    fn bridge_over_river(span: f32, family: &str, len: f32, yaw_deg: f32, rise: f32, walk: f32) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(96, 96, 4.0, 40.0);
        let rad = (yaw_deg as f64).to_radians();
        let (dx, dz) = (rad.cos() as f32, rad.sin() as f32);
        let (cx, cz) = (192.0f32, 192.0f32);
        for j in 0..96 {
            for i in 0..96 {
                let x = i as f32 * 4.0 - cx;
                let z = j as f32 * 4.0 - cz;
                let along = x * dx + z * dz;
                let depth = (1.0 - (along / (len * 0.42)).powi(2)).max(0.0) * 11.0;
                h.set(i, j, 40.0 - depth);
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([cx - dx * len * 0.5, cz - dz * len * 0.5]);
        let b = n.add_node([cx + dx * len * 0.5, cz + dz * len * 0.5]);
        let e = n.connect(a, b, family).unwrap();
        let bset = Bridge { span, rise, walk, ..Bridge::new("truss") };
        n.set_built(e, Some(bset), None);
        (n, h)
    }

    #[test]
    fn through_truss_has_lods_headroom_and_reasonable_poly_budget() {
        let (n, h) = bridge_over_river(32.0, "asf2", 90.0, 0.0, 0.0, 0.0);
        let st = styles(None, &n);
        let lay = layout(&n, &st);
        let g = Ground::around(&n, &lay, &h);
        let pieces: Vec<_> = all(&n, &st, None, &g, "m").into_iter().filter(|p| p.height.is_some()).collect();
        assert!(!pieces.is_empty());

        let mut max_y = f64::MIN;
        let mut total_faces_lod1 = 0usize;
        let mut total_faces_lod4 = 0usize;
        for p in &pieces {
            let m = Model::read(&p.model.write()).unwrap();
            assert_eq!(m.property("class").as_deref(), Some("road"));
            let lod1 = m.lod(1.0).unwrap();
            let lod4 = m.lod(4.0).unwrap();
            assert!(lod1.faces.len() > lod4.faces.len(), "LOD 1.0 must carry extra detail beyond LOD 4.0");
            assert!(lod1.faces.len() < 15_000, "chunk face count too high: {}", lod1.faces.len());
            total_faces_lod1 += lod1.faces.len();
            total_faces_lod4 += lod4.faces.len();

            for q in &lod1.points {
                assert!(q.0.iter().all(|v| v.is_finite()) && q.1 == 0);
                max_y = max_y.max(q.0[1] as f64 + p.height.unwrap() as f64);
            }
            // Overhead clearance: roadway is at ~40.03; no GEOMETRY face inside central lane [y=40.5..44.8]
            let geom = m.lod(LOD_GEOMETRY).unwrap();
            assert!(!geom.selection("Component01").is_empty());
            for f in &geom.faces {
                let mid: [f64; 3] = (0..f.count as usize).fold([0.0; 3], |acc, i| {
                    let pt = geom.points[f.vertices[i].point as usize].0;
                    [acc[0] + pt[0] as f64, acc[1] + pt[1] as f64, acc[2] + pt[2] as f64]
                });
                let c = [
                    mid[0] / f.count as f64 + p.origin[0] as f64,
                    mid[1] / f.count as f64 + p.height.unwrap() as f64,
                    mid[2] / f.count as f64 + p.origin[1] as f64,
                ];
                // Central driving envelope around Z = 192 (|z - 192| < 2.5).
                if (c[2] - 192.0).abs() < 2.5 && c[1] > 40.5 && c[1] < 44.8 {
                    panic!("obstacle inside vehicle clearance envelope at {c:?}");
                }
            }
            let rw = m.lod(LOD_ROADWAY).unwrap();
            for f in &rw.faces {
                assert!(rw.normals[f.vertices[0].normal as usize][1] < -0.5);
            }
        }
        // Through truss rises ~6.1 m+ above the 40.03 deck.
        assert!(max_y > 46.0, "expected tall through truss, got max_y={max_y}");
        assert!(total_faces_lod1 > 1500 && total_faces_lod4 < total_faces_lod1, "lod1={total_faces_lod1} lod4={total_faces_lod4}");
    }

    #[test]
    fn diagonal_sloped_wide_pony_and_rail_trusses_are_valid() {
        let cases = [
            ("angled_37", 32.0f32, "asf2", 80.0f32, 37.0f32, 2.5f32, 0.0f32),
            ("wide_asf1_walk", 36.0, "asf1", 96.0, 0.0, 0.0, 1.5),
            ("narrow_mud", 24.0, "mud", 70.0, 90.0, 0.0, 0.0),
            ("pony_short", 12.0, "asf3", 60.0, 15.0, 0.0, 0.0),
            ("railway", 32.0, "Rail_Track", 88.0, 0.0, 0.0, 0.0),
        ];
        for (name, span, family, len, yaw, rise, walk) in cases {
            let (n, h) = bridge_over_river(span, family, len, yaw, rise, walk);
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
            if name == "pony_short" {
                let max_y = pieces
                    .iter()
                    .flat_map(|p| {
                        let m = Model::read(&p.model.write()).unwrap();
                        let h0 = p.height.unwrap() as f64;
                        m.lod(1.0).unwrap().points.iter().map(|q| q.0[1] as f64 + h0).collect::<Vec<_>>()
                    })
                    .fold(f64::MIN, f64::max);
                assert!(max_y < 44.0, "short span should stay a low pony truss, got {max_y}");
            }
        }
    }

    #[test]
    fn truss_detail_textures_exist_on_work_drive() {
        let root = std::path::Path::new("P:/dz/structures/rail/bridges/data");
        if !root.is_dir() {
            return;
        }
        for name in [
            "rails_bridge_tread_co.paa",
            "rails_bridge_tread_nohq.paa",
            "rails_bridge_dt.paa",
            "rails_bridge_tread_smdi.paa",
        ] {
            assert!(root.join(name).is_file(), "missing {name}");
        }
    }
}
