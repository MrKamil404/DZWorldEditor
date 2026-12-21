//! Procedural underground passages (caves, timbered mine adits, concrete bunkers) and custom
//! underground kits (`kit:<file>` of kind `"underground"`), generated along polylines.
//!
//! Each generated passage writes its MLOD `.p3d` models, materials and `config.cpp`
//! (`HouseNoDestruct` classes) into `P:\<map id>\generated_underground` (packed into
//! `generated_underground.pbo` at Build, like `generated_snow`), places the pieces into
//! `World::objects` with `FLAG_ABSOLUTE | FLAG_UNDERGROUND`, optionally cuts terrain holes at open
//! entrances with a terrain-matched ground collar, and feeds `cfgundergroundtriggers.json` so
//! DayZ switches to underground lighting inside.

use crate::fsutil::atomic_write;
use crate::objects::{Obj, ObjectStore, FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use crate::road_net::kit::{self, Kit};
use crate::road_net::structure::{Builder, V};
use crate::road_net::Piece;
use crate::terrain::Heightmap;
use crate::world::World;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

/// Folder under `P:\<map id>\` where generated underground models are written and packed.
pub const FOLDER: &str = "generated_underground";

const ROCK_GREY: &str = "dz\\rocks\\data\\maintextures\\Rock_grey_co.paa";
const ROCK_MID: &str = "dz\\rocks\\data\\maintextures\\rock_mid_co.paa";
const ROCK_NOHQ: &str = "dz\\rocks\\data\\maintextures\\rock_nohq.paa";
const GRAVEL_TEX: &str = "dz\\rocks\\data\\maintextures\\terrain\\cp_gravel_co.paa";
const GRAVEL_NOHQ: &str = "dz\\rocks\\data\\maintextures\\terrain\\cp_gravel_nohq.paa";
const GROUND_TEX: &str = "dz\\structures\\data\\dirt\\ground_02_co.paa";
const GROUND_NOHQ: &str = "dz\\structures\\data\\dirt\\ground_01_nohq.paa";
const TIMBER_POST: &str = "dz\\structures\\data\\wood\\wood_barkstripped_co.paa";
const TIMBER_PLANK: &str = "dz\\structures\\data\\wood\\wood_planks_brown_old_co.paa";
const TIMBER_PLANK_NOHQ: &str = "dz\\structures\\data\\wood\\wood_planks_brown_old_nohq.paa";
const TIMBER_PLANK_SMDI: &str = "dz\\structures\\data\\wood\\wood_planks_smdi.paa";
const CONCRETE_WALL: &str = "dz\\structures\\data\\concrete\\concrete_dirty_co.paa";
const CONCRETE_WALL_NOHQ: &str = "dz\\structures\\data\\concrete\\concrete_dirty_nohq.paa";
const CONCRETE_WALL_SMDI: &str = "dz\\structures\\data\\concrete\\concrete_dirty_dtsmdi.paa";
const CONCRETE_FLOOR: &str = "dz\\structures\\data\\concrete\\concrete_panels_dirty_co.paa";
const CONCRETE_FLOOR_NOHQ: &str = "dz\\structures\\data\\concrete\\concrete_panels_dirty_nohq.paa";
const CONCRETE_FLOOR_SMDI: &str = "dz\\structures\\data\\concrete\\concrete_panels_dirty_smdi.paa";
const METAL_RUST: &str = "dz\\structures\\data\\metal\\metalrust1_co.paa";
const METAL_RUST_NOHQ: &str = "dz\\structures\\data\\metal\\metalrust1_nohq.paa";
const METAL_RUST_SMDI: &str = "dz\\structures\\data\\metal\\rusty_metal_dtsmdi.paa";
const LAMP_GLOW: &str = "#(argb,8,8,3)color(1.0,0.88,0.62,1.0,co)";

/// Built-in look of an underground passage when no custom kit is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UndergroundStyle {
    #[default]
    Cave,
    Mine,
    Bunker,
}

impl UndergroundStyle {
    pub const ALL: [UndergroundStyle; 3] = [UndergroundStyle::Cave, UndergroundStyle::Mine, UndergroundStyle::Bunker];
    pub fn name(self) -> &'static str {
        match self {
            UndergroundStyle::Cave => "Natural rock cave",
            UndergroundStyle::Mine => "Timbered mine adit",
            UndergroundStyle::Bunker => "Concrete bunker",
        }
    }
}

/// Settings of an underground passage generator laid along a polyline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UndergroundGen {
    pub style: UndergroundStyle,
    /// Custom underground kit (`kit:<file>`), or empty to use `style`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub kit: String,
    /// Clear interior width, m.
    pub width: f32,
    /// Clear interior height at the crown, m.
    pub height: f32,
    /// Start of the polyline emerges as an open entrance portal.
    pub open_start: bool,
    /// End of the polyline emerges as an open entrance portal (false = dead-end cave/mine).
    pub open_end: bool,
    /// Floor slope into the hill for single-entrance passages, % (negative = descending).
    pub grade: f32,
    /// Organic rock displacement (0 = smooth, 1 = rugged cave rock).
    pub roughness: f32,
    /// Distance between timber mine frames or concrete bunker ribs, m.
    pub timber_spacing: f32,
    /// Lay narrow-gauge mine rails (0.75 m) along the floor.
    pub mine_rails: bool,
    /// Place warm glowing lamp fixtures along the passage.
    pub lamps: bool,
    /// Cut terrain holes at open entrances and add a terrain-matched collar.
    pub cut_holes: bool,
    /// Add underground darkness & transition triggers to `cfgundergroundtriggers.json`.
    pub underground_trigger: bool,
    pub seed: u32,
}

impl Default for UndergroundGen {
    fn default() -> Self {
        Self::mine()
    }
}

impl UndergroundGen {
    pub fn cave() -> Self {
        Self {
            style: UndergroundStyle::Cave,
            kit: String::new(),
            width: 5.0,
            height: 4.0,
            open_start: true,
            open_end: false,
            grade: -3.0,
            roughness: 0.65,
            timber_spacing: 3.0,
            mine_rails: false,
            lamps: false,
            cut_holes: true,
            underground_trigger: true,
            seed: 1,
        }
    }

    pub fn mine() -> Self {
        Self {
            style: UndergroundStyle::Mine,
            kit: String::new(),
            width: 3.8,
            height: 3.3,
            open_start: true,
            open_end: false,
            grade: -1.5,
            roughness: 0.35,
            timber_spacing: 2.6,
            mine_rails: true,
            lamps: true,
            cut_holes: true,
            underground_trigger: true,
            seed: 1,
        }
    }

    pub fn bunker() -> Self {
        Self {
            style: UndergroundStyle::Bunker,
            kit: String::new(),
            width: 4.2,
            height: 3.5,
            open_start: true,
            open_end: true,
            grade: 0.0,
            roughness: 0.0,
            timber_spacing: 4.0,
            mine_rails: false,
            lamps: true,
            cut_holes: true,
            underground_trigger: true,
            seed: 1,
        }
    }
}

/// Whether a model path belongs to `generated_underground`.
pub fn is_underground(model: &str) -> bool {
    let lower = model.to_ascii_lowercase().replace('/', "\\");
    lower.contains(&format!("\\{FOLDER}\\"))
}

/// Result of running an underground generator on a polyline.
pub struct Generated {
    pub objects: Vec<Obj>,
    pub models: Vec<String>,
    pub holes: Vec<[u32; 2]>,
}

/// Sampled 3D spine of an underground passage: `(arc_s, [x, z], forward_xz, floor_y)`.
#[derive(Clone, Copy, Debug)]
struct SpineSample {
    s: f64,
    p: [f64; 2],
    h: [f64; 2],
    y: f64,
}

/// Resamples a polyline with Catmull-Rom smoothing and computes its 3D floor elevation profile.
/// When `pt_ys` provides explicit 3D heights (e.g. a sunk shape), the passage follows those
/// heights directly; otherwise it computes an automatic underground profile from `grade`.
fn build_spine(pts: &[[f32; 2]], pt_ys: Option<&[f32]>, height: &Heightmap, g: &UndergroundGen) -> Vec<SpineSample> {
    if pts.len() < 2 {
        return Vec::new();
    }
    let has_ys = pt_ys.is_some_and(|ys| ys.len() == pts.len() && ys.iter().all(|y| y.is_finite()));
    let raw: Vec<[f64; 2]> = pts.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let raw_y: Vec<f64> = if has_ys {
        pt_ys.unwrap().iter().map(|&y| y as f64).collect()
    } else {
        Vec::new()
    };
    let step = match g.style {
        UndergroundStyle::Cave => 1.0,
        UndergroundStyle::Mine => 1.25,
        UndergroundStyle::Bunker => 1.5,
    };
    // Smooth corners with Catmull-Rom subdivision.
    let mut dense: Vec<[f64; 2]> = Vec::new();
    let mut dense_y: Vec<f64> = Vec::new();
    for i in 0..raw.len() - 1 {
        let i0 = i.saturating_sub(1);
        let i1 = i;
        let i2 = i + 1;
        let i3 = (i + 2).min(raw.len() - 1);
        let (p0, p1, p2, p3) = (raw[i0], raw[i1], raw[i2], raw[i3]);
        let seg_len = (p2[0] - p1[0]).hypot(p2[1] - p1[1]);
        let subs = (seg_len / step).ceil().max(1.0) as usize;
        for k in 0..subs {
            let t = k as f64 / subs as f64;
            let t2 = t * t;
            let t3 = t2 * t;
            let cr = |a: f64, b: f64, c: f64, d: f64| {
                0.5 * ((2.0 * b) + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3)
            };
            let q = [cr(p0[0], p1[0], p2[0], p3[0]), cr(p0[1], p1[1], p2[1], p3[1])];
            if dense.last().is_none_or(|prev| (q[0] - prev[0]).hypot(q[1] - prev[1]) > 0.25) {
                dense.push(q);
                if has_ys {
                    dense_y.push(cr(raw_y[i0], raw_y[i1], raw_y[i2], raw_y[i3]));
                }
            }
        }
    }
    if let Some(&last) = raw.last() {
        if dense.last().is_none_or(|prev| (last[0] - prev[0]).hypot(last[1] - prev[1]) > 0.1) {
            dense.push(last);
            if has_ys {
                dense_y.push(*raw_y.last().unwrap());
            }
        }
    }
    if dense.len() < 2 {
        return Vec::new();
    }
    let mut arc = vec![0.0f64; dense.len()];
    for i in 1..dense.len() {
        arc[i] = arc[i - 1] + (dense[i][0] - dense[i - 1][0]).hypot(dense[i][1] - dense[i - 1][1]);
    }
    let total = *arc.last().unwrap_or(&0.0);
    if total < 2.0 {
        return Vec::new();
    }
    let mut ys: Vec<f64> = if has_ys {
        dense_y
    } else {
        let sample_h = |p: [f64; 2]| height.sample(p[0] as f32, p[1] as f32) as f64;
        let y_start = sample_h(dense[0]);
        let y_end = sample_h(*dense.last().unwrap());
        let grade = (g.grade.clamp(-15.0, 15.0) as f64) / 100.0;
        let clear_h = g.height.clamp(2.2, 8.0) as f64 + 1.0;

        dense
            .iter()
            .zip(&arc)
            .map(|(&p, &s)| {
                let t = s / total;
                let raw_y = match (g.open_start, g.open_end) {
                    (true, true) => y_start + (y_end - y_start) * t,
                    (true, false) => y_start + s * grade,
                    (false, true) => y_end + (total - s) * grade,
                    (false, false) => y_start.min(y_end) - clear_h - 1.5,
                };
                // Keep interior ceiling safely below the terrain surface once past open portals.
                let near_start = g.open_start && s < 7.0;
                let near_end = g.open_end && (total - s) < 7.0;
                if near_start || near_end {
                    raw_y
                } else {
                    let ground = sample_h(p);
                    let blend_s = if g.open_start { smoothstep(5.0, 12.0, s) } else { 1.0 };
                    let blend_e = if g.open_end { smoothstep(5.0, 12.0, total - s) } else { 1.0 };
                    let blend = blend_s.min(blend_e);
                    let max_y = ground - clear_h;
                    raw_y.min(raw_y + (max_y - raw_y) * blend)
                }
            })
            .collect()
    };
    // Smooth the floor elevation slightly so there are no sharp kinks.
    for _ in 0..2 {
        let prev = ys.clone();
        for i in 1..ys.len() - 1 {
            ys[i] = 0.25 * prev[i - 1] + 0.5 * prev[i] + 0.25 * prev[i + 1];
        }
    }

    let mut out = Vec::with_capacity(dense.len());
    for i in 0..dense.len() {
        let a = dense[i.saturating_sub(1)];
        let b = dense[(i + 1).min(dense.len() - 1)];
        let dx = b[0] - a[0];
        let dz = b[1] - a[1];
        let l = dx.hypot(dz).max(1e-6);
        out.push(SpineSample { s: arc[i], p: dense[i], h: [dx / l, dz / l], y: ys[i] });
    }
    out
}

fn eval_spine(spine: &[SpineSample], s: f64) -> ([f64; 2], [f64; 2], f64) {
    if spine.is_empty() {
        return ([0.0, 0.0], [1.0, 0.0], 0.0);
    }
    let last = spine.last().unwrap();
    if s <= 0.0 {
        return (spine[0].p, spine[0].h, spine[0].y);
    }
    if s >= last.s {
        return (last.p, last.h, last.y);
    }
    let k = spine.partition_point(|x| x.s < s).clamp(1, spine.len() - 1);
    let a = spine[k - 1];
    let b = spine[k];
    let t = ((s - a.s) / (b.s - a.s).max(1e-6)).clamp(0.0, 1.0);
    let p = [a.p[0] + (b.p[0] - a.p[0]) * t, a.p[1] + (b.p[1] - a.p[1]) * t];
    let hx = a.h[0] + (b.h[0] - a.h[0]) * t;
    let hz = a.h[1] + (b.h[1] - a.h[1]) * t;
    let hl = hx.hypot(hz).max(1e-6);
    let y = a.y + (b.y - a.y) * t;
    (p, [hx / hl, hz / hl], y)
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deterministic 3D smooth value noise in `[-1, 1]` for organic cave rock surfaces.
fn noise3(x: f64, y: f64, z: f64, seed: u32) -> f64 {
    let hash = |ix: i64, iy: i64, iz: i64| -> f64 {
        let mut h = (ix as u64).wrapping_mul(374761393)
            ^ (iy as u64).wrapping_mul(668265263)
            ^ (iz as u64).wrapping_mul(2147483647)
            ^ (seed as u64).wrapping_mul(1274126177);
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        h ^= h >> 16;
        (h & 0xFFFF) as f64 / 32767.5 - 1.0
    };
    let (ix, iy, iz) = (x.floor() as i64, y.floor() as i64, z.floor() as i64);
    let (fx, fy, fz) = (x - ix as f64, y - iy as f64, z - iz as f64);
    let (ux, uy, uz) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy), fz * fz * (3.0 - 2.0 * fz));
    let mut sum = 0.0;
    for dz in 0..=1 {
        let wz = if dz == 0 { 1.0 - uz } else { uz };
        for dy in 0..=1 {
            let wy = if dy == 0 { 1.0 - uy } else { uy };
            for dx in 0..=1 {
                let wx = if dx == 0 { 1.0 - ux } else { ux };
                sum += wx * wy * wz * hash(ix + dx, iy + dy, iz + dz);
            }
        }
    }
    sum
}

fn rock_noise(x: f64, y: f64, z: f64, seed: u32) -> f64 {
    // Macro cavern bulges + sharp ridged facets + horizontal sedimentary rock strata.
    let macro_n = noise3(x * 0.24, y * 0.24, z * 0.24, seed);
    let ridge1 = 1.0 - noise3(x * 0.72, y * 0.85, z * 0.72, seed.wrapping_add(19)).abs() * 2.0;
    let ridge2 = 1.0 - noise3(x * 1.65, y * 1.85, z * 1.65, seed.wrapping_add(47)).abs() * 2.0;
    let strata = (y * 2.4 + noise3(x * 0.35, y * 0.35, z * 0.35, seed.wrapping_add(83)) * 2.6).sin();
    0.42 * macro_n + 0.30 * ridge1 + 0.16 * ridge2 + 0.12 * strata
}

/// Geometric face normal oriented in the same hemisphere as `hint`.
fn oriented_normal(a: V, b: V, c: V, hint: V) -> V {
    let e1 = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    let e2 = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
    let n = [
        e1[1] * e2[2] - e1[2] * e2[1],
        e1[2] * e2[0] - e1[0] * e2[2],
        e1[0] * e2[1] - e1[1] * e2[0],
    ];
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len < 1e-6 {
        return hint;
    }
    let dot = n[0] * hint[0] + n[1] * hint[1] + n[2] * hint[2];
    let s = if dot >= 0.0 { 1.0 / len } else { -1.0 / len };
    [n[0] * s, n[1] * s, n[2] * s]
}

/// Adds a faceted, irregular rock boulder/outcrop centred at `center` with radii `[rx, ry, rz]`.
fn add_rock_boulder(b: &mut Builder, s: f64, skin: crate::road_net::structure::Skin, center: V, radii: [f64; 3], seed: u32, with_hull: bool) {
    // 3 rings (bottom, equator, top) + north/south poles = organic 18-vertex rock block.
    let mut ring_bot = Vec::with_capacity(6);
    let mut ring_top = Vec::with_capacity(6);
    let jitter = |dx: f64, dy: f64, dz: f64| -> V {
        let px = center[0] + dx * radii[0];
        let py = center[1] + dy * radii[1];
        let pz = center[2] + dz * radii[2];
        let n = 1.0 + 0.32 * rock_noise(px * 0.9, py * 0.9, pz * 0.9, seed);
        [center[0] + dx * radii[0] * n, center[1] + dy * radii[1] * n, center[2] + dz * radii[2] * n]
    };
    let pole_bot = jitter(0.0, -1.0, 0.0);
    let pole_top = jitter(0.0, 1.0, 0.0);
    for i in 0..6 {
        let a = (i as f64 / 6.0) * std::f64::consts::TAU + (seed as f64 * 0.37);
        ring_bot.push(jitter(a.cos() * 0.95, -0.38, a.sin() * 0.95));
        let a2 = a + std::f64::consts::PI / 6.0;
        ring_top.push(jitter(a2.cos() * 0.85, 0.42, a2.sin() * 0.85));
    }
    let tri_face = |b: &mut Builder, p0: V, p1: V, p2: V| {
        let mx = (p0[0] + p1[0] + p2[0]) / 3.0;
        let my = (p0[1] + p1[1] + p2[1]) / 3.0;
        let mz = (p0[2] + p1[2] + p2[2]) / 3.0;
        let out = [mx - center[0], my - center[1], mz - center[2]];
        let n = oriented_normal(p0, p1, p2, out);
        let uv = [
            [p0[0] + p0[2], p0[1]],
            [p1[0] + p1[2], p1[1]],
            [p2[0] + p2[2], p2[1]],
        ];
        b.face(s, skin, &[p0, p1, p2], &uv, n, false);
    };
    for i in 0..6 {
        let j = (i + 1) % 6;
        tri_face(b, pole_bot, ring_bot[j], ring_bot[i]);
        tri_face(b, ring_bot[i], ring_bot[j], ring_top[i]);
        tri_face(b, ring_bot[j], ring_top[j], ring_top[i]);
        tri_face(b, pole_top, ring_top[i], ring_top[j]);
    }
    if with_hull {
        let rx = radii[0] * 0.72;
        let ry = radii[1] * 0.72;
        let rz = radii[2] * 0.72;
        let c = center;
        b.hull(s, [
            [c[0] - rx, c[1] - ry, c[2] - rz], [c[0] + rx, c[1] - ry, c[2] - rz],
            [c[0] + rx, c[1] - ry, c[2] + rz], [c[0] - rx, c[1] - ry, c[2] + rz],
            [c[0] - rx, c[1] + ry, c[2] - rz], [c[0] + rx, c[1] + ry, c[2] - rz],
            [c[0] + rx, c[1] + ry, c[2] + rz], [c[0] - rx, c[1] + ry, c[2] + rz],
        ]);
    }
}

/// Captures the map's surface mask + satellite around `pts` so the ground patches cut around
/// underground portals match the surrounding hillside seamlessly (same as road tunnels).
pub fn capture_look(w: &World, pts: &[[f32; 2]]) -> Option<crate::road_net::structure::Look> {
    if pts.is_empty() {
        return None;
    }
    let size = w.meta.size_m() as f64;
    let margin = 32.0;
    let (mut x0, mut z0, mut x1, mut z1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for p in pts {
        x0 = x0.min(p[0] as f64);
        z0 = z0.min(p[1] as f64);
        x1 = x1.max(p[0] as f64);
        z1 = z1.max(p[1] as f64);
    }
    let lo = [(x0 - margin).clamp(0.0, size), (z0 - margin).clamp(0.0, size)];
    let hi = [(x1 + margin).clamp(0.0, size), (z1 + margin).clamp(0.0, size)];
    if hi[0] - lo[0] < 1.0 || hi[1] - lo[1] < 1.0 {
        return None;
    }
    Some(crate::road_net::structure::Look::of(w, lo, hi))
}

/// Builds the 3D pieces for an underground passage along `pts` (either built-in style or custom
/// kit `kit`). Optional `pt_ys` supplies explicit 3D heights per vertex (from a sunk/raised shape).
pub fn build_pieces(pts: &[[f32; 2]], height: &Heightmap, g: &UndergroundGen, kit: Option<(&str, &Kit)>, map_id: &str) -> (Vec<Piece>, Vec<[u32; 2]>) {
    build_pieces_with_look(pts, None, height, g, kit, None, None, map_id)
}

pub fn build_pieces_3d(
    pts: &[[f32; 2]],
    pt_ys: Option<&[f32]>,
    height: &Heightmap,
    g: &UndergroundGen,
    kit: Option<(&str, &Kit)>,
    map_id: &str,
) -> (Vec<Piece>, Vec<[u32; 2]>) {
    build_pieces_with_look(pts, pt_ys, height, g, kit, None, None, map_id)
}

fn build_pieces_with_look(
    pts: &[[f32; 2]],
    pt_ys: Option<&[f32]>,
    height: &Heightmap,
    g: &UndergroundGen,
    kit: Option<(&str, &Kit)>,
    look: Option<&crate::road_net::structure::Look>,
    textures: Option<&crate::road_net::junction::Textures>,
    map_id: &str,
) -> (Vec<Piece>, Vec<[u32; 2]>) {
    let spine = build_spine(pts, pt_ys, height, g);
    if spine.len() < 2 {
        return (Vec::new(), Vec::new());
    }
    let total = spine.last().unwrap().s;
    let folder = format!("{}\\{FOLDER}", map_id.to_ascii_lowercase());
    let mut pieces = if let Some((name, k)) = kit {
        let frame = |s: f64| eval_spine(&spine, s);
        kit::underground(k, name, &folder, total, g.open_start, g.open_end, &frame)
    } else {
        build_builtin(&spine, height, g, map_id)
    };
    let mut holes = Vec::new();
    if g.cut_holes {
        let half_w = kit.map_or(g.width as f64 * 0.5, |(_, k)| k.manifest.half as f64).max(1.2);
        let h_clear = g.height.clamp(2.2, 8.0) as f64;
        holes = passage_holes(&spine, half_w, h_clear, g, height);
        if !holes.is_empty() {
            pieces.extend(ground_around(&spine, half_w, h_clear, g, &holes, height, look, textures, map_id));
        }
    }
    for p in &mut pieces {
        p.underground = true;
    }
    (pieces, holes)
}

/// Builds a realistic built-in Cave, Mine adit, or Concrete Bunker along `spine`.
fn build_builtin(spine: &[SpineSample], height: &Heightmap, g: &UndergroundGen, map_id: &str) -> Vec<Piece> {
    let total = spine.last().unwrap().s;
    let hw = (g.width.clamp(2.2, 12.0) as f64) * 0.5;
    let hh = g.height.clamp(2.4, 8.0) as f64;
    let rough = g.roughness.clamp(0.0, 1.0) as f64;
    let penetration = match g.style {
        UndergroundStyle::Bunker => "concrete",
        _ => "granite",
    };
    let mut b = Builder::new(map_id, total, penetration).in_folder(map_id, FOLDER);

    let (wall_skin, floor_skin, rw_surface) = match g.style {
        UndergroundStyle::Cave => (
            b.skin_files("ug_rock_grey", ROCK_GREY, ROCK_NOHQ, "", "", 3.5, [0.08; 3], 18, (1.0, 0.2), true),
            b.skin_files("ug_gravel", GRAVEL_TEX, GRAVEL_NOHQ, "", "", 3.2, [0.06; 3], 15, (1.0, 0.2), true),
            "gravel_large_ext",
        ),
        UndergroundStyle::Mine => (
            b.skin_files("ug_rock_mid", ROCK_MID, ROCK_NOHQ, "", "", 3.5, [0.08; 3], 18, (1.0, 0.2), true),
            b.skin_files("ug_ground", GROUND_TEX, GROUND_NOHQ, "", "", 3.0, [0.06; 3], 15, (1.0, 0.2), true),
            "gravel_large_ext",
        ),
        UndergroundStyle::Bunker => (
            b.skin_files("ug_conc_wall", CONCRETE_WALL, CONCRETE_WALL_NOHQ, "", CONCRETE_WALL_SMDI, 4.0, [0.18; 3], 25, (1.2, 0.2), true),
            b.skin_files("ug_conc_floor", CONCRETE_FLOOR, CONCRETE_FLOOR_NOHQ, "", CONCRETE_FLOOR_SMDI, 4.0, [0.18; 3], 25, (1.2, 0.2), true),
            "concrete_ext",
        ),
    };
    let post_skin = b.skin_files("ug_post", TIMBER_POST, TIMBER_PLANK_NOHQ, "", TIMBER_PLANK_SMDI, 2.5, [0.12; 3], 20, (1.1, 0.2), true);
    let plank_skin = b.skin_files("ug_plank", TIMBER_PLANK, TIMBER_PLANK_NOHQ, "", TIMBER_PLANK_SMDI, 3.0, [0.12; 3], 20, (1.1, 0.2), true);
    let rail_skin = b.skin_files("ug_rail", METAL_RUST, METAL_RUST_NOHQ, "", METAL_RUST_SMDI, 1.5, [0.35; 3], 40, (1.5, 0.3), true);
    let lamp_skin = b.skin_files("ug_lamp", LAMP_GLOW, "", "", "", 1.0, [0.9; 3], 60, (1.0, 0.1), false);

    // Cross-section ring points (across, up) from right floor edge over the arch to left floor edge.
    let ring: Vec<[f64; 2]> = match g.style {
        UndergroundStyle::Bunker => {
            // Chamfered concrete bunker vault.
            vec![
                [-hw, 0.0],
                [-hw, hh * 0.65],
                [-hw * 0.72, hh * 0.95],
                [-hw * 0.3, hh],
                [hw * 0.3, hh],
                [hw * 0.72, hh * 0.95],
                [hw, hh * 0.65],
                [hw, 0.0],
            ]
        }
        UndergroundStyle::Mine => {
            // Rectangular/trapezoidal excavated mine gallery clearly outside the timber sets.
            let rw = hw + 0.32;
            let rh = hh + 0.34;
            vec![
                [-rw, 0.0],
                [-rw, rh * 0.35],
                [-rw * 0.96, rh * 0.72],
                [-rw * 0.80, rh * 0.94],
                [-rw * 0.45, rh],
                [0.0, rh * 1.02],
                [rw * 0.45, rh],
                [rw * 0.80, rh * 0.94],
                [rw * 0.96, rh * 0.72],
                [rw, rh * 0.35],
                [rw, 0.0],
            ]
        }
        UndergroundStyle::Cave => {
            // Circular/oval natural rock cave profile: rounded lower haunches that tuck gently
            // toward the uneven walkable floor instead of sharp 90-degree wall corners.
            let segs = 16usize;
            let start_ang = -0.22f64;
            let end_ang = std::f64::consts::PI + 0.22;
            let cy = hh * 0.44;
            let ry = hh * 0.56;
            (0..=segs)
                .map(|i| {
                    let t = i as f64 / segs as f64;
                    let a = start_ang + (end_ang - start_ang) * t;
                    let x = -a.cos() * hw * 1.06;
                    let y = if i == 0 || i == segs { 0.0 } else { (cy + a.sin() * ry).max(0.08) };
                    [x, y]
                })
                .collect()
        }
    };

    let thick = 0.75;
    let displace = |sp: &SpineSample, u: f64, v: f64| -> [f64; 2] {
        let amp = match g.style {
            UndergroundStyle::Cave => rough.max(0.25) * 0.72,
            UndergroundStyle::Mine => rough * 0.28,
            UndergroundStyle::Bunker => 0.0,
        };
        if amp < 1e-4 {
            return [u, v];
        }
        let fade_s = if g.open_start { smoothstep(0.0, 2.0, sp.s) } else { 1.0 };
        let fade_e = if g.open_end { smoothstep(0.0, 2.0, total - sp.s) } else { 1.0 };
        let fade = 0.35 + 0.65 * fade_s.min(fade_e);
        let left = [-sp.h[1], sp.h[0]];
        let wx = sp.p[0] + left[0] * u;
        let wz = sp.p[1] + left[1] * u;
        let wy = sp.y + v;
        let n = rock_noise(wx, wy, wz, g.seed) * amp * fade;
        let cy = hh * 0.45;
        let dx = u;
        let dy = v - cy;
        let len = dx.hypot(dy).max(0.15);
        // Keep floor edge vertices grounded while letting walls & ceiling bulge organically.
        let floor_pin = smoothstep(0.0, 0.35, v);
        [u + (dx / len) * n, (v + (dy / len) * n * floor_pin).max(0.0)]
    };

    let to_world = |sp: &SpineSample, u: f64, v: f64| -> V {
        let left = [-sp.h[1], sp.h[0]];
        [sp.p[0] + left[0] * u, sp.y + v, sp.p[1] + left[1] * u]
    };

    // Floor cross-section subdivisions: multi-strip uneven floor for Cave/Mine, crisp flat slab for Bunker.
    let floor_cols: usize = match g.style {
        UndergroundStyle::Bunker => 1,
        UndergroundStyle::Mine | UndergroundStyle::Cave => 4,
    };

    // Precompute inner & outer shell rings and floor strips at every spine sample.
    let mut inner: Vec<Vec<V>> = Vec::with_capacity(spine.len());
    let mut outer: Vec<Vec<V>> = Vec::with_capacity(spine.len());
    let mut floors: Vec<Vec<V>> = Vec::with_capacity(spine.len());
    let m = ring.len();
    for sp in spine {
        let mut ir = Vec::with_capacity(m);
        let mut or = Vec::with_capacity(m);
        for &[u, v] in &ring {
            let [du, dv] = displace(sp, u, v);
            ir.push(to_world(sp, du, dv));
            let cy = hh * 0.45;
            let l = du.hypot(dv - cy).max(0.2);
            or.push(to_world(sp, du + (du / l) * thick, dv + ((dv - cy) / l).max(-0.2) * thick));
        }
        // Build floor strip from ir[0] (right) to ir[m-1] (left).
        let mut fl = Vec::with_capacity(floor_cols + 1);
        let u_r = ring[0][0];
        let u_l = ring[m - 1][0];
        for c in 0..=floor_cols {
            let t = c as f64 / floor_cols as f64;
            if c == 0 {
                fl.push(ir[0]);
            } else if c == floor_cols {
                fl.push(ir[m - 1]);
            } else {
                let u = u_r + (u_l - u_r) * t;
                let left = [-sp.h[1], sp.h[0]];
                let wx = sp.p[0] + left[0] * u;
                let wz = sp.p[1] + left[1] * u;
                let edge_rise = ((t - 0.5).abs() * 2.0).powi(2);
                let dy = match g.style {
                    UndergroundStyle::Cave => {
                        let bump = rock_noise(wx * 1.1, sp.y, wz * 1.1, g.seed.wrapping_add(311)) * 0.11 * rough.max(0.3);
                        edge_rise * 0.16 + bump
                    }
                    UndergroundStyle::Mine => {
                        // Slightly worn centre track with loose rock/rubble piled slightly toward walls.
                        let bump = noise3(wx * 1.2, sp.y, wz * 1.2, g.seed.wrapping_add(211)) * 0.06;
                        edge_rise * 0.11 + bump
                    }
                    UndergroundStyle::Bunker => 0.0,
                };
                fl.push(to_world(sp, u, dy.clamp(-0.08, 0.24)));
            }
        }
        inner.push(ir);
        outer.push(or);
        floors.push(fl);
    }

    // 1. Interior shell (walls + ceiling), exterior shell (blocks sunlight), floor & roadway, and
    //    separate convex collision slabs so the passage is completely hollow and walkable.
    let faceted = matches!(g.style, UndergroundStyle::Cave | UndergroundStyle::Mine);
    for k in 1..spine.len() {
        let mid_s = (spine[k - 1].s + spine[k].s) * 0.5;
        let s0 = spine[k - 1].s;
        let s1 = spine[k].s;
        // Multi-strip floor + roadway + collision slab.
        for c in 0..floor_cols {
            let t0 = c as f64 / floor_cols as f64;
            let t1 = (c + 1) as f64 / floor_cols as f64;
            let fl_r0 = floors[k - 1][c];
            let fl_r1 = floors[k][c];
            let fl_l0 = floors[k - 1][c + 1];
            let fl_l1 = floors[k][c + 1];
            let fn_up = if faceted { oriented_normal(fl_r0, fl_r1, fl_l1, [0.0, 1.0, 0.0]) } else { [0.0, 1.0, 0.0] };
            b.face(
                mid_s,
                floor_skin,
                &[fl_r0, fl_r1, fl_l1, fl_l0],
                &[[s0, t0 * hw * 2.0], [s1, t0 * hw * 2.0], [s1, t1 * hw * 2.0], [s0, t1 * hw * 2.0]],
                fn_up,
                false,
            );
            b.walk(mid_s, rw_surface, [fl_r0, fl_r1, fl_l1, fl_l0]);
        }
        let down = |p: V| [p[0], p[1] - 0.55, p[2]];
        let fl_r0 = floors[k - 1][0];
        let fl_r1 = floors[k][0];
        let fl_l0 = floors[k - 1][floor_cols];
        let fl_l1 = floors[k][floor_cols];
        b.hull(mid_s, [down(fl_r0), down(fl_r1), down(fl_l1), down(fl_l0), fl_r0, fl_r1, fl_l1, fl_l0]);

        // Arch inner & outer faces + wall/ceiling collision slabs.
        let mut arc_v = 0.0;
        for j in 1..m {
            let seg_v = (ring[j][0] - ring[j - 1][0]).hypot(ring[j][1] - ring[j - 1][1]);
            let a0 = inner[k - 1][j - 1];
            let a1 = inner[k][j - 1];
            let b1 = inner[k][j];
            let b0 = inner[k - 1][j];
            let cx = (spine[k - 1].p[0] + spine[k].p[0]) * 0.5;
            let cz = (spine[k - 1].p[1] + spine[k].p[1]) * 0.5;
            let cy = (spine[k - 1].y + spine[k].y) * 0.5 + hh * 0.45;
            let mx = (a0[0] + a1[0] + b0[0] + b1[0]) * 0.25;
            let my = (a0[1] + a1[1] + b0[1] + b1[1]) * 0.25;
            let mz = (a0[2] + a1[2] + b0[2] + b1[2]) * 0.25;
            let inward_hint = [cx - mx, cy - my, cz - mz];
            let uv = [[s0, arc_v], [s1, arc_v], [s1, arc_v + seg_v], [s0, arc_v + seg_v]];
            if faceted {
                // Split into two rock triangles with crisp per-face normals so rock facets catch light.
                let n1 = oriented_normal(a0, a1, b1, inward_hint);
                let n2 = oriented_normal(a0, b1, b0, inward_hint);
                b.face(mid_s, wall_skin, &[a0, a1, b1], &[uv[0], uv[1], uv[2]], n1, false);
                b.face(mid_s, wall_skin, &[a0, b1, b0], &[uv[0], uv[2], uv[3]], n2, false);
            } else {
                b.face(mid_s, wall_skin, &[a0, a1, b1, b0], &uv, inward_hint, false);
            }
            // Outer face (blocks light leaking through hillside).
            let oa0 = outer[k - 1][j - 1];
            let oa1 = outer[k][j - 1];
            let ob1 = outer[k][j];
            let ob0 = outer[k - 1][j];
            b.face(mid_s, wall_skin, &[oa0, ob0, ob1, oa1], &uv, [-inward_hint[0], -inward_hint[1], -inward_hint[2]], false);
            b.hull(mid_s, [a0, a1, b1, b0, oa0, oa1, ob1, ob0]);
            arc_v += seg_v;
        }
    }

    // 1b. Cave rock outcrops along lower walls so the interior reads unmistakably as carved rock.
    if g.style == UndergroundStyle::Cave {
        let mut s = 2.6;
        let mut idx = 0u32;
        while s < total - 2.2 {
            let (p, h, y) = eval_spine(spine, s);
            let left = [-h[1], h[0]];
            let side = if idx % 2 == 0 { 1.0 } else { -1.0 };
            let r_w = 0.55 + (noise3(s, 1.0, idx as f64, g.seed).abs()) * 0.45;
            let r_h = 0.45 + (noise3(s, 2.0, idx as f64, g.seed).abs()) * 0.65;
            let u = side * (hw * 0.92);
            let c = [p[0] + left[0] * u, y + r_h * 0.55, p[1] + left[1] * u];
            add_rock_boulder(&mut b, s, wall_skin, c, [r_w, r_h, r_w * 1.15], g.seed.wrapping_add(idx * 37), false);
            s += 3.6 + (noise3(s * 0.3, 0.0, 0.0, g.seed) + 1.0) * 1.4;
            idx += 1;
        }
    }

    // 2. Style-specific interior structure: timber mine sets, connected bunker ribs, mine rails, lamps.
    let spacing = g.timber_spacing.clamp(1.4, 8.0) as f64;
    if matches!(g.style, UndergroundStyle::Mine | UndergroundStyle::Bunker) {
        let mut s = 1.2;
        let mut idx = 0usize;
        while s < total - 0.8 {
            let (p, h, y) = eval_spine(spine, s);
            let left = [-h[1], h[0]];
            let pt = |across: f64, up_y: f64, along: f64| -> V {
                [p[0] + left[0] * across + h[0] * along, y + up_y, p[1] + left[1] * across + h[1] * along]
            };
            if g.style == UndergroundStyle::Mine {
                // Prominent rectangular/trapezoidal timber mine sets clearly standing in front of
                // the excavated rock wall and below the flat rock roof.
                let w_bot = hw - 0.04;
                let w_top = (hw - 0.18).max(0.8);
                let cap_y = hh - 0.12;
                let l_post = b.beam(s, post_skin, pt(w_bot, -0.15, 0.0), pt(w_top, cap_y + 0.04, 0.0), 0.26, 0.26, false);
                let r_post = b.beam(s, post_skin, pt(-w_bot, -0.15, 0.0), pt(-w_top, cap_y + 0.04, 0.0), 0.26, 0.26, false);
                let cap = b.beam(s, post_skin, pt(-w_top - 0.22, cap_y, 0.0), pt(w_top + 0.22, cap_y, 0.0), 0.28, 0.28, false);
                b.hull(s, l_post);
                b.hull(s, r_post);
                b.hull(s, cap);
                // Prominent diagonal knee braces tying posts to the cap beam.
                b.beam(s, post_skin, pt(w_top + 0.02, cap_y - 0.72, 0.0), pt(w_top - 0.62, cap_y - 0.04, 0.0), 0.18, 0.18, true);
                b.beam(s, post_skin, pt(-w_top - 0.02, cap_y - 0.72, 0.0), pt(-w_top + 0.62, cap_y - 0.04, 0.0), 0.18, 0.18, true);
                // Timber lagging planks spanning overhead & along walls to the next frame.
                if s + spacing < total - 0.4 {
                    let (p2, h2, y2) = eval_spine(spine, s + spacing);
                    let l2 = [-h2[1], h2[0]];
                    let pt2 = |across: f64, up_y: f64| -> V { [p2[0] + l2[0] * across, y2 + up_y, p2[1] + l2[1] * across] };
                    for frac in [-0.78, -0.39, 0.0, 0.39, 0.78] {
                        b.beam(s + spacing * 0.5, plank_skin, pt(w_top * frac, cap_y + 0.18, 0.0), pt2(w_top * frac, cap_y + 0.18), 0.32, 0.08, true);
                    }
                    for side in [-1.0, 1.0] {
                        for h_frac in [0.28, 0.56, 0.84] {
                            let u = side * (w_bot + (w_top - w_bot) * h_frac + 0.16);
                            b.beam(s + spacing * 0.5, plank_skin, pt(u, cap_y * h_frac, 0.0), pt2(u, cap_y * h_frac), 0.08, 0.26, true);
                        }
                    }
                }
            } else {
                // Continuous 5-segment concrete portal rib (post -> chamfer haunch -> ceiling beam
                // -> chamfer haunch -> post) with overlapping joints so nothing floats detached.
                let col_u = hw - 0.13;
                let knee_y = hh * 0.65;
                let top_u = hw * 0.72;
                let top_y = hh * 0.94;
                // Left & right vertical columns.
                b.beam(s, wall_skin, pt(col_u, -0.05, 0.0), pt(col_u, knee_y + 0.06, 0.0), 0.26, 0.28, false);
                b.beam(s, wall_skin, pt(-col_u, -0.05, 0.0), pt(-col_u, knee_y + 0.06, 0.0), 0.26, 0.28, false);
                // Diagonal chamfer haunches connecting columns directly to the ceiling beam.
                b.beam(s, wall_skin, pt(col_u + 0.03, knee_y - 0.04, 0.0), pt(top_u - 0.04, top_y + 0.02, 0.0), 0.26, 0.26, false);
                b.beam(s, wall_skin, pt(-col_u - 0.03, knee_y - 0.04, 0.0), pt(-top_u + 0.04, top_y + 0.02, 0.0), 0.26, 0.26, false);
                // Overhead beam connecting both haunches cleanly.
                b.beam(s, wall_skin, pt(-top_u - 0.06, top_y, 0.0), pt(top_u + 0.06, top_y, 0.0), 0.26, 0.24, false);
            }
            if g.lamps && idx % 2 == 0 {
                let ly = if g.style == UndergroundStyle::Mine { hh - 0.30 } else { hh - 0.16 };
                b.beam(s, rail_skin, pt(0.0, ly + 0.10, -0.18), pt(0.0, ly + 0.10, 0.18), 0.22, 0.06, true);
                b.beam(s, lamp_skin, pt(0.0, ly + 0.02, -0.14), pt(0.0, ly + 0.02, 0.14), 0.16, 0.08, true);
            }
            s += spacing;
            idx += 1;
        }
        // Continuous low concrete cable curbs along both bunker walls.
        if g.style == UndergroundStyle::Bunker {
            for k in 1..spine.len() {
                let a = spine[k - 1];
                let c = spine[k];
                let mid_s = (a.s + c.s) * 0.5;
                let la = [-a.h[1], a.h[0]];
                let lc = [-c.h[1], c.h[0]];
                for side in [-1.0, 1.0] {
                    let u = side * (hw - 0.10);
                    let p0 = [a.p[0] + la[0] * u, a.y + 0.10, a.p[1] + la[1] * u];
                    let p1 = [c.p[0] + lc[0] * u, c.y + 0.10, c.p[1] + lc[1] * u];
                    b.beam(mid_s, wall_skin, p0, p1, 0.20, 0.20, true);
                }
            }
        }
    } else if g.lamps {
        let mut s = 3.0;
        while s < total - 2.0 {
            let (p, h, y) = eval_spine(spine, s);
            let left = [-h[1], h[0]];
            let pt = |across: f64, up_y: f64, along: f64| -> V {
                [p[0] + left[0] * across + h[0] * along, y + up_y, p[1] + left[1] * across + h[1] * along]
            };
            b.beam(s, rail_skin, pt(hw * 0.65, hh * 0.55, 0.0), pt(hw * 0.55, hh * 0.55, 0.0), 0.06, 0.06, true);
            b.beam(s, lamp_skin, pt(hw * 0.55, hh * 0.50, -0.08), pt(hw * 0.55, hh * 0.50, 0.08), 0.14, 0.14, true);
            s += 7.0;
        }
    }

    // 3. Optional narrow-gauge mine rails (0.75 m gauge) along the floor.
    if g.mine_rails {
        let gauge = 0.75;
        let half_g = gauge * 0.5;
        let mut s = 0.6;
        while s < total - 0.6 {
            let (p, h, y) = eval_spine(spine, s);
            let left = [-h[1], h[0]];
            let a = [p[0] - left[0] * 0.62, y + 0.04, p[1] - left[1] * 0.62];
            let c = [p[0] + left[0] * 0.62, y + 0.04, p[1] + left[1] * 0.62];
            b.beam(s, plank_skin, a, c, 0.14, 0.08, true);
            s += 0.85;
        }
        for k in 1..spine.len() {
            let a = spine[k - 1];
            let c = spine[k];
            let mid_s = (a.s + c.s) * 0.5;
            let la = [-a.h[1], a.h[0]];
            let lc = [-c.h[1], c.h[0]];
            for side in [-1.0, 1.0] {
                let p0 = [a.p[0] + la[0] * side * half_g, a.y + 0.12, a.p[1] + la[1] * side * half_g];
                let p1 = [c.p[0] + lc[0] * side * half_g, c.y + 0.12, c.p[1] + lc[1] * side * half_g];
                b.beam(mid_s, rail_skin, p0, p1, 0.06, 0.09, true);
            }
        }
    }

    // 4. Open portals & closed dead-end bulkheads (style-specific, watertight, planar UVs).
    for (at_start, is_open) in [(true, g.open_start), (false, g.open_end)] {
        let idx = if at_start { 0 } else { spine.len() - 1 };
        let sp = spine[idx];
        let dir = if at_start { -1.0 } else { 1.0 };
        let out_n = [sp.h[0] * dir, 0.0, sp.h[1] * dir];
        let in_n = [-out_n[0], 0.0, -out_n[2]];
        let left = [-sp.h[1], sp.h[0]];
        let pt = |across: f64, up_y: f64, forward: f64| -> V {
            [sp.p[0] + left[0] * across + sp.h[0] * forward * dir, sp.y + up_y, sp.p[1] + left[1] * across + sp.h[1] * forward * dir]
        };

        if is_open {
            // Short threshold sill tucked cleanly inside the cut portal mouth (the surrounding
            // terrain is restored seamlessly by `ground_around`, same as road tunnels).
            let sill_len = 0.85;
            let sill_w = hw + 0.35;
            let a_l0 = pt(sill_w, -0.02, -0.15);
            let a_r0 = pt(-sill_w, -0.02, -0.15);
            let a_l1 = pt(sill_w, -0.04, sill_len);
            let a_r1 = pt(-sill_w, -0.04, sill_len);
            b.face(sp.s, floor_skin, &[a_r0, a_r1, a_l1, a_l0], &[[0.0, 0.0], [sill_len, 0.0], [sill_len, sill_w * 2.0], [0.0, sill_w * 2.0]], [0.0, 1.0, 0.0], false);
            b.walk(sp.s, rw_surface, [a_r0, a_r1, a_l1, a_l0]);
            let down = |p: V| [p[0], p[1] - 0.6, p[2]];
            b.hull(sp.s, [down(a_r0), down(a_r1), down(a_l1), down(a_l0), a_r0, a_r1, a_l1, a_l0]);

            match g.style {
                UndergroundStyle::Cave => {
                    // Natural rock arch entrance: overlapping faceted boulders framing the mouth
                    // and settling smoothly into the surrounding hillside elevation.
                    let count = 11usize;
                    for i in 0..count {
                        let t = i as f64 / (count - 1) as f64;
                        let ang = -0.18 + (std::f64::consts::PI + 0.36) * t;
                        let rad_u = hw + 0.72;
                        let rad_v = hh * 0.60 + 0.50;
                        let u = -ang.cos() * rad_u;
                        let v_arch = (hh * 0.42 + ang.sin() * rad_v).max(-0.25);
                        let fwd = 0.15 + (1.0 - ang.sin().max(0.0)) * 0.65;
                        let mut c = pt(u, v_arch, fwd);
                        let gy = height.sample(c[0] as f32, c[2] as f32) as f64;
                        // Anchor lower flank boulders smoothly to the local slope height.
                        if i <= 1 || i >= count - 2 {
                            c[1] = c[1].min(gy + 0.45).max(sp.y - 0.35);
                        }
                        let rx = 0.90 + (noise3(i as f64, 1.0, 0.0, g.seed).abs()) * 0.42;
                        let ry = if i == 0 || i == count - 1 { 1.35 } else { 0.84 + (noise3(i as f64, 2.0, 0.0, g.seed).abs()) * 0.34 };
                        let rz = 0.98 + (noise3(i as f64, 3.0, 0.0, g.seed).abs()) * 0.40;
                        add_rock_boulder(&mut b, sp.s, wall_skin, c, [rx, ry, rz], g.seed.wrapping_add(500 + i as u32 * 29), true);
                    }
                    // Flanking rock outcrops embedded into the natural terrain slope on both sides.
                    for side in [-1.0, 1.0] {
                        let mut c1 = pt(side * (hw + 1.65), hh * 0.20, 0.95);
                        let g1 = height.sample(c1[0] as f32, c1[2] as f32) as f64;
                        c1[1] = g1 - 0.15;
                        let mut c2 = pt(side * (hw + 2.35), 0.0, 1.85);
                        let g2 = height.sample(c2[0] as f32, c2[2] as f32) as f64;
                        c2[1] = g2 - 0.35;
                        add_rock_boulder(&mut b, sp.s, wall_skin, c1, [1.25, 1.25, 1.3], g.seed.wrapping_add(if side > 0.0 { 701 } else { 733 }), true);
                        add_rock_boulder(&mut b, sp.s, wall_skin, c2, [1.3, 1.0, 1.35], g.seed.wrapping_add(if side > 0.0 { 757 } else { 787 }), false);
                    }
                }
                UndergroundStyle::Mine => {
                    // Timbered mine adit portal: protruding timber brow roof, doubled posts,
                    // slope-matched timber wing walls & flanking rock banks.
                    let brow = 1.55;
                    let cap_y = hh - 0.06;
                    for fwd in [0.20, brow] {
                        for side in [-1.0, 1.0] {
                            let post = b.beam(sp.s, post_skin, pt(side * (hw + 0.08), -1.4, fwd), pt(side * (hw - 0.06), cap_y + 0.12, fwd), 0.32, 0.32, false);
                            b.hull(sp.s, post);
                        }
                        let cap = b.beam(sp.s, post_skin, pt(-hw - 0.55, cap_y + 0.08, fwd), pt(hw + 0.55, cap_y + 0.08, fwd), 0.34, 0.32, false);
                        b.hull(sp.s, cap);
                    }
                    for i in 0..7 {
                        let u = -hw - 0.35 + (2.0 * hw + 0.70) * (i as f64 / 6.0);
                        b.beam(sp.s, plank_skin, pt(u, cap_y + 0.28, -0.35), pt(u, cap_y + 0.28, brow + 0.35), 0.36, 0.12, false);
                    }
                    for side in [-1.0, 1.0] {
                        let tip_xy = pt(side * (hw + 1.8), 0.0, brow + 1.1);
                        let gy = height.sample(tip_xy[0] as f32, tip_xy[2] as f32) as f64;
                        let tip_up = (gy - sp.y - hh * 0.45).clamp(-0.3, hh * 0.5);
                        let wing = b.beam(sp.s, plank_skin, pt(side * (hw + 0.22), hh * 0.42, 0.2), pt(side * (hw + 1.8), tip_up, brow + 1.1), 0.26, hh * 1.05, false);
                        b.hull(sp.s, wing);
                        let mut rc = pt(side * (hw + 1.7), 0.0, 0.75);
                        rc[1] = height.sample(rc[0] as f32, rc[2] as f32) as f64 - 0.15;
                        add_rock_boulder(&mut b, sp.s, wall_skin, rc, [1.2, 1.3, 1.35], g.seed.wrapping_add(if side > 0.0 { 811 } else { 839 }), true);
                    }
                }
                UndergroundStyle::Bunker => {
                    // Reinforced concrete bunker headwall, deep side piers & slope-matched wing walls.
                    let lintel = b.beam(sp.s, wall_skin, pt(-hw - 1.4, hh + 0.45, 0.30), pt(hw + 1.4, hh + 0.45, 0.30), 0.95, 1.05, false);
                    b.hull(sp.s, lintel);
                    for side in [-1.0, 1.0] {
                        let pier = b.beam(sp.s, wall_skin, pt(side * (hw + 0.55), -1.8, 0.30), pt(side * (hw + 0.55), hh + 0.85, 0.30), 1.1, 0.95, false);
                        b.hull(sp.s, pier);
                        let tip_xy = pt(side * (hw + 2.3), 0.0, 2.3);
                        let gy = height.sample(tip_xy[0] as f32, tip_xy[2] as f32) as f64;
                        let tip_up = (gy - sp.y - hh * 0.45).clamp(-0.4, hh * 0.5);
                        let wing = b.beam(sp.s, wall_skin, pt(side * (hw + 0.82), hh * 0.40, 0.30), pt(side * (hw + 2.3), tip_up, 2.3), 0.65, hh * 1.05, false);
                        b.hull(sp.s, wing);
                    }
                }
            }

            // Close the ring thickness face at the portal rim.
            for j in 1..m {
                let (i0, i1, o1, o0) = (inner[idx][j - 1], inner[idx][j], outer[idx][j], outer[idx][j - 1]);
                b.face(sp.s, wall_skin, &[i0, i1, o1, o0], &[[0.0, 0.0], [1.0, 0.0], [1.0, thick], [0.0, thick]], out_n, false);
            }
        } else {
            // Watertight dead-end closure: includes every arch segment AND the bottom floor strip
            // with clean planar UVs (zero triangular gap, zero radial UV pinch).
            let mut loop_pts: Vec<V> = Vec::with_capacity(m + floor_cols);
            for p in &inner[idx] {
                loop_pts.push(*p);
            }
            for c in (1..floor_cols).rev() {
                loop_pts.push(floors[idx][c]);
            }
            let n_loop = loop_pts.len();
            let planar_uv = |v: V| -> [f64; 2] {
                let dx = v[0] - sp.p[0];
                let dz = v[2] - sp.p[1];
                let u = dx * left[0] + dz * left[1];
                [u, v[1] - sp.y]
            };

            match g.style {
                UndergroundStyle::Cave => {
                    // Organic concave rock alcove: 2 tapered rock rings closing to a rugged rock face.
                    let center_v = hh * 0.44;
                    let make_taper = |scale: f64, depth: f64, salt: u32| -> Vec<V> {
                        loop_pts
                            .iter()
                            .map(|&v| {
                                let dx = v[0] - sp.p[0];
                                let dz = v[2] - sp.p[1];
                                let u = (dx * left[0] + dz * left[1]) * scale;
                                let vy = center_v + (v[1] - sp.y - center_v) * scale;
                                let base = pt(u, vy.max(0.0), depth);
                                let jitter = rock_noise(base[0], base[1], base[2], g.seed.wrapping_add(salt)) * 0.42 * rough.max(0.35);
                                [base[0] + sp.h[0] * dir * jitter, (base[1] + jitter * 0.5).max(sp.y - 0.1), base[2] + sp.h[1] * dir * jitter]
                            })
                            .collect()
                    };
                    let r1 = make_taper(0.72, 1.05, 901);
                    let r2 = make_taper(0.36, 1.95, 937);
                    let apex = pt(0.0, center_v, 2.35);
                    for i in 0..n_loop {
                        let j = (i + 1) % n_loop;
                        let n_a = oriented_normal(loop_pts[i], loop_pts[j], r1[j], in_n);
                        b.face(sp.s, wall_skin, &[loop_pts[i], loop_pts[j], r1[j]], &[planar_uv(loop_pts[i]), planar_uv(loop_pts[j]), planar_uv(r1[j])], n_a, false);
                        b.face(sp.s, wall_skin, &[loop_pts[i], r1[j], r1[i]], &[planar_uv(loop_pts[i]), planar_uv(r1[j]), planar_uv(r1[i])], n_a, false);
                        let n_b = oriented_normal(r1[i], r1[j], r2[j], in_n);
                        b.face(sp.s, wall_skin, &[r1[i], r1[j], r2[j]], &[planar_uv(r1[i]), planar_uv(r1[j]), planar_uv(r2[j])], n_b, false);
                        b.face(sp.s, wall_skin, &[r1[i], r2[j], r2[i]], &[planar_uv(r1[i]), planar_uv(r2[j]), planar_uv(r2[i])], n_b, false);
                        let n_c = oriented_normal(r2[i], r2[j], apex, in_n);
                        b.face(sp.s, wall_skin, &[r2[i], r2[j], apex], &[planar_uv(r2[i]), planar_uv(r2[j]), planar_uv(apex)], n_c, false);
                    }
                    // Collapsed boulders at the foot of the dead-end cave alcove.
                    for (k_b, (u, v, rad)) in [(-hw * 0.42, 0.45, 0.85), (0.12, 0.55, 0.95), (hw * 0.45, 0.38, 0.78)].iter().enumerate() {
                        add_rock_boulder(&mut b, sp.s, wall_skin, pt(*u, *v, 0.85), [*rad, *rad * 0.85, *rad * 0.9], g.seed.wrapping_add(970 + k_b as u32 * 17), false);
                    }
                }
                UndergroundStyle::Mine => {
                    // Excavated rock heading face (watertight, planar UV) braced by end timbers.
                    let mid_pt = pt(0.0, hh * 0.48, 0.55);
                    for i in 0..n_loop {
                        let j = (i + 1) % n_loop;
                        let n = oriented_normal(mid_pt, loop_pts[i], loop_pts[j], in_n);
                        b.face(sp.s, wall_skin, &[mid_pt, loop_pts[i], loop_pts[j]], &[planar_uv(mid_pt), planar_uv(loop_pts[i]), planar_uv(loop_pts[j])], n, false);
                    }
                    // Heavy end bulkhead timbers & cross-planks against the rock face.
                    let w_bot = hw - 0.08;
                    let cap_y = hh - 0.14;
                    b.beam(sp.s, post_skin, pt(w_bot, -0.1, -0.15), pt(w_bot - 0.12, cap_y, -0.15), 0.26, 0.26, false);
                    b.beam(sp.s, post_skin, pt(-w_bot, -0.1, -0.15), pt(-w_bot + 0.12, cap_y, -0.15), 0.26, 0.26, false);
                    b.beam(sp.s, post_skin, pt(-w_bot, cap_y, -0.15), pt(w_bot, cap_y, -0.15), 0.28, 0.28, false);
                    for h_frac in [0.22, 0.48, 0.74] {
                        b.beam(sp.s, plank_skin, pt(-w_bot + 0.06, cap_y * h_frac, 0.02), pt(w_bot - 0.06, cap_y * h_frac, 0.02), 0.14, 0.26, true);
                    }
                }
                UndergroundStyle::Bunker => {
                    // Flat watertight reinforced concrete end wall (planar UV) + heavy blast door frame.
                    let mid_pt = pt(0.0, hh * 0.48, 0.0);
                    for i in 0..n_loop {
                        let j = (i + 1) % n_loop;
                        b.face(sp.s, wall_skin, &[mid_pt, loop_pts[i], loop_pts[j]], &[planar_uv(mid_pt), planar_uv(loop_pts[i]), planar_uv(loop_pts[j])], in_n, false);
                    }
                    // Heavy steel blast door recessed in a thick concrete frame.
                    let dw = (hw * 0.48).clamp(0.7, 1.15);
                    let dh = (hh * 0.72).clamp(2.0, 2.55);
                    b.beam(sp.s, wall_skin, pt(-dw - 0.18, 0.0, -0.14), pt(-dw - 0.18, dh + 0.18, -0.14), 0.28, 0.28, false);
                    b.beam(sp.s, wall_skin, pt(dw + 0.18, 0.0, -0.14), pt(dw + 0.18, dh + 0.18, -0.14), 0.28, 0.28, false);
                    b.beam(sp.s, wall_skin, pt(-dw - 0.30, dh + 0.14, -0.14), pt(dw + 0.30, dh + 0.14, -0.14), 0.28, 0.28, false);
                    // Steel door leaf + cross-bars + locking wheel.
                    let d0 = pt(-dw, 0.04, -0.06);
                    let d1 = pt(dw, 0.04, -0.06);
                    let d2 = pt(dw, dh, -0.06);
                    let d3 = pt(-dw, dh, -0.06);
                    b.face(sp.s, rail_skin, &[d0, d1, d2, d3], &[[0.0, 0.0], [dw * 2.0, 0.0], [dw * 2.0, dh], [0.0, dh]], in_n, false);
                    b.beam(sp.s, rail_skin, pt(-dw + 0.08, dh * 0.32, -0.12), pt(dw - 0.08, dh * 0.32, -0.12), 0.08, 0.10, true);
                    b.beam(sp.s, rail_skin, pt(-dw + 0.08, dh * 0.72, -0.12), pt(dw - 0.08, dh * 0.72, -0.12), 0.08, 0.10, true);
                    b.beam(sp.s, rail_skin, pt(dw * 0.45, dh * 0.45, -0.16), pt(dw * 0.45, dh * 0.57, -0.16), 0.24, 0.06, true);
                }
            }
            // Solid collision bulkhead behind the dead end.
            b.hull(sp.s, [
                pt(-hw - 0.4, -0.5, 0.0), pt(hw + 0.4, -0.5, 0.0), pt(hw + 0.4, -0.5, 0.9), pt(-hw - 0.4, -0.5, 0.9),
                pt(-hw - 0.4, hh + 0.5, 0.0), pt(hw + 0.4, hh + 0.5, 0.0), pt(hw + 0.4, hh + 0.5, 0.9), pt(-hw - 0.4, hh + 0.5, 0.9),
            ]);
        }
    }

    b.pieces("house", "hide")
}

/// Closest point to `p` along `spine`: returns `(arc_s, signed_across, floor_y)`.
/// Extends tangentially before `0` and past `total` so points in front of portals are measured accurately.
fn locate_on_spine(spine: &[SpineSample], p: [f64; 2]) -> (f64, f64, f64) {
    let mut best_d2 = f64::MAX;
    let mut best = (0.0, 0.0, spine[0].y);
    let total = spine.last().unwrap().s;
    for k in 1..spine.len() {
        let a = spine[k - 1];
        let b = spine[k];
        let dx = b.p[0] - a.p[0];
        let dz = b.p[1] - a.p[1];
        let len2 = dx * dx + dz * dz;
        if len2 < 1e-9 {
            continue;
        }
        let u = (((p[0] - a.p[0]) * dx + (p[1] - a.p[1]) * dz) / len2).clamp(0.0, 1.0);
        let qx = a.p[0] + dx * u;
        let qz = a.p[1] + dz * u;
        let vx = p[0] - qx;
        let vz = p[1] - qz;
        let d2 = vx * vx + vz * vz;
        if d2 < best_d2 {
            best_d2 = d2;
            let s = a.s + (b.s - a.s) * u;
            let y = a.y + (b.y - a.y) * u;
            let len = len2.sqrt();
            let hx = dx / len;
            let hz = dz / len;
            let across = -vx * hz + vz * hx;
            let mut t = s;
            if k == 1 && u <= 1e-6 {
                let past = vx * a.h[0] + vz * a.h[1];
                if past < 0.0 {
                    t = past;
                }
            } else if k == spine.len() - 1 && u >= 1.0 - 1e-6 {
                let past = vx * b.h[0] + vz * b.h[1];
                if past > 0.0 {
                    t = total + past;
                }
            }
            best = (t, across, y);
        }
    }
    best
}

/// Signed distance (> 0 inside the carved passage / open portal mouth, < 0 outside) of the ground
/// surface at `p`, matching how road tunnels (`road_net/tunnel.rs`) decide which terrain cells and
/// triangles must be cut away.
fn inside_passage(
    spine: &[SpineSample],
    p: [f64; 2],
    half_w: f64,
    clear_h: f64,
    g: &UndergroundGen,
    wall: f64,
    h: &Heightmap,
) -> f64 {
    let total = spine.last().unwrap().s;
    let (t, d, floor_y) = locate_on_spine(spine, p);
    let max_reach = half_w + wall + 4.0;
    if d.abs() > max_reach || t < -6.0 || t > total + 6.0 {
        return -(d.abs() - half_w - wall).max(-t).max(t - total).max(1.0);
    }
    let gy = h.sample(p[0] as f32, p[1] as f32) as f64;
    let rel_y = gy - floor_y;
    let over_floor = rel_y + 0.08;
    // Approximate ceiling height at lateral offset `d` so the cut follows the vault/arch profile.
    let w_eff = (half_w + wall).max(0.5);
    let u = (d.abs() / w_eff).clamp(0.0, 1.0);
    let roof_y = match g.style {
        UndergroundStyle::Cave => clear_h * (1.0 - u * u).sqrt().max(0.25) + wall * 0.5,
        UndergroundStyle::Mine | UndergroundStyle::Bunker => clear_h * (1.0 - 0.18 * u * u) + wall * 0.5,
    };
    let under_roof = roof_y - rel_y;
    let inside_w = w_eff - d.abs();
    let inside_t = t.min(total - t);
    let mut m = over_floor.min(under_roof).min(inside_w).min(inside_t);
    // Open entrance mouths cut cleanly through the hillside just in front of the portal rim.
    if g.open_start {
        let mouth = over_floor.min(under_roof + 0.6).min(inside_w).min(t + 1.2).min(1.0 - t);
        m = m.max(mouth);
    }
    if g.open_end {
        let mouth = over_floor.min(under_roof + 0.6).min(inside_w).min(t - (total - 1.0)).min((total + 1.2) - t);
        m = m.max(mouth);
    }
    m
}

/// Terrain cells where the ground surface runs through the passage or its open portal mouths,
/// sampled on a 0.4 m sub-grid per cell (same algorithm as `road_net/tunnel.rs::Site::cells`).
fn passage_holes(spine: &[SpineSample], half_w: f64, clear_h: f64, g: &UndergroundGen, h: &Heightmap) -> Vec<[u32; 2]> {
    let cell = h.cell as f64;
    let wall = 0.75 + 0.30;
    let reach = half_w + wall + cell;
    let r = (reach / cell).ceil() as i64;
    let mut near: std::collections::BTreeSet<[i64; 2]> = Default::default();
    let max_x = h.cols.saturating_sub(2) as i64;
    let max_z = h.rows.saturating_sub(2) as i64;
    for sp in spine {
        let cx = (sp.p[0] / cell).floor() as i64;
        let cz = (sp.p[1] / cell).floor() as i64;
        for j in (cz - r).max(0)..=(cz + r).min(max_z) {
            for i in (cx - r).max(0)..=(cx + r).min(max_x) {
                near.insert([i, j]);
            }
        }
    }
    let n = (cell / 0.4).ceil().max(4.0) as usize;
    let mut cells = Vec::new();
    for [cx, cz] in near {
        let x0 = cx as f64 * cell;
        let z0 = cz as f64 * cell;
        let hit = (0..=n).any(|a| {
            let x = x0 + (a as f64 / n as f64) * cell;
            (0..=n).any(|b| {
                let z = z0 + (b as f64 / n as f64) * cell;
                inside_passage(spine, [x, z], half_w, clear_h, g, wall, h) > 0.0
            })
        });
        if hit {
            cells.push([cx as u32, cz as u32]);
        }
    }
    cells
}

/// Restores the terrain around the cut `cells` as models clipped cleanly to the passage walls and
/// textured from the map's surface mask + satellite image (the same technique as `road_net/tunnel.rs`).
#[allow(clippy::too_many_arguments)]
fn ground_around(
    spine: &[SpineSample],
    half_w: f64,
    clear_h: f64,
    g: &UndergroundGen,
    cells: &[[u32; 2]],
    h: &Heightmap,
    look: Option<&crate::road_net::structure::Look>,
    textures: Option<&crate::road_net::junction::Textures>,
    map_id: &str,
) -> Vec<Piece> {
    if cells.is_empty() {
        return Vec::new();
    }
    let cell = h.cell as f64;
    let folder = format!("{}\\{FOLDER}", map_id.to_ascii_lowercase());
    let wall_cut = 0.35;
    let mut out = Vec::new();

    let cell_set: crate::holes::Holes = cells.iter().copied().collect();
    for group in crate::holes::groups(&cell_set) {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for c in &group {
            for k in 0..2 {
                lo[k] = lo[k].min(c[k] as f64 * cell);
                hi[k] = hi[k].max((c[k] + 1) as f64 * cell);
            }
        }
        let size = [(hi[0] - lo[0]).max(1e-3), (hi[1] - lo[1]).max(1e-3)];
        let mut b = Builder::new(map_id, 1.0, "dirt").in_folder(map_id, FOLDER);
        let (texture, image) = match (textures, look) {
            (Some(t), Some(lk)) => {
                let (name, img) = t.ground(lk, &folder, lo, size);
                (name, Some(img))
            }
            _ => (GROUND_TEX.to_string(), None),
        };
        let material = format!("{folder}\\s_ground.rvmat");
        let skin = b.add_skin(&texture, &material, 1.0, Some(crate::road_net::structure::ground_material()));

        let lift = |p: [f64; 2]| -> V { [p[0], h.sample(p[0] as f32, p[1] as f32) as f64, p[1]] };
        let inside = |p: [f64; 2]| inside_passage(spine, p, half_w, clear_h, g, wall_cut, h);

        for c in &group {
            let (x, z) = (c[0] as f64 * cell, c[1] as f64 * cell);
            // The two triangles of the cell, matching DayZ's SE-NW terrain triangulation.
            for tri in [[[x, z], [x + cell, z], [x, z + cell]], [[x + cell, z + cell], [x, z + cell], [x + cell, z]]] {
                let mut solid = Vec::new();
                cut_ground_tri(&inside, h, tri, true, &mut solid, &mut |poly: &[[f64; 2]]| {
                    let uv = |p: [f64; 2]| [(p[0] - lo[0]) / size[0], (hi[1] - p[1]) / size[1]];
                    let inv = 1.0 / poly.len() as f64;
                    let mid = [
                        poly.iter().map(|p| p[0]).sum::<f64>() * inv,
                        poly.iter().map(|p| p[1]).sum::<f64>() * inv,
                    ];
                    // Slight overlap (6 mm) so no hairline crack appears between adjacent sub-triangles.
                    let poly: Vec<[f64; 2]> = poly
                        .iter()
                        .map(|&p| {
                            let dx = p[0] - mid[0];
                            let dz = p[1] - mid[1];
                            let l = dx.hypot(dz).max(1e-9);
                            [p[0] + dx / l * 0.006, p[1] + dz / l * 0.006]
                        })
                        .collect();
                    for k in 1..poly.len() - 1 {
                        let t = [poly[0], poly[k], poly[k + 1]];
                        b.face(0.5, skin, &t.map(lift), &t.map(uv), [0.0, 1.0, 0.0], false);
                        let q = [t[0], t[1], t[2], t[2]].map(lift);
                        b.walk(0.5, "dirt_ext", q);
                    }
                });
                for t in solid {
                    let top = t.map(lift);
                    let bot = top.map(|v| [v[0], v[1] - 0.35, v[2]]);
                    b.wedge(0.5, bot, top);
                }
            }
        }
        for mut p in b.pieces("", "hide") {
            if let Some(i) = &image {
                p.textures.push((texture.clone(), i.clone()));
            }
            out.push(p);
        }
    }
    out
}

/// Recursively clips a terrain triangle to the region outside the passage (`inside(p) <= 0`),
/// down to 0.22 m along the cut boundary (same algorithm as `road_net/tunnel.rs::cut`).
fn cut_ground_tri(
    inside: &dyn Fn([f64; 2]) -> f64,
    h: &Heightmap,
    tri: [[f64; 2]; 3],
    mut open: bool,
    solid: &mut Vec<[[f64; 2]; 3]>,
    keep: &mut dyn FnMut(&[[f64; 2]]),
) {
    let centre = [(tri[0][0] + tri[1][0] + tri[2][0]) / 3.0, (tri[0][1] + tri[1][1] + tri[2][1]) / 3.0];
    let reach = tri.iter().map(|p| (p[0] - centre[0]).hypot(p[1] - centre[1])).fold(0.0, f64::max);
    let hs = tri.map(|p| h.sample(p[0] as f32, p[1] as f32) as f64);
    let run = (tri[1][0] - tri[0][0])
        .hypot(tri[1][1] - tri[0][1])
        .min((tri[2][0] - tri[1][0]).hypot(tri[2][1] - tri[1][1]))
        .min((tri[0][0] - tri[2][0]).hypot(tri[0][1] - tri[2][1]));
    let steep = (hs[0].max(hs[1]).max(hs[2]) - hs[0].min(hs[1]).min(hs[2])) / run.max(1e-9);
    let f = inside(centre);
    if f.abs() > reach * (1.3 + steep) {
        if f < 0.0 {
            keep(&tri);
            if open {
                solid.push(tri);
            }
        }
        return;
    }
    if open && reach < 1.2 {
        open = false;
        if f < 0.0 && tri.iter().all(|&p| inside(p) < 0.25) {
            solid.push(tri);
        }
    }
    if reach > 0.22 {
        let m = [[0, 1], [1, 2], [2, 0]].map(|[a, b]| [(tri[a][0] + tri[b][0]) * 0.5, (tri[a][1] + tri[b][1]) * 0.5]);
        for t in [[tri[0], m[0], m[2]], [m[0], tri[1], m[1]], [m[2], m[1], tri[2]], [m[0], m[1], m[2]]] {
            cut_ground_tri(inside, h, t, open, solid, keep);
        }
        return;
    }
    let v = tri.map(inside);
    let mut poly = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b) = (k, (k + 1) % 3);
        if v[a] <= 0.0 {
            poly.push(tri[a]);
        }
        if (v[a] <= 0.0) != (v[b] <= 0.0) {
            let t = v[a] / (v[a] - v[b]);
            poly.push([tri[a][0] + (tri[b][0] - tri[a][0]) * t, tri[a][1] + (tri[b][1] - tri[a][1]) * t]);
        }
    }
    if poly.len() >= 3 {
        keep(&poly);
    }
}

/// Short curved underground passage for the Kit Editor live preview & Content Browser thumbnail.
pub fn kit_sample(kit: Arc<Kit>) -> Vec<Piece> {
    let g = UndergroundGen { open_start: true, open_end: false, cut_holes: false, ..UndergroundGen::mine() };
    let pts = [[8.0f32, 20.0], [22.0, 20.0], [38.0, 24.0], [52.0, 32.0]];
    let h = Heightmap::new(32, 32, 4.0, 50.0);
    build_pieces(&pts, &h, &g, Some(("sample", &kit)), "sample").0
}

/// Sample preview of a built-in underground style (`Cave`, `Mine`, `Bunker`).
pub fn style_sample(style: UndergroundStyle) -> Vec<Piece> {
    let mut g = match style {
        UndergroundStyle::Cave => UndergroundGen::cave(),
        UndergroundStyle::Mine => UndergroundGen::mine(),
        UndergroundStyle::Bunker => UndergroundGen::bunker(),
    };
    g.cut_holes = false;
    g.open_start = true;
    g.open_end = false;
    let pts = [[8.0f32, 20.0], [22.0, 20.0], [38.0, 24.0]];
    let h = Heightmap::new(32, 32, 4.0, 50.0);
    build_pieces(&pts, &h, &g, None, "sample").0
}

/// Generates an underground passage along `pts` (with optional per-point 3D elevations `pt_ys`),
/// writes its models/textures/config into `root/<map_id>/generated_underground/`, and returns the
/// placed `Obj`s and terrain hole cells.
pub fn generate(
    w: &World,
    gen_id: u64,
    pts: &[[f32; 2]],
    g: &UndergroundGen,
    kit: Option<(&str, &Kit)>,
    root: &Path,
) -> Result<Generated> {
    generate_3d(w, gen_id, pts, None, None, g, kit, root)
}

pub fn generate_3d(
    w: &World,
    gen_id: u64,
    pts: &[[f32; 2]],
    pt_ys: Option<&[f32]>,
    look: Option<&crate::road_net::structure::Look>,
    g: &UndergroundGen,
    kit: Option<(&str, &Kit)>,
    root: &Path,
) -> Result<Generated> {
    let map_id = &w.meta.map_id;
    let own = map_id.to_ascii_lowercase();
    let owned_look = if look.is_none() { capture_look(w, pts) } else { None };
    let look_ref = look.or(owned_look.as_ref());
    let textures = crate::road_net::junction::Textures::in_full(root);
    let (pieces, holes) = build_pieces_with_look(pts, pt_ys, &w.height, g, kit, look_ref, Some(&textures), map_id);
    if pieces.is_empty() {
        return Ok(Generated { objects: Vec::new(), models: Vec::new(), holes });
    }
    let dir = root.join(map_id).join(FOLDER);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).with_context(|| data.display().to_string())?;

    let mut objects = Vec::with_capacity(pieces.len());
    let mut models = Vec::with_capacity(pieces.len());
    for (idx, p) in pieces.iter().enumerate() {
        for (path, img) in &p.textures {
            let name = path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase();
            let file = dir.join(&name);
            if !file.is_file() {
                let fmt = if name.ends_with("_co.paa") { crate::paa_write::Format::Dxt1 } else { crate::paa_write::Format::Dxt5 };
                let encoded = crate::paa_write::encode(&img.rgba, img.width as usize, img.height as usize, fmt);
                atomic_write(&file, &encoded)?;
            }
        }
        for (path, text) in &p.materials {
            let name = path.rsplit('\\').next().unwrap_or(path).to_ascii_lowercase();
            let file = dir.join(&name);
            if std::fs::read_to_string(&file).ok().as_deref() != Some(text.as_str()) {
                atomic_write(&file, text.as_bytes())?;
            }
        }
        let bytes = p.model.write();
        let name = format!("ug_{gen_id}_{idx}_{:08x}.p3d", hash_bytes(&bytes) as u32);
        let file = dir.join(&name);
        if std::fs::read(&file).ok().as_deref() != Some(bytes.as_slice()) {
            atomic_write(&file, &bytes)?;
        }
        let rel = format!("{own}\\{FOLDER}\\{name}");
        let y = p.height.unwrap_or_else(|| w.height.sample(p.origin[0], p.origin[1]));
        objects.push(Obj {
            x: p.origin[0],
            z: p.origin[1],
            elevation: y,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            model: 0,
            flags: FLAG_ABSOLUTE | FLAG_UNDERGROUND,
        });
        models.push(rel);
    }
    write_config(&dir, map_id)?;
    if g.cut_holes && !holes.is_empty() {
        let spine = build_spine(pts, pt_ys, &w.height, g);
        if spine.len() >= 2 {
            let half_w = kit.map_or(g.width as f64 * 0.5, |(_, k)| k.manifest.half as f64).max(1.2);
            let h_clear = g.height.clamp(2.2, 8.0) as f64;
            let clutter = crate::clutter::scatter_on_holes(w, root, &holes, |p| {
                inside_passage(&spine, p, half_w, h_clear, g, 0.35, &w.height) < -0.45
            });
            for c in clutter {
                objects.push(Obj {
                    x: c.x,
                    z: c.z,
                    elevation: c.elevation,
                    yaw: c.yaw,
                    pitch: 0.0,
                    roll: 0.0,
                    scale: c.scale,
                    model: 0,
                    flags: 0,
                });
                models.push(c.model);
            }
        }
    }
    Ok(Generated { objects, models, holes })
}

/// Writes `config.cpp` (`CfgPatches` + `CfgVehicles` `HouseNoDestruct`) for every `.p3d` in `dir`.
pub fn write_config(dir: &Path, map_id: &str) -> Result<()> {
    let own = map_id.to_ascii_lowercase();
    let mut models: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_ascii_lowercase())
        .filter(|n| n.ends_with(".p3d"))
        .collect();
    models.sort();
    let mut config = format!(
        "class CfgPatches\n{{\n\tclass {map_id}_{FOLDER}\n\t{{\n\t\tunits[]={{}};\n\t\tweapons[]={{}};\n\t\trequiredVersion=0.1;\n\t\trequiredAddons[]={{\"DZ_Data\"}};\n\t}};\n}};\n"
    );
    if !models.is_empty() {
        config.push_str("class CfgVehicles\n{\n\tclass HouseNoDestruct;\n");
        for name in &models {
            let stem = name.trim_end_matches(".p3d");
            let class: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
            config.push_str(&format!("\tclass Land_{class}: HouseNoDestruct\n\t{{\n\t\tscope=1;\n\t\tmodel=\"\\{own}\\{FOLDER}\\{name}\";\n\t}};\n"));
        }
        config.push_str("};\n");
    }
    let file = dir.join("config.cpp");
    if std::fs::read_to_string(&file).ok().as_deref() != Some(config.as_str()) {
        atomic_write(&file, config.as_bytes())?;
    }
    Ok(())
}

/// Cleans unused `.p3d` models in `P:\<map_id>\generated_underground` not referenced by `w.objects`
/// and refreshes `config.cpp`.
pub fn sync_folder(w: &World, root: &Path) -> Result<()> {
    let dir = root.join(&w.meta.map_id).join(FOLDER);
    if !dir.is_dir() {
        return Ok(());
    }
    let used: HashSet<String> = w
        .objects
        .iter()
        .map(|(_, o)| w.objects.model_path(o))
        .filter(|p| is_underground(p))
        .filter_map(|p| p.rsplit(['\\', '/']).next().map(|n| n.to_ascii_lowercase()))
        .collect();
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if name.ends_with(".p3d") && !used.contains(&name) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    if used.is_empty() {
        let _ = std::fs::remove_file(dir.join("config.cpp"));
    } else {
        write_config(&dir, &w.meta.map_id)?;
    }
    Ok(())
}

/// Underground lighting triggers (`cfgundergroundtriggers.json`) for every `Underground` generator
/// on `w` with `underground_trigger == true`, in the same JSON schema DayZ and `tunnel::sync_mission_triggers` use.
pub fn trigger_jsons(w: &World, comment: &str) -> Vec<serde_json::Value> {
    use crate::library::GeneratorKind;
    let round3 = |v: f64| (v * 1000.0).round() / 1000.0;
    let mut out = Vec::new();
    for gen in &w.generators {
        let GeneratorKind::Underground(g) = &gen.kind else { continue };
        if !g.underground_trigger {
            continue;
        }
        let shapes = gen.target.shapes(w, crate::shapes::ShapeKind::Polyline);
        let Some(shape) = shapes.first() else { continue };
        let pt_ys = (!shape.heights.is_empty()).then_some(shape.heights.as_slice());
        let spine = build_spine(&shape.points, pt_ys, &w.height, g);
        if spine.len() < 2 {
            continue;
        }
        let total = spine.last().unwrap().s;
        let width = g.width.clamp(2.2, 12.0) as f64 + 1.2;
        let height = g.height.clamp(2.4, 8.0) as f64 + 1.0;
        let box_json = |s0: f64, s1: f64, acco: f64, line_fade: bool, crumbs: Vec<serde_json::Value>| {
            let (p0, _, y0) = eval_spine(&spine, s0);
            let (p1, _, y1) = eval_spine(&spine, s1);
            let dx = p1[0] - p0[0];
            let dz = p1[1] - p0[1];
            let seg_len = dx.hypot(dz).max(2.0);
            let yaw = dx.atan2(dz).to_degrees();
            let mid = [(p0[0] + p1[0]) * 0.5, (p0[1] + p1[1]) * 0.5];
            let cy = (y0 + y1) * 0.5 + height * 0.5 - 0.3;
            let mut obj = serde_json::json!({
                "Comment": comment,
                "Position": [round3(mid[0]), round3(cy), round3(mid[1])],
                "Orientation": [round3(yaw), 0, 0],
                "Size": [round3(width), round3(height), round3(seg_len + 1.0)],
                "EyeAccommodation": acco,
                "InterpolationSpeed": 1,
                "AmbientSoundSet": "Underground_SoundSet",
                "Breadcrumbs": crumbs
            });
            if line_fade {
                if let Some(map) = obj.as_object_mut() {
                    map.insert("UseLinePointFade".into(), serde_json::Value::Bool(true));
                }
            }
            obj
        };
        let fade = (total * 0.35).clamp(4.0, 12.0).min(total * 0.5);
        for (is_open, portal_s, dir) in [(g.open_start, 0.0, 1.0f64), (g.open_end, total, -1.0f64)] {
            if !is_open {
                continue;
            }
            let tr_a = portal_s;
            let tr_b = (portal_s + dir * fade).clamp(0.0, total);
            let crumbs: Vec<serde_json::Value> = [(0.0, 1.0, false), (0.33, 0.6, false), (0.66, 0.25, true), (1.0, 0.0, true)]
                .iter()
                .map(|&(u, acco, lerp)| {
                    let (p, _, y) = eval_spine(&spine, tr_a + (tr_b - tr_a) * u);
                    serde_json::json!({
                        "Position": [round3(p[0]), round3(y + 1.6), round3(p[1])],
                        "EyeAccommodation": acco,
                        "UseRaycast": 0,
                        "Radius": -1,
                        "LightLerp": u8::from(lerp)
                    })
                })
                .collect();
            out.push(box_json(tr_a, tr_b, 0.0, true, crumbs));
        }
        let inner_a = if g.open_start { fade } else { 0.0 };
        let inner_b = if g.open_end { (total - fade).max(inner_a) } else { total };
        let mut s = inner_a;
        while s < inner_b - 0.5 {
            let next = (s + 18.0).min(inner_b);
            out.push(box_json(s, next, 0.0, false, Vec::new()));
            s = next;
        }
    }
    out
}

fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Normalizes a model path for comparison when replacing generator objects.
pub fn object_model_path(store: &ObjectStore, o: &Obj) -> String {
    store.model_path(o).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    #[test]
    fn built_in_underground_styles_produce_hollow_walkable_models() {
        let mut h = Heightmap::new(64, 64, 4.0, 20.0);
        // A hill in the middle so the passage goes underground.
        for j in 0..64 {
            for i in 0..64 {
                let d = ((i as f32 * 4.0 - 128.0) / 36.0).hypot((j as f32 * 4.0 - 128.0) / 36.0);
                h.set(i, j, 20.0 + 18.0 * (-d * d).exp());
            }
        }
        let pts = [[88.0f32, 128.0], [112.0, 128.0], [136.0, 134.0], [156.0, 128.0]];
        for style in UndergroundStyle::ALL {
            let g = match style {
                UndergroundStyle::Cave => UndergroundGen::cave(),
                UndergroundStyle::Mine => UndergroundGen::mine(),
                UndergroundStyle::Bunker => UndergroundGen::bunker(),
            };
            let (pieces, holes) = build_pieces(&pts, &h, &g, None, "TestMap");
            assert!(!pieces.is_empty(), "{style:?} should generate pieces");
            assert!(!holes.is_empty(), "{style:?} should cut entrance holes");
            for p in &pieces {
                assert!(p.underground);
                assert!(p.height.is_some());
                assert!(!p.model.lods.is_empty());
            }
            assert!(pieces.iter().any(|p| p.model.lod(forest_core::mlod::LOD_ROADWAY).is_some_and(|l| !l.faces.is_empty())), "{style:?} needs walkable roadway");
            assert!(pieces.iter().any(|p| p.model.lod(forest_core::mlod::LOD_GEOMETRY).is_some_and(|l| !l.faces.is_empty())), "{style:?} needs collision geometry");
        }
    }

    #[test]
    fn underground_generate_writes_models_and_config_to_work_drive() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("MineMap", 64, 4.0), 20.0);
        for j in 0..64 {
            for i in 0..64 {
                let d_hill = ((i as f32 * 4.0 - 128.0) / 30.0).hypot((j as f32 * 4.0 - 128.0) / 30.0);
                w.height.set(i, j, 20.0 + 16.0 * (-d_hill * d_hill).exp());
            }
        }
        let pts = [[96.0f32, 128.0], [128.0, 128.0], [152.0, 132.0]];
        let gen = generate(&w, 7, &pts, &UndergroundGen::mine(), None, d.path()).unwrap();
        assert!(!gen.objects.is_empty());
        assert_eq!(gen.objects.len(), gen.models.len());
        let dir = d.path().join("MineMap").join(FOLDER);
        let cfg = std::fs::read_to_string(dir.join("config.cpp")).unwrap();
        assert!(cfg.contains("class MineMap_generated_underground"));
        assert!(cfg.contains("HouseNoDestruct"));
        for rel in &gen.models {
            assert!(is_underground(rel), "{rel}");
            assert!(d.path().join(rel.replace('\\', "/")).is_file(), "{rel}");
        }
    }

    #[test]
    fn underground_generator_stays_in_newer_generators_for_older_versions() {
        let d = tempfile::tempdir().unwrap();
        let mut w = World::new(WorldMeta::new("UgCompat", 64, 4.0), 20.0);
        w.generators.push(crate::library::GeneratorInstance {
            id: 1,
            name: "Mine adit".into(),
            target: crate::library::GenTarget::Map,
            kind: crate::library::GeneratorKind::Underground(UndergroundGen::mine()),
            objects: Vec::new(),
            removed: Vec::new(),
            modifier: None,
            mask_modifier: None,
            sat_modifier: None,
            holes: Vec::new(),
            courses: Vec::new(), river_modifier: None, reservoirs: Vec::new(),
        });
        crate::project::save(&w, d.path(), crate::project::SaveParts::ALL).unwrap();
        let raw: serde_json::Value = serde_json::from_slice(&std::fs::read(d.path().join("project.dzwe")).unwrap()).unwrap();
        assert!(raw["generators"].as_array().unwrap().is_empty(), "must not land in generators read by 0.6.1/0.7.0");
        assert_eq!(raw["newer_generators"].as_array().unwrap().len(), 1);
        let back = crate::project::load(d.path()).unwrap();
        assert_eq!(back.generators.len(), 1);
        assert!(matches!(back.generators[0].kind, crate::library::GeneratorKind::Underground(_)));
    }

    #[test]
    fn sample_underground_kit_imports_and_lays_along_polyline() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../samples/kits");
        let files: [(&str, &Path); 3] = [
            ("corridor", &root.join("underground-corridor.gltf")),
            ("portal", &root.join("underground-portal.gltf")),
            ("end", &root.join("underground-end.gltf")),
        ];
        if !files.iter().all(|(_, p)| p.is_file()) {
            return;
        }
        let kit = kit::Kit::make("Sample mine adit", "underground", &files, &kit::Settings::default(), None).unwrap();
        assert!(kit.manifest.underground());
        assert!(kit.manifest.warnings.iter().all(|w| !w.contains("metres")), "{:?}", kit.manifest.warnings);
        let preview = kit_sample(Arc::new(kit));
        assert!(preview.len() >= 3, "expected portal + corridor segments + end cap, got {}", preview.len());
    }
}
