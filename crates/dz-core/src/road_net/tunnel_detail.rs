//! Detailed architectural builders for generated road and railway tunnels: retaining cutting walls
//! with weathered base plinths, overhanging coping caps, counterfort buttress pilasters, weep-hole
//! drain pipes and top safety guardrails; kind-specific portals (voussoir stone arch ring and
//! keystone for `vault`, concrete rain visor collar for `round`, overhanging canopy brow for
//! `box`, plus flared wing walls, buttress pilasters, vent louvers, date tablets, hazard bollards
//! and top guardrails); and interior tunnel infrastructure (contrasting structural ribs with plinth
//! corbels, dark dado bands, kerb drain grates, safety grab rails, cable trays, fire-main pipes,
//! delineator reflectors, emergency SOS/fire cabinets, conduit-linked ceiling lamps and suspended
//! ventilation jet fans).

use super::structure::{
    cylinder, material, obar, obox, steps, up, v_add, v_cross, v_dot, v_mul, v_sub, v_unit,
    Builder, Material, Skin, KERB, V,
};
use super::tunnel::{grown, Site, Tunnel, LINING, PORTAL};
use super::{cross, left, sub, P};

/// Shared materials for tunnel walls, portals, cuttings, and interior infrastructure.
pub(crate) struct Skins {
    pub(crate) lining: Skin,
    pub(crate) face: Skin,
    pub(crate) trim: Skin,
    pub(crate) trim_int: Skin,
    pub(crate) dark_base: Skin,
    pub(crate) dark_int: Skin,
    pub(crate) steel: Skin,
    pub(crate) steel_int: Skin,
    pub(crate) rust: Skin,
    pub(crate) rust_int: Skin,
    pub(crate) hazard: Skin,
    pub(crate) hazard_int: Skin,
    pub(crate) emergency: Skin,
    pub(crate) dark_void: Skin,
    pub(crate) lamp: Skin,
}

impl Skins {
    pub(crate) fn new(out: &mut Builder, stuff: &'static Material, portal_mat: &'static Material) -> Self {
        let masonry = matches!(portal_mat.id, "stone" | "stone_rough" | "brick");
        let lining_masonry = matches!(stuff.id, "stone" | "stone_rough" | "brick");
        let trim_mat = if masonry || portal_mat.id == "concrete" {
            material("limestone", "")
        } else if super::structure::penetration(portal_mat) == "iron" {
            material("steel_bridge", "")
        } else {
            material("concrete", "")
        };
        let trim_int_mat = if lining_masonry || stuff.id == "concrete" {
            material("limestone", "")
        } else if super::structure::penetration(stuff) == "iron" {
            material("steel_bridge", "")
        } else {
            material("concrete", "")
        };
        let dark_base_mat = if masonry {
            material("stone_rough", "")
        } else {
            material("concrete_old", "")
        };
        let dark_int_mat = if lining_masonry {
            material("stone_rough", "")
        } else {
            material("concrete_old", "")
        };

        let lining = out.skin_interior(stuff);
        let face = out.skin(portal_mat);
        let trim = out.skin(trim_mat);
        let trim_int = out.skin_interior(trim_int_mat);
        let dark_base = out.skin(dark_base_mat);
        let dark_int = out.skin_interior(dark_int_mat);
        let rust = out.skin(material("steel_rust", ""));
        let rust_int = out.skin_interior(material("steel_rust", ""));
        let emergency = out.skin_interior(material("steel_red", ""));

        let steel = out.skin_files(
            "tun_steel",
            "dz\\structures\\data\\metal\\metal_grey_rusty_co.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_dtsmdi.paa",
            2.2,
            [0.55; 3],
            58,
            (1.15, 0.22),
            false,
        );
        let steel_int = out.skin_files(
            "tun_steel",
            "dz\\structures\\data\\metal\\metal_grey_rusty_co.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_nohq.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_dtsmdi.paa",
            2.2,
            [0.55; 3],
            58,
            (1.15, 0.22),
            true,
        );
        let hazard = out.skin_files(
            "tun_hazard",
            "dz\\structures\\data\\metal\\metal03_yellow_co.paa",
            "",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "",
            1.5,
            [0.32; 3],
            42,
            (0.95, 0.28),
            false,
        );
        let hazard_int = out.skin_files(
            "tun_hazard",
            "dz\\structures\\data\\metal\\metal03_yellow_co.paa",
            "",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
            "",
            1.5,
            [0.32; 3],
            42,
            (0.95, 0.28),
            true,
        );
        let dark_void = out.add_skin(
            "#(argb,8,8,3)color(0.05,0.05,0.06,1,CO)",
            &format!("{}\\s_tun_void.rvmat", out.folder),
            1.0,
            Some(super::structure::super_material_spec(
                "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)",
                "#(argb,8,8,3)color(1,0,0,1,SMDI)",
                "#(argb,8,8,3)color(1,0.3,0.2,1,AS)",
                [0.02; 3],
                20,
                [0.0; 3],
            )),
        );
        let lamp = out.glow_interior();

        Self {
            lining,
            face,
            trim,
            trim_int,
            dark_base,
            dark_int,
            steel,
            steel_int,
            rust,
            rust_int,
            hazard,
            hazard_int,
            emergency,
            dark_void,
            lamp,
        }
    }
}

/// Samples the lateral position and inward-pointing 2D unit normal on `inner` at height `y` for
/// `side` (`+1.0` = left / `+x`, `-1.0` = right / `-x`).
pub(crate) fn wall_sample(inner: &[P], side: f64, y: f64) -> Option<(f64, P)> {
    for w in inner.windows(2) {
        let (a, b) = (w[0], w[1]);
        let going_up = side > 0.0 && b[1] > a[1] + 1e-6;
        let going_down = side < 0.0 && b[1] < a[1] - 1e-6;
        if !(going_up || going_down) {
            continue;
        }
        let lo = a[1].min(b[1]);
        let hi = a[1].max(b[1]);
        if y < lo - 1e-4 || y > hi + 1e-4 {
            continue;
        }
        let f = ((y - a[1]) / (b[1] - a[1])).clamp(0.0, 1.0);
        let x = a[0] + (b[0] - a[0]) * f;
        if side * x < 0.0 {
            continue;
        }
        let d = sub(b, a);
        let l = d[0].hypot(d[1]).max(1e-6);
        let in_n = [-d[1] / l, d[0] / l];
        return Some((x, in_n));
    }
    None
}

/// Maps a 2D normal `[nx_left, ny_up]` in tunnel section space into a 3D world vector at `t`.
fn section_normal(s: &Site, t: f64, n2: P) -> V {
    let sd = s.side_at(t);
    v_unit([sd[0] * n2[0], n2[1], sd[2] * n2[0]])
}

/// Retaining cutting walls with base plinths, overhanging dressed coping caps, counterfort
/// buttress pilasters, steel weep-hole drain pipes, end piers, and top safety guardrails.
pub(super) fn cutting(out: &mut Builder, s: &Site, skins: &Skins, from: f64, to: f64) {
    let ts = steps(from, to, 1.0);
    if ts.len() < 2 {
        return;
    }
    for side in [1.0, -1.0] {
        let tops: Vec<f64> = ts.iter().map(|&t| s.wall(t, side)).collect();
        let foot: Vec<f64> = ts.iter().map(|&t| s.run.floor(s.lay, s.ground, t, side * s.half)).collect();
        let at = |k: usize, o: f64, y: f64| up(s.run.beside(s.lay, ts[k], side * (s.half + o)), y);

        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let l = left(s.run.at(s.lay, mid).1);
            let inwards = [-side * l[0], 0.0, -side * l[1]];
            let wall = |o: f64, y0: [f64; 2], y1: [f64; 2]| {
                (
                    [at(k - 1, o, y0[0]), at(k, o, y0[1]), at(k, o, y1[1]), at(k - 1, o, y1[0])],
                    [[ts[k - 1], -y0[0]], [ts[k], -y0[1]], [ts[k], -y1[1]], [ts[k - 1], -y1[0]]],
                )
            };
            let (t_y, f_y) = ([tops[k - 1], tops[k]], [foot[k - 1], foot[k]]);
            let lip = t_y.map(|y| y - 0.22);

            // Main retaining wall inner face.
            let (q, uv) = wall(0.0, f_y, t_y);
            out.face(mid, skins.face, &q, &uv, inwards, false);

            // Weathered splash/plinth base strip along the bottom of tall cutting walls.
            let tall = (t_y[0] - f_y[0]).min(t_y[1] - f_y[1]);
            if tall > KERB + 0.45 {
                let p_top = [f_y[0] + KERB + 0.36, f_y[1] + KERB + 0.36];
                let (pq, puv) = wall(-0.05, f_y, p_top);
                out.face(mid, skins.dark_base, &pq, &puv, inwards, true);
                let top_lip = [pq[3], pq[2], at(k, 0.0, p_top[1]), at(k - 1, 0.0, p_top[0])];
                out.face(mid, skins.dark_base, &top_lip, &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.05], [ts[k - 1], 0.05]], [0.0, 1.0, 0.0], true);
            }

            // Dressed coping cap overhanging both sides with underside drip reveal.
            let o_in = [k - 1, k].map(|idx| -0.09 * ((tops[idx] - foot[idx] - KERB - 0.20) / 0.45).clamp(0.0, 1.0));
            let o_out = [k - 1, k].map(|idx| LINING + 0.06 * ((tops[idx] - foot[idx] - KERB - 0.20) / 0.45).clamp(0.0, 1.0));
            if o_in[0].min(o_in[1]) < -0.01 {
                let q = [at(k - 1, o_in[0], lip[0]), at(k, o_in[1], lip[1]), at(k, o_in[1], t_y[1]), at(k - 1, o_in[0], t_y[0])];
                out.face(mid, skins.trim, &q, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], inwards, false);
                out.face(mid, skins.trim, &[q[0], q[1], at(k, 0.0, lip[1]), at(k - 1, 0.0, lip[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.09], [ts[k - 1], 0.09]], [0.0, -1.0, 0.0], true);
                let qb = [at(k - 1, o_out[0], lip[0]), at(k, o_out[1], lip[1]), at(k, o_out[1], t_y[1]), at(k - 1, o_out[0], t_y[0])];
                out.face(mid, skins.trim, &qb, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], v_mul(inwards, -1.0), true);
            }
            out.face(mid, skins.trim, &[at(k - 1, o_in[0], t_y[0]), at(k, o_in[1], t_y[1]), at(k, o_out[1], t_y[1]), at(k - 1, o_out[0], t_y[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], LINING + 0.15], [ts[k - 1], LINING + 0.15]], [0.0, 1.0, 0.0], false);

            // Outer back face into the hillside.
            let low = |idx: usize| s.ground.height(s.run.beside(s.lay, ts[idx], side * (s.half + LINING))).min(tops[idx]) - 0.35;
            let (q, uv) = wall(LINING, [low(k - 1), low(k)], t_y);
            out.face(mid, skins.face, &q, &uv, v_mul(inwards, -1.0), false);
        }

        // Open cutting end pilaster piers with dressed coping caps.
        for (k, dir) in [(0, -1.0), (ts.len() - 1, 1.0)] {
            if ts[k] < 0.01 || ts[k] > s.run.length - 0.01 {
                let y = foot[k] - 0.5;
                let fw = s.heading(ts[k]);
                let sd = s.side_at(ts[k]);
                let h = v_mul(fw, dir);
                out.face(ts[k], skins.face, &[at(k, 0.0, y), at(k, LINING, y), at(k, LINING, tops[k]), at(k, 0.0, tops[k])], &[[0.0, -y], [LINING, -y], [LINING, -tops[k]], [0.0, -tops[k]]], h, false);
                if tops[k] - foot[k] > KERB + 0.45 {
                    let pc = up(s.run.beside(s.lay, ts[k], side * (s.half + LINING * 0.42)), (foot[k] + tops[k]) * 0.5);
                    obox(out, ts[k], skins.face, pc, fw, [0.0, 1.0, 0.0], sd, 0.28, (tops[k] - foot[k]) * 0.5, LINING * 0.62, 1 << 2, false);
                    let cc = up(s.run.beside(s.lay, ts[k], side * (s.half + LINING * 0.42)), tops[k] + 0.08);
                    obox(out, ts[k], skins.trim, cc, fw, [0.0, 1.0, 0.0], sd, 0.34, 0.10, LINING * 0.72, 0, true);
                }
            }
        }

        // Counterfort buttress pilasters every ~5.5 m and steel weep-hole drain pipes every ~4.0 m.
        if to - from > 4.0 {
            let pil_ts = steps(from + 2.5, to - 1.5, 5.5);
            for pt in pil_ts {
                if pt <= from + 1.0 || pt >= to - 1.0 {
                    continue;
                }
                let y_top = s.wall(pt, side);
                let y_bot = s.run.floor(s.lay, s.ground, pt, side * s.half);
                if y_top - y_bot < KERB + 0.9 {
                    continue;
                }
                let fw = s.heading(pt);
                let sd = s.side_at(pt);
                let inner_mask = (1 << 2) | if side > 0.0 { 1 << 5 } else { 1 << 4 };
                let pc = up(s.run.beside(s.lay, pt, side * (s.half - 0.08)), (y_bot + y_top - 0.20) * 0.5);
                obox(out, pt, skins.face, pc, fw, [0.0, 1.0, 0.0], sd, 0.26, (y_top - 0.20 - y_bot) * 0.5, 0.12, inner_mask, false);
                let cc = up(s.run.beside(s.lay, pt, side * (s.half - 0.09)), y_top - 0.10);
                obox(out, pt, skins.trim, cc, fw, [0.0, 1.0, 0.0], sd, 0.32, 0.11, 0.16, inner_mask & !(1 << 2), true);
            }

            let weep_ts = steps(from + 1.5, to - 1.5, 4.0);
            for wt in weep_ts {
                let y_top = s.wall(wt, side);
                let y_bot = s.run.floor(s.lay, s.ground, wt, side * s.half);
                if y_top - y_bot < 1.35 {
                    continue;
                }
                let y_w = y_bot + KERB + 0.48;
                let a = up(s.run.beside(s.lay, wt, side * (s.half + 0.04)), y_w);
                let b = up(s.run.beside(s.lay, wt, side * (s.half - 0.18)), y_w - 0.02);
                cylinder(out, wt, skins.rust, a, b, 0.055, 6, false, true);
                let col_b = up(s.run.beside(s.lay, wt, side * (s.half - 0.03)), y_w);
                cylinder(out, wt, skins.rust, a, col_b, 0.085, 6, false, true);
            }
        }

        // Top steel safety guardrail along deep retaining walls.
        guardrail_strip(
            out,
            skins.steel,
            from,
            to,
            |t| {
                let y_top = s.wall(t, side);
                let y_bot = s.run.floor(s.lay, s.ground, t, side * s.half);
                (y_top - y_bot >= 1.55).then(|| up(s.run.beside(s.lay, t, side * (s.half + LINING * 0.65)), y_top))
            },
        );

        // Collision hulls.
        for a in (0..ts.len() - 1).step_by(2) {
            let b = (a + 2).min(ts.len() - 1);
            if tops[a].max(tops[b]) > foot[a].max(foot[b]) + KERB + 0.1 {
                let y = foot[a].min(foot[b]) - 0.5;
                out.hull((ts[a] + ts[b]) * 0.5, [at(a, 0.0, y), at(b, 0.0, y), at(b, LINING, y), at(a, LINING, y), at(a, 0.0, tops[a]), at(b, 0.0, tops[b]), at(b, LINING, tops[b]), at(a, LINING, tops[a])]);
            }
        }
    }
}

/// Emits a weathered steel pedestrian guardrail along a curve/range wherever `sample(t)` returns
/// the base anchor point on the coping top.
pub(crate) fn guardrail_strip(out: &mut Builder, skin: Skin, from: f64, to: f64, sample: impl Fn(f64) -> Option<V>) {
    if to - from < 1.0 {
        return;
    }
    let ts = steps(from, to, 2.4);
    for w in ts.windows(2) {
        let (Some(p0), Some(p1)) = (sample(w[0]), sample(w[1])) else { continue };
        let mid = (w[0] + w[1]) * 0.5;
        out.beam(mid, skin, v_add(p0, [0.0, 0.96, 0.0]), v_add(p1, [0.0, 0.96, 0.0]), 0.06, 0.05, true);
        out.beam(mid, skin, v_add(p0, [0.0, 0.50, 0.0]), v_add(p1, [0.0, 0.50, 0.0]), 0.045, 0.035, true);
    }
    for &t in &ts {
        if let Some(p) = sample(t) {
            out.beam(t, skin, p, v_add(p, [0.0, 1.00, 0.0]), 0.065, 0.065, true);
        }
    }
}

/// Portal headwall, kind-specific arch/collar/canopy brow, pilasters, coping, wing walls,
/// weep pipes, tie-rod plates, clearance bollards, ventilation louvers, and top guardrails.
pub(super) fn portal(out: &mut Builder, s: &Site, t: &Tunnel, skins: &Skins, at: f64, dir: f64) {
    let wide = s.half + LINING;
    let top = s.top();
    let dug = at > 0.01 && at < s.run.length - 0.01;
    let behind = |d: f64| s.ground.height(s.run.beside(s.lay, at - dir * PORTAL, d)) - s.run.level(at);
    let (l, r) = (behind(wide), behind(-wide));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let over = (-4..=4).map(|i| wide * i as f64 * 0.25).map(|d| behind(d) - line(d)).fold(0.0, f64::max) + 0.35;
    let (l, r) = ((l + over).max(top + 0.5), (r + over).max(top + 0.5));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let foot = (s.low(at).min(s.low(at - dir * PORTAL)) - s.run.level(at) - 1.0).min(-0.8);

    let outline: Vec<P> = match t.portal.as_str() {
        kind if dug => {
            let step_pts: &[(f64, f64)] = match kind {
                "frame" => &[(0.0, 0.0)],
                "stepped" => &[(1.8, 0.0), (0.2, 0.0), (0.2, 0.6), (-wide * 0.45, 0.6), (-wide * 0.45, 1.2)],
                _ => &[(1.8, 0.0)],
            };
            let side_iter = |k: f64| step_pts.iter().map(move |(o, y)| [k * (wide + o), line(k * (wide + o)) + y]);
            let mut o = vec![[wide + step_pts[0].0, foot]];
            o.extend(side_iter(1.0));
            o.extend(side_iter(-1.0).collect::<Vec<_>>().into_iter().rev());
            o.push([-wide - step_pts[0].0, foot]);
            o
        }
        "frame" => {
            let mut o = grown(&s.inner, LINING + 0.28);
            let n = o.len();
            o[0][1] = foot;
            o[n - 1][1] = foot;
            o
        }
        "stepped" => {
            let (w, h) = (wide + 2.8, top + 0.95);
            let side = [[w, foot], [w, h * 0.42], [w - 1.35, h * 0.42], [w - 1.35, h * 0.74], [w - 2.7, h * 0.74], [w - 2.7, h]];
            side.into_iter().chain(side.into_iter().rev().map(|p| [-p[0], p[1]])).collect()
        }
        _ => {
            let (w, h) = (wide + 2.0, top + 1.05);
            vec![[w, foot], [w, h], [-w, h], [-w, foot]]
        }
    };

    let fw = s.heading(at);
    let sd = s.side_at(at);
    let outwards = v_mul(fw, dir);
    let place = |q: P, depth: f64| v_sub(s.point(at, q), v_mul(outwards, depth));
    let crown_y = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let wall_max_x = outline.iter().map(|p| p[0].abs()).fold(0.0, f64::max);
    let p_high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);

    // 1. Triangulated headwall front and back faces.
    let mut poly = outline.clone();
    let n = s.inner.len();
    poly.push([s.inner[n - 1][0], foot]);
    poly.extend(s.inner[1..n - 1].iter().rev());
    poly.push([s.inner[0][0], foot]);
    let area: f64 = (0..poly.len()).map(|k| cross(poly[k], poly[(k + 1) % poly.len()])).sum();
    if area < 0.0 {
        poly.reverse();
    }
    for tri in super::triangulate(&poly) {
        let q = tri.map(|i| poly[i as usize]);
        let uv = q.map(|p| [p[0], -p[1]]);
        out.face(at, skins.face, &q.map(|p| place(p, 0.0)), &uv, outwards, false);
        out.face(at, skins.face, &q.map(|p| place(p, PORTAL)), &uv, v_mul(outwards, -1.0), false);
    }

    // 2. Perimeter side faces + contrasting dressed coping slabs crowning horizontal steps.
    for w in outline.windows(2) {
        let q = [place(w[0], 0.0), place(w[1], 0.0), place(w[1], PORTAL), place(w[0], PORTAL)];
        let long = super::len(sub(w[1], w[0]));
        let n2 = [w[1][1] - w[0][1], w[0][0] - w[1][0]];
        let l2 = left(s.run.at(s.lay, at).1);
        out.face(at, skins.face, &q, &[[0.0, 0.0], [long, 0.0], [long, PORTAL], [0.0, PORTAL]], [l2[0] * n2[0], n2[1], l2[1] * n2[0]], false);
        if (dug || t.portal != "frame") && (w[0][0] - w[1][0]).abs() > 0.45 {
            let out_by = 0.14 * (w[0][0] - w[1][0]).signum();
            let (a, b) = ([w[0][0] + out_by, w[0][1]], [w[1][0] - out_by, w[1][1]]);
            let c = |p: P, depth: f64, o: f64| place([p[0], p[1] + o], depth);
            let (f, r) = (-0.16, PORTAL + 0.14);
            let cap = [c(a, f, -0.02), c(b, f, -0.02), c(b, r, -0.02), c(a, r, -0.02), c(a, f, 0.24), c(b, f, 0.24), c(b, r, 0.24), c(a, r, 0.24)];
            out.solid(at, skins.trim, &cap, 0, false);

            // Top safety guardrail on flat headwall sections above the opening (including stepped shoulders).
            if (w[0][0] - w[1][0]).abs() > 1.1 && w[0][1].min(w[1][1]) > 2.5 {
                let d0 = w[0][0].min(w[1][0]) + 0.22;
                let d1 = w[0][0].max(w[1][0]) - 0.22;
                if d1 - d0 > 0.7 {
                    let y_of = |d: f64| {
                        let f = ((d - w[0][0]) / (w[1][0] - w[0][0])).clamp(0.0, 1.0);
                        w[0][1] + (w[1][1] - w[0][1]) * f + 0.24
                    };
                    let segs = steps(d0, d1, 2.2);
                    for sw in segs.windows(2) {
                        let a0 = place([sw[0], y_of(sw[0])], 0.08);
                        let a1 = place([sw[1], y_of(sw[1])], 0.08);
                        out.beam(at, skins.steel, v_add(a0, [0.0, 0.96, 0.0]), v_add(a1, [0.0, 0.96, 0.0]), 0.06, 0.05, true);
                        out.beam(at, skins.steel, v_add(a0, [0.0, 0.50, 0.0]), v_add(a1, [0.0, 0.50, 0.0]), 0.045, 0.035, true);
                    }
                    for &d in &segs {
                        let p = place([d, y_of(d)], 0.08);
                        out.beam(at, skins.steel, p, v_add(p, [0.0, 1.00, 0.0]), 0.065, 0.065, true);
                    }
                }
            }
        }
    }

    // 3. Kind-specific opening ring, keystone / visor brow hood, and frame details.
    portal_opening_trim(out, s, t, skins, at, dir, foot, crown_y, &place, outwards, fw, sd);

    // 4. Lower weathered base plinths + flanking buttress pilasters + weep holes + wing walls.
    if t.portal != "frame" {
        let side_high = if t.portal == "stepped" { p_high * 0.74 } else { p_high };
        let plinth_h = 0.85;
        for side in [-1.0, 1.0] {
            let x_in = s.half + 0.35;
            let x_out = (wall_max_x + 0.08).max(x_in + 0.4);
            let p_c = place([side * (x_in + x_out) * 0.5, (foot + plinth_h) * 0.5], -0.05);
            obox(out, at, skins.dark_base, p_c, sd, [0.0, 1.0, 0.0], outwards, (x_out - x_in) * 0.5, (plinth_h - foot) * 0.5, 0.07, 1 << 2, true);

            // Heavy flanking buttress pilasters framing the portal opening.
            let px0 = s.half + LINING + 0.25;
            let px1 = (px0 + 0.72).min(wall_max_x - 0.12);
            if px1 - px0 > 0.30 {
                let pc_x = side * (px0 + px1) * 0.5;
                let phw = (px1 - px0) * 0.5;
                let pil_top = side_high;
                let pc = place([pc_x, (foot + pil_top) * 0.5], -0.14);
                obox(out, at, skins.face, pc, sd, [0.0, 1.0, 0.0], outwards, phw, (pil_top - foot) * 0.5, 0.18, 1 << 2, false);
                let pb = place([pc_x, (foot + plinth_h + 0.12) * 0.5], -0.17);
                obox(out, at, skins.dark_base, pb, sd, [0.0, 1.0, 0.0], outwards, phw + 0.06, (plinth_h + 0.12 - foot) * 0.5, 0.21, 1 << 2, true);
                let pcap = place([pc_x, pil_top + 0.12], -0.19);
                obox(out, at, skins.trim, pcap, sd, [0.0, 1.0, 0.0], outwards, phw + 0.10, 0.14, 0.24, 0, false);

                // Weep-hole drain pipes + masonry tie-rod anchor plates on headwall cheeks.
                for wy in [1.05, 2.25] {
                    if wy < side_high - 1.2 {
                        let wx = side * (px1 + 0.45);
                        if wx.abs() < wall_max_x - 0.35 {
                            let wa = place([wx, wy], 0.05);
                            let wb = place([wx, wy - 0.02], -0.20);
                            cylinder(out, at, skins.rust, wa, wb, 0.055, 6, false, true);
                            cylinder(out, at, skins.rust, wa, place([wx, wy], -0.04), 0.085, 6, false, true);
                        }
                    }
                }
                if t.kind == "vault" && side_high > crown_y * 0.85 {
                    let tx = side * (s.half + LINING + 0.95);
                    if tx.abs() < wall_max_x - 0.30 {
                        let tc = place([tx, crown_y - 0.35], -0.025);
                        obox(out, at, skins.rust, tc, sd, [0.0, 1.0, 0.0], outwards, 0.14, 0.14, 0.025, 0, true);
                        obox(out, at, skins.rust, place([tx, crown_y - 0.35], -0.055), sd, [0.0, 1.0, 0.0], outwards, 0.045, 0.045, 0.025, 0, true);
                    }
                }
            }

            // Flared sloped retaining wing walls sweeping out into the hillside when not inside a cutting.
            if !dug {
                let wing_len = (side_high - 0.6).clamp(2.8, 5.6);
                let flare_dir = v_unit(v_add(v_mul(outwards, 0.80), v_mul(sd, side * 0.60)));
                let w_start = place([side * (wall_max_x - 0.25), 0.0], PORTAL * 0.5);
                let w_end = v_add(w_start, v_mul(flare_dir, wing_len));
                let w_n = v_unit(v_cross([0.0, 1.0, 0.0], flare_dir));
                let w_out = if v_dot(w_n, v_mul(sd, side)) < 0.0 { v_mul(w_n, -1.0) } else { w_n };
                let thick = 0.52;
                let top0 = side_high * 0.82;
                let end_g = s.ground.height([w_end[0], w_end[2]]) - s.run.level(at);
                let top1 = (end_g + 0.45).min(top0 - 1.2).max(0.6);
                let bot0 = foot;
                let bot1 = (end_g - 1.2).min(top1 - 0.8);
                let lvl = s.run.level(at);
                let p0i = [w_start[0], lvl + bot0, w_start[2]];
                let p1i = [w_end[0], lvl + bot1, w_end[2]];
                let q0i = [w_start[0], lvl + top0, w_start[2]];
                let q1i = [w_end[0], lvl + top1, w_end[2]];
                let wing = [p0i, p1i, v_add(p1i, v_mul(w_out, thick)), v_add(p0i, v_mul(w_out, thick)), q0i, q1i, v_add(q1i, v_mul(w_out, thick)), v_add(q0i, v_mul(w_out, thick))];
                out.solid(at, skins.face, &wing, 1, false);
                out.hull(at, wing);
                let co = v_mul(w_out, 0.08);
                let c0i = v_sub(q0i, co);
                let c1i = v_sub(q1i, co);
                let ch = [0.0, 0.16, 0.0];
                let cap = [c0i, c1i, v_add(q1i, v_add(v_mul(w_out, thick), co)), v_add(q0i, v_add(v_mul(w_out, thick), co)), v_add(c0i, ch), v_add(c1i, ch), v_add(v_add(q1i, v_add(v_mul(w_out, thick), co)), ch), v_add(v_add(q0i, v_add(v_mul(w_out, thick), co)), ch)];
                out.solid(at, skins.trim, &cap, 1, true);
            }
        }

        // Portal fascia detail above opening: stone date plaque on `vault`, vent louver on `box`/`round`.
        let head_space = p_high - (crown_y + 0.65);
        if head_space >= 0.45 {
            let cy = crown_y + 0.65 + (head_space * 0.45).min(0.65);
            if t.kind == "vault" {
                let pc = place([0.0, cy], -0.05);
                obox(out, at, skins.trim, pc, sd, [0.0, 1.0, 0.0], outwards, 1.05, 0.28, 0.05, 0, true);
                obox(out, at, skins.dark_base, place([0.0, cy], -0.075), sd, [0.0, 1.0, 0.0], outwards, 0.88, 0.18, 0.025, 0, true);
            } else {
                let fw_h = (head_space * 0.36).clamp(0.24, 0.42);
                let fw_w = (s.half * 0.42).clamp(1.2, 2.2);
                let vc = place([0.0, cy + 0.08], -0.03);
                obox(out, at, skins.dark_void, vc, sd, [0.0, 1.0, 0.0], outwards, fw_w, fw_h, 0.03, 0, true);
                // Frame surround.
                for sy in [-1.0, 1.0] {
                    obox(out, at, skins.steel, place([0.0, cy + 0.08 + sy * fw_h], -0.07), sd, [0.0, 1.0, 0.0], outwards, fw_w + 0.08, 0.045, 0.06, 0, true);
                }
                for sx in [-1.0, 1.0] {
                    obox(out, at, skins.steel, place([sx * fw_w, cy + 0.08], -0.07), sd, [0.0, 1.0, 0.0], outwards, 0.055, fw_h + 0.04, 0.06, 0, true);
                }
                // Horizontal louver slats.
                let slat_n = ((fw_h * 2.0) / 0.12).floor().max(2.0) as usize;
                for i in 1..slat_n {
                    let sy = cy + 0.08 - fw_h + fw_h * 2.0 * i as f64 / slat_n as f64;
                    obox(out, at, skins.steel, place([0.0, sy], -0.055), sd, [0.0, 1.0, 0.0], outwards, fw_w - 0.03, 0.018, 0.038, 0, true);
                }
            }
        }
    }

    // 5. Flanking hazard clearance marker posts/plates mounted flush onto the portal jambs (`detail: true`).
    for side in [-1.0, 1.0] {
        let bx = side * (s.half + 0.24);
        let bc = place([bx, KERB + 0.90], -0.25);
        obox(out, at, skins.steel, bc, sd, [0.0, 1.0, 0.0], outwards, 0.16, 0.90, 0.13, 0, true);
        for k in 0..3 {
            let hy = KERB + 0.38 + k as f64 * 0.48;
            obox(out, at, skins.hazard, place([bx, hy], -0.395), sd, [0.0, 1.0, 0.0], outwards, 0.13, 0.12, 0.02, 0, true);
        }
    }

    // 6. Collision hulls beside and above the opening.
    let w_max = outline.iter().map(|p| p[0]).fold(0.0, f64::max);
    let side_high = if t.portal == "stepped" { p_high * 0.74 } else { p_high };
    let block = |d0: f64, d1: f64, y0: f64, y1: f64| {
        let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
        [c(d0, 0.0, y0), c(d1, 0.0, y0), c(d1, PORTAL, y0), c(d0, PORTAL, y0), c(d0, 0.0, y1), c(d1, 0.0, y1), c(d1, PORTAL, y1), c(d0, PORTAL, y1)]
    };
    out.hull(at, block(s.half, w_max, foot, side_high));
    out.hull(at, block(-w_max, -s.half, foot, side_high));
    out.hull(at, block(-s.half, s.half, crown_y, p_high.max(crown_y + 0.1)));
}

/// Kind-specific opening ring: dressed voussoir arch + keystone (`vault`), projecting concrete
/// collar + rain visor brow (`round`), or heavy cantilevered canopy brow + chamfered frame (`box`).
#[allow(clippy::too_many_arguments)]
fn portal_opening_trim(
    out: &mut Builder,
    s: &Site,
    t: &Tunnel,
    skins: &Skins,
    at: f64,
    _dir: f64,
    foot: f64,
    crown_y: f64,
    place: &impl Fn(P, f64) -> V,
    outwards: V,
    _fw: V,
    sd: V,
) {
    let inner = &s.inner;
    let ring = grown(inner, 0.48);
    let centre = s.point(at, [0.0, 1.0]);
    let mut v = 0.0;

    match t.kind.as_str() {
        "box" => {
            // Chamfered concrete inner collar ring (no stone keystone on a rectangular portal).
            for k in 1..inner.len() {
                let long = super::len(sub(ring[k], ring[k - 1]));
                let low = |p: P| [p[0], if p[1] < 0.0 { foot } else { p[1] }];
                let (a, b, c, d) = (low(inner[k - 1]), low(inner[k]), low(ring[k]), low(ring[k - 1]));
                let uv = [[v, 0.0], [v + long, 0.0], [v + long, 0.48], [v, 0.48]];
                out.face(at, skins.trim, &[place(a, -0.18), place(b, -0.18), place(c, -0.18), place(d, -0.18)], &uv, outwards, false);
                let m = v_mul(v_add(place(c, 0.0), place(d, 0.0)), 0.5);
                out.face(at, skins.trim, &[place(d, -0.18), place(c, -0.18), place(c, 0.02), place(d, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.20], [v, 0.20]], v_sub(m, centre), true);
                out.face(at, skins.trim, &[place(a, -0.18), place(b, -0.18), place(b, 0.02), place(a, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.20], [v, 0.20]], v_sub(centre, m), true);
                v += long;
            }
            // Heavy projecting concrete canopy visor brow across the top of the box opening.
            let brow_hw = s.half + 0.72;
            let brow_y = crown_y + 0.26;
            let brow_c = place([0.0, brow_y], -0.44);
            obox(out, at, skins.trim, brow_c, sd, [0.0, 1.0, 0.0], outwards, brow_hw, 0.20, 0.48, 0, false);
            // Underside drip edge + vertical hazard clearance stripes across the brow fascia!
            obox(out, at, skins.dark_base, place([0.0, crown_y + 0.06], -0.40), sd, [0.0, 1.0, 0.0], outwards, brow_hw - 0.06, 0.05, 0.40, 0, true);
            obox(out, at, skins.hazard, place([0.0, brow_y - 0.04], -0.925), sd, [0.0, 1.0, 0.0], outwards, s.half - 0.10, 0.075, 0.015, 0, true);
        }
        "round" => {
            // Bold concrete tunnel collar ring + projecting sloped rain visor hood over the upper arc.
            for k in 1..inner.len() {
                let long = super::len(sub(ring[k], ring[k - 1]));
                let low = |p: P| [p[0], if p[1] < 0.0 { foot } else { p[1] }];
                let (a, b, c, d) = (low(inner[k - 1]), low(inner[k]), low(ring[k]), low(ring[k - 1]));
                let mid_y = (a[1] + b[1]) * 0.5;
                let proj = if mid_y > crown_y * 0.62 {
                    -0.22 - 0.44 * ((mid_y - crown_y * 0.62) / (crown_y * 0.38).max(0.1)).clamp(0.0, 1.0)
                } else {
                    -0.20
                };
                let uv = [[v, 0.0], [v + long, 0.0], [v + long, 0.48], [v, 0.48]];
                out.face(at, skins.trim, &[place(a, proj), place(b, proj), place(c, proj), place(d, proj)], &uv, outwards, false);
                let m = v_mul(v_add(place(c, 0.0), place(d, 0.0)), 0.5);
                out.face(at, skins.trim, &[place(d, proj), place(c, proj), place(c, 0.02), place(d, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, -proj + 0.02], [v, -proj + 0.02]], v_sub(m, centre), false);
                out.face(at, skins.trim, &[place(a, proj), place(b, proj), place(b, 0.02), place(a, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, -proj + 0.02], [v, -proj + 0.02]], v_sub(centre, m), false);
                v += long;
            }
            // Subtle clearance hazard strip across upper crown collar.
            obox(out, at, skins.hazard, place([0.0, crown_y + 0.24], -0.665), sd, [0.0, 1.0, 0.0], outwards, 1.35, 0.075, 0.015, 0, true);
        }
        _ => {
            // `vault`: 3D dressed-limestone voussoir arch ring with alternating relief depths,
            // tapered projecting keystone, and impost springer blocks!
            let key_mid = inner.len() / 2;
            let spring_y = crown_y * 0.48;
            for k in 1..inner.len() {
                let long = super::len(sub(ring[k], ring[k - 1]));
                let low = |p: P| [p[0], if p[1] < 0.0 { foot } else { p[1] }];
                let (a, b, c, d) = (low(inner[k - 1]), low(inner[k]), low(ring[k]), low(ring[k - 1]));
                let is_arch = (a[1] + b[1]) * 0.5 > spring_y + 0.05;
                let proj = if !is_arch {
                    -0.12
                } else if k % 2 == 0 {
                    -0.17
                } else {
                    -0.13
                };
                let uv = [[v, 0.0], [v + long, 0.0], [v + long, 0.48], [v, 0.48]];
                out.face(at, skins.trim, &[place(a, proj), place(b, proj), place(c, proj), place(d, proj)], &uv, outwards, false);
                let m = v_mul(v_add(place(c, 0.0), place(d, 0.0)), 0.5);
                out.face(at, skins.trim, &[place(d, proj), place(c, proj), place(c, 0.02), place(d, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, -proj + 0.02], [v, -proj + 0.02]], v_sub(m, centre), true);
                out.face(at, skins.trim, &[place(a, proj), place(b, proj), place(b, 0.02), place(a, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, -proj + 0.02], [v, -proj + 0.02]], v_sub(centre, m), true);
                // Side cheeks on alternating protruding voussoirs (`detail: true`).
                if is_arch && k % 2 == 0 && k != key_mid {
                    out.face(at, skins.trim, &[place(a, proj), place(d, proj), place(d, -0.10), place(a, -0.10)], &[[0.0, 0.0], [0.48, 0.0], [0.48, 0.07], [0.0, 0.07]], v_mul(sd, a[0].signum()), true);
                    out.face(at, skins.trim, &[place(b, -0.10), place(c, -0.10), place(c, proj), place(b, proj)], &[[0.0, 0.0], [0.48, 0.0], [0.48, 0.07], [0.0, 0.07]], v_mul(sd, -b[0].signum()), true);
                }
                v += long;
            }
            // Impost springer blocks where the vault arch meets the vertical sidewalls.
            for side in [-1.0, 1.0] {
                let ic = place([side * (s.half + 0.28), spring_y], -0.12);
                obox(out, at, skins.trim, ic, sd, [0.0, 1.0, 0.0], outwards, 0.34, 0.14, 0.14, 0, true);
            }
            // Tall tapered dressed keystone crowning the arch.
            let key_box = {
                let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
                [
                    c(-0.34, -0.24, crown_y - 0.05),
                    c(0.34, -0.24, crown_y - 0.05),
                    c(0.34, 0.02, crown_y - 0.05),
                    c(-0.34, 0.02, crown_y - 0.05),
                    c(-0.46, -0.24, crown_y + 0.62),
                    c(0.46, -0.24, crown_y + 0.62),
                    c(0.46, 0.02, crown_y + 0.62),
                    c(-0.46, 0.02, crown_y + 0.62),
                ]
            };
            out.solid(at, skins.trim, &key_box, 0, false);
        }
    }
    if t.portal == "frame" {
        // Grounded dark footing plinths under both frame portal legs.
        for side in [-1.0, 1.0] {
            let fc = place([side * (s.half + LINING * 0.55), (foot + 0.72) * 0.5], -0.06);
            obox(out, at, skins.dark_base, fc, sd, [0.0, 1.0, 0.0], outwards, LINING * 0.72, (0.72 - foot) * 0.5, 0.12, 1 << 2, true);
        }
    }
}

/// Interior tunnel infrastructure: contrasting ribs with pilaster corbels, weathered dado splash
/// band, kerb drain grates, wall-mounted grab rails, cable trays, fire-main pipes, hazard
/// delineators, emergency SOS/fire cabinets, conduit-linked ceiling lamps, and jet fans.
pub(super) fn interior(out: &mut Builder, s: &Site, t: &Tunnel, skins: &Skins, vi: &[f64]) {
    let (from, to) = s.tube;
    let tube_len = to - from;
    if tube_len < 2.0 {
        return;
    }
    let crown_y = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let inner_ts = steps(from, to, 2.5);

    // 1. Structural lining ribs every ~7.5 m with contrasting material & thickened jamb corbels.
    if tube_len > 10.0 {
        let rib_w = if t.kind == "box" { 0.36 } else { 0.30 };
        let rib_in = if t.kind == "box" { 0.18 } else { 0.14 };
        let inner_rib: Vec<P> = s
            .inner
            .iter()
            .map(|&p| {
                let d_len = p[0].hypot(p[1] - 1.0).max(1e-6);
                [p[0] - p[0] / d_len * rib_in, p[1] - (p[1] - 1.0) / d_len * rib_in]
            })
            .collect();
        let rib_count = (tube_len / 7.5).floor() as usize;
        for i in 1..rib_count {
            let at = from + tube_len * i as f64 / rib_count as f64;
            let (t0, t1) = (at - rib_w * 0.5, at + rib_w * 0.5);
            let h = s.heading(at);
            let sd = s.side_at(at);
            let centre = s.point(at, [0.0, 1.0]);
            for k in 1..s.inner.len() {
                let (a0, a1) = (s.point(t0, inner_rib[k - 1]), s.point(t1, inner_rib[k - 1]));
                let (b0, b1) = (s.point(t0, inner_rib[k]), s.point(t1, inner_rib[k]));
                let (o0, o1) = (s.point(t0, s.inner[k - 1]), s.point(t1, s.inner[k - 1]));
                let (p0, p1) = (s.point(t0, s.inner[k]), s.point(t1, s.inner[k]));
                let c = v_mul(v_add(a0, b1), 0.5);
                out.face(at, skins.trim_int, &[a0, a1, b1, b0], &[[t0, -vi[k - 1]], [t1, -vi[k - 1]], [t1, -vi[k]], [t0, -vi[k]]], v_sub(centre, c), false);
                out.face(at, skins.trim_int, &[o0, a0, b0, p0], &[[0.0, -vi[k - 1]], [rib_in, -vi[k - 1]], [rib_in, -vi[k]], [0.0, -vi[k]]], v_mul(h, -1.0), true);
                out.face(at, skins.trim_int, &[a1, o1, p1, b1], &[[0.0, -vi[k - 1]], [rib_in, -vi[k - 1]], [rib_in, -vi[k]], [0.0, -vi[k]]], h, true);
            }
            // Thickened pilaster footing corbels at the base of each rib.
            for side in [-1.0, 1.0] {
                if let Some((wx, _)) = wall_sample(&s.inner, side, 0.85) {
                    let cc = s.point(at, [wx - side * 0.10, (KERB + 1.15) * 0.5]);
                    obox(out, at, skins.dark_int, cc, h, [0.0, 1.0, 0.0], sd, rib_w * 0.62, (1.15 - KERB) * 0.5, 0.12, 1 << 2, true);
                }
            }
        }
    }

    // 2. Dark soot/splash dado band + wall-mounted grab rails + cable trays + fire-main water pipe.
    let dado_top = (KERB + 0.52).min(crown_y * 0.35);
    let rail_y = (KERB + 0.96).min(crown_y * 0.45);
    let util_y1 = (crown_y * 0.56).clamp(2.05, 3.05);
    let util_y2 = util_y1 - 0.32;
    let refl_y = (KERB + 0.68).min(crown_y * 0.38);

    for side in [-1.0, 1.0] {
        // Low weathered dado strip above the kerb along both sidewalls.
        let s_bot = wall_sample(&s.inner, side, KERB);
        let s_top = wall_sample(&s.inner, side, dado_top);
        if let (Some((xb, nb)), Some((xt, nt))) = (s_bot, s_top) {
            for w in inner_ts.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                let p0 = s.point(w[0], [xb + nb[0] * 0.025, KERB]);
                let p1 = s.point(w[1], [xb + nb[0] * 0.025, KERB]);
                let p2 = s.point(w[1], [xt + nt[0] * 0.025, dado_top]);
                let p3 = s.point(w[0], [xt + nt[0] * 0.025, dado_top]);
                out.face(mid, skins.dark_int, &[p0, p1, p2, p3], &[[w[0], 0.0], [w[1], 0.0], [w[1], dado_top - KERB], [w[0], dado_top - KERB]], section_normal(s, mid, nb), true);
            }
        }

        // Wall-mounted galvanized safety grab rail (`detail: true`).
        if let Some((xr, nr)) = wall_sample(&s.inner, side, rail_y) {
            if nr[0].abs() > 0.72 {
                let off = 0.11;
                for w in inner_ts.windows(2) {
                    let mid = (w[0] + w[1]) * 0.5;
                    let a = s.point(w[0], [xr + nr[0] * off, rail_y + nr[1] * off]);
                    let b = s.point(w[1], [xr + nr[0] * off, rail_y + nr[1] * off]);
                    obar(out, mid, skins.steel_int, a, b, [0.0, 1.0, 0.0], 0.045, 0.045, true, true);
                }
                for &bt in &steps(from + 1.0, to - 1.0, 3.0) {
                    let a = s.point(bt, [xr, rail_y]);
                    let b = s.point(bt, [xr + nr[0] * off, rail_y + nr[1] * off]);
                    obar(out, bt, skins.rust_int, a, b, [0.0, 1.0, 0.0], 0.04, 0.035, false, true);
                }
            }
        }

        // Upper sidewall utility lines: cable tray + conduit (left), fire-main water pipe + conduit (right).
        if let Some((x1, n1)) = wall_sample(&s.inner, side, util_y1) {
            let off1 = 0.10;
            for w in inner_ts.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                let a = s.point(w[0], [x1 + n1[0] * off1, util_y1 + n1[1] * off1]);
                let b = s.point(w[1], [x1 + n1[0] * off1, util_y1 + n1[1] * off1]);
                if side > 0.0 {
                    // Galvanized cable tray on the left wall.
                    obar(out, mid, skins.steel_int, a, b, [0.0, 1.0, 0.0], 0.08, 0.18, true, true);
                } else {
                    // Rusted steel fire-main water pipe on the right wall.
                    cylinder(out, mid, skins.rust_int, a, b, 0.075, 6, false, true);
                }
            }
            for &bt in &steps(from + 1.5, to - 1.5, 4.0) {
                let a = s.point(bt, [x1, util_y1]);
                let b = s.point(bt, [x1 + n1[0] * (off1 + 0.05), util_y1 + n1[1] * (off1 + 0.05)]);
                obar(out, bt, skins.steel_int, a, b, [0.0, 1.0, 0.0], 0.05, 0.06, false, true);
            }
        }
        if let Some((x2, n2)) = wall_sample(&s.inner, side, util_y2) {
            let off2 = 0.085;
            for w in inner_ts.windows(2) {
                let mid = (w[0] + w[1]) * 0.5;
                let a = s.point(w[0], [x2 + n2[0] * off2, util_y2 + n2[1] * off2]);
                let b = s.point(w[1], [x2 + n2[0] * off2, util_y2 + n2[1] * off2]);
                cylinder(out, mid, skins.steel_int, a, b, 0.04, 6, false, true);
            }
        }

        // Amber sidewall delineator reflector plates every ~6 m at driver headlight height.
        if let Some((xd, nd)) = wall_sample(&s.inner, side, refl_y) {
            for &rt in &steps(from + 3.0, to - 3.0, 6.0) {
                let fw = s.heading(rt);
                let sd = s.side_at(rt);
                let pc = s.point(rt, [xd + nd[0] * 0.038, refl_y + nd[1] * 0.038]);
                obox(out, rt, skins.steel_int, pc, fw, [0.0, 1.0, 0.0], sd, 0.06, 0.13, 0.015, 0, true);
                let hc = s.point(rt, [xd + nd[0] * 0.052, refl_y + nd[1] * 0.052]);
                obox(out, rt, skins.hazard_int, hc, fw, [0.0, 1.0, 0.0], sd, 0.045, 0.10, 0.012, 0, true);
            }
        }

        // Recessed steel kerb drainage grates every ~10 m (flush on the kerb face; zero road clash).
        let walk_w = t.walk.max(0.0) as f64;
        if walk_w >= 0.2 {
            let gutter_x = side * (s.half - walk_w + 0.015);
            for &gt in &steps(from + 4.0, to - 4.0, 10.0) {
                let fw = s.heading(gt);
                let sd = s.side_at(gt);
                let gc = s.point(gt, [gutter_x, KERB * 0.5]);
                obox(out, gt, skins.rust_int, gc, fw, [0.0, 1.0, 0.0], sd, 0.42, KERB * 0.44, 0.015, 0, true);
            }
        }
    }

    // 3. Emergency SOS / fire-hydrant wall cabinets every ~32 m on longer tunnels.
    if tube_len >= 24.0 && crown_y >= 3.8 {
        let cab_ts = steps(from + 12.0, to - 12.0, 32.0);
        for (idx, ct) in cab_ts.into_iter().enumerate() {
            let side = if idx % 2 == 0 { -1.0 } else { 1.0 };
            if let Some((xc, nc)) = wall_sample(&s.inner, side, 1.0) {
                if nc[0].abs() < 0.78 {
                    continue;
                }
                let fw = s.heading(ct);
                let sd = s.side_at(ct);
                let cy = KERB + 0.82;
                let frame_c = s.point(ct, [xc + nc[0] * 0.075, cy]);
                obox(out, ct, skins.steel_int, frame_c, fw, [0.0, 1.0, 0.0], sd, 0.48, 0.72, 0.085, 0, true);
                let door_c = s.point(ct, [xc + nc[0] * 0.165, cy]);
                obox(out, ct, skins.emergency, door_c, fw, [0.0, 1.0, 0.0], sd, 0.40, 0.64, 0.018, 0, true);
                // Recessed bezel trim, door ribs, hinges, lever handle, and lower vent louvers.
                for ry in [-0.52f64, 0.52] {
                    obox(out, ct, skins.steel_int, s.point(ct, [xc + nc[0] * 0.186, cy + ry]), fw, [0.0, 1.0, 0.0], sd, 0.36, 0.028, 0.012, 0, true);
                }
                for hy in [-0.42f64, 0.0, 0.42] {
                    let hp = s.point(ct - 0.39, [xc + nc[0] * 0.188, cy + hy]);
                    cylinder(out, ct, skins.steel_int, v_add(hp, [0.0, -0.055, 0.0]), v_add(hp, [0.0, 0.055, 0.0]), 0.018, 6, true, true);
                }
                let handle_c = s.point(ct + 0.28, [xc + nc[0] * 0.190, cy - 0.04]);
                obox(out, ct, skins.steel_int, handle_c, fw, [0.0, 1.0, 0.0], sd, 0.028, 0.09, 0.015, 0, true);
                obox(out, ct, skins.steel_int, s.point(ct + 0.22, [xc + nc[0] * 0.212, cy - 0.04]), fw, [0.0, 1.0, 0.0], sd, 0.065, 0.016, 0.016, 0, true);
                for slot in 0..3 {
                    obox(out, ct, skins.steel_int, s.point(ct, [xc + nc[0] * 0.190, cy - 0.38 + slot as f64 * 0.07]), fw, [0.0, 1.0, 0.0], sd, 0.24, 0.016, 0.014, 0, true);
                }
                // Caged unlit indicator beacon mounted flush on the top edge of the cabinet frame.
                let bc = s.point(ct, [xc + nc[0] * 0.095, cy + 0.77]);
                obox(out, ct, skins.steel_int, bc, fw, [0.0, 1.0, 0.0], sd, 0.12, 0.022, 0.075, 0, true);
                obox(out, ct, skins.lamp, s.point(ct, [xc + nc[0] * 0.095, cy + 0.825]), fw, [0.0, 1.0, 0.0], sd, 0.085, 0.045, 0.05, 0, true);
                for gx in [-0.055f64, 0.055] {
                    obox(out, ct, skins.steel_int, s.point(ct + gx, [xc + nc[0] * 0.145, cy + 0.825]), fw, [0.0, 1.0, 0.0], sd, 0.010, 0.052, 0.010, 0, true);
                }
            }
        }
    }

    // 4. Upgraded dual-tube industrial fluorescent lamps linked by an overhead conduit pipe.
    let mut lamp_positions = Vec::new();
    if t.lamps >= 1.0 {
        let n = (tube_len / t.lamps as f64).floor().max(1.0) as usize;
        // Continuous conduit pipe down the tunnel crown.
        let c_ts = steps(from + 0.5, to - 0.5, 4.0);
        for w in c_ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            cylinder(out, mid, skins.steel_int, s.point(w[0], [0.0, crown_y - 0.035]), s.point(w[1], [0.0, crown_y - 0.035]), 0.032, 6, false, true);
        }
        for k in 0..n {
            let at = from + tube_len * (k as f64 + 0.5) / n as f64;
            lamp_positions.push(at);
            let end = |o: f64, h: f64| s.point((at + o).clamp(from, to), [0.0, crown_y - h]);
            let end_x = |o: f64, x: f64, h: f64| s.point((at + o).clamp(from, to), [x, crown_y - h]);
            let fw = s.heading(at);
            let sd = s.side_at(at);
            // Junction box, anchor plates & twin suspension stems.
            obox(out, at, skins.steel_int, end(0.0, 0.04), fw, [0.0, 1.0, 0.0], sd, 0.10, 0.04, 0.10, 0, true);
            for o in [-0.56, 0.56] {
                obox(out, at, skins.steel_int, end(o, 0.015), fw, [0.0, 1.0, 0.0], sd, 0.10, 0.018, 0.14, 0, true);
                cylinder(out, at, skins.steel_int, end(o, 0.0), end(o, 0.12), 0.024, 6, false, true);
            }
            // Stepped metal reflector hood + flared side skirts + sealed end caps.
            out.beam(at, skins.steel_int, end(-0.84, 0.12), end(0.84, 0.12), 0.34, 0.055, true);
            out.beam(at, skins.steel_int, end(-0.84, 0.155), end(0.84, 0.155), 0.44, 0.024, true);
            for sx in [-0.205f64, 0.205] {
                out.beam(at, skins.steel_int, end_x(-0.84, sx, 0.185), end_x(0.84, sx, 0.185), 0.024, 0.06, true);
            }
            for o in [-0.82, 0.82] {
                obox(out, at, skins.steel_int, end(o, 0.175), fw, [0.0, 1.0, 0.0], sd, 0.032, 0.065, 0.21, 0, true);
            }
            // Dual parallel frosted unlit glass tubes + end socket collars + wire guard straps.
            for tx in [-0.085f64, 0.085] {
                cylinder(out, at, skins.lamp, end_x(-0.77, tx, 0.195), end_x(0.77, tx, 0.195), 0.032, 6, true, true);
                for o in [-0.77, 0.77] {
                    cylinder(out, at, skins.steel_int, end_x(o - 0.025, tx, 0.195), end_x(o + 0.025, tx, 0.195), 0.038, 6, true, true);
                }
            }
            for o in [-0.42, 0.0, 0.42] {
                obox(out, at, skins.steel_int, end(o, 0.232), fw, [0.0, 1.0, 0.0], sd, 0.014, 0.010, 0.205, 0, true);
            }
        }
    }

    // 5. Overhead ventilation jet-fan turbines suspended from the crown on long, tall tunnels.
    if tube_len >= 32.0 && crown_y >= 5.2 {
        let fan_count = (tube_len / 38.0).floor().max(1.0) as usize;
        for k in 0..fan_count {
            let mut at = from + tube_len * (k as f64 + 0.5) / fan_count as f64;
            // Offset clear of any nearby ceiling lamp.
            if let Some(&nearest) = lamp_positions.iter().min_by(|a, b| (**a - at).abs().total_cmp(&(**b - at).abs())) {
                if (nearest - at).abs() < 2.6 {
                    at = (at + 3.2).min(to - 6.0);
                    if at < from + 6.0 {
                        continue;
                    }
                }
            }
            let fw = s.heading(at);
            let sd = s.side_at(at);
            let fan_r = 0.42;
            let fan_len = 2.4;
            let fan_y = crown_y - 0.62;
            let a = s.point(at - fan_len * 0.5, [0.0, fan_y]);
            let b = s.point(at + fan_len * 0.5, [0.0, fan_y]);

            // Octagonal steel shroud duct (kept in LOD 4.0) + flared intake/exhaust rings.
            cylinder(out, at, skins.steel_int, a, b, fan_r, 8, false, false);
            for (end_p, sign) in [(a, -1.0), (b, 1.0)] {
                let ring_a = v_add(end_p, v_mul(fw, sign * 0.04));
                let ring_b = v_add(end_p, v_mul(fw, -sign * 0.14));
                cylinder(out, at, skins.rust_int, ring_a, ring_b, fan_r + 0.045, 8, false, true);
                // Dark inner void disc & stator blade cross grille.
                let disc_a = v_add(end_p, v_mul(fw, -sign * 0.06));
                let disc_b = v_add(end_p, v_mul(fw, -sign * 0.10));
                cylinder(out, at, skins.dark_void, disc_a, disc_b, fan_r - 0.03, 8, true, true);
                let fc = v_add(end_p, v_mul(fw, -sign * 0.03));
                obox(out, at, skins.steel_int, fc, fw, [0.0, 1.0, 0.0], sd, 0.025, fan_r - 0.04, 0.035, 0, true);
                obox(out, at, skins.steel_int, fc, fw, [0.0, 1.0, 0.0], sd, 0.025, 0.035, fan_r - 0.04, 0, true);
            }
            // Four steel hanger rods + ceiling mounting brackets.
            for ox in [-0.72, 0.72] {
                for oz in [-0.28, 0.28] {
                    let bot = s.point(at + ox, [oz, fan_y + fan_r * 0.78]);
                    let top_p = s.point(at + ox, [oz, crown_y - 0.02]);
                    out.beam(at, skins.steel_int, bot, top_p, 0.045, 0.045, true);
                    obox(out, at, skins.rust_int, top_p, fw, [0.0, 1.0, 0.0], sd, 0.08, 0.02, 0.08, 0, true);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::structure::Ground;
    use super::super::tunnel::{Tunnel, KINDS, PORTALS};
    use super::super::{layout, pieces as all, styles, RoadNet};
    use crate::terrain::Heightmap;
    use forest_core::mlod::{Model, LOD_GEOMETRY, LOD_ROADWAY};
    use std::path::Path;

    fn ridge(t: Tunnel) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(96, 96, 4.0, 50.0);
        for j in 0..96 {
            for i in 0..96 {
                let d = (i as f32 * 4.0 - 192.0).abs();
                h.set(i, j, 50.0 + ((84.0 - d) * 0.75).clamp(0.0, 22.0));
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([80.0, 192.0]);
        let b = n.add_node([304.0, 194.0]);
        let e = n.connect(a, b, "asf2").unwrap();
        n.edges.iter_mut().find(|x| x.id == e).unwrap().tunnel = Some(t);
        (n, h)
    }

    #[test]
    fn tunnel_detail_textures_exist_on_work_drive() {
        let p = Path::new("P:\\");
        if !p.exists() {
            return;
        }
        for rel in [
            "dz\\structures\\data\\metal\\metal_grey_rusty_co.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_nohq.paa",
            "dz\\structures\\data\\metal\\metal_grey_rusty_dtsmdi.paa",
            "dz\\structures\\data\\metal\\metal03_yellow_co.paa",
            "dz\\structures\\data\\detailmaps\\metal_detail_dt.paa",
        ] {
            assert!(p.join(rel).exists(), "missing texture on P:\\: {rel}");
        }
    }

    #[test]
    fn detailed_tunnels_have_lods_and_reasonable_poly_budget() {
        for (k, p_style) in KINDS.iter().zip(PORTALS.iter()) {
            for cutting in [true, false] {
                let mut t = Tunnel::new(k.id);
                t.portal = p_style.0.into();
                t.lamps = 14.0;
                t.walk = 0.8;
                t.cutting = cutting;
                let (n, h) = ridge(t);
                let st = styles(None, &n);
                let lay = layout(&n, &st);
                let g = Ground::around(&n, &lay, &h);
                let pcs = all(&n, &st, None, &g, "m");
                let houses: Vec<_> = pcs.iter().filter(|p| p.model.property("class").as_deref() == Some("house")).collect();
                assert!(!houses.is_empty());
                let mut max_faces = 0usize;
                let mut saw_l4 = false;
                for p in houses {
                    let m = Model::read(&p.model.write()).unwrap();
                    let l1 = m.lod(1.0).unwrap();
                    if let Some(l4) = m.lod(4.0) {
                        saw_l4 = true;
                        assert!(l1.faces.len() > l4.faces.len(), "{} {} cutting={cutting}: l1={} l4={}", k.id, p_style.0, l1.faces.len(), l4.faces.len());
                    }
                    max_faces = max_faces.max(l1.faces.len());
                    assert!(l1.faces.len() < 45_000, "{} {} cutting={cutting}: {} faces", k.id, p_style.0, l1.faces.len());
                    assert!(!m.lod(LOD_GEOMETRY).unwrap().selection("Component01").is_empty());
                    assert!(!m.lod(LOD_ROADWAY).unwrap().faces.is_empty());
                }
                assert!(saw_l4 && max_faces > 100);
            }
        }
    }
}
