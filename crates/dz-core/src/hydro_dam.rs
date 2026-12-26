//! The concrete dam of a hydro power station, made as models of its own or of the pieces of the
//! Kirov dam of Takistan. The power house and its pipes are left to be placed by hand. Made as
//! models of its own it is a gravity dam with an
//! upright face to the water and a sloped one below, a road on its top between low walls, and a
//! spillway where the river goes through, its sill a little over the water and the road on a
//! deck over it. The models are made like the generated bridges (`road_net::structure`), of the
//! game's concrete, with solid parts and a roadway, and go into the `generated_dams` folder of
//! the map, which Build packs into a PBO of its own. They are made again from the dam line and
//! the ground where they are missing (a project moved to another computer), like the water.
//!
//! The game has no dam this size except the pieces of the Kirov dam of Takistan
//! (`dz\structures_takistan\industrial\dam`, measured with a probe of their ODOL files):
//! * blocks of the body 49 m wide (`KirovDam_Front_*`, `KirovDam_Back_*`), up to 47 m high, an
//!   overflow (`KirovDam_Overflow_*`), outlets, a road for the top (`KirovDam_Road*`), penstocks
//!   (`KirovDam_Penstock_*`, straight ones 36.5 m long along z) and houses;
//! * `KirovDam_PowerPlant`, a power house with an interior (more than 20 doors, floors on several
//!   levels and ladders), which goes well at the foot of the dam.
//!
//! They come with the game in `nasdara\addons`, apart from the base game like the Sakhal ones.
//!
//! No map of the game on the work drive places them, so how they go together was read from their
//! shapes (side and top pictures of their visual LODs). It is a buttress dam with arches between
//! the buttresses, its face to the water sloping about 0.6 m per metre, its back upright:
//! * `Back_Bottom` (28.9 m high, face from z -14.7 at the bottom, back at z 26.5) carries
//!   `Back_Top` (41.3 m) 16.5 m further down the valley, so their faces run on: 70.3 m in all,
//!   the top at z 25 of the lower block.
//! * The `Front` slabs, turned round, lie on that face: `Front_Bottom` 11.1 m before the lower
//!   block and `Front_Top` 20.85 m over it.
//! * `Road` has its roadway 17.8 m over its origin, put at the top.
//! * `Overflow_Top` (13.2 m wide, 46 m high) is the spillway: a block at the top (z -20 to -15.5)
//!   and a chute down the valley to z 13.8. It does not fill a gap in the body: its chute runs
//!   the other way to the face, so it stands against the upright back, its block at the top.
//!   `Overflow_Bottom` (34 m high) carries the chute on, its curve starting at z -18.3, y 34 where
//!   the chute of the upper one ends, 32.1 m further down the valley and 34 m lower, and turns it
//!   out at the bottom.
//! * The `_Dam` pieces are the same ones broken (`Front_Top_Dam`, `Road_Dam`); the `_Special`
//!   ones have a door at the bottom and a hatch at the top.

use crate::dams::DamGen;
use crate::road_net::structure::{self, v_add, v_mul, v_sub, Builder, V};
use crate::road_net::Piece;
use crate::terrain::Heightmap;
use serde::{Deserialize, Serialize};

/// Folder of the map the models go into, packed by Build.
pub const FOLDER: &str = "generated_dams";

/// The folder of the Kirov dam pieces.
const KIROV: &str = r"dz\structures_takistan\industrial\dam\";
/// Width of a piece of the Kirov dam, along the line.
const KIROV_BAY: f32 = 49.0;
/// Height of the Kirov dam from the bottom of its lowest blocks to the road.
const KIROV_HEIGHT: f32 = 70.26;
/// The pieces of a bay of the Kirov dam: model, metres down the valley from the line, metres
/// over the bottom, turned round, and their height (left out where the ground is over them).
const KIROV_BAY_PIECES: [(&str, f32, f32, bool, f32); 5] = [
    ("kirovdam_back_bottom.p3d", -24.6, 0.0, false, 28.9),
    ("kirovdam_back_top.p3d", -8.1, 28.92, false, 41.3),
    ("kirovdam_front_bottom.p3d", -35.7, 0.0, true, 20.85),
    ("kirovdam_front_top.p3d", -23.5, 20.85, true, 47.3),
    ("kirovdam_road.p3d", 0.0, KIROV_HEIGHT - 17.77, false, 20.7),
];
/// The spillway against the back of the dam, like the bays: model, metres down the valley,
/// metres over the bottom of the bays, and height.
const KIROV_OVERFLOW: [(&str, f32, f32, f32); 2] = [
    ("kirovdam_overflow_top.p3d", 21.9, KIROV_HEIGHT - 46.43, 46.1),
    ("kirovdam_overflow_bottom.p3d", 54.0, KIROV_HEIGHT - 46.43 - 34.0, 34.1),
];

/// Metres between the points the body is cut at.
const STEP: f32 = 4.0;
/// How far the body goes on past the ends of the line, into the sides of the valley.
const INTO_SIDES: f32 = 6.0;
/// The low walls along the top.
const PARAPET: [f64; 2] = [0.35, 1.1];

/// What the body of a hydro dam is made of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamBody {
    /// The buttress dam of Takistan, of the game's pieces.
    Kirov,
    /// Models of its own, fitted to the valley. Also a kind from a newer version.
    #[default]
    #[serde(other)]
    Generated,
}

impl DamBody {
    // Kirov is temporarily hidden from the UI while its Takistan piece layout is reworked;
    // the enum variant stays so existing projects referencing it continue to open.
    pub const ALL: [DamBody; 1] = [DamBody::Generated];
    pub fn name(self) -> &'static str {
        match self {
            DamBody::Generated => "Generated",
            DamBody::Kirov => "Kirov dam of Takistan",
        }
    }
}

/// The settings of a hydro dam.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HydroDam {
    pub body: DamBody,
    /// Width of the spillway, in metres; 0 for none.
    pub spillway: f32,
    /// Metres the lower face reaches out per metre of height.
    pub batter: f32,
}

impl Default for HydroDam {
    fn default() -> Self {
        Self { body: DamBody::Generated, spillway: 24.0, batter: 0.75 }
    }
}

/// One cut through the dam: the top on the side of the water and the other, the foot of the
/// sloped face and the foot under the water side.
#[derive(Clone, Copy, Debug)]
struct Cut {
    t: f64,
    corners: [V; 4],
}

/// The models of the dam along `line` with its top at `crest`, the water on the side `toward`
/// gives (1 to the right of the line, -1 to the left), and the spillway `gate` metres along the
/// line with its sill at `sill`.
pub fn pieces(h: &Heightmap, line: &[[f32; 2]], crest: f32, sill: f32, toward: f32, gate: Option<f32>, g: &DamGen, map_id: &str) -> Vec<Piece> {
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    if total < 1.0 {
        return Vec::new();
    }
    let half = (g.crest_width * 0.5).max(1.5) as f64;
    let batter = g.hydro.batter.clamp(0.2, 2.0) as f64;
    let mut b = Builder::new(map_id, (total + 2.0 * INTO_SIDES) as f64, "concrete").in_folder(map_id, FOLDER);
    let skin_body = b.skin_files(
        "dam_beton",
        r"dz\structures\industrial\dams\data\dam_conc_beton1_co.paa",
        r"dz\structures\industrial\dams\data\dam_conc_beton1_nohq.paa",
        r"dz\structures\data\detailmaps\concrete_rough_dt.paa",
        r"dz\structures\data\concrete\concretewall_dtsmdi.paa",
        10.0,
        [0.24; 3],
        40,
        (0.85, 0.30),
        false,
    );
    let skin_old = b.skin(structure::material("concrete_old", "concrete"));
    let skin_conc = b.skin(structure::material("concrete", "concrete"));
    let skin_panel = b.skin(structure::material("concrete_panels", "concrete"));
    let skin_road = b.skin_files(
        "dam_road",
        r"dz\structures\industrial\dams\data\dam_conc_cesta_co.paa",
        r"dz\structures\industrial\dams\data\dam_conc_cesta_nohq.paa",
        r"dz\structures\data\detailmaps\concrete_rough_dt.paa",
        r"dz\structures\data\concrete\concretewall_dtsmdi.paa",
        4.5,
        [0.22; 3],
        36,
        (0.8, 0.3),
        false,
    );
    let skin_steel = b.skin(structure::material("steel_bridge", "steel_green"));
    let skin_gate = b.skin_files(
        "dam_iron",
        r"dz\structures\industrial\dams\data\dam_conc_zelezo_co.paa",
        r"dz\structures\industrial\dams\data\dam_conc_zelezo_nohq.paa",
        r"dz\structures\data\detailmaps\metal_detail_dt.paa",
        r"dz\structures\industrial\dams\data\dam_conc_zelezo_dtsmdi.paa",
        2.5,
        [0.55; 3],
        55,
        (1.15, 0.22),
        false,
    );
    let skin_lamp = b.glow();

    // A cut at `s` metres along the line, its top at `top`.
    let cut = |s: f32, top: f32| -> Cut {
        let (p, right) = crate::dams::point_along(line, s);
        let n = [(right[0] * toward) as f64, (right[1] * toward) as f64];
        let at = |d: f64| [p[0] as f64 + n[0] * d, p[1] as f64 + n[1] * d];
        let ground = |d: f64| { let q = at(d); h.sample(q[0] as f32, q[1] as f32) as f64 };
        let top = top as f64;
        let mut foot = top;
        let mut reach = half;
        for _ in 0..3 {
            let lowest = (0..=8).map(|k| ground(half - (half + reach) * k as f64 / 8.0)).fold(f64::MAX, f64::min);
            foot = (lowest - 3.0).min(top - 1.0);
            reach = half + (crest as f64 - foot) * batter;
        }
        let up = |q: [f64; 2], y: f64| [q[0], y, q[1]];
        Cut { t: (s + INTO_SIDES) as f64, corners: [up(at(half), top), up(at(-half), top), up(at(-reach), foot), up(at(half), foot)] }
    };
    let stations = |from: f32, to: f32| -> Vec<f32> {
        let n = ((to - from) / STEP).ceil().max(1.0) as usize;
        (0..=n).map(|k| from + (to - from) * k as f32 / n as f32).collect()
    };
    let spill = gate.filter(|_| g.hydro.spillway > 0.5).map(|a| {
        let w = g.hydro.spillway.min(total * 0.8);
        (a.clamp(w * 0.5, total - w * 0.5) - w * 0.5, a.clamp(w * 0.5, total - w * 0.5) + w * 0.5)
    });
    let runs: Vec<(f32, f32, bool)> = match spill {
        Some((a, z)) => vec![(-INTO_SIDES, a, false), (a, z, true), (z, total + INTO_SIDES, false)],
        None => vec![(-INTO_SIDES, total + INTO_SIDES, false)],
    };
    let crest_y = crest as f64;
    let curb_w = if half >= 2.2 { 0.65 } else { 0.0 };
    let curb_h = 0.22;
    let wall_h = 0.82;
    let rail_y = PARAPET[1];
    let cornice_out = 1.05;
    let cornice_h = 0.9;
    let down_vec = |c: &Cut| v_mul(v_unit_across(c), -1.0);
    // Draws the road surface, raised curbs, concrete parapets, coping and top rail between `p` and `q`.
    let draw_crest = |b: &mut Builder, t: f64, p: &Cut, q: &Cut, p_mid_y: f64, q_mid_y: f64| {
        let mid_top = |c: &Cut, y: f64| { let m = v_mul(v_add(c.corners[0], c.corners[1]), 0.5); [m[0], y, m[2]] };
        let (pm, qm) = (mid_top(p, p_mid_y), mid_top(q, q_mid_y));
        let (pd, qd) = (v_unit_across(p), v_unit_across(q));
        let length = (q.t - p.t).abs();
        let road_half = (half - PARAPET[0] - curb_w).max(0.5);
        // Asphalt road deck (raised 0.03 m to prevent z-fighting with structural top face).
        let (r0, r1) = (v_add(pm, v_mul(pd, road_half)), v_add(pm, v_mul(pd, -road_half)));
        let (s0, s1) = (v_add(qm, v_mul(qd, road_half)), v_add(qm, v_mul(qd, -road_half)));
        let lift_road = [0.0, 0.03, 0.0];
        b.face(t, skin_road, &[v_add(r0, lift_road), v_add(s0, lift_road), v_add(s1, lift_road), v_add(r1, lift_road)], &[[p.t, 0.0], [p.t + length, 0.0], [p.t + length, 2.0 * road_half], [p.t, 2.0 * road_half]], [0.0, 1.0, 0.0], false);
        // Raised concrete sidewalks/curbs on both sides of the asphalt (with collision hulls).
        if curb_w > 0.0 {
            for side in [-1.0f64, 1.0] {
                let off = side * (half - PARAPET[0] - curb_w * 0.5);
                let a = v_add(v_add(pm, v_mul(pd, off)), [0.0, curb_h * 0.5, 0.0]);
                let c = v_add(v_add(qm, v_mul(qd, off)), [0.0, curb_h * 0.5, 0.0]);
                let curb_corners = b.beam(t, skin_panel, a, c, curb_w, curb_h, true);
                b.hull(t, curb_corners);
            }
        }
        // Low parapet wall + wider coping cap + steel guard rail on both edges (with collision hulls).
        for side in [-1.0f64, 1.0] {
            let off = side * (half - PARAPET[0] * 0.5);
            let wa = v_add(v_add(pm, v_mul(pd, off)), [0.0, wall_h * 0.5, 0.0]);
            let wc = v_add(v_add(qm, v_mul(qd, off)), [0.0, wall_h * 0.5, 0.0]);
            let corners = b.beam(t, skin_panel, wa, wc, PARAPET[0], wall_h, true);
            b.hull(t, corners);
            let cap_h = 0.14;
            let ca = v_add(v_add(pm, v_mul(pd, off)), [0.0, wall_h + cap_h * 0.5, 0.0]);
            let cc = v_add(v_add(qm, v_mul(qd, off)), [0.0, wall_h + cap_h * 0.5, 0.0]);
            let cap_corners = b.beam(t, skin_conc, ca, cc, PARAPET[0] + 0.14, cap_h, true);
            b.hull(t, cap_corners);
            let ra = v_add(v_add(pm, v_mul(pd, off)), [0.0, rail_y - 0.04, 0.0]);
            let rc = v_add(v_add(qm, v_mul(qd, off)), [0.0, rail_y - 0.04, 0.0]);
            b.beam(t, skin_steel, ra, rc, 0.08, 0.07, true);
            // Rail post at start of segment.
            let post_bot = v_add(v_add(pm, v_mul(pd, off)), [0.0, wall_h + cap_h, 0.0]);
            let post_top = v_add(v_add(pm, v_mul(pd, off)), [0.0, rail_y, 0.0]);
            b.beam(t, skin_steel, post_bot, post_top, 0.07, 0.07, true);
        }
    };
    // Draws a detailed industrial streetlamp standing on the downstream parapet edge at `s`.
    let draw_lamp = |b: &mut Builder, s: f32| {
        let c = cut(s, crest);
        let d = v_unit_across(&c);
        let along_ax = structure::v_unit(structure::v_cross(d, [0.0, 1.0, 0.0]));
        let up_ax = [0.0, 1.0, 0.0];
        let base = v_add(c.corners[1], v_mul(d, PARAPET[0] * 0.5));
        // Bolted base plinth and flange collar seated squarely on the parapet coping.
        let p0 = v_add(base, [0.0, wall_h + 0.14, 0.0]);
        structure::obox(b, c.t, skin_steel, v_add(p0, [0.0, 0.08, 0.0]), along_ax, up_ax, d, 0.16, 0.08, 0.16, 0, true);
        structure::cylinder(b, c.t, skin_steel, v_add(p0, [0.0, 0.16, 0.0]), v_add(p0, [0.0, 0.34, 0.0]), 0.115, 8, true, true);
        // Tapered tubular steel mast (lower + upper shafts with joint collar) and collision hull.
        let mid_y = v_add(base, [0.0, 2.75, 0.0]);
        let pole_top = v_add(base, [0.0, 4.85, 0.0]);
        structure::cylinder(b, c.t, skin_steel, v_add(p0, [0.0, 0.32, 0.0]), mid_y, 0.085, 8, false, true);
        structure::cylinder(b, c.t, skin_steel, v_add(mid_y, [0.0, -0.05, 0.0]), v_add(mid_y, [0.0, 0.08, 0.0]), 0.10, 8, true, true);
        structure::cylinder(b, c.t, skin_steel, mid_y, pole_top, 0.062, 8, true, true);
        b.hull(c.t, structure::obox_corners(v_add(base, [0.0, 2.9, 0.0]), along_ax, up_ax, d, 0.11, 2.0, 0.11));
        // Curved gooseneck tubular arm with diagonal gusset brace over the road deck.
        let arm_1 = v_add(v_add(pole_top, [0.0, 0.32, 0.0]), v_mul(d, 0.42));
        let arm_2 = v_add(v_add(pole_top, [0.0, 0.44, 0.0]), v_mul(d, 1.05));
        let arm_end = v_add(v_add(pole_top, [0.0, 0.34, 0.0]), v_mul(d, 1.62));
        structure::cylinder(b, c.t, skin_steel, pole_top, arm_1, 0.048, 8, true, true);
        structure::cylinder(b, c.t, skin_steel, arm_1, arm_2, 0.044, 8, true, true);
        structure::cylinder(b, c.t, skin_steel, arm_2, arm_end, 0.040, 8, true, true);
        let brace_a = v_add(pole_top, [0.0, -0.52, 0.0]);
        let brace_b = v_add(v_add(pole_top, [0.0, 0.36, 0.0]), v_mul(d, 0.72));
        structure::cylinder(b, c.t, skin_steel, brace_a, brace_b, 0.024, 6, false, true);
        // Cobra-head luminaire: rear slipfitter collar, stepped metal hood, side skirts, unlit frosted lens.
        let hood_c = v_add(v_add(arm_end, [0.0, -0.02, 0.0]), v_mul(d, 0.24));
        structure::obox(b, c.t, skin_steel, v_add(arm_end, [0.0, 0.0, 0.0]), along_ax, up_ax, d, 0.11, 0.065, 0.10, 0, true);
        structure::obox(b, c.t, skin_steel, hood_c, along_ax, up_ax, d, 0.19, 0.075, 0.36, 0, true);
        structure::obox(b, c.t, skin_steel, v_add(hood_c, [0.0, 0.085, 0.0]), along_ax, up_ax, d, 0.14, 0.032, 0.28, 0, true);
        // Recessed unlit frosted glass lens underneath with central steel divider bar.
        structure::obox(b, c.t, skin_lamp, v_add(hood_c, [0.0, -0.085, 0.03]), along_ax, up_ax, d, 0.145, 0.028, 0.255, 0, true);
        structure::obox(b, c.t, skin_steel, v_add(hood_c, [0.0, -0.115, 0.03]), along_ax, up_ax, d, 0.018, 0.012, 0.255, 0, true);
        // Thin protective perimeter bezel lip around the glass.
        for sx in [-0.155f64, 0.155] {
            structure::obox(b, c.t, skin_steel, v_add(v_add(hood_c, [0.0, -0.08, 0.03]), v_mul(along_ax, sx)), along_ax, up_ax, d, 0.018, 0.032, 0.27, 0, true);
        }
    };
    // Helper: finds a point on the downstream sloped face at world elevation `y`.
    let face_point_at = |c: &Cut, y: f64| -> V {
        let h_tot = (c.corners[1][1] - c.corners[2][1]).max(0.01);
        let k = ((c.corners[1][1] - y) / h_tot).clamp(0.0, 1.0);
        v_add(c.corners[1], v_mul(v_sub(c.corners[2], c.corners[1]), k))
    };

    // Place one inspection gallery portal at the deepest solid point (strictly inside its run).
    let portal_s = {
        let mut best: Option<(f32, f32, f32, f64)> = None;
        for &(a, z, is_spill) in &runs {
            if is_spill || z - a < 20.0 {
                continue;
            }
            let lo = a + 8.0;
            let hi = z - 8.0;
            let mut s = lo;
            while s <= hi {
                let c = cut(s, crest);
                let foot_y = c.corners[2][1];
                if crest_y - foot_y > 10.0 && best.is_none_or(|(_, _, _, by)| foot_y < by) {
                    best = Some((s, lo, hi, foot_y));
                }
                s += 4.0;
            }
        }
        best.map(|(s, lo, hi, _)| {
            // Shift midway between adjacent 16 m buttresses (at 8 + 16*k) without leaving the run.
            let phase = (s - 8.0).rem_euclid(16.0);
            let shifted = if phase < 4.5 {
                if s + (8.0 - phase) <= hi { s + (8.0 - phase) } else { s }
            } else if phase > 11.5 {
                if s - (phase - 8.0) >= lo { s - (phase - 8.0) } else { s }
            } else {
                s
            };
            shifted.clamp(lo, hi)
        })
    };
    let mut next_buttress = 8.0f32;
    let mut next_lamp = 12.0f32;

    for (from, to, spillway) in runs {
        let chute_top = if spillway {
            let spill_floor = stations(from, to)
                .into_iter()
                .map(|s| {
                    let (p, _) = crate::dams::point_along(line, s);
                    h.sample(p[0], p[1])
                })
                .fold(f32::MAX, f32::min);
            sill.min(crest - 4.0).max(spill_floor + 1.5).min(sill)
        } else {
            crest
        };
        let top = if spillway { chute_top } else { crest };
        let mut cuts: Vec<Cut> = stations(from, to).into_iter().map(|s| cut(s, top)).collect();
        if spillway {
            // Keep the spillway chute bottom horizontal and deeply buried across the whole riverbed
            // so steep channel flanks never leave a diagonal gap beneath it.
            let min_foot = cuts.iter().map(|c| c.corners[2][1]).fold(f64::MAX, f64::min) - 2.0;
            let spill_reach = half + (crest as f64 - min_foot) * batter;
            for c in &mut cuts {
                let d = v_unit_across(c);
                let top_up = c.corners[0];
                let top_dn = c.corners[1];
                let mid_top = v_mul(v_add(top_up, top_dn), 0.5);
                c.corners[2] = [mid_top[0] - d[0] * spill_reach, min_foot, mid_top[2] - d[2] * spill_reach];
                c.corners[3] = [top_up[0], min_foot, top_up[2]];
            }
        }
        for pair in cuts.windows(2) {
            let (p, q) = (pair[0], pair[1]);
            let t = (p.t + q.t) * 0.5;
            let s_mid = (t - INTO_SIDES as f64) as f32;
            let mid = v_mul(p.corners.iter().chain(&q.corners).fold([0.0; 3], |a, c| v_add(a, *c)), 0.125);
            let length = (q.t - p.t).abs();
            // Main body: top, vertical upstream face, sloped downstream face, bottom.
            for (i, j) in [(0, 1), (3, 0), (1, 2), (2, 3)] {
                let face = [p.corners[i], q.corners[i], q.corners[j], p.corners[j]];
                let centre = v_mul(face.iter().fold([0.0; 3], |a, c| v_add(a, *c)), 0.25);
                let across = structure::v_len(v_sub(p.corners[j], p.corners[i]));
                let skin = if spillway && (i, j) == (1, 2) { skin_conc } else { skin_body };
                b.face(t, skin, &face, &[[p.t, 0.0], [p.t + length, 0.0], [p.t + length, across], [p.t, across]], v_sub(centre, mid), false);
            }
            b.hull(t, [p.corners[0], p.corners[1], p.corners[2], p.corners[3], q.corners[0], q.corners[1], q.corners[2], q.corners[3]]);
            if !spillway {
                b.walk(t, "concrete_ext", [p.corners[0], q.corners[0], q.corners[1], p.corners[1]]);
                draw_crest(&mut b, t, &p, &q, crest_y, crest_y);
                // Cantilevered downstream cornice under the road deck for a monumental silhouette.
                let (pd, qd) = (down_vec(&p), down_vec(&q));
                let co_a = v_add(v_add(p.corners[1], v_mul(pd, cornice_out * 0.5)), [0.0, -cornice_h * 0.5, 0.0]);
                let co_b = v_add(v_add(q.corners[1], v_mul(qd, cornice_out * 0.5)), [0.0, -cornice_h * 0.5, 0.0]);
                b.beam(t, skin_conc, co_a, co_b, cornice_out + 0.3, cornice_h, true);
                let min_h = (crest_y - p.corners[2][1]).min(crest_y - q.corners[2][1]);
                // Vertical buttresses / pilasters every 16 m along the sloped face.
                if s_mid >= next_buttress {
                    next_buttress = s_mid + 16.0;
                    if (s_mid - from) > 3.0 && (to - s_mid) > 3.0 && min_h > 5.0 {
                        let c = cut(s_mid, crest);
                        let d = down_vec(&c);
                        let top_pt = v_add(face_point_at(&c, crest_y - cornice_h), v_mul(d, 0.5));
                        let bot_pt = v_add(c.corners[2], v_mul(d, 0.5));
                        b.beam(c.t, skin_old, top_pt, bot_pt, 1.5, 1.65, true);
                        // Beveled buttress cap under the cornice.
                        let cap_a = face_point_at(&c, crest_y - cornice_h * 0.5);
                        let cap_b = v_add(cap_a, v_mul(d, 1.35));
                        b.beam(c.t, skin_conc, cap_a, cap_b, 1.65, cornice_h * 0.7, true);
                    }
                }
                // Streetlamps every 24 m along the solid crest.
                if s_mid >= next_lamp {
                    next_lamp = s_mid + 24.0;
                    if (s_mid - from) > 4.0 && (to - s_mid) > 4.0 {
                        draw_lamp(&mut b, s_mid);
                    }
                }
            } else {
                // Smooth lighter concrete chute overlay.
                let (pd, qd) = (down_vec(&p), down_vec(&q));
                let lift = 0.08;
                let ca = v_add(p.corners[1], v_mul(pd, lift));
                let cb = v_add(q.corners[1], v_mul(qd, lift));
                let cc = v_add(q.corners[2], v_mul(qd, lift));
                let cd = v_add(p.corners[2], v_mul(pd, lift));
                let across = structure::v_len(v_sub(cd, ca));
                b.face(t, skin_conc, &[ca, cb, cc, cd], &[[p.t, 0.0], [p.t + length, 0.0], [p.t + length, across], [p.t, across]], v_mul(v_add(pd, qd), 0.5), false);
            }
        }
        // The ends of each stretch: a step down to the spillway, or the end in the hillside.
        for (c, sign) in [(cuts[0], -1.0), (cuts[cuts.len() - 1], 1.0)] {
            let along = v_sub(cut(c.t as f32 - INTO_SIDES + sign as f32, top).corners[0], c.corners[0]);
            let size = structure::v_len(v_sub(c.corners[0], c.corners[2]));
            b.face(c.t, skin_body, &c.corners, &[[0.0, 0.0], [size, 0.0], [size, size], [0.0, size]], along, false);
        }
        if spillway && cuts.len() >= 2 {
            let (first, last) = (cuts[0], cuts[cuts.len() - 1]);
            let spill_w = last.t - first.t;
            // Solid training / wing walls flush inside both sides of the spillway chute, grounded to min_foot.
            for (side_c, inward) in [(&first, 1.0f64), (&last, -1.0f64)] {
                let d = down_vec(side_c);
                let along_ax = structure::v_unit(structure::v_cross(d, [0.0, 1.0, 0.0]));
                let shift = v_mul(along_ax, inward * 0.58);
                let wa = v_add(v_add(v_add(side_c.corners[1], shift), [0.0, 1.25, 0.0]), v_mul(d, 0.3));
                let wb = v_add(v_add(v_add(side_c.corners[2], shift), [0.0, 1.25, 0.0]), v_mul(d, 1.2));
                let wing = b.beam(side_c.t, skin_old, wa, wb, 1.30, 2.5, true);
                b.hull(side_c.t, wing);
            }
            // Horizontal concrete stilling basin apron anchored seamlessly at the actual chute toe.
            let mid_t = (first.t + last.t) * 0.5;
            let (mut g_min, mut g_max) = (f64::MAX, f64::MIN);
            for k in 0..=8 {
                let s = from + (to - from) * k as f32 / 8.0;
                let c = cut(s, chute_top);
                let d = down_vec(&c);
                for off in [-3.0, -1.5, 0.0, 2.0] {
                    let q = v_add(c.corners[2], v_mul(d, off));
                    let gy = h.sample(q[0] as f32, q[2] as f32) as f64;
                    g_min = g_min.min(gy);
                    g_max = g_max.max(gy);
                }
            }
            let apron_y = (g_max.min(g_min + 0.45) + 0.08).max(first.corners[2][1] + 0.5);
            let d_f = down_vec(&first);
            let d_l = down_vec(&last);
            let ap_len = 3.2;
            let toe_f = face_point_at(&first, apron_y);
            let toe_l = face_point_at(&last, apron_y);
            let af0 = v_add([toe_f[0], apron_y, toe_f[2]], v_mul(d_f, -1.5));
            let af1 = v_add([toe_f[0], apron_y, toe_f[2]], v_mul(d_f, ap_len));
            let al0 = v_add([toe_l[0], apron_y, toe_l[2]], v_mul(d_l, -1.5));
            let al1 = v_add([toe_l[0], apron_y, toe_l[2]], v_mul(d_l, ap_len));
            let ap_bot = apron_y - 2.0;
            let ap_corners = [
                [af0[0], ap_bot, af0[2]], [af1[0], ap_bot, af1[2]],
                [al1[0], ap_bot, al1[2]], [al0[0], ap_bot, al0[2]],
                af0, af1, al1, al0,
            ];
            b.hull(mid_t, ap_corners);
            b.walk(mid_t, "concrete_ext", [af0, af1, al1, al0]);
            for (face, nrm) in [
                ([af0, af1, al1, al0], [0.0, 1.0, 0.0]),
                ([af1, [af1[0], ap_bot, af1[2]], [al1[0], ap_bot, al1[2]], al1], d_f),
            ] {
                b.face(mid_t, skin_conc, &face, &[[0.0, 0.0], [ap_len + 1.5, 0.0], [ap_len + 1.5, spill_w], [0.0, spill_w]], nrm, false);
            }
            // The road crosses on a deck, on piers standing on the sill, with sluice gates and hoist boxes.
            let middle = |c: &Cut, y: f64| { let m = v_mul(v_add(c.corners[0], c.corners[1]), 0.5); [m[0], y, m[2]] };
            let deck = 1.0;
            let width = 2.0 * half;
            let t = (first.t + last.t) * 0.5;
            let corners = b.beam(t, skin_conc, middle(&first, crest_y - deck * 0.5), middle(&last, crest_y - deck * 0.5), width, deck, false);
            b.hull(t, corners);
            let (a0, a1, b1, b0) = (corners[4], corners[5], corners[6], corners[7]);
            b.walk(t, "concrete_ext", [a0, a1, b1, b0]);
            // Road deck, curbs, parapets and rails across the spillway bridge.
            let bridge_step = ((last.t - first.t) / STEP as f64).ceil().max(1.0) as usize;
            let b_cuts: Vec<Cut> = (0..=bridge_step).map(|k| {
                let s = (first.t as f32 - INTO_SIDES) + (last.t - first.t) as f32 * k as f32 / bridge_step as f32;
                cut(s, crest)
            }).collect();
            for pair in b_cuts.windows(2) {
                let (bp, bq) = (pair[0], pair[1]);
                let bt = (bp.t + bq.t) * 0.5;
                draw_crest(&mut b, bt, &bp, &bq, crest_y, crest_y);
            }
            // Piers, hoist housings and ribbed steel sluice gates across each bay.
            // Gates sit toward the downstream edge of the bridge deck (-0.45 * half) so the clamped
            // reservoir water stays cleanly behind the closed gates and never peeks into the chute.
            let gate_off = -half * 0.45;
            let bays = ((last.t - first.t) / 8.0).floor().max(1.0) as usize;
            let gate_bot = chute_top as f64;
            let gate_top = (crest_y - deck - 0.10).max(gate_bot + 0.4);
            let pier_ts: Vec<f32> = (0..=bays).map(|k| (first.t as f32 - INTO_SIDES) + (last.t - first.t) as f32 * k as f32 / bays as f32).collect();
            for (k, &ps) in pier_ts.iter().enumerate() {
                if k > 0 && k < bays {
                    let c = cut(ps, chute_top);
                    let pd = v_unit_across(&c);
                    let along_ax = structure::v_unit(structure::v_cross(pd, [0.0, 1.0, 0.0]));
                    let up_ax = [0.0, 1.0, 0.0];
                    let pier_h = (crest_y - deck - gate_bot).max(0.4);
                    let pier_mid = middle(&c, gate_bot + pier_h * 0.5);
                    structure::obox(&mut b, c.t, skin_panel, pier_mid, along_ax, up_ax, pd, 0.75, pier_h * 0.5, width * 0.44, 0, false);
                    b.hull(c.t, structure::obox_corners(pier_mid, along_ax, up_ax, pd, 0.75, pier_h * 0.5, width * 0.44));
                    // Pier cap under the road deck and steel gate guide rails.
                    let pcap_mid = middle(&c, crest_y - deck - 0.18);
                    structure::obox(&mut b, c.t, skin_conc, pcap_mid, along_ax, up_ax, pd, 0.95, 0.18, width * 0.48, 0, true);
                    b.hull(c.t, structure::obox_corners(pcap_mid, along_ax, up_ax, pd, 0.95, 0.18, width * 0.48));
                    for s_off in [-0.72f64, 0.72] {
                        let gp = v_add(v_add(middle(&c, (gate_bot + gate_top) * 0.5), v_mul(pd, gate_off)), v_mul(along_ax, s_off));
                        structure::obox(&mut b, c.t, skin_steel, gp, along_ax, up_ax, pd, 0.10, (gate_top - gate_bot).max(0.2) * 0.5, 0.18, 0, true);
                    }
                    // Hoist machinery housing squarely on the downstream crest parapet (with collision hull & beveled cap).
                    let hb_xz = v_add(c.corners[1], v_mul(pd, PARAPET[0] * 0.5));
                    let hb = [hb_xz[0], crest_y, hb_xz[2]];
                    let h_mid = v_add(hb, [0.0, 0.85, 0.0]);
                    structure::obox(&mut b, c.t, skin_conc, h_mid, along_ax, up_ax, pd, 0.72, 0.85, 0.52, 0, true);
                    b.hull(c.t, structure::obox_corners(h_mid, along_ax, up_ax, pd, 0.72, 0.85, 0.52));
                    let h_cap = v_add(hb, [0.0, 1.76, 0.0]);
                    structure::obox(&mut b, c.t, skin_panel, h_cap, along_ax, up_ax, pd, 0.80, 0.10, 0.60, 0, true);
                    b.hull(c.t, structure::obox_corners(h_cap, along_ax, up_ax, pd, 0.80, 0.10, 0.60));
                    // Flush inspection hatch facing the road deck (no slab protruding through the outer face).
                    let hatch_c = v_add(v_add(hb, [0.0, 1.15, 0.0]), v_mul(pd, 0.53));
                    structure::obox(&mut b, c.t, skin_gate, hatch_c, along_ax, up_ax, pd, 0.36, 0.42, 0.025, 0, true);
                    structure::obox(&mut b, c.t, skin_steel, v_add(v_add(hatch_c, v_mul(along_ax, 0.24)), v_mul(pd, 0.03)), along_ax, up_ax, pd, 0.02, 0.08, 0.02, 0, true);
                }
            }
            for (bi, w) in pier_ts.windows(2).enumerate() {
                // Only inset at intermediate piers; seal outer end bays cleanly into the dam walls.
                let pad_l = if bi == 0 { -0.15 } else { 0.72 };
                let pad_r = if bi + 1 == bays { -0.15 } else { 0.72 };
                let (ca, cb) = (cut(w[0] + pad_l, chute_top), cut(w[1] - pad_r, chute_top));
                if cb.t - ca.t < 0.8 {
                    continue;
                }
                let gt = (ca.t + cb.t) * 0.5;
                let gm = (gate_bot + gate_top) * 0.5;
                let gh = (gate_top - gate_bot).max(0.3);
                // Sluice gate panel sealed between piers and abutment walls.
                let pa = v_add(middle(&ca, gm), v_mul(v_unit_across(&ca), gate_off));
                let pb = v_add(middle(&cb, gm), v_mul(v_unit_across(&cb), gate_off));
                let gate_corners = b.beam(gt, skin_gate, pa, pb, 0.30, gh, true);
                b.hull(gt, gate_corners);
                // Horizontal stiffening ribs flush against the downstream face of the gate.
                for f in [0.22f64, 0.5, 0.78] {
                    let ry = gate_bot + gh * f;
                    let ra = v_add(middle(&ca, ry), v_mul(v_unit_across(&ca), gate_off - 0.16));
                    let rb = v_add(middle(&cb, ry), v_mul(v_unit_across(&cb), gate_off - 0.16));
                    b.beam(gt, skin_steel, ra, rb, 0.16, 0.14, true);
                }
            }
        }
    }
    if let Some(ps) = portal_s {
        let c = cut(ps, crest);
        let d = down_vec(&c);
        let along_ax = structure::v_unit(structure::v_cross(d, [0.0, 1.0, 0.0]));
        let up_ax = [0.0, 1.0, 0.0];
        let door_half_w = 0.98;
        let door_half_h = 1.42;
        let out = (door_half_h * batter + 0.55).max(1.35);
        let front_probe = v_add(c.corners[2], v_mul(d, out));
        let ground_front = h.sample(front_probe[0] as f32, front_probe[2] as f32) as f64;
        let base_y = (ground_front + door_half_h).max(c.corners[2][1] + 2.2).min(crest_y - 6.0);
        let fp = face_point_at(&c, base_y);
        let body_hz = (out + 2.0) * 0.5;
        let body_top = base_y + door_half_h + 0.52;
        let body_bot = ground_front - 1.2;
        let body_hy = ((body_top - body_bot) * 0.5).max(1.85);
        let body_y = (body_top + body_bot) * 0.5;
        let body_c = v_add([fp[0], body_y, fp[2]], v_mul(d, (out - 2.0) * 0.5));
        // Concrete portal headwall anchored deep below ground (with collision hull).
        structure::obox(&mut b, c.t, skin_panel, body_c, along_ax, up_ax, d, 1.92, body_hy, body_hz, 0, true);
        b.hull(c.t, structure::obox_corners(body_c, along_ax, up_ax, d, 1.92, body_hy, body_hz));
        // Flanking concrete jamb piers & lintel creating a genuine recessed doorway alcove.
        let recess = 0.24;
        for sx in [-1.0f64, 1.0] {
            let jc = v_add(v_add(fp, v_mul(d, out + recess * 0.5)), v_mul(along_ax, sx * (door_half_w + 0.24)));
            structure::obox(&mut b, c.t, skin_conc, jc, along_ax, up_ax, d, 0.22, door_half_h + 0.22, recess * 0.5, 0, true);
        }
        let lintel_c = v_add(v_add(fp, [0.0, door_half_h + 0.16, 0.0]), v_mul(d, out + recess * 0.5));
        structure::obox(&mut b, c.t, skin_conc, lintel_c, along_ax, up_ax, d, door_half_w + 0.46, 0.20, recess * 0.5, 0, true);
        // Overhanging rain canopy over the doorway (with collision hull).
        let cap_hz = (out + 1.65) * 0.5;
        let cap_c = v_add([fp[0], body_top + 0.16, fp[2]], v_mul(d, (out - 0.35) * 0.5));
        structure::obox(&mut b, c.t, skin_conc, cap_c, along_ax, up_ax, d, 2.20, 0.16, cap_hz, 0, true);
        b.hull(c.t, structure::obox_corners(cap_c, along_ax, up_ax, d, 2.20, 0.16, cap_hz));
        // Concrete landing pad & threshold sill flush in front of the door.
        let pad_hz = 1.15;
        let pad_c = v_add([fp[0], ground_front - 0.22, fp[2]], v_mul(d, out + 0.72));
        structure::obox(&mut b, c.t, skin_conc, pad_c, along_ax, up_ax, d, 1.75, 0.42, pad_hz, 0, true);
        b.hull(c.t, structure::obox_corners(pad_c, along_ax, up_ax, d, 1.75, 0.42, pad_hz));
        // Detailed steel bulkhead double doors: perimeter frame, stiffener ribs, kickplates, hinges, handles, vents.
        let df = v_add(fp, v_mul(d, out + 0.04));
        structure::obox(&mut b, c.t, skin_steel, df, along_ax, up_ax, d, door_half_w + 0.06, door_half_h + 0.06, 0.04, 0, true);
        structure::obox(&mut b, c.t, skin_gate, v_add(df, v_mul(d, 0.045)), along_ax, up_ax, d, door_half_w - 0.04, door_half_h - 0.04, 0.035, 0, true);
        // Center astragal seam bar & perimeter framing rails.
        structure::obox(&mut b, c.t, skin_steel, v_add(df, v_mul(d, 0.095)), along_ax, up_ax, d, 0.035, door_half_h, 0.028, 0, true);
        for ry in [-door_half_h + 0.18, -0.15, 0.55, door_half_h - 0.16] {
            structure::obox(&mut b, c.t, skin_steel, v_add(v_add(df, [0.0, ry, 0.0]), v_mul(d, 0.088)), along_ax, up_ax, d, door_half_w - 0.03, 0.055, 0.02, 0, true);
        }
        for leaf in [-1.0f64, 1.0] {
            // Bottom kickplate & louvered upper ventilation grille.
            let lx = leaf * (door_half_w * 0.5);
            structure::obox(&mut b, c.t, skin_steel, v_add(v_add(df, v_mul(along_ax, lx)), v_add([0.0, -door_half_h + 0.24, 0.0], v_mul(d, 0.092))), along_ax, up_ax, d, door_half_w * 0.42, 0.18, 0.015, 0, true);
            for slot in 0..4 {
                let sy = 0.78 + slot as f64 * 0.095;
                structure::obox(&mut b, c.t, skin_steel, v_add(v_add(df, v_mul(along_ax, lx)), v_add([0.0, sy, 0.0], v_mul(d, 0.096))), along_ax, up_ax, d, 0.24, 0.022, 0.018, 0, true);
            }
            // Three heavy hinge barrels along each outer jamb.
            for hy in [-0.95f64, 0.0, 0.95] {
                let hp = v_add(v_add(df, v_mul(along_ax, leaf * (door_half_w - 0.02))), v_add([0.0, hy, 0.0], v_mul(d, 0.105)));
                structure::cylinder(&mut b, c.t, skin_steel, v_add(hp, [0.0, -0.09, 0.0]), v_add(hp, [0.0, 0.09, 0.0]), 0.032, 6, true, true);
            }
            // Lever handle + lock plate beside the center seam.
            let hx = leaf * 0.14;
            let hc = v_add(v_add(df, v_mul(along_ax, hx)), v_add([0.0, -0.10, 0.0], v_mul(d, 0.115)));
            structure::obox(&mut b, c.t, skin_steel, hc, along_ax, up_ax, d, 0.045, 0.12, 0.018, 0, true);
            structure::obox(&mut b, c.t, skin_steel, v_add(v_add(hc, v_mul(along_ax, leaf * 0.075)), v_mul(d, 0.032)), along_ax, up_ax, d, 0.08, 0.018, 0.018, 0, true);
        }
        // Flush caged industrial bulkhead lamp mounted directly on the concrete lintel above the door.
        let lp = v_add(v_add(fp, [0.0, door_half_h + 0.30, 0.0]), v_mul(d, out + recess + 0.01));
        structure::obox(&mut b, c.t, skin_steel, lp, along_ax, up_ax, d, 0.22, 0.12, 0.03, 0, true);
        structure::obox(&mut b, c.t, skin_lamp, v_add(lp, v_mul(d, 0.055)), along_ax, up_ax, d, 0.16, 0.075, 0.045, 0, true);
        for gx in [-0.11f64, 0.0, 0.11] {
            structure::obox(&mut b, c.t, skin_steel, v_add(v_add(lp, v_mul(along_ax, gx)), v_mul(d, 0.105)), along_ax, up_ax, d, 0.012, 0.095, 0.012, 0, true);
        }
        structure::obox(&mut b, c.t, skin_steel, v_add(lp, v_mul(d, 0.105)), along_ax, up_ax, d, 0.18, 0.012, 0.012, 0, true);
        // Short conduit stub from the lamp into the canopy/wall.
        structure::cylinder(&mut b, c.t, skin_steel, v_add(lp, [0.0, 0.12, 0.0]), v_add(lp, [0.0, 0.30, 0.0]), 0.022, 6, false, true);
    }
    b.pieces("house", "hide")
}

/// The unit vector across the dam at a cut, from its sloped side to the water.
fn v_unit_across(c: &Cut) -> V {
    structure::v_unit(v_sub(c.corners[0], c.corners[1]))
}

/// Writes the models into the folder of the generated water under `root` and places them; with
/// no `root` the models are only placed.
pub fn place(w: &mut crate::world::World, root: Option<&std::path::Path>, pieces: Vec<Piece>) -> anyhow::Result<Vec<crate::objects::Obj>> {
    let map_id = w.meta.map_id.clone();
    let dir = root.map(|r| r.join(&map_id).join(FOLDER));
    if let Some(d) = &dir {
        std::fs::create_dir_all(d)?;
    }
    let mut out = Vec::new();
    for p in pieces {
        let name = write_piece(dir.as_deref(), &p)?;
        let model = w.objects.intern(&format!("{}\\{FOLDER}\\{name}", map_id.to_ascii_lowercase()));
        out.push(crate::objects::Obj { x: p.origin[0], z: p.origin[1], elevation: p.height.unwrap_or(0.0), yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
    }
    Ok(out)
}

/// Writes the model of a piece and its materials into `dir`; its name, from what it holds.
fn write_piece(dir: Option<&std::path::Path>, p: &Piece) -> anyhow::Result<String> {
    let bytes = p.model.write();
    let name = format!("dam_{:016x}.p3d", crate::road_net::fnv(&bytes));
    if let Some(d) = dir {
        std::fs::create_dir_all(d)?;
        for (path, text) in &p.materials {
            let file = d.join(path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase());
            if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                crate::fsutil::atomic_write(&file, text.as_bytes())?;
            }
        }
        let file = d.join(&name);
        if !file.is_file() {
            crate::fsutil::atomic_write(&file, &bytes)?;
        }
    }
    Ok(name)
}

/// Whether a model is one of the generated dams.
pub fn is_generated_dam(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains(&format!("\\{FOLDER}\\")) || p.contains(&format!("/{FOLDER}/"))
}

fn config_cpp(map_id: &str) -> String {
    format!("class CfgPatches {{\n    class {map_id}_{FOLDER} {{\n        units[] = {{}};\n        weapons[] = {{}};\n        requiredVersion = 0.1;\n        requiredAddons[] = {{\"DZ_Data\", \"DZ_Structures_Industrial\"}};\n    }};\n}};\n")
}

/// Makes `P:\<map_id>\generated_dams\` match the dams in `w`: makes the models it uses again
/// where they are missing, removes those it no longer uses (but not those another project of the
/// map uses, see [`crate::fsutil::prune_shared`]) and writes `config.cpp`.
pub fn sync_folder(w: &crate::world::World, root: &std::path::Path) -> anyhow::Result<()> {
    let dir = root.join(&w.meta.map_id).join(FOLDER);
    let used: std::collections::HashSet<String> = w.objects.iter().map(|(_, o)| w.objects.model_path(o)).filter(|p| is_generated_dam(p)).filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase())).collect();
    if used.is_empty() && !dir.is_dir() {
        return Ok(());
    }
    if used.iter().any(|n| !dir.join(n).is_file()) {
        for g in &w.generators {
            let crate::library::GeneratorKind::Dam(d) = &g.kind else { continue };
            if d.kind != crate::dams::DamKind::Hydro || g.objects.is_empty() {
                continue;
            }
            let Some(line) = g.target.shapes(w, crate::shapes::ShapeKind::Polyline).into_iter().next() else { continue };
            let line = crate::gen::prepare_line(&line.points, &d.line);
            let rivers: Vec<crate::rivers::Course> = w.generators.iter().filter(|o| o.id != g.id).flat_map(|o| o.courses.iter().cloned()).collect();
            let Ok(pieces) = crate::dams::hydro_pieces(&w.base, &line, d, &rivers, &w.meta.map_id) else { continue };
            for p in &pieces {
                let bytes = p.model.write();
                if used.contains(&format!("dam_{:016x}.p3d", crate::road_net::fnv(&bytes))) {
                    write_piece(Some(&dir), p)?;
                }
            }
        }
    }
    if !crate::fsutil::prune_shared(&dir, &w.meta.project_id, &used, |n| n.ends_with(".p3d"))? {
        let _ = std::fs::remove_dir_all(&dir);
        return Ok(());
    }
    crate::fsutil::atomic_write(&dir.join("config.cpp"), config_cpp(&w.meta.map_id).as_bytes())?;
    Ok(())
}

/// The Kirov dam of Takistan along `line`, its road at `crest`, the water on the side `toward`
/// gives: bays of 49 m end to end, one of them in the middle of the spillway `gate` metres along
/// the line, to past both ends, each with the blocks, the slabs of the face and the road, and the
/// spillway against the back of that bay. Pieces the ground covers are left out.
pub fn kirov(w: &mut crate::world::World, line: &[[f32; 2]], crest: f32, toward: f32, gate: f32) -> Vec<crate::objects::Obj> {
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    let bottom = crest - KIROV_HEIGHT;
    let gate = gate.clamp(0.0, total);
    let half = KIROV_BAY * 0.5;
    // Every bay that reaches over a part of the line.
    let first = ((-half - gate) / KIROV_BAY).floor() as i32 + 1;
    let last = ((total + half - gate) / KIROV_BAY).ceil() as i32 - 1;
    let mut out = Vec::new();
    let mut put = |w: &mut crate::world::World, along: f32, model: &str, down_by: f32, over: f32, round: bool, height: f32, width: f32| {
        let (p, right) = crate::dams::point_along(line, along);
        let down = [-right[0] * toward, -right[1] * toward];
        // Left out only when the ground across the bay width (both at the piece and along the dam
        // axis) is above its top, so lower blocks stay in place whenever the downstream riverbed
        // drops below them.
        let under = (-2..=2)
            .flat_map(|k| [down_by, 0.0f32].into_iter().map(move |off| (k, off)))
            .map(|(k, off)| {
                let (q, _) = crate::dams::point_along(line, along + k as f32 * width / 5.0);
                w.base.sample(q[0] + down[0] * off, q[1] + down[1] * off)
            })
            .fold(f32::MAX, f32::min);
        if under > bottom + over + height {
            return;
        }
        let at = [p[0] + down[0] * down_by, p[1] + down[1] * down_by];
        let yaw = down[0].atan2(down[1]).to_degrees() + if round { 180.0 } else { 0.0 };
        let model = w.objects.intern(&format!("{KIROV}{model}"));
        out.push(crate::objects::Obj { x: at[0], z: at[1], elevation: bottom + over, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
    };
    for k in first..=last {
        let along = gate + k as f32 * KIROV_BAY;
        for (model, down_by, over, round, height) in KIROV_BAY_PIECES {
            put(w, along, model, down_by, over, round, height, KIROV_BAY);
        }
    }
    for (model, down_by, over, height) in KIROV_OVERFLOW {
        put(w, gate, model, down_by, over, false, height, 13.2);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dams::DamKind;
    use forest_core::mlod::{LOD_GEOMETRY, LOD_ROADWAY};

    /// A valley running north (z), its floor at 55 m where the dam stands, the sides rising 1 m
    /// per 4 m.
    fn valley() -> Heightmap {
        let mut h = Heightmap::new(200, 200, 2.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                h.set(i, j, 50.0 + z / 20.0 + (x - 200.0).abs() / 4.0);
            }
        }
        h
    }

    #[test]
    fn a_hydro_dam_has_a_body_a_spillway_and_a_road() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let dir = tempfile::tempdir().unwrap();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        let made = crate::dams::run(&mut w, Some(dir.path()), &line, &g, &g.shore, true, &[]).unwrap();
        assert!(made.modifier.is_none(), "concrete, not earth");
        let path = |o: &crate::objects::Obj| w.objects.models[o.model as usize].path.clone();
        let body: Vec<_> = made.objects.iter().filter(|o| path(o).contains("\\dam_")).collect();
        assert!(body.len() >= 4, "{}", body.len());
        let folder = dir.path().join("damtest").join(FOLDER);
        let mut top = f32::MIN;
        let mut walked = 0;
        for o in &body {
            let name = path(o).rsplit('\\').next().unwrap().to_string();
            let model = forest_core::mlod::Model::read(&std::fs::read(folder.join(&name)).unwrap()).expect("valid MLOD");
            let geo = model.lod(LOD_GEOMETRY).unwrap();
            assert!(!geo.faces.is_empty() && geo.property("autocenter").as_deref() == Some("0"));
            walked += model.lod(LOD_ROADWAY).map_or(0, |l| l.faces.len());
            let (_, hi) = model.lod(1.0).unwrap().bounds().unwrap();
            top = top.max(o.elevation + hi[1]);
        }
        assert!(walked > 0, "the road on the top can be walked on");
        // Parapets sit at crest + PARAPET[1], with streetlamp poles rising above them.
        assert!(top >= 70.0 + PARAPET[1] as f32 - 0.05 && top <= 70.0 + 6.0, "{top}");
        assert!(folder.join("s_dam_beton.rvmat").is_file());
        assert!(folder.join("s_concrete_old.rvmat").is_file());
        assert!(folder.join("s_dam_road.rvmat").is_file());
        assert!(folder.join("s_dam_iron.rvmat").is_file());
        assert!(folder.join("s_steel_bridge.rvmat").is_file());
    }

    #[test]
    fn the_spillway_is_lower_than_the_top_and_the_road_crosses_it_on_a_deck() {
        let h = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        // The water to the north, the left of the line: the sloped face is to the south.
        let with = pieces(&h, &line, 70.0, 68.8, -1.0, Some(60.0), &g, "damtest");
        let without = pieces(&h, &line, 70.0, 68.8, -1.0, None, &DamGen { kind: DamKind::Hydro, hydro: HydroDam { spillway: 0.0, ..Default::default() }, ..Default::default() }, "damtest");
        // The roadway over the middle of the valley: on the deck, at the top, in both.
        let road_at = |pcs: &[Piece], x: f32| -> Vec<f32> {
            pcs.iter().flat_map(|p| {
                let o = [p.origin[0], p.height.unwrap(), p.origin[1]];
                p.model.lod(LOD_ROADWAY).map(|l| l.points.iter().map(|(q, _)| [q[0] + o[0], q[1] + o[1], q[2] + o[2]]).filter(|q| (q[0] - x).abs() < 13.0 && q[2] > 94.0).map(|q| q[1]).collect::<Vec<_>>()).unwrap_or_default()
            }).collect()
        };
        assert!(!road_at(&with, 200.0).is_empty() && road_at(&with, 200.0).iter().all(|y| (y - 70.0).abs() < 0.01), "{:?}", road_at(&with, 200.0));
        assert!(!road_at(&without, 200.0).is_empty());
        // The sill of the spillway is under the top: check its concrete face just downstream of the sluice gates.
        let solid_top_at = |pcs: &[Piece], x: f32| -> f32 {
            pcs.iter().flat_map(|p| {
                let o = [p.origin[0], p.height.unwrap(), p.origin[1]];
                p.model.lod(1.0).unwrap().points.iter().map(move |(q, _)| [q[0] + o[0], q[1] + o[1], q[2] + o[2]]).filter(|q| (q[0] - x).abs() < 2.1 && q[2] < 100.0 - 3.5 && q[2] > 100.0 - 8.0).map(|q| q[1]).collect::<Vec<_>>()
            }).fold(f32::MIN, f32::max)
        };
        assert!(solid_top_at(&with, 192.0) < 69.5, "{}", solid_top_at(&with, 192.0));
        // Without a spillway the solid crest and its downstream cornice run on at crest height.
        let top_no_spill = solid_top_at(&without, 192.0);
        assert!(top_no_spill >= 69.9 && top_no_spill <= 70.05, "{top_no_spill}");
    }

    #[test]
    fn missing_dam_models_are_made_again_and_unused_ones_go() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        w.meta.project_id = "p".into();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        w.shape_layers = vec![crate::shapes::ShapeLayer { name: "S".into(), visible: true, shapes: vec![crate::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polyline, points: line.clone(), attributes: Vec::new() }] }];
        let dir = tempfile::tempdir().unwrap();
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        let made = crate::dams::run(&mut w, Some(dir.path()), &line, &g, &g.shore, true, &[]).unwrap();
        let ids: Vec<u32> = made.objects.iter().map(|o| w.objects.insert(*o)).collect();
        w.generators.push(crate::library::GeneratorInstance { id: 1, name: "Dam".into(), kind: crate::library::GeneratorKind::Dam(g), target: crate::library::GenTarget::Shape { layer: "S".into(), index: 0 }, objects: ids.clone(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
        let folder = dir.path().join("damtest").join(FOLDER);
        let models = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(&folder).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d")).collect()).unwrap_or_default();
            v.sort();
            v
        };
        sync_folder(&w, dir.path()).unwrap();
        let all = models();
        assert!(all.len() >= 4 && folder.join("config.cpp").is_file());
        // A project moved to another computer: the models are made again from the line.
        std::fs::remove_dir_all(&folder).unwrap();
        sync_folder(&w, dir.path()).unwrap();
        assert_eq!(models(), all);
        // Without the dam the folder goes.
        for id in ids {
            w.objects.remove(id);
        }
        w.generators.clear();
        sync_folder(&w, dir.path()).unwrap();
        assert!(!folder.exists());
    }

    #[test]
    fn the_kirov_dam_is_laid_in_bays_out_from_its_spillway() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        // Water to the north, the left of the line; the spillway 60 m along, at x 200. The top
        // is 55 m over the floor of the valley, so most of the dam shows.
        let made = kirov(&mut w, &line, 110.0, -1.0, 60.0);
        let path = |o: &crate::objects::Obj| w.objects.models[o.model as usize].path.to_ascii_lowercase();
        // Roads on the line at the height of the top, end to end, one in the middle of the spillway.
        let mut roads: Vec<f32> = made.iter().filter(|o| path(o).ends_with("kirovdam_road.p3d")).inspect(|o| assert!((o.elevation + 17.77 - 110.0).abs() < 0.01 && (o.z - 100.0).abs() < 0.01)).map(|o| o.x).collect();
        roads.sort_by(f32::total_cmp);
        // Three bays reach over the line, from x 126.5 to 273.5.
        assert_eq!(roads, vec![151.0, 200.0, 249.0]);
        // The spillway against the back of the dam, down the valley (south, -z), its block at the
        // top; the lower one 32.1 m further and 34 m lower, carrying its chute on.
        let top: Vec<_> = made.iter().filter(|o| path(o).ends_with("kirovdam_overflow_top.p3d")).collect();
        assert_eq!(top.len(), 1);
        assert!((top[0].x - 200.0).abs() < 0.01 && (top[0].z - (100.0 - 21.9)).abs() < 0.01, "{:?}", top[0]);
        assert!((top[0].elevation + 46.43 - 110.0).abs() < 0.01);
        assert!((top[0].yaw.abs() - 180.0).abs() < 0.01, "+z faces down the valley: {}", top[0].yaw);
        let low: Vec<_> = made.iter().filter(|o| path(o).ends_with("kirovdam_overflow_bottom.p3d")).collect();
        assert_eq!(low.len(), 1);
        assert!((top[0].z - low[0].z - 32.1).abs() < 0.01 && (top[0].elevation - low[0].elevation - 34.0).abs() < 0.01);
        // In a valley 15 m deep the lower blocks and the lower spillway are all under the ground.
        let shallow = kirov(&mut w, &line, 70.0, -1.0, 60.0);
        let path = |o: &crate::objects::Obj| w.objects.models[o.model as usize].path.to_ascii_lowercase();
        assert!(!shallow.iter().any(|o| path(o).ends_with("kirovdam_back_bottom.p3d") || path(o).ends_with("kirovdam_overflow_bottom.p3d")));
        assert_eq!(shallow.iter().filter(|o| path(o).ends_with("kirovdam_road.p3d")).count(), 3);
    }

    #[test]
    fn trees_under_the_water_of_a_dam_are_taken_and_others_stay() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let r = crate::dams::reservoir(&w.base, &line, &DamGen::default()).unwrap();
        let tree = w.objects.intern(r"dz\plants\tree\t_betulapendula_1f.p3d");
        let at = |w: &mut crate::world::World, x: f32, z: f32, flags: u32| w.objects.insert(crate::objects::Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree, flags });
        let wet = at(&mut w, 200.0, 140.0, 0);
        let dry = at(&mut w, 200.0, 60.0, 0);
        let up_the_side = at(&mut w, 120.0, 140.0, 0);
        let locked = at(&mut w, 202.0, 140.0, crate::objects::FLAG_LOCKED);
        let owned = at(&mut w, 198.0, 140.0, 0);
        w.generators.push(crate::library::GeneratorInstance { id: 9, name: "Forest".into(), kind: crate::library::GeneratorKind::Forest(Default::default()), target: crate::library::GenTarget::Map, objects: vec![owned], modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
        let gone = crate::ponds::drowned(&w, &[(&r.area.points, r.area.level)]);
        assert_eq!(gone, vec![wet, owned], "Forest trees under water are taken; not {dry}, {up_the_side}, nor {locked}");
    }

    #[test]
    fn trees_inside_the_dam_body_are_taken_and_others_stay() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Hydro, ..Default::default() };
        let r = crate::dams::reservoir(&w.base, &line, &g).unwrap();
        let fp = crate::dams::footprint(&w.base, &line, r.crest, &g);
        let tree = w.objects.intern(r"dz\plants\tree\t_betulapendula_1f.p3d");
        let at = |w: &mut crate::world::World, x: f32, z: f32| w.objects.insert(crate::objects::Obj { x, z, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree, flags: 0 });
        let on_slope = at(&mut w, 200.0, 92.0);
        let far_dry = at(&mut w, 200.0, 30.0);
        let gone = crate::ponds::drowned(&w, &[(&r.area.points, r.area.level), (&fp, f32::INFINITY)]);
        assert!(gone.contains(&on_slope), "tree inside dam body must be cleared");
        assert!(!gone.contains(&far_dry), "tree well below the dam must stay");
    }

    #[test]
    fn an_unknown_body_opens_as_a_generated_one() {
        let h: HydroDam = serde_json::from_str(r#"{"body":"Marble","spillway":10.0}"#).unwrap();
        assert_eq!((h.body, h.spillway), (DamBody::Generated, 10.0));
    }
}
