//! Medieval castle & ruin generator (`GeneratorKind::Castle`).
//!
//! Designed from direct WRP and ODOL measurements of all 6 castles on ChernarusPlus
//! (Devil's Castle, Krona, Black Mountain, Rog, Zub, Skalisty) and Branzow on Livonia:
//!
//! * Castles always crown a hilltop (+7 to +30 m prominence over the surrounding 85 m ring)
//!   and are **never flattened flat**: wall/bastion/tower models carry 8–18 m underground
//!   foundations (`castle_wall1_20` Y[-8.59..+8.59], `castle_wall2_30` Y[-10..+10],
//!   `castle_bergfrit2` Y[-18.34..+18.34]).
//! * On Chernarus, curtain walls use `_nolc` variants and breaches are capped with
//!   `castle_wall1_end1_nolc` / `end2_nolc` and low `castle_walls_5_d_nolc` rubble.
//! * `castle_stairs_nolc` stands at the exact **9.7 m** entrance offset in front of
//!   `castle_bergfrit2` with matching yaw.
//! * Livonia uses a distinct ruined style: `castle_wall3`, `castle_wall3_d_l/r`, and
//!   `castle_bastion2`.

use std::f32::consts::TAU;

use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::footprint::{Footprint, Point, Solids};
use crate::keypoints::KeyPoint;
use crate::library::new_id;
use crate::model_info::ModelDb;
use crate::objects::Obj;
use crate::town::{Area, Clearing, KeptSurfaces, Town, TownPaint};
use crate::world::{ModMode, ModShape, TerrainModifier, World};
use crate::Job;

// ---------------------------------------------------------------- vanilla model catalogue

const BERGFRIT_2: &str = r"dz\structures\specific\castles\castle_bergfrit2.p3d";
const DONJON: &str = r"dz\structures\specific\castles\castle_donjon.p3d";
const BASTION: &str = r"dz\structures\specific\castles\castle_bastion_nolc.p3d";
const GATE: &str = r"dz\structures\specific\castles\castle_gate.p3d";
const STAIRS: &str = r"dz\structures\specific\castles\castle_stairs_nolc.p3d";
const WALL1_20: &str = r"dz\structures\specific\castles\castle_wall1_20_nolc.p3d";
#[allow(dead_code)]
const WALL1_CORNER1: &str = r"dz\structures\specific\castles\castle_wall1_corner1_nolc.p3d";
const WALL1_CORNER2: &str = r"dz\structures\specific\castles\castle_wall1_corner2_nolc.p3d";
const WALL1_END1: &str = r"dz\structures\specific\castles\castle_wall1_end1_nolc.p3d";
const WALL1_END2: &str = r"dz\structures\specific\castles\castle_wall1_end2_nolc.p3d";
#[allow(dead_code)]
const WALL2_30: &str = r"dz\structures\specific\castles\castle_wall2_30_nolc.p3d";
const WALLS_5_D: &str = r"dz\structures\specific\castles\castle_walls_5_d_nolc.p3d";

const BASTION_2: &str = r"dz\structures_bliss\specific\castles\castle_bastion2.p3d";
const WALL_3: &str = r"dz\structures_bliss\specific\castles\castle_wall3.p3d";
const WALL_3_DL: &str = r"dz\structures_bliss\specific\castles\castle_wall3_d_l.p3d";
const WALL_3_DR: &str = r"dz\structures_bliss\specific\castles\castle_wall3_d_r.p3d";

const SIGN_RELIC: &str = r"dz\structures\signs\misc\sign_relic_building.p3d";
const TRAIL_ROOF: &str = r"dz\structures\residential\misc\misc_trailroof_big.p3d";
const PATH_DIRT: &str = r"dz\structures\roads\parts\path_dirt_30.p3d";
const ROCKS: [&str; 2] = [r"dz\rocks\stone4.p3d", r"dz\rocks\stone5.p3d"];
const TREES: [&str; 3] = [
    r"dz\plants\tree\t_betulapendula_2s.p3d",
    r"dz\plants\tree\t_piceaabies_2s.p3d",
    r"dz\plants\bush\b_corylusavellana_2s.p3d",
];

/// Exact measured entrance stair distance from `Castle_Bergfrit2` center (Devil's Castle & Black Mtn).
pub const BERGFRIT_STAIR_OFFSET: f32 = 9.7;

// ---------------------------------------------------------------- settings

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CastleStyle {
    Livonia,
    #[default]
    #[serde(other)]
    Chernarus,
}

impl CastleStyle {
    pub const ALL: [CastleStyle; 2] = [CastleStyle::Chernarus, CastleStyle::Livonia];
    pub fn name(self) -> &'static str {
        match self {
            CastleStyle::Chernarus => "Chernarus",
            CastleStyle::Livonia => "Livonia",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CastleSize {
    Ruin,
    Citadel,
    #[default]
    #[serde(other)]
    Keep,
}

impl CastleSize {
    pub const ALL: [CastleSize; 3] = [CastleSize::Ruin, CastleSize::Keep, CastleSize::Citadel];
    pub fn name(self) -> &'static str {
        match self {
            CastleSize::Ruin => "Hilltop ruin",
            CastleSize::Keep => "Keep and bailey",
            CastleSize::Citadel => "Double-ring citadel",
        }
    }
}

fn default_true() -> bool { true }
fn default_seed() -> u64 { 1 }
fn default_radius() -> f32 { 42.0 }
fn default_ruination() -> f32 { 0.40 }
fn default_hill() -> f32 { 0.55 }
fn default_trees() -> f32 { 0.45 }
fn default_rocks() -> f32 { 0.60 }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CastleGen {
    pub style: CastleStyle,
    pub size: CastleSize,
    #[serde(default = "default_seed")]
    pub seed: u64,
    #[serde(default = "default_radius")]
    pub radius: f32,
    /// Azimuth facing outward from the main gate (degrees). `None` picks the gentlest slope.
    pub heading: Option<f32>,
    #[serde(default = "default_ruination")]
    pub ruination: f32,
    pub outer_bailey: bool,
    #[serde(default = "default_hill")]
    pub hill_shaping: f32,
    #[serde(default = "default_trees")]
    pub courtyard_trees: f32,
    #[serde(default = "default_rocks")]
    pub rock_outcrops: f32,
    #[serde(default = "default_true")]
    pub tourist_trail: bool,
    #[serde(default = "default_true")]
    pub clear: bool,
    #[serde(default = "default_true")]
    pub paint: bool,
    #[serde(default = "default_true")]
    pub add_keypoint: bool,
    pub stone_surface: String,
}

impl Default for CastleGen {
    fn default() -> Self {
        Self::preset(CastleStyle::Chernarus, CastleSize::Keep)
    }
}

impl CastleGen {
    pub fn preset(style: CastleStyle, size: CastleSize) -> Self {
        let (radius, ruination, outer_bailey, hill_shaping) = match size {
            CastleSize::Ruin => (32.0, 0.70, false, 0.45),
            CastleSize::Keep => (42.0, 0.40, false, 0.60),
            CastleSize::Citadel => (56.0, 0.32, true, 0.80),
        };
        Self {
            style,
            size,
            seed: 1,
            radius,
            heading: None,
            ruination,
            outer_bailey,
            hill_shaping,
            courtyard_trees: 0.45,
            rock_outcrops: 0.60,
            tourist_trail: true,
            clear: true,
            paint: true,
            add_keypoint: true,
            stone_surface: String::new(),
        }
    }

    pub fn preview_model(&self) -> Option<String> {
        Some(if self.style == CastleStyle::Livonia { BASTION_2 } else { BERGFRIT_2 }.to_string())
    }
}

pub struct CastleBuilt {
    pub town: Town,
    pub hill: Option<TerrainModifier>,
    pub keypoint: Option<KeyPoint>,
    pub gate_heading: f32,
}

/// Computes local prominence of `centre` over the 85 m ring around it.
pub fn prominence(w: &World, centre: Point, ring: f32) -> f32 {
    let hc = w.height.sample(centre[0], centre[1]);
    let mut sum = 0.0f32;
    let n = 24usize;
    for i in 0..n {
        let a = i as f32 / n as f32 * TAU;
        let (s, c) = a.sin_cos();
        sum += w.height.sample(centre[0] + s * ring, centre[1] + c * ring);
    }
    hc - sum / n as f32
}

/// Picks the azimuth (degrees) with the gentlest downward slope leading away from `centre`.
pub fn gentlest_slope_heading(w: &World, centre: Point, r: f32) -> f32 {
    let mut best = 0.0f32;
    let mut best_drop = f32::MAX;
    for k in 0..24 {
        let deg = k as f32 * 15.0;
        let (s, c) = deg.to_radians().sin_cos();
        let h0 = w.height.sample(centre[0] + s * r * 0.8, centre[1] + c * r * 0.8);
        let h1 = w.height.sample(centre[0] + s * r * 2.1, centre[1] + c * r * 2.1);
        let drop = h0 - h1;
        if drop < best_drop {
            best_drop = drop;
            best = deg;
        }
    }
    best
}

fn find_layer(w: &World, wanted: &str, hints: &[&str]) -> Option<u8> {
    if !wanted.is_empty() {
        if let Some(i) = w.layers.iter().position(|l| l.name.eq_ignore_ascii_case(wanted)) {
            return Some(i as u8);
        }
    }
    w.layers
        .iter()
        .position(|l| {
            let n = l.name.to_ascii_lowercase();
            hints.iter().any(|h| n.contains(h))
        })
        .map(|i| i as u8)
}

pub fn build(w: &mut World, db: &ModelDb, area: &Area, g: &CastleGen, job: &Job) -> Result<CastleBuilt> {
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(6151) ^ 31);
    job.stage("Shaping castle hilltop and curtain walls");

    let r = g.radius.clamp(24.0, 95.0);
    let is_livonia = g.style == CastleStyle::Livonia;

    // 1. Optional gentle hilltop shaping if natural prominence is below target.
    let target_prom = match g.size { CastleSize::Citadel => 20.0, CastleSize::Keep => 14.0, CastleSize::Ruin => 10.0 } * g.hill_shaping.clamp(0.0, 1.0);
    let current_prom = prominence(w, area.centre, (r * 1.9).max(85.0));
    let hill = if g.hill_shaping > 0.01 && current_prom < target_prom {
        let lift = (target_prom - current_prom).clamp(2.0, 26.0);
        let m = TerrainModifier {
            id: new_id(),
            name: "Castle hilltop".into(),
            enabled: true,
            x: area.centre[0],
            z: area.centre[1],
            yaw: 0.0,
            shape: ModShape::Circle { radius: r * 0.95 },
            mode: ModMode::Offset,
            target: None,
            amount: lift,
            falloff: r * 1.45,
            attached: None,
            follow: false,
        };
        let rect = w.modifier_rect(&m);
        w.modifiers.push(m.clone());
        w.recompose(rect);
        Some(m)
    } else {
        None
    };

    let gate_deg = g.heading.unwrap_or_else(|| gentlest_slope_heading(w, area.centre, r));
    let (gs, gc) = gate_deg.to_radians().sin_cos();

    let mut out = Town::default();
    let mut solids = Solids::default();
    let mut paint_polys = Vec::new();
    let mut buildings = 0usize;
    let mut others = 0usize;

    let wall3_info = db.get(WALL_3);
    let wall3_step = if wall3_info.known && (wall3_info.max[0] - wall3_info.min[0]) > 1.0 {
        ((wall3_info.max[0] - wall3_info.min[0]) - 1.5).clamp(8.0, 12.5)
    } else {
        10.0
    };
    let b2_info = db.get(BASTION_2);
    let bastion2_trim = if b2_info.known && (b2_info.max[0] - b2_info.min[0]) > 1.0 {
        ((b2_info.max[0] - b2_info.min[0]) * 0.40).clamp(4.5, 7.5)
    } else {
        5.5
    };

    let height = &w.height;
    let objects = &mut w.objects;
    let edge_elev = |x: f32, z: f32, ref_h: f32| -> f32 {
        (ref_h - height.sample(x, z)).clamp(-3.5, 2.5)
    };

    let mut push_obj = |model: &str, x: f32, z: f32, yaw: f32, elev_off: f32, is_struct: bool| {
        let mid = objects.intern(model);
        out.objects.push(Obj {
            x,
            z,
            elevation: elev_off,
            yaw: yaw.rem_euclid(360.0),
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: mid,
            flags: 0,
        });
        if is_struct {
            buildings += 1;
            let info = db.get(model);
            let half = if info.known { [(info.max[0] - info.min[0]) * 0.4, (info.max[2] - info.min[2]) * 0.4] } else { [5.0, 5.0] };
            solids.push(Footprint::new([x, z], yaw, half));
        } else {
            others += 1;
        }
    };

    let mut build_ward = |cx: f32, cz: f32, rad: f32, sides: usize, is_outer: bool| {
        #[derive(Clone, Copy, PartialEq, Eq)]
        enum Corner { None, CornerPillar, Donjon, Bastion2 }

        let mut verts = Vec::with_capacity(sides);
        for i in 0..sides {
            let a = gate_deg.to_radians() + i as f32 / sides as f32 * TAU;
            let jitter = rng.gen_range(0.93..1.07);
            let (s, c) = a.sin_cos();
            verts.push([cx + s * rad * jitter, cz + c * rad * jitter]);
        }
        paint_polys.push(verts.clone());

        let ward_h = verts.iter().map(|v| height.sample(v[0], v[1])).sum::<f32>() / sides as f32;

        // Place ONLY true corner pieces on polygon vertices. `castle_bastion_nolc` is a straight-wall
        // horseshoe (`local right = ±10.5, dir = -8.3`) and is placed inline on straight wall edges.
        let mut corners = vec![Corner::None; sides];
        for i in 0..sides {
            corners[i] = if is_livonia {
                if !is_outer && (i == 2 || (g.size == CastleSize::Citadel && i == 4)) {
                    Corner::Bastion2
                } else {
                    Corner::None
                }
            } else if !is_outer && g.size == CastleSize::Keep && i == sides / 2 {
                Corner::Donjon
            } else if !is_outer && g.size == CastleSize::Citadel && (i == 2 || i == 4) {
                Corner::Donjon
            } else {
                Corner::CornerPillar
            };
        }

        // Compute outward unit normals of every edge (vertices run clockwise around center).
        let mut out_normals = Vec::with_capacity(sides);
        for i in 0..sides {
            let a = verts[i];
            let b = verts[(i + 1) % sides];
            let dx = b[0] - a[0];
            let dz = b[1] - a[1];
            let len = dx.hypot(dz).max(1e-3);
            let (ex, ez) = (dx / len, dz / len);
            // Left-hand normal of clockwise edge points OUTWARD.
            out_normals.push([-ez, ex]);
        }

        for i in 0..sides {
            let corner = corners[i];
            if corner == Corner::None {
                continue;
            }
            let n_prev = out_normals[(i + sides - 1) % sides];
            let n_next = out_normals[i];
            let bx = n_prev[0] + n_next[0];
            let bz = n_prev[1] + n_next[1];
            let bl = bx.hypot(bz).max(1e-3);
            let (ux, uz) = (bx / bl, bz / bl);
            let corner_yaw = ux.atan2(uz).to_degrees().rem_euclid(360.0);
            let (model, shift_out) = match corner {
                Corner::Donjon => (DONJON, 1.5),
                Corner::CornerPillar => (WALL1_CORNER2, 0.0),
                Corner::Bastion2 => (BASTION_2, 1.5),
                Corner::None => unreachable!(),
            };
            let px = verts[i][0] + ux * shift_out;
            let pz = verts[i][1] + uz * shift_out;
            push_obj(model, px, pz, corner_yaw, edge_elev(px, pz, ward_h), true);
        }

        let trim_for = |c: Corner| match c {
            Corner::Donjon => 6.2,
            Corner::CornerPillar => 1.4,
            Corner::Bastion2 => bastion2_trim,
            Corner::None => 0.0,
        };

        let wall_step = if is_livonia { wall3_step } else { 19.0 };
        let wall_half = wall_step * 0.5;

        let lay_span = |p0: Point, p1: Point, edge_yaw: f32, ref_h: f32, rng: &mut StdRng, push_obj: &mut dyn FnMut(&str, f32, f32, f32, f32, bool)| {
            let dx = p1[0] - p0[0];
            let dz = p1[1] - p0[1];
            let span = dx.hypot(dz);
            if span < 5.0 {
                return;
            }
            let (ex, ez) = (dx / span, dz / span);
            if span < wall_step * 0.85 {
                // Short leftover gap: fill with low rubble rather than cramming a full 20 m wall inside a bastion/gate.
                if g.ruination <= 0.001 || rng.gen_bool(0.6) {
                    let sx = (p0[0] + p1[0]) * 0.5;
                    let sz = (p0[1] + p1[1]) * 0.5;
                    let m = if is_livonia {
                        if rng.gen_bool(0.5) { WALL_3_DL } else { WALL_3_DR }
                    } else {
                        WALLS_5_D
                    };
                    push_obj(m, sx, sz, edge_yaw, edge_elev(sx, sz, ref_h), false);
                }
                return;
            }
            let n = ((span - 0.5).max(0.0) / wall_step).ceil().max(1.0) as usize;
            let mut ruined_flags = vec![false; n];
            for rf in &mut ruined_flags {
                *rf = rng.gen::<f32>() < g.ruination;
            }
            for k in 0..n {
                let d = if n == 1 {
                    span * 0.5
                } else {
                    wall_half + (span - 2.0 * wall_half) * (k as f32 / (n - 1) as f32)
                };
                let sx = p0[0] + ex * d;
                let sz = p0[1] + ez * d;
                let elev = edge_elev(sx, sz, ref_h);
                if ruined_flags[k] {
                    if rng.gen_bool(0.55) {
                        let m = if is_livonia {
                            if rng.gen_bool(0.5) { WALL_3_DL } else { WALL_3_DR }
                        } else {
                            WALLS_5_D
                        };
                        push_obj(m, sx, sz, edge_yaw, elev, false);
                    }
                } else {
                    let prev_ruin = k > 0 && ruined_flags[k - 1];
                    let next_ruin = k + 1 < n && ruined_flags[k + 1];
                    let m = if is_livonia {
                        if prev_ruin { WALL_3_DL } else if next_ruin { WALL_3_DR } else { WALL_3 }
                    } else if prev_ruin && next_ruin {
                        WALLS_5_D
                    } else if prev_ruin {
                        WALL1_END1
                    } else if next_ruin {
                        WALL1_END2
                    } else {
                        WALL1_20
                    };
                    push_obj(m, sx, sz, edge_yaw, elev, !matches!(m, WALLS_5_D));
                }
            }
        };

        let mut bastions_placed = 0usize;
        let bastion_chance = if g.size == CastleSize::Ruin { 0.40 } else { 0.75 };

        for i in 0..sides {
            let a = verts[i];
            let b = verts[(i + 1) % sides];
            let dx = b[0] - a[0];
            let dz = b[1] - a[1];
            let len = dx.hypot(dz).max(1e-3);
            let (ex, ez) = (dx / len, dz / len);
            let out_n = out_normals[i];
            // Measured on Devil's Castle: +Z faces OUTWARD (smooth stone), -Z faces INSIDE (walkway).
            let edge_yaw = (dx.atan2(dz).to_degrees() - 90.0).rem_euclid(360.0);
            let trim_s = trim_for(corners[i]);
            let trim_e = trim_for(corners[(i + 1) % sides]);
            if trim_s + trim_e >= len - 2.0 {
                continue;
            }
            let p0 = [a[0] + ex * trim_s, a[1] + ez * trim_s];
            let p1 = [b[0] - ex * trim_e, b[1] - ez * trim_e];
            let usable = (p1[0] - p0[0]).hypot(p1[1] - p0[1]);
            let ref_h = (height.sample(p0[0], p0[1]) + height.sample(p1[0], p1[1])) * 0.5;

            let force_bastion = !is_livonia
                && !is_outer
                && g.size != CastleSize::Ruin
                && bastions_placed == 0
                && (i == 1 || i == sides - 1);
            let want_bastion = !is_livonia
                && i != 0
                && usable >= 38.5
                && (force_bastion || rng.gen::<f32>() < bastion_chance);

            if i == 0 && !is_livonia {
                let gate_half = 10.0f32;
                let gate_c = if usable >= 56.0 {
                    [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5]
                } else if usable >= 37.5 {
                    [p0[0] + ex * gate_half, p0[1] + ez * gate_half]
                } else {
                    [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5]
                };
                // Compensate for castle_gate X-bbox asymmetry ([-9.48..+11.59], center ~ +1.05 m along +X).
                let gx = gate_c[0] - ex * 1.0;
                let gz = gate_c[1] - ez * 1.0;
                push_obj(GATE, gx, gz, edge_yaw, edge_elev(gx, gz, ref_h), true);
                let left_end = [gate_c[0] - ex * gate_half, gate_c[1] - ez * gate_half];
                let right_start = [gate_c[0] + ex * gate_half, gate_c[1] + ez * gate_half];
                lay_span(p0, left_end, edge_yaw, ref_h, &mut rng, &mut push_obj);
                lay_span(right_start, p1, edge_yaw, ref_h, &mut rng, &mut push_obj);
            } else if want_bastion {
                let bastion_half = 10.5f32;
                let bastion_c = if usable >= 58.0 {
                    [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5]
                } else if i % 2 == 1 {
                    [p0[0] + ex * bastion_half, p0[1] + ez * bastion_half]
                } else {
                    [p1[0] - ex * bastion_half, p1[1] - ez * bastion_half]
                };
                // Inline semicircular bastion: open U-arch faces inward (-out_n), side cheeks at ±10.5 m align flush.
                let bx = bastion_c[0] + out_n[0] * 8.3;
                let bz = bastion_c[1] + out_n[1] * 8.3;
                push_obj(BASTION, bx, bz, edge_yaw, edge_elev(bx, bz, ref_h), true);
                bastions_placed += 1;
                let left_end = [bastion_c[0] - ex * bastion_half, bastion_c[1] - ez * bastion_half];
                let right_start = [bastion_c[0] + ex * bastion_half, bastion_c[1] + ez * bastion_half];
                lay_span(p0, left_end, edge_yaw, ref_h, &mut rng, &mut push_obj);
                lay_span(right_start, p1, edge_yaw, ref_h, &mut rng, &mut push_obj);
            } else {
                lay_span(p0, p1, edge_yaw, ref_h, &mut rng, &mut push_obj);
            }
        }
        verts
    };

    let sides = if g.size == CastleSize::Citadel { 6 } else { 5 };
    let inner_verts = build_ward(area.centre[0], area.centre[1], r, sides, false);
    let has_outer = g.outer_bailey || g.size == CastleSize::Citadel;
    let outer_r = (r * 1.65).max(r + 28.0);
    let clear_verts = if has_outer {
        build_ward(area.centre[0], area.centre[1], outer_r, 7, true)
    } else {
        inner_verts
    };

    job.check()?;
    job.stage("Placing keep, entrance stairs and surroundings");

    // 2. Keep (Bergfrit2) + mandatory Castle_Stairs_nolc at exact 9.7 m offset.
    let keep_x = area.centre[0] - gs * r * 0.22;
    let keep_z = area.centre[1] - gc * r * 0.22;
    if is_livonia {
        push_obj(BASTION_2, keep_x, keep_z, gate_deg, 0.0, true);
    } else {
        push_obj(BERGFRIT_2, keep_x, keep_z, gate_deg, 0.0, true);
        let sx = keep_x + gs * BERGFRIT_STAIR_OFFSET;
        let sz = keep_z + gc * BERGFRIT_STAIR_OFFSET;
        let stair_elev = (height.sample(keep_x, keep_z) - height.sample(sx, sz)).clamp(-2.5, 2.5);
        push_obj(STAIRS, sx, sz, gate_deg, stair_elev, true);
    }

    // 3. Tourist trail + relic sign + trail shelter at the gentle approach slope.
    if g.tourist_trail {
        let base_d = if has_outer { outer_r + 12.0 } else { r * 1.05 };
        for k in 0..4 {
            let d = base_d + k as f32 * 24.0;
            let px = area.centre[0] + gs * d;
            let pz = area.centre[1] + gc * d;
            push_obj(PATH_DIRT, px, pz, gate_deg, 0.0, false);
        }
        let sx = area.centre[0] + gs * (base_d + 16.0) + gc * 6.5;
        let sz = area.centre[1] + gc * (base_d + 16.0) - gs * 6.5;
        push_obj(SIGN_RELIC, sx, sz, gate_deg + 180.0, 0.0, false);
        let rx = area.centre[0] + gs * (base_d + 28.0) - gc * 8.0;
        let rz = area.centre[1] + gc * (base_d + 28.0) + gs * 8.0;
        push_obj(TRAIL_ROOF, rx, rz, gate_deg + 90.0, 0.0, false);
    }

    // 4. Steep slope rock outcrops.
    let n_rocks = (g.rock_outcrops.clamp(0.0, 1.0) * 26.0).round() as usize;
    for _ in 0..n_rocks {
        let a = rng.gen_range(0.0..TAU);
        let dist = r * rng.gen_range(0.95..1.60);
        let (s, c) = a.sin_cos();
        push_obj(ROCKS[rng.gen_range(0..ROCKS.len())], area.centre[0] + s * dist, area.centre[1] + c * dist, rng.gen_range(0.0..360.0), -0.4, false);
    }

    // 5. Overgrown courtyard trees & bushes.
    let n_trees = (g.courtyard_trees.clamp(0.0, 1.0) * 18.0).round() as usize;
    for _ in 0..n_trees {
        let a = rng.gen_range(0.0..TAU);
        let dist = rng.gen_range(0.0..r * 0.72);
        let (s, c) = a.sin_cos();
        let tx = area.centre[0] + s * dist;
        let tz = area.centre[1] + c * dist;
        if (tx - keep_x).hypot(tz - keep_z) < 13.0 {
            continue;
        }
        push_obj(TREES[rng.gen_range(0..TREES.len())], tx, tz, rng.gen_range(0.0..360.0), 0.0, false);
    }

    if g.clear {
        out.cleared = Clearing::new(vec![clear_verts], Vec::new(), KeptSurfaces::default());
    }
    if g.paint {
        if let Some(layer) = find_layer(w, &g.stone_surface, &["cp_grass", "en_grass", "sa_grass", "grass"]) {
            out.paint.push(TownPaint { layer, polygons: paint_polys });
        }
    }

    let keypoint = g.add_keypoint.then(|| KeyPoint {
        name: format!("Castle_{}", g.seed),
        kind: "Ruin".into(),
        properties: String::new(),
        x: area.centre[0],
        z: area.centre[1],
        angle: gate_deg,
        width: r,
        height: r,
        show: true,
        text: "Castle Ruins".into(),
    });

    out.homes = buildings;
    out.others = others;
    Ok(CastleBuilt {
        town: out,
        hill,
        keypoint,
        gate_heading: gate_deg,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    fn hilltop_world() -> World {
        World::new(WorldMeta::new("castle_test", 256, 4.0), 200.0)
    }

    #[test]
    fn bergfrit_always_has_stairs_at_9_7m() {
        let mut w = hilltop_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([512.0, 512.0], 80.0);
        let g = CastleGen::preset(CastleStyle::Chernarus, CastleSize::Keep);
        let res = build(&mut w, &db, &area, &g, &Job::default()).unwrap();
        let keep = res.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == BERGFRIT_2).expect("keep");
        let stair = res.town.objects.iter().find(|o| w.objects.models[o.model as usize].path == STAIRS).expect("stairs");
        let d = (keep.x - stair.x).hypot(keep.z - stair.z);
        assert!((d - BERGFRIT_STAIR_OFFSET).abs() < 0.05, "stair distance was {d}");
        assert!((keep.yaw - stair.yaw).abs() < 0.05, "yaw mismatch");
        assert!(res.hill.is_some());
        assert!(res.keypoint.is_some_and(|k| k.kind == "Ruin"));
    }

    #[test]
    fn livonia_style_uses_wall3_and_bastion2() {
        let mut w = hilltop_world();
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([512.0, 512.0], 80.0);
        let g = CastleGen::preset(CastleStyle::Livonia, CastleSize::Keep);
        let res = build(&mut w, &db, &area, &g, &Job::default()).unwrap();
        let has_b2 = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == BASTION_2);
        let has_w3 = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == WALL_3);
        let has_berg = res.town.objects.iter().any(|o| w.objects.models[o.model as usize].path == BERGFRIT_2);
        assert!(has_b2 && has_w3 && !has_berg);
    }

    #[test]
    fn curtain_walls_and_bastions_face_outward_and_paint_grass() {
        let mut w = hilltop_world();
        let sl = |name: &str| crate::world::SurfaceLayer { name: name.into(), texture: String::new(), material: String::new(), color: [0, 0, 0] };
        w.layers = vec![sl("concrete"), sl("gravel"), sl("cp_grass")];
        let db = ModelDb::new(std::path::PathBuf::new());
        let area = Area::round([512.0, 512.0], 80.0);
        let g = CastleGen { ruination: 0.0, ..CastleGen::preset(CastleStyle::Chernarus, CastleSize::Keep) };
        let res = build(&mut w, &db, &area, &g, &Job::default()).unwrap();

        let mut checked = 0;
        for o in &res.town.objects {
            let p = &w.objects.models[o.model as usize].path;
            if p == WALL1_20 || p == WALL2_30 || p == BASTION {
                let (sy, cy) = o.yaw.to_radians().sin_cos();
                let rx = o.x - area.centre[0];
                let rz = o.z - area.centre[1];
                let dot = sy * rx + cy * rz;
                assert!(dot > 0.0, "{p} at ({rx:.1},{rz:.1}) yaw={:.1} faces inward (dot={dot:.1})", o.yaw);
                checked += 1;
            }
        }
        assert!(checked >= 4, "expected curtain walls/bastions, checked {checked}");
        assert_eq!(res.town.paint.first().map(|p| p.layer), Some(2), "auto ground must select grass layer");
    }

    #[test]
    fn bastions_sit_inline_with_walls_and_uniform_elevation() {
        let db = ModelDb::new(std::path::PathBuf::new());
        for size in [CastleSize::Keep, CastleSize::Citadel] {
            let mut w = hilltop_world();
            let area = Area::round([512.0, 512.0], 80.0);
            let g = CastleGen {
                ruination: 0.0,
                hill_shaping: 0.0,
                ..CastleGen::preset(CastleStyle::Chernarus, size)
            };
            let res = build(&mut w, &db, &area, &g, &Job::default()).unwrap();
            let walls: Vec<&Obj> = res
                .town
                .objects
                .iter()
                .filter(|o| w.objects.models[o.model as usize].path == WALL1_20)
                .collect();
            let bastions: Vec<&Obj> = res
                .town
                .objects
                .iter()
                .filter(|o| w.objects.models[o.model as usize].path == BASTION)
                .collect();
            let gates: Vec<&Obj> = res
                .town
                .objects
                .iter()
                .filter(|o| w.objects.models[o.model as usize].path == GATE)
                .collect();
            let corners = res
                .town
                .objects
                .iter()
                .filter(|o| w.objects.models[o.model as usize].path == WALL1_CORNER2)
                .count();

            assert!(!bastions.is_empty(), "{size:?} must place at least one inline bastion");
            assert!(corners >= 2, "{size:?} must place corner pillars at vertices, got {corners}");

            for b in &bastions {
                let nearest = walls
                    .iter()
                    .min_by(|a, c| {
                        (a.x - b.x)
                            .hypot(a.z - b.z)
                            .total_cmp(&(c.x - b.x).hypot(c.z - b.z))
                    })
                    .expect("wall near bastion");
                let dyaw = ((nearest.yaw - b.yaw + 540.0) % 360.0) - 180.0;
                assert!(dyaw.abs() < 1.0, "{size:?} bastion yaw {} != nearest wall yaw {} (dyaw={dyaw:.2})", b.yaw, nearest.yaw);
                for wall in &walls {
                    let d = (wall.x - b.x).hypot(wall.z - b.z);
                    assert!(d >= 17.5, "{size:?} wall too close to bastion center: {d:.2} m");
                }
                assert!(b.elevation.abs() < 0.1, "{size:?} bastion elevation {} != 0 on flat ground", b.elevation);
            }
            for wall in &walls {
                assert!(wall.elevation.abs() < 0.1, "{size:?} wall elevation {} != 0 on flat ground", wall.elevation);
            }
            for gate in &gates {
                assert!(gate.elevation.abs() < 0.1, "{size:?} gate elevation {} != 0 on flat ground", gate.elevation);
            }
        }
    }
}
