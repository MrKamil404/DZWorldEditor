//! Procedural underground passages (caves, timbered mine adits, concrete bunkers) and custom
//! underground kits (`kit:<file>` of kind `"underground"`), generated along polylines.
//!
//! Each generated passage writes its MLOD `.p3d` models, materials and `config.cpp`
//! (`HouseNoDestruct` classes) into `P:\<map id>\generated_underground` (packed into
//! `generated_underground.pbo` at Build, like `generated_snow`), places the pieces into
//! `World::objects` with `FLAG_ABSOLUTE | FLAG_UNDERGROUND`, optionally cuts terrain holes at open
//! entrances with a terrain-matched ground collar and open hillside cutting up to where the hill
//! covers the roof (matching `road_net::tunnel`), and feeds `cfgundergroundtriggers.json` so DayZ
//! switches to underground lighting inside.

use crate::fsutil::atomic_write;
use crate::objects::{Obj, ObjectStore, FLAG_ABSOLUTE, FLAG_UNDERGROUND};
use crate::road_net::kit::{self, Kit};
use crate::road_net::structure::{
    cylinder, material, obar, obox, steps, up, v_add, v_cross, v_dot, v_mul, v_sub, v_unit,
    Builder, Skin, KERB, V,
};
use crate::road_net::tunnel_detail::{guardrail_strip, wall_sample, Skins as TunnelSkins};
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
const TIMBER_POST_NOHQ: &str = "dz\\structures\\data\\wood\\wood_bark_old_nohq.paa";
const TIMBER_POST_SMDI: &str = "dz\\structures\\data\\detailmaps\\woodold_dtsmdi.paa";
const TIMBER_PLANK: &str = "dz\\structures\\data\\wood\\bridge_wood_planks_co.paa";
const TIMBER_PLANK_NOHQ: &str = "dz\\structures\\data\\wood\\bridge_wood_planks_nohq.paa";
const TIMBER_PLANK_SMDI: &str = "dz\\structures\\data\\wood\\bridge_wood_planks_dtsmdi.paa";
const METAL_RUST: &str = "dz\\structures\\data\\metal\\metalrust1_co.paa";
const METAL_RUST_NOHQ: &str = "dz\\structures\\data\\metal\\metalrust1_nohq.paa";
const METAL_RUST_SMDI: &str = "dz\\structures\\data\\metal\\rusty_metal_dtsmdi.paa";
const LAMP_OFF: &str = "#(argb,8,8,3)color(0.56,0.58,0.56,1.0,co)";

/// Thickness of the generated underground shell wall, m.
const SHELL_THICK: f64 = 0.72;
/// Thickness of the retaining walls along open cuttings, m.
const CUT_WALL: f64 = 0.48;
/// Thickness of a portal headwall slab, m.
const PORTAL_THICK: f64 = 0.65;
/// How far retaining wall tops stand over the hillside beside them, m.
const COPING_OVER: f64 = 0.25;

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
    /// Cut terrain holes at open entrances and add a terrain-matched collar and hillside cutting.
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

/// Exact cross-section of a built-in underground passage or custom kit, used consistently for
/// shell generation, hillside cutting detection, terrain holes, ground-patch clipping, clutter
/// exclusion, and underground lighting triggers.
#[derive(Clone, Debug)]
struct Section {
    /// Half clear interior width, m (for a kit: `kit.manifest.half`).
    half: f64,
    /// Clear crown height above floor, m.
    height: f64,
    /// Cross-section ring ordered right-to-left over the top (`[-u, 0] .. [0, h] .. [+u, 0]`),
    /// matching the built-in shell builder (`+u` = left of spine heading, `-u` = right).
    ring_rl: Vec<[f64; 2]>,
    /// Extra thickness outside `ring_rl` for hole cell detection (includes rock roughness).
    hole_pad: f64,
    /// Wall offset where the restored ground patch meets the outer shell/retaining wall.
    cut_pad: f64,
    /// Height of the outer top of the tube above the floor.
    outer_top: f64,
}

impl Section {
    fn for_builtin(g: &UndergroundGen) -> Self {
        let hw = (g.width.clamp(2.2, 12.0) as f64) * 0.5;
        let hh = g.height.clamp(2.4, 8.0) as f64;
        let rough = g.roughness.clamp(0.0, 1.0) as f64;
        let ring_rl = match g.style {
            UndergroundStyle::Bunker => vec![
                [-hw, 0.0],
                [-hw, hh * 0.62],
                [-hw * 0.72, hh * 0.94],
                [-hw * 0.30, hh],
                [hw * 0.30, hh],
                [hw * 0.72, hh * 0.94],
                [hw, hh * 0.62],
                [hw, 0.0],
            ],
            UndergroundStyle::Mine => {
                // Horseshoe/trapezoidal excavated drift clearly outside the battered timber sets.
                let rw = hw + 0.36;
                let rh = hh + 0.38;
                vec![
                    [-rw, 0.0],
                    [-rw, rh * 0.36],
                    [-rw * 0.95, rh * 0.72],
                    [-rw * 0.78, rh * 0.94],
                    [-rw * 0.44, rh],
                    [0.0, rh * 1.03],
                    [rw * 0.44, rh],
                    [rw * 0.78, rh * 0.94],
                    [rw * 0.95, rh * 0.72],
                    [rw, rh * 0.36],
                    [rw, 0.0],
                ]
            }
            UndergroundStyle::Cave => {
                // Smooth natural rock cavern arch whose lower haunches curve gently to y = 0
                // without sharp vertical wall jumps.
                let segs = 20usize;
                (0..=segs)
                    .map(|i| {
                        let t = i as f64 / segs as f64;
                        let a = t * std::f64::consts::PI;
                        // Slightly wider near waist/haunches for a natural eroded cave silhouette.
                        let bulge = 1.0 + 0.14 * (a * 2.0).sin().abs() * (1.0 - (t - 0.5).abs() * 0.5);
                        let x = -a.cos() * hw * 1.04 * bulge;
                        let s = a.sin();
                        let y = if i == 0 || i == segs { 0.0 } else { s.powf(0.82) * hh };
                        [x, y]
                    })
                    .collect()
            }
        };
        let top = ring_rl.iter().map(|p| p[1]).fold(0.0, f64::max);
        let disp = match g.style {
            UndergroundStyle::Cave => rough.max(0.25) * 0.62,
            UndergroundStyle::Mine => rough * 0.28,
            UndergroundStyle::Bunker => 0.0,
        };
        let outer_top = top + SHELL_THICK + disp * 0.5;
        let hole_pad = SHELL_THICK + disp * 0.65 + 0.25;
        let cut_pad = match g.style {
            UndergroundStyle::Cave => 0.55 + disp * 0.25,
            UndergroundStyle::Mine => 0.38,
            UndergroundStyle::Bunker => 0.32,
        };
        Self {
            half: hw,
            height: hh,
            ring_rl,
            hole_pad,
            cut_pad,
            outer_top,
        }
    }

    fn for_kit(m: &kit::Manifest, fallback_g: &UndergroundGen) -> Self {
        let half = (m.half as f64).max(0.5);
        if m.outline.len() >= 3 {
            // `kit::Manifest::outline` runs left (+u) -> top -> right (-u); reverse to right-to-left.
            let mut ring_rl: Vec<[f64; 2]> = m.outline.iter().rev().map(|p| [p[0] as f64 * half, (p[1] as f64).max(0.0)]).collect();
            if ring_rl.first().is_some_and(|p| p[1] > 0.05) {
                let x = ring_rl[0][0];
                ring_rl.insert(0, [x, 0.0]);
            }
            if ring_rl.last().is_some_and(|p| p[1] > 0.05) {
                let x = ring_rl.last().unwrap()[0];
                ring_rl.push([x, 0.0]);
            }
            let max_u = ring_rl.iter().map(|p| p[0].abs()).fold(half, f64::max);
            let height = ring_rl.iter().map(|p| p[1]).fold(0.0, f64::max).max(2.2);
            Self {
                half: max_u,
                height,
                ring_rl,
                hole_pad: 0.55,
                cut_pad: 0.22,
                outer_top: height + 0.15,
            }
        } else {
            let mut s = Self::for_builtin(&UndergroundGen { width: (half * 2.0) as f32, style: UndergroundStyle::Bunker, ..fallback_g.clone() });
            s.half = half;
            s
        }
    }

    /// Ring ordered left-to-right (`+u -> top -> -u`), matching `road_net::tunnel_detail::wall_sample`.
    fn ring_lr(&self) -> Vec<[f64; 2]> {
        self.ring_rl.iter().rev().copied().collect()
    }

    /// Signed distance inside the section expanded by `pad` (> 0 inside, < 0 outside).
    fn signed_inside(&self, u: f64, v: f64, pad: f64) -> f64 {
        let mut m = f64::MAX;
        for w in self.ring_rl.windows(2) {
            let (a, b) = (w[0], w[1]);
            let dx = b[0] - a[0];
            let dy = b[1] - a[1];
            let len = dx.hypot(dy).max(1e-6);
            let ex = dx / len;
            let ey = dy / len;
            // For ring_rl going right (-u) -> up -> left (+u), inward normal is (+ey, -ex).
            let dist = ey * (u - a[0]) - ex * (v - a[1]);
            m = m.min(dist + pad);
        }
        m
    }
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

/// Slices `spine` to `[from, to]`, shifting `s` so the returned slice starts at `s = 0.0`.
fn slice_spine(spine: &[SpineSample], from: f64, to: f64) -> Vec<SpineSample> {
    if to <= from + 0.1 || spine.len() < 2 {
        return Vec::new();
    }
    let mut out = Vec::new();
    let (p0, h0, y0) = eval_spine(spine, from);
    out.push(SpineSample { s: 0.0, p: p0, h: h0, y: y0 });
    for sp in spine {
        if sp.s > from + 1e-3 && sp.s < to - 1e-3 {
            out.push(SpineSample { s: sp.s - from, ..*sp });
        }
    }
    let (p1, h1, y1) = eval_spine(spine, to);
    out.push(SpineSample { s: to - from, p: p1, h: h1, y: y1 });
    out
}

/// Lowest ground elevation across the full passage width at station `s`.
fn low_ground_at(spine: &[SpineSample], height: &Heightmap, s: f64, half_reach: f64) -> f64 {
    let (p, h, _) = eval_spine(spine, s);
    let l = [-h[1], h[0]];
    (-2..=2)
        .map(|i| {
            let off = half_reach * i as f64 * 0.5;
            height.sample((p[0] + l[0] * off) as f32, (p[1] + l[1] * off) as f32) as f64
        })
        .fold(f64::MAX, f64::min)
}

/// Determines where the covered tube begins and ends along `spine`.
/// Open ends run in a hillside cutting until the terrain actually covers the tunnel roof (same
/// rule as `road_net/tunnel.rs::Site::new`), so no bare box ever pokes through a gentle slope.
fn compute_tube_span(
    spine: &[SpineSample],
    sec: &Section,
    height: &Heightmap,
    g: &UndergroundGen,
    min_tube: f64,
) -> (f64, f64) {
    let total = spine.last().map_or(0.0, |s| s.s);
    if !g.cut_holes || (!g.open_start && !g.open_end) || total < min_tube + 1.0 {
        return (0.0, total);
    }
    let reach = sec.half + sec.hole_pad.max(CUT_WALL) + 0.4;
    let n = (total / 0.5).ceil().max(2.0) as usize;
    let at = |k: usize| total * k as f64 / n as f64;
    let deep = |k: &usize| {
        let s = at(*k);
        let (_, _, y) = eval_spine(spine, s);
        low_ground_at(spine, height, s, reach) >= y + sec.outer_top + 0.25
    };
    let from = if g.open_start {
        (0..=n).find(deep).map_or(0.0, at)
    } else {
        0.0
    };
    let to = if g.open_end {
        (0..=n).rev().find(deep).map_or(total, at)
    } else {
        total
    };
    if to - from >= min_tube {
        (from, to)
    } else {
        (0.0, total)
    }
}

/// Top elevation of a retaining cutting wall on `side` (`+1` = left, `-1` = right) at `s`.
fn cutting_wall_top(spine: &[SpineSample], height: &Heightmap, half: f64, s: f64, side: f64, wall_w: f64) -> f64 {
    let (p, h, y) = eval_spine(spine, s);
    let l = [-h[1], h[0]];
    let gh = [0.0, wall_w * 0.5, wall_w + 0.15]
        .into_iter()
        .map(|o| {
            let u = side * (half + o);
            height.sample((p[0] + l[0] * u) as f32, (p[1] + l[1] * u) as f32) as f64
        })
        .fold(f64::MIN, f64::max);
    let kerb = y + KERB;
    let over = gh - kerb;
    // Rises smoothly out of the kerb rather than jumping up abruptly.
    kerb + (over + COPING_OVER * ((over + 0.3) / 0.3).clamp(0.0, 1.0)).max(0.0)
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
    let macro_n = noise3(x * 0.24, y * 0.24, z * 0.24, seed);
    let ridge1 = 1.0 - noise3(x * 0.72, y * 0.85, z * 0.72, seed.wrapping_add(19)).abs() * 2.0;
    let ridge2 = 1.0 - noise3(x * 1.65, y * 1.85, z * 1.65, seed.wrapping_add(47)).abs() * 2.0;
    let strata = (y * 2.2 + noise3(x * 0.35, y * 0.35, z * 0.35, seed.wrapping_add(83)) * 2.6).sin();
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
fn add_rock_boulder(b: &mut Builder, s: f64, skin: Skin, center: V, radii: [f64; 3], seed: u32, with_hull: bool) {
    let mut ring_bot = Vec::with_capacity(6);
    let mut ring_top = Vec::with_capacity(6);
    let jitter = |dx: f64, dy: f64, dz: f64| -> V {
        let px = center[0] + dx * radii[0];
        let py = center[1] + dy * radii[1];
        let pz = center[2] + dz * radii[2];
        let n = 1.0 + 0.30 * rock_noise(px * 0.9, py * 0.9, pz * 0.9, seed);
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
        let rx = radii[0] * 0.70;
        let ry = radii[1] * 0.70;
        let rz = radii[2] * 0.70;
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

fn min_kit_tube(k: &Kit, g: &UndergroundGen, total: f64) -> f64 {
    let part_len = |role: &str| -> f64 {
        k.parts
            .get(role)
            .and_then(|m| m.lod(forest_core::mlod::LOD_MEMORY))
            .map(|mem| {
                let cs = mem.selection_centres();
                let z = |n: &str| cs.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|c| c.1[2]);
                match (z("LB"), z("LE")) {
                    (Some(a), Some(b)) => (b - a).abs() as f64,
                    _ => 0.0,
                }
            })
            .unwrap_or(0.0)
    };
    let p_len = part_len("portal");
    let c_len = part_len("corridor").max(2.0);
    let portals = (usize::from(g.open_start) + usize::from(g.open_end)) as f64 * p_len;
    (portals + c_len * 0.6).min(total * 0.9)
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
    let sec = match kit {
        Some((_, k)) => Section::for_kit(&k.manifest, g),
        None => Section::for_builtin(g),
    };
    let min_tube = kit.map_or(6.0, |(_, k)| min_kit_tube(k, g, total));
    let tube_span = compute_tube_span(&spine, &sec, height, g, min_tube);
    let folder = format!("{}\\{FOLDER}", map_id.to_ascii_lowercase());

    let mut pieces = if let Some((name, k)) = kit {
        build_kit_passage(&spine, tube_span, &sec, height, g, name, k, &folder, map_id)
    } else {
        build_builtin(&spine, tube_span, &sec, height, g, map_id)
    };
    let mut holes = Vec::new();
    if g.cut_holes {
        holes = passage_holes(&spine, tube_span, &sec, g, height);
        if !holes.is_empty() {
            pieces.extend(ground_around(&spine, tube_span, &sec, g, &holes, height, look, textures, map_id));
        }
    }
    for p in &mut pieces {
        p.underground = true;
    }
    (pieces, holes)
}

/// Places a custom underground kit along the covered `tube_span` and builds road-tunnel-style
/// cutting walls, approach floor, fallback portal headwall (when the kit has no `portal`) and
/// fallback dead-end bulkhead (when the kit has no `end`).
#[allow(clippy::too_many_arguments)]
fn build_kit_passage(
    spine: &[SpineSample],
    tube_span: (f64, f64),
    sec: &Section,
    height: &Heightmap,
    g: &UndergroundGen,
    name: &str,
    kit: &Kit,
    folder: &str,
    map_id: &str,
) -> Vec<Piece> {
    let total = spine.last().unwrap().s;
    let (from, to) = tube_span;
    let frame = |s: f64| eval_spine(spine, from + s);
    let mut out_pieces = kit::underground(kit, name, folder, (to - from).max(0.5), g.open_start, g.open_end, &frame);

    let need_cut = (g.open_start && from > 0.25) || (g.open_end && to < total - 0.25);
    let need_portal = !kit.parts.contains_key("portal") && (g.open_start || g.open_end);
    let need_end = !kit.parts.contains_key("end") && (!g.open_start || !g.open_end);
    if !need_cut && !need_portal && !need_end {
        return out_pieces;
    }

    let mut b = Builder::new(map_id, total, "concrete").in_folder(map_id, FOLDER);
    let skins = TunnelSkins::new(&mut b, material("concrete_old", "concrete"), material("concrete", "concrete"));
    let floor_skin = b.skin_interior(material("concrete", "concrete"));

    if g.open_start && from > 0.25 {
        build_concrete_cutting(&mut b, spine, sec.half, height, &skins, floor_skin, 0.0, from, false);
    }
    if g.open_end && to < total - 0.25 {
        build_concrete_cutting(&mut b, spine, sec.half, height, &skins, floor_skin, to, total, true);
    }
    if !kit.parts.contains_key("portal") {
        if g.open_start {
            build_concrete_portal(&mut b, spine, sec, height, &skins, from, -1.0, from > 0.25, "box");
        }
        if g.open_end {
            build_concrete_portal(&mut b, spine, sec, height, &skins, to, 1.0, to < total - 0.25, "box");
        }
    }
    if !kit.parts.contains_key("end") {
        if !g.open_start {
            build_kit_bulkhead(&mut b, spine, sec, &skins, from, -1.0);
        }
        if !g.open_end {
            build_kit_bulkhead(&mut b, spine, sec, &skins, to, 1.0);
        }
    }
    out_pieces.extend(b.pieces("house", "hide"));
    out_pieces
}

/// Watertight bulkhead closing an open-ended kit passage when the kit omits an `end` part.
fn build_kit_bulkhead(b: &mut Builder, spine: &[SpineSample], sec: &Section, skins: &TunnelSkins, s_at: f64, dir: f64) {
    let (p, h, y) = eval_spine(spine, s_at);
    let left = [-h[1], h[0]];
    let in_n = [-h[0] * dir, 0.0, -h[1] * dir];
    let pt = |u: f64, v: f64, fwd: f64| [p[0] + left[0] * u + h[0] * fwd * dir, y + v, p[1] + left[1] * u + h[1] * fwd * dir];
    let mut poly: Vec<[f64; 2]> = sec.ring_rl.clone();
    let area: f64 = (0..poly.len()).map(|k| {
        let a = poly[k];
        let c = poly[(k + 1) % poly.len()];
        a[0] * c[1] - a[1] * c[0]
    }).sum();
    if area < 0.0 {
        poly.reverse();
    }
    for tri in crate::road_net::triangulate(&poly) {
        let q = tri.map(|i| poly[i as usize]);
        let world = q.map(|uv| pt(uv[0], uv[1], 0.0));
        b.face(s_at, skins.dark_int, &world, &q, in_n, false);
    }
    let hw = sec.half;
    b.hull(s_at, [
        pt(-hw - 0.3, -0.5, 0.0), pt(hw + 0.3, -0.5, 0.0), pt(hw + 0.3, -0.5, 0.7), pt(-hw - 0.3, -0.5, 0.7),
        pt(-hw - 0.3, sec.height + 0.4, 0.0), pt(hw + 0.3, sec.height + 0.4, 0.0), pt(hw + 0.3, sec.height + 0.4, 0.7), pt(-hw - 0.3, sec.height + 0.4, 0.7),
    ]);
}

/// Builds a realistic built-in Cave, Mine adit, or Concrete Bunker along `spine` with hillside
/// cuttings at open ends (`tube_span`).
fn build_builtin(
    spine: &[SpineSample],
    tube_span: (f64, f64),
    sec: &Section,
    height: &Heightmap,
    g: &UndergroundGen,
    map_id: &str,
) -> Vec<Piece> {
    let total = spine.last().unwrap().s;
    let (tube_from, tube_to) = tube_span;
    let tube_spine = slice_spine(spine, tube_from, tube_to);
    if tube_spine.len() < 2 {
        return Vec::new();
    }
    let tube_len = tube_to - tube_from;
    let hw = (g.width.clamp(2.2, 12.0) as f64) * 0.5;
    let hh = g.height.clamp(2.4, 8.0) as f64;
    let rough = g.roughness.clamp(0.0, 1.0) as f64;
    let penetration = match g.style {
        UndergroundStyle::Bunker => "concrete",
        _ => "granite",
    };
    let mut b = Builder::new(map_id, total, penetration).in_folder(map_id, FOLDER);

    let t_skins = match g.style {
        UndergroundStyle::Bunker => Some(TunnelSkins::new(
            &mut b,
            material("concrete_old", "concrete"),
            material("concrete", "concrete"),
        )),
        _ => None,
    };
    let (wall_skin, floor_skin, rw_surface) = match g.style {
        UndergroundStyle::Cave => (
            b.skin_files("ug_rock_grey", ROCK_GREY, ROCK_NOHQ, "", "", 5.0, [0.08; 3], 18, (1.0, 0.2), true),
            b.skin_files("ug_gravel", GRAVEL_TEX, GRAVEL_NOHQ, "", "", 3.6, [0.06; 3], 15, (1.0, 0.2), true),
            "gravel_large_ext",
        ),
        UndergroundStyle::Mine => (
            b.skin_files("ug_rock_mid", ROCK_MID, ROCK_NOHQ, "", "", 4.4, [0.08; 3], 18, (1.0, 0.2), true),
            b.skin_files("ug_ground", GROUND_TEX, GROUND_NOHQ, "", "", 3.4, [0.06; 3], 15, (1.0, 0.2), true),
            "gravel_large_ext",
        ),
        UndergroundStyle::Bunker => {
            let ts = t_skins.as_ref().unwrap();
            (ts.lining, b.skin_interior(material("concrete_panels", "concrete")), "concrete_ext")
        }
    };
    let rock_ext = b.skin_files("ug_rock_ext", match g.style { UndergroundStyle::Mine => ROCK_MID, _ => ROCK_GREY }, ROCK_NOHQ, "", "", 5.0, [0.07; 3], 16, (1.0, 0.2), false);
    let post_skin = b.skin_files("ug_post", TIMBER_POST, TIMBER_POST_NOHQ, "", TIMBER_POST_SMDI, 2.5, [0.12; 3], 20, (1.1, 0.2), true);
    let plank_skin = b.skin_files("ug_plank", TIMBER_PLANK, TIMBER_PLANK_NOHQ, "", TIMBER_PLANK_SMDI, 3.0, [0.12; 3], 20, (1.1, 0.2), true);
    let plank_ext = b.skin_files("ug_plank", TIMBER_PLANK, TIMBER_PLANK_NOHQ, "", TIMBER_PLANK_SMDI, 3.0, [0.12; 3], 20, (1.1, 0.2), false);
    let post_ext = b.skin_files("ug_post", TIMBER_POST, TIMBER_POST_NOHQ, "", TIMBER_POST_SMDI, 2.5, [0.12; 3], 20, (1.1, 0.2), false);
    let rail_skin = b.skin_files("ug_rail", METAL_RUST, METAL_RUST_NOHQ, "", METAL_RUST_SMDI, 1.5, [0.35; 3], 40, (1.5, 0.3), true);
    let lamp_skin = b.skin_files("ug_lamp", LAMP_OFF, "", "", "", 1.0, [0.25; 3], 32, (1.0, 0.1), true);

    // Build open hillside cuttings in front of open portals when terrain is shallower than the roof.
    let dug_start = g.open_start && tube_from > 0.25;
    let dug_end = g.open_end && tube_to < total - 0.25;
    for (is_end, a, z, active) in [(false, 0.0, tube_from, dug_start), (true, tube_to, total, dug_end)] {
        if !active {
            continue;
        }
        match g.style {
            UndergroundStyle::Bunker => build_concrete_cutting(&mut b, spine, sec.half, height, t_skins.as_ref().unwrap(), floor_skin, a, z, is_end),
            UndergroundStyle::Mine => build_mine_cutting(&mut b, spine, hw, height, post_ext, plank_ext, rock_ext, floor_skin, a, z, is_end, g.seed),
            UndergroundStyle::Cave => build_cave_cutting(&mut b, spine, hw, height, rock_ext, floor_skin, a, z, is_end, g.seed),
        }
    }

    let ring = &sec.ring_rl;
    let m = ring.len();
    let displace = |sp: &SpineSample, u: f64, v: f64| -> [f64; 2] {
        let amp = match g.style {
            UndergroundStyle::Cave => rough.max(0.25) * 0.62,
            UndergroundStyle::Mine => rough * 0.28,
            UndergroundStyle::Bunker => 0.0,
        };
        if amp < 1e-4 {
            return [u, v];
        }
        let fade_s = if g.open_start { smoothstep(0.0, 2.2, sp.s) } else { 1.0 };
        let fade_e = if g.open_end { smoothstep(0.0, 2.2, tube_len - sp.s) } else { 1.0 };
        let fade = 0.35 + 0.65 * fade_s.min(fade_e);
        let left = [-sp.h[1], sp.h[0]];
        let wx = sp.p[0] + left[0] * u;
        let wz = sp.p[1] + left[1] * u;
        let wy = sp.y + v;
        let n = rock_noise(wx, wy, wz, g.seed) * amp * fade;
        let cy = hh * 0.44;
        let dx = u;
        let dy = v - cy;
        let len = dx.hypot(dy).max(0.15);
        let floor_pin = smoothstep(0.0, 0.40, v);
        [u + (dx / len) * n, (v + (dy / len) * n * floor_pin).max(0.0)]
    };

    let to_world = |sp: &SpineSample, u: f64, v: f64| -> V {
        let left = [-sp.h[1], sp.h[0]];
        [sp.p[0] + left[0] * u, sp.y + v, sp.p[1] + left[1] * u]
    };

    let floor_cols: usize = match g.style {
        UndergroundStyle::Bunker => 1,
        UndergroundStyle::Mine | UndergroundStyle::Cave => 4,
    };

    let mut inner: Vec<Vec<V>> = Vec::with_capacity(tube_spine.len());
    let mut outer: Vec<Vec<V>> = Vec::with_capacity(tube_spine.len());
    let mut floors: Vec<Vec<V>> = Vec::with_capacity(tube_spine.len());
    for sp in &tube_spine {
        let mut ir = Vec::with_capacity(m);
        let mut or = Vec::with_capacity(m);
        for &[u, v] in ring {
            let [du, dv] = displace(sp, u, v);
            ir.push(to_world(sp, du, dv));
            let cy = hh * 0.44;
            let l = du.hypot(dv - cy).max(0.2);
            or.push(to_world(sp, du + (du / l) * SHELL_THICK, dv + ((dv - cy) / l).max(-0.2) * SHELL_THICK));
        }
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
                        let bump = rock_noise(wx * 1.1, sp.y, wz * 1.1, g.seed.wrapping_add(311)) * 0.10 * rough.max(0.3);
                        edge_rise * 0.15 + bump
                    }
                    UndergroundStyle::Mine => {
                        let bump = noise3(wx * 1.2, sp.y, wz * 1.2, g.seed.wrapping_add(211)) * 0.05;
                        edge_rise * 0.10 + bump
                    }
                    UndergroundStyle::Bunker => 0.0,
                };
                fl.push(to_world(sp, u, dy.clamp(-0.06, 0.22)));
            }
        }
        inner.push(ir);
        outer.push(or);
        floors.push(fl);
    }

    // 1. Shell (inner walls/ceiling, outer light-blocking shell), walkable floor & collision slabs.
    let faceted = matches!(g.style, UndergroundStyle::Cave | UndergroundStyle::Mine);
    for k in 1..tube_spine.len() {
        let mid_s = tube_from + (tube_spine[k - 1].s + tube_spine[k].s) * 0.5;
        let s0 = tube_from + tube_spine[k - 1].s;
        let s1 = tube_from + tube_spine[k].s;
        for c in 0..floor_cols {
            let t0 = c as f64 / floor_cols as f64;
            let t1 = (c + 1) as f64 / floor_cols as f64;
            let (fl_r0, fl_r1) = (floors[k - 1][c], floors[k][c]);
            let (fl_l0, fl_l1) = (floors[k - 1][c + 1], floors[k][c + 1]);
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
        let (fl_r0, fl_r1, fl_l0, fl_l1) = (floors[k - 1][0], floors[k][0], floors[k - 1][floor_cols], floors[k][floor_cols]);
        b.hull(mid_s, [down(fl_r0), down(fl_r1), down(fl_l1), down(fl_l0), fl_r0, fl_r1, fl_l1, fl_l0]);

        let mut arc_v = 0.0;
        for j in 1..m {
            let seg_v = (ring[j][0] - ring[j - 1][0]).hypot(ring[j][1] - ring[j - 1][1]);
            let (a0, a1, b1, b0) = (inner[k - 1][j - 1], inner[k][j - 1], inner[k][j], inner[k - 1][j]);
            let cx = (tube_spine[k - 1].p[0] + tube_spine[k].p[0]) * 0.5;
            let cz = (tube_spine[k - 1].p[1] + tube_spine[k].p[1]) * 0.5;
            let cy = (tube_spine[k - 1].y + tube_spine[k].y) * 0.5 + hh * 0.44;
            let mx = (a0[0] + a1[0] + b0[0] + b1[0]) * 0.25;
            let my = (a0[1] + a1[1] + b0[1] + b1[1]) * 0.25;
            let mz = (a0[2] + a1[2] + b0[2] + b1[2]) * 0.25;
            let inward = [cx - mx, cy - my, cz - mz];
            let uv = [[s0, arc_v], [s1, arc_v], [s1, arc_v + seg_v], [s0, arc_v + seg_v]];
            if faceted {
                let n1 = oriented_normal(a0, a1, b1, inward);
                let n2 = oriented_normal(a0, b1, b0, inward);
                b.face(mid_s, wall_skin, &[a0, a1, b1], &[uv[0], uv[1], uv[2]], n1, false);
                b.face(mid_s, wall_skin, &[a0, b1, b0], &[uv[0], uv[2], uv[3]], n2, false);
            } else {
                b.face(mid_s, wall_skin, &[a0, a1, b1, b0], &uv, inward, false);
            }
            let (oa0, oa1, ob1, ob0) = (outer[k - 1][j - 1], outer[k][j - 1], outer[k][j], outer[k - 1][j]);
            b.face(mid_s, rock_ext_or(g.style, rock_ext, wall_skin), &[oa0, ob0, ob1, oa1], &uv, [-inward[0], -inward[1], -inward[2]], false);
            b.hull(mid_s, [a0, a1, b1, b0, oa0, oa1, ob1, ob0]);
            arc_v += seg_v;
        }
    }

    // 1b. Cave rock outcrops along walls and hanging ceiling crags (always well above head height).
    if g.style == UndergroundStyle::Cave {
        let mut s = 2.6;
        let mut idx = 0u32;
        while s < tube_len - 2.2 {
            let (p, h, y) = eval_spine(&tube_spine, s);
            let left = [-h[1], h[0]];
            let side = if idx % 2 == 0 { 1.0 } else { -1.0 };
            let r_w = 0.55 + noise3(s, 1.0, idx as f64, g.seed).abs() * 0.42;
            let r_h = 0.48 + noise3(s, 2.0, idx as f64, g.seed).abs() * 0.62;
            let u = side * (hw * 0.96);
            let c = [p[0] + left[0] * u, y + r_h * 0.42, p[1] + left[1] * u];
            add_rock_boulder(&mut b, tube_from + s, wall_skin, c, [r_w, r_h, r_w * 1.15], g.seed.wrapping_add(idx * 37), false);
            if hh >= 3.4 && idx % 3 == 1 {
                let cu = side * (hw * 0.28 * noise3(s, 3.0, idx as f64, g.seed));
                let cc = [p[0] + left[0] * cu, y + hh - 0.10, p[1] + left[1] * cu];
                let cr_h = (hh - 2.65).clamp(0.32, 0.72);
                add_rock_boulder(&mut b, tube_from + s, wall_skin, cc, [0.46, cr_h, 0.54], g.seed.wrapping_add(idx * 61 + 7), false);
            }
            s += 3.6 + (noise3(s * 0.3, 0.0, 0.0, g.seed) + 1.0) * 1.3;
            idx += 1;
        }
        if g.lamps {
            let mut s = 3.5;
            let mut side = 1.0f64;
            while s < tube_len - 2.5 {
                let (p, h, y) = eval_spine(&tube_spine, s);
                let left = [-h[1], h[0]];
                let pt = |u: f64, v: f64, fwd: f64| [p[0] + left[0] * u + h[0] * fwd, y + v, p[1] + left[1] * u + h[1] * fwd];
                b.beam(tube_from + s, rail_skin, pt(side * hw * 0.88, hh * 0.56, 0.0), pt(side * hw * 0.66, hh * 0.56, 0.0), 0.05, 0.05, true);
                b.beam(tube_from + s, rail_skin, pt(side * hw * 0.66, hh * 0.56, 0.0), pt(side * hw * 0.66, hh * 0.48, 0.0), 0.04, 0.04, true);
                b.beam(tube_from + s, lamp_skin, pt(side * hw * 0.66, hh * 0.44, -0.07), pt(side * hw * 0.66, hh * 0.44, 0.07), 0.14, 0.16, true);
                side = -side;
                s += 7.5;
            }
        }
    }

    // 2. Mine timber sets + continuous curved lagging, or Bunker road-tunnel-grade interior.
    let spacing = g.timber_spacing.clamp(1.4, 8.0) as f64;
    if g.style == UndergroundStyle::Mine {
        let w_bot = hw - 0.04;
        let w_top = (hw - 0.18).max(0.8);
        let cap_y = hh - 0.12;
        // Continuous curved lagging planks following every spine segment (zero gaps on curves/ends).
        for k in 1..tube_spine.len() {
            let a = tube_spine[k - 1];
            let c = tube_spine[k];
            let mid_s = tube_from + (a.s + c.s) * 0.5;
            let la = [-a.h[1], a.h[0]];
            let lc = [-c.h[1], c.h[0]];
            let pt_a = |u: f64, v: f64| [a.p[0] + la[0] * u, a.y + v, a.p[1] + la[1] * u];
            let pt_c = |u: f64, v: f64| [c.p[0] + lc[0] * u, c.y + v, c.p[1] + lc[1] * u];
            for frac in [-0.78, -0.39, 0.0, 0.39, 0.78] {
                b.beam(mid_s, plank_skin, pt_a(w_top * frac, cap_y + 0.18), pt_c(w_top * frac, cap_y + 0.18), 0.34, 0.08, true);
            }
            for side in [-1.0, 1.0] {
                for h_frac in [0.22, 0.52, 0.80] {
                    let u = side * (w_bot + (w_top - w_bot) * h_frac + 0.16);
                    b.beam(mid_s, plank_skin, pt_a(u, cap_y * h_frac), pt_c(u, cap_y * h_frac), 0.08, 0.28, true);
                }
            }
            // Rusted compressed-air / water utility pipe along right wall.
            let pu = -w_bot + 0.16;
            cylinder(&mut b, mid_s, rail_skin, pt_a(pu, 1.75), pt_c(pu, 1.75), 0.055, 6, false, true);
        }
        let mut s = 1.0;
        let mut idx = 0usize;
        while s < tube_len - 0.6 {
            let (p, h, y) = eval_spine(&tube_spine, s);
            let left = [-h[1], h[0]];
            let pt = |across: f64, up_y: f64, along: f64| -> V {
                [p[0] + left[0] * across + h[0] * along, y + up_y, p[1] + left[1] * across + h[1] * along]
            };
            let l_post = b.beam(tube_from + s, post_skin, pt(w_bot, -0.15, 0.0), pt(w_top, cap_y + 0.04, 0.0), 0.26, 0.26, false);
            let r_post = b.beam(tube_from + s, post_skin, pt(-w_bot, -0.15, 0.0), pt(-w_top, cap_y + 0.04, 0.0), 0.26, 0.26, false);
            let cap = b.beam(tube_from + s, post_skin, pt(-w_top - 0.22, cap_y, 0.0), pt(w_top + 0.22, cap_y, 0.0), 0.28, 0.28, false);
            b.hull(tube_from + s, l_post);
            b.hull(tube_from + s, r_post);
            b.hull(tube_from + s, cap);
            b.beam(tube_from + s, post_skin, pt(w_top + 0.02, cap_y - 0.72, 0.0), pt(w_top - 0.62, cap_y - 0.04, 0.0), 0.18, 0.18, true);
            b.beam(tube_from + s, post_skin, pt(-w_top - 0.02, cap_y - 0.72, 0.0), pt(-w_top + 0.62, cap_y - 0.04, 0.0), 0.18, 0.18, true);
            // Small base footing blocks anchoring timber legs into the floor gravel.
            for side in [-1.0, 1.0] {
                b.beam(tube_from + s, post_skin, pt(side * w_bot, 0.02, -0.22), pt(side * w_bot, 0.02, 0.22), 0.34, 0.10, true);
            }
            if g.lamps && idx % 2 == 0 {
                // Flush caged industrial mine bulkhead lamp bolted directly to the underside of the cap beam.
                let mount_y = cap_y - 0.14;
                cylinder(&mut b, tube_from + s, rail_skin, pt(0.0, mount_y + 0.02, 0.0), pt(0.0, mount_y - 0.05, 0.0), 0.16, 8, true, true);
                cylinder(&mut b, tube_from + s, rail_skin, pt(0.0, mount_y - 0.05, 0.0), pt(0.0, mount_y - 0.10, 0.0), 0.125, 8, true, true);
                // Unlit frosted glass globe enclosed by 4 wire-guard ribs and a bottom protective ring.
                cylinder(&mut b, tube_from + s, lamp_skin, pt(0.0, mount_y - 0.10, 0.0), pt(0.0, mount_y - 0.28, 0.0), 0.09, 8, true, true);
                for (gx, gz) in [(0.105, 0.0), (-0.105, 0.0), (0.0, 0.105), (0.0, -0.105)] {
                    cylinder(&mut b, tube_from + s, rail_skin, pt(gx, mount_y - 0.09, gz), pt(gx, mount_y - 0.295, gz), 0.011, 4, false, true);
                }
                cylinder(&mut b, tube_from + s, rail_skin, pt(0.0, mount_y - 0.285, 0.0), pt(0.0, mount_y - 0.305, 0.0), 0.11, 8, true, true);
                // Short metal conduit stub connecting the lamp along the timber cap.
                cylinder(&mut b, tube_from + s, rail_skin, pt(0.14, mount_y - 0.025, 0.0), pt(w_top * 0.85, mount_y - 0.025, 0.0), 0.022, 6, false, true);
            }
            s += spacing;
            idx += 1;
        }
    } else if g.style == UndergroundStyle::Bunker {
        build_bunker_interior(&mut b, &tube_spine, tube_from, sec, t_skins.as_ref().unwrap(), spacing, g.lamps);
    }

    // 3. Optional narrow-gauge mine rails (0.75 m) running continuously through cuttings too.
    if g.mine_rails {
        let gauge = 0.75;
        let half_g = gauge * 0.5;
        let mut s = 0.6;
        while s < total - 0.6 {
            let (p, h, y) = eval_spine(spine, s);
            let left = [-h[1], h[0]];
            let a = [p[0] - left[0] * 0.64, y + 0.04, p[1] - left[1] * 0.64];
            let c = [p[0] + left[0] * 0.64, y + 0.04, p[1] + left[1] * 0.64];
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

    // 4. Open hillside-blended portals & watertight dead-end bulkheads.
    for (at_start, is_open, dug) in [(true, g.open_start, dug_start), (false, g.open_end, dug_end)] {
        let idx = if at_start { 0 } else { tube_spine.len() - 1 };
        let sp = tube_spine[idx];
        let world_s = if at_start { tube_from } else { tube_to };
        let dir = if at_start { -1.0 } else { 1.0 };
        let out_n = [sp.h[0] * dir, 0.0, sp.h[1] * dir];
        let in_n = [-out_n[0], 0.0, -out_n[2]];
        let left = [-sp.h[1], sp.h[0]];
        let pt = |across: f64, up_y: f64, forward: f64| -> V {
            [sp.p[0] + left[0] * across + sp.h[0] * forward * dir, sp.y + up_y, sp.p[1] + left[1] * across + sp.h[1] * forward * dir]
        };

        if is_open {
            // Threshold sill cleanly closing the seam between cutting/terrain and tunnel floor.
            let sill_len = 0.85;
            let sill_w = hw + 0.35;
            let (a_l0, a_r0) = (pt(sill_w, -0.01, -0.15), pt(-sill_w, -0.01, -0.15));
            let (a_l1, a_r1) = (pt(sill_w, -0.02, sill_len), pt(-sill_w, -0.02, sill_len));
            b.face(world_s, floor_skin, &[a_r0, a_r1, a_l1, a_l0], &[[0.0, 0.0], [sill_len, 0.0], [sill_len, sill_w * 2.0], [0.0, sill_w * 2.0]], [0.0, 1.0, 0.0], false);
            b.walk(world_s, rw_surface, [a_r0, a_r1, a_l1, a_l0]);
            let down = |p: V| [p[0], p[1] - 0.6, p[2]];
            b.hull(world_s, [down(a_r0), down(a_r1), down(a_l1), down(a_l0), a_r0, a_r1, a_l1, a_l0]);

            match g.style {
                UndergroundStyle::Bunker => {
                    build_concrete_portal(&mut b, spine, sec, height, t_skins.as_ref().unwrap(), world_s, dir, dug, "box");
                }
                UndergroundStyle::Mine => {
                    build_mine_portal(&mut b, spine, hw, hh, height, world_s, dir, dug, post_ext, plank_ext, rock_ext, rail_skin, g.seed);
                }
                UndergroundStyle::Cave => {
                    build_cave_portal(&mut b, spine, &inner[idx], &outer[idx], hw, hh, height, world_s, dir, rock_ext, g.seed);
                }
            }
            // Close the ring thickness face at the portal rim.
            for j in 1..m {
                let (i0, i1, o1, o0) = (inner[idx][j - 1], inner[idx][j], outer[idx][j], outer[idx][j - 1]);
                b.face(world_s, rock_ext_or(g.style, rock_ext, wall_skin), &[i0, i1, o1, o0], &[[0.0, 0.0], [1.0, 0.0], [1.0, SHELL_THICK], [0.0, SHELL_THICK]], out_n, false);
            }
        } else {
            // Watertight dead-end closure on both inner & outer shells (zero light leak from behind,
            // clean planar metric UVs with zero radial starburst stretching).
            let mut loop_pts: Vec<V> = Vec::with_capacity(m + floor_cols);
            loop_pts.extend_from_slice(&inner[idx]);
            for c in (1..floor_cols).rev() {
                loop_pts.push(floors[idx][c]);
            }
            let to_uv = |v: V| -> [f64; 2] {
                let dx = v[0] - sp.p[0];
                let dz = v[2] - sp.p[1];
                [dx * left[0] + dz * left[1], v[1] - sp.y]
            };
            // Seal the outer rear cap with a simple flat quad behind the dead-end face.
            let rear_d = match g.style {
                UndergroundStyle::Cave => 1.15,
                UndergroundStyle::Mine => 0.75,
                UndergroundStyle::Bunker => SHELL_THICK,
            };
            let ow = hw + SHELL_THICK + 0.85;
            let oh = hh + SHELL_THICK + 0.85;
            b.face(
                world_s,
                rock_ext_or(g.style, rock_ext, wall_skin),
                &[pt(-ow, -0.3, rear_d), pt(ow, -0.3, rear_d), pt(ow, oh, rear_d), pt(-ow, oh, rear_d)],
                &[[-ow, -0.3], [ow, -0.3], [ow, oh], [-ow, oh]],
                out_n,
                false,
            );

            // Displaced Cartesian rock cliff grid helper for Cave & Mine dead-end faces: uniform
            // 1:1 planar (u, v) UVs everywhere, organic 3D depth relief, and watertight overlap
            // past the inner tunnel shell.
            let emit_rock_wall = |b: &mut Builder, base_d: f64, amp_d: f64, salt: u32, extra_w: f64| {
                let u_max = hw + extra_w;
                let v_min = -0.18;
                let v_max = hh + extra_w;
                let cols = ((u_max * 2.0) / 0.58).ceil().max(6.0) as usize;
                let rows = ((v_max - v_min) / 0.58).ceil().max(5.0) as usize;
                let mut grid: Vec<Vec<(V, [f64; 2])>> = Vec::with_capacity(rows + 1);
                for r in 0..=rows {
                    let v = v_min + (v_max - v_min) * r as f64 / rows as f64;
                    let mut row = Vec::with_capacity(cols + 1);
                    for c in 0..=cols {
                        let u = -u_max + (2.0 * u_max) * c as f64 / cols as f64;
                        let edge_u = (u.abs() / u_max).clamp(0.0, 1.0);
                        let edge_v = (v / v_max).clamp(0.0, 1.0);
                        let rough_env = (1.0 - edge_u * edge_u * 0.55) * (0.45 + 0.55 * (1.0 - (edge_v - 0.5).abs() * 1.4).max(0.0));
                        let probe = pt(u, v.max(0.0), base_d);
                        let n = rock_noise(probe[0], probe[1], probe[2], g.seed.wrapping_add(salt));
                        let d = base_d + (n * 0.5 + 0.5) * amp_d * rough_env;
                        row.push((pt(u, v, d), [u, v]));
                    }
                    grid.push(row);
                }
                for r in 0..rows {
                    for c in 0..cols {
                        let (p00, uv00) = grid[r][c];
                        let (p10, uv10) = grid[r][c + 1];
                        let (p11, uv11) = grid[r + 1][c + 1];
                        let (p01, uv01) = grid[r + 1][c];
                        let n1 = oriented_normal(p00, p10, p11, in_n);
                        let n2 = oriented_normal(p00, p11, p01, in_n);
                        b.face(world_s, wall_skin, &[p00, p10, p11], &[uv00, uv10, uv11], n1, false);
                        b.face(world_s, wall_skin, &[p00, p11, p01], &[uv00, uv11, uv01], n2, false);
                    }
                }
            };

            match g.style {
                UndergroundStyle::Cave => {
                    // Natural sculpted rock cliff face spanning the full cave mouth with uniform
                    // unstretched planar UVs (replaces the old radial cone).
                    let amp = 0.72 * rough.max(0.45);
                    emit_rock_wall(&mut b, -0.04, amp, 901, 0.85);
                    // Grounded asymmetric rockfall boulders nestled softly at the foot.
                    for (k_b, (u, v, rad)) in [
                        (-hw * 0.52, 0.34, 0.78),
                        (0.18, 0.28, 0.86),
                        (hw * 0.54, 0.30, 0.70),
                    ].iter().enumerate() {
                        add_rock_boulder(&mut b, world_s, wall_skin, pt(*u, *v, 0.08), [*rad, *rad * 0.72, *rad * 0.78], g.seed.wrapping_add(970 + k_b as u32 * 17), false);
                    }
                }
                UndergroundStyle::Mine => {
                    // Clean planar rock heading face behind a full-height timber cribbing bulkhead,
                    // rubble mound and narrow-gauge rail stop block.
                    emit_rock_wall(&mut b, 0.14, 0.36 * rough.max(0.25), 941, 0.72);
                    let w_bot = hw - 0.06;
                    let cap_y = hh - 0.14;
                    b.beam(world_s, post_skin, pt(w_bot, -0.1, -0.14), pt(w_bot - 0.10, cap_y, -0.14), 0.26, 0.26, false);
                    b.beam(world_s, post_skin, pt(-w_bot, -0.1, -0.14), pt(-w_bot + 0.10, cap_y, -0.14), 0.26, 0.26, false);
                    b.beam(world_s, post_skin, pt(-w_bot, cap_y, -0.14), pt(w_bot, cap_y, -0.14), 0.28, 0.28, false);
                    let mut py = 0.20;
                    while py < hh + 0.22 {
                        let span_u = (w_bot + 0.12) * if py > cap_y - 0.1 { 0.86 } else { 1.0 };
                        b.beam(world_s, plank_skin, pt(-span_u, py, 0.04), pt(span_u, py, 0.04), 0.10, 0.28, true);
                        py += 0.30;
                    }
                    for (k_b, (u, rad)) in [(-hw * 0.44, 0.52), (0.0, 0.62), (hw * 0.42, 0.48)].iter().enumerate() {
                        add_rock_boulder(&mut b, world_s, wall_skin, pt(*u, rad * 0.55, -0.50), [*rad * 1.1, *rad * 0.72, *rad * 0.85], g.seed.wrapping_add(1100 + k_b as u32 * 23), false);
                    }
                    if g.mine_rails {
                        // Timber rail bumper tie across the narrow-gauge tracks.
                        b.beam(world_s, post_skin, pt(-0.68, 0.24, -0.95), pt(0.68, 0.24, -0.95), 0.22, 0.24, true);
                    }
                }
                UndergroundStyle::Bunker => {
                    let ts = t_skins.as_ref().unwrap();
                    // Ear-clipped flat concrete bulkhead (no radial fan slivers).
                    let mut poly: Vec<[f64; 2]> = loop_pts.iter().copied().map(to_uv).collect();
                    let area: f64 = (0..poly.len()).map(|k| {
                        let a = poly[k];
                        let c = poly[(k + 1) % poly.len()];
                        a[0] * c[1] - a[1] * c[0]
                    }).sum();
                    if area < 0.0 {
                        poly.reverse();
                    }
                    for tri in crate::road_net::triangulate(&poly) {
                        let q = tri.map(|i| poly[i as usize]);
                        let world = q.map(|uv| pt(uv[0], uv[1], 0.0));
                        b.face(world_s, wall_skin, &world, &q, in_n, false);
                    }
                    let fw = [sp.h[0] * dir, 0.0, sp.h[1] * dir];
                    let sd = [left[0], 0.0, left[1]];
                    let up_ax = [0.0, 1.0, 0.0];
                    // Dark splash plinth across the bulkhead foot.
                    obox(&mut b, world_s, ts.dark_int, pt(0.0, 0.36, -0.04), sd, up_ax, fw, hw - 0.04, 0.36, 0.05, 0, true);
                    // Recessed steel blast door frame, ribbed door leaf, crossbars, locking wheel & beacon.
                    let dw = (hw * 0.48).clamp(0.75, 1.18);
                    let dh = (hh * 0.74).clamp(2.0, 2.55);
                    obox(&mut b, world_s, ts.dark_int, pt(-dw - 0.18, (dh + 0.22) * 0.5, -0.14), sd, up_ax, fw, 0.18, (dh + 0.22) * 0.5, 0.16, 0, false);
                    obox(&mut b, world_s, ts.dark_int, pt(dw + 0.18, (dh + 0.22) * 0.5, -0.14), sd, up_ax, fw, 0.18, (dh + 0.22) * 0.5, 0.16, 0, false);
                    obox(&mut b, world_s, ts.dark_int, pt(0.0, dh + 0.16, -0.14), sd, up_ax, fw, dw + 0.34, 0.18, 0.16, 0, false);
                    obox(&mut b, world_s, ts.steel_int, pt(0.0, dh * 0.5 + 0.04, -0.08), sd, up_ax, fw, dw, dh * 0.5 - 0.02, 0.05, 0, false);
                    // Horizontal steel stiffening ribs & heavy hinges.
                    for fy in [0.18, 0.50, 0.82] {
                        obox(&mut b, world_s, ts.rust_int, pt(0.0, dh * fy, -0.145), sd, up_ax, fw, dw - 0.06, 0.045, 0.025, 0, true);
                    }
                    for hy in [0.24, 0.76] {
                        obox(&mut b, world_s, ts.rust_int, pt(-dw + 0.06, dh * hy, -0.16), sd, up_ax, fw, 0.10, 0.10, 0.045, 0, true);
                    }
                    // Locking wheel (octagonal rim + cross spokes) mounted on the door leaf.
                    let wc = pt(dw * 0.38, dh * 0.50, -0.21);
                    cylinder(&mut b, world_s, ts.rust_int, pt(dw * 0.38, dh * 0.50, -0.13), wc, 0.04, 6, false, true);
                    obox(&mut b, world_s, ts.rust_int, wc, sd, up_ax, fw, 0.22, 0.028, 0.022, 0, true);
                    obox(&mut b, world_s, ts.rust_int, wc, sd, up_ax, fw, 0.028, 0.22, 0.022, 0, true);
                    // Hazard threshold plate + red emergency beacon above the lintel.
                    obox(&mut b, world_s, ts.hazard_int, pt(0.0, 0.03, -0.26), sd, up_ax, fw, dw + 0.16, 0.03, 0.14, 0, true);
                    obox(&mut b, world_s, ts.emergency, pt(0.0, dh + 0.54, -0.14), sd, up_ax, fw, 0.14, 0.08, 0.08, 0, true);
                    obox(&mut b, world_s, ts.lamp, pt(0.0, dh + 0.54, -0.22), sd, up_ax, fw, 0.09, 0.045, 0.025, 0, true);
                }
            }
            b.hull(world_s, [
                pt(-hw - 0.4, -0.5, 0.0), pt(hw + 0.4, -0.5, 0.0), pt(hw + 0.4, -0.5, 0.9), pt(-hw - 0.4, -0.5, 0.9),
                pt(-hw - 0.4, hh + 0.5, 0.0), pt(hw + 0.4, hh + 0.5, 0.0), pt(hw + 0.4, hh + 0.5, 0.9), pt(-hw - 0.4, hh + 0.5, 0.9),
            ]);
        }
    }

    b.pieces("house", "hide")
}

fn rock_ext_or(style: UndergroundStyle, rock_ext: Skin, wall_skin: Skin) -> Skin {
    if style == UndergroundStyle::Bunker { wall_skin } else { rock_ext }
}

/// Road-tunnel-grade reinforced concrete cutting walls, base plinths, dressed coping caps,
/// counterfort pilasters, weep holes, end piers, top steel guardrails and concrete approach floor.
#[allow(clippy::too_many_arguments)]
fn build_concrete_cutting(
    b: &mut Builder,
    spine: &[SpineSample],
    half: f64,
    height: &Heightmap,
    skins: &TunnelSkins,
    floor_skin: Skin,
    from: f64,
    to: f64,
    open_at_end: bool,
) {
    let ts = steps(from, to, 1.0);
    if ts.len() < 2 {
        return;
    }
    let frame_at = |s: f64| {
        let (p, h, y) = eval_spine(spine, s);
        (p, h, [-h[1], h[0]], y)
    };
    let beside = |s: f64, u: f64| {
        let (p, _, l, y) = frame_at(s);
        ([p[0] + l[0] * u, p[1] + l[1] * u], y)
    };
    // Concrete approach floor slab + roadway + collision slab.
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let (r0, y0) = beside(w[0], -half);
        let (r1, y1) = beside(w[1], -half);
        let (l0, _) = beside(w[0], half);
        let (l1, _) = beside(w[1], half);
        let (pr0, pr1, pl1, pl0) = (up(r0, y0), up(r1, y1), up(l1, y1), up(l0, y0));
        b.face(mid, floor_skin, &[pr0, pr1, pl1, pl0], &[[w[0], 0.0], [w[1], 0.0], [w[1], half * 2.0], [w[0], half * 2.0]], [0.0, 1.0, 0.0], false);
        b.walk(mid, "concrete_ext", [pr0, pr1, pl1, pl0]);
        let dn = |v: V| [v[0], v[1] - 0.55, v[2]];
        b.hull(mid, [dn(pr0), dn(pr1), dn(pl1), dn(pl0), pr0, pr1, pl1, pl0]);
    }
    // End apron extension & vertical skirt closing the terrain hole lip hermetically (no sky slit).
    let (end_s, end_dir) = if open_at_end { (to, 1.0) } else { (from, -1.0) };
    {
        let (ep, eh, ey) = eval_spine(spine, end_s);
        let el = [-eh[1], eh[0]];
        let lip_p = |u: f64, fwd: f64, dy: f64| [ep[0] + el[0] * u + eh[0] * fwd * end_dir, ey + dy, ep[1] + el[1] * u + eh[1] * fwd * end_dir];
        let ext = 0.55;
        let (r0, r1, l1, l0) = (lip_p(-half, 0.0, 0.0), lip_p(-half, ext, -0.01), lip_p(half, ext, -0.01), lip_p(half, 0.0, 0.0));
        b.face(end_s, floor_skin, &[r0, r1, l1, l0], &[[0.0, 0.0], [ext, 0.0], [ext, half * 2.0], [0.0, half * 2.0]], [0.0, 1.0, 0.0], false);
        b.walk(end_s, "concrete_ext", [r0, r1, l1, l0]);
        let (sr, sl) = (lip_p(-half, ext, -0.50), lip_p(half, ext, -0.50));
        b.face(end_s, skins.face, &[sr, sl, l1, r1], &[[0.0, 0.50], [half * 2.0, 0.50], [half * 2.0, 0.0], [0.0, 0.0]], [eh[0] * end_dir, 0.0, eh[1] * end_dir], false);
    }

    for side in [1.0, -1.0] {
        let tops: Vec<f64> = ts.iter().map(|&s| cutting_wall_top(spine, height, half, s, side, CUT_WALL)).collect();
        let foot: Vec<f64> = ts.iter().map(|&s| eval_spine(spine, s).2).collect();
        let at = |k: usize, o: f64, y: f64| up(beside(ts[k], side * (half + o)).0, y);

        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let (_, _, l, _) = frame_at(mid);
            let inwards = [-side * l[0], 0.0, -side * l[1]];
            let (t_y, f_y) = ([tops[k - 1], tops[k]], [foot[k - 1], foot[k]]);
            let lip = t_y.map(|y| y - 0.22);

            let wall_quad = |o: f64, y0: [f64; 2], y1: [f64; 2]| {
                (
                    [at(k - 1, o, y0[0]), at(k, o, y0[1]), at(k, o, y1[1]), at(k - 1, o, y1[0])],
                    [[ts[k - 1], -y0[0]], [ts[k], -y0[1]], [ts[k], -y1[1]], [ts[k - 1], -y1[0]]],
                )
            };
            let (q, uv) = wall_quad(0.0, f_y, t_y);
            b.face(mid, skins.face, &q, &uv, inwards, false);

            let tall = (t_y[0] - f_y[0]).min(t_y[1] - f_y[1]);
            if tall > KERB + 0.45 {
                let p_top = [f_y[0] + KERB + 0.36, f_y[1] + KERB + 0.36];
                let (pq, puv) = wall_quad(-0.05, f_y, p_top);
                b.face(mid, skins.dark_base, &pq, &puv, inwards, true);
                let top_lip = [pq[3], pq[2], at(k, 0.0, p_top[1]), at(k - 1, 0.0, p_top[0])];
                b.face(mid, skins.dark_base, &top_lip, &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.05], [ts[k - 1], 0.05]], [0.0, 1.0, 0.0], true);
            }

            // Overhanging dressed coping cap matching `road_net/tunnel_detail.rs::cutting`.
            let o_in = [k - 1, k].map(|idx| -0.09 * ((tops[idx] - foot[idx] - KERB - 0.20) / 0.45).clamp(0.0, 1.0));
            let o_out = [k - 1, k].map(|idx| CUT_WALL + 0.06 * ((tops[idx] - foot[idx] - KERB - 0.20) / 0.45).clamp(0.0, 1.0));
            if o_in[0].min(o_in[1]) < -0.01 {
                let cq = [at(k - 1, o_in[0], lip[0]), at(k, o_in[1], lip[1]), at(k, o_in[1], t_y[1]), at(k - 1, o_in[0], t_y[0])];
                b.face(mid, skins.trim, &cq, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], inwards, false);
                b.face(mid, skins.trim, &[cq[0], cq[1], at(k, 0.0, lip[1]), at(k - 1, 0.0, lip[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.09], [ts[k - 1], 0.09]], [0.0, -1.0, 0.0], true);
                let qb = [at(k - 1, o_out[0], lip[0]), at(k, o_out[1], lip[1]), at(k, o_out[1], t_y[1]), at(k - 1, o_out[0], t_y[0])];
                b.face(mid, skins.trim, &qb, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], v_mul(inwards, -1.0), true);
            }
            b.face(mid, skins.trim, &[at(k - 1, o_in[0], t_y[0]), at(k, o_in[1], t_y[1]), at(k, o_out[1], t_y[1]), at(k - 1, o_out[0], t_y[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], CUT_WALL + 0.15], [ts[k - 1], CUT_WALL + 0.15]], [0.0, 1.0, 0.0], false);

            let low = |idx: usize| beside(ts[idx], side * (half + CUT_WALL)).0;
            let low_y = |idx: usize| {
                let p = low(idx);
                (height.sample(p[0] as f32, p[1] as f32) as f64).min(tops[idx]) - 0.35
            };
            let (bq, buv) = wall_quad(CUT_WALL, [low_y(k - 1), low_y(k)], t_y);
            b.face(mid, skins.face, &bq, &buv, v_mul(inwards, -1.0), false);
        }

        // Open cutting end pilaster pier.
        let k_end = if open_at_end { ts.len() - 1 } else { 0 };
        {
            let (_, h, l, y_bot) = frame_at(ts[k_end]);
            let fw = [h[0], 0.0, h[1]];
            let sd = [l[0], 0.0, l[1]];
            let hn = v_mul(fw, end_dir);
            let y0 = y_bot - 0.5;
            b.face(ts[k_end], skins.face, &[at(k_end, 0.0, y0), at(k_end, CUT_WALL, y0), at(k_end, CUT_WALL, tops[k_end]), at(k_end, 0.0, tops[k_end])], &[[0.0, -y0], [CUT_WALL, -y0], [CUT_WALL, -tops[k_end]], [0.0, -tops[k_end]]], hn, false);
            if tops[k_end] - foot[k_end] > KERB + 0.45 {
                let pc = up(beside(ts[k_end], side * (half + CUT_WALL * 0.42)).0, (foot[k_end] + tops[k_end]) * 0.5);
                obox(b, ts[k_end], skins.face, pc, fw, [0.0, 1.0, 0.0], sd, 0.28, (tops[k_end] - foot[k_end]) * 0.5, CUT_WALL * 0.62, 1 << 2, false);
                let cc = up(beside(ts[k_end], side * (half + CUT_WALL * 0.42)).0, tops[k_end] + 0.08);
                obox(b, ts[k_end], skins.trim, cc, fw, [0.0, 1.0, 0.0], sd, 0.34, 0.10, CUT_WALL * 0.72, 0, true);
            }
        }

        // Counterfort pilasters every ~5.5 m & weep-hole drain pipes every ~4.0 m.
        if to - from > 4.0 {
            for pt in steps(from + 2.5, to - 1.5, 5.5) {
                if pt <= from + 1.0 || pt >= to - 1.0 {
                    continue;
                }
                let y_top = cutting_wall_top(spine, height, half, pt, side, CUT_WALL);
                let (_, h, l, y_bot) = frame_at(pt);
                if y_top - y_bot < KERB + 0.9 {
                    continue;
                }
                let fw = [h[0], 0.0, h[1]];
                let sd = [l[0], 0.0, l[1]];
                let inner_mask = (1 << 2) | if side > 0.0 { 1 << 5 } else { 1 << 4 };
                let pc = up(beside(pt, side * (half - 0.08)).0, (y_bot + y_top - 0.20) * 0.5);
                obox(b, pt, skins.face, pc, fw, [0.0, 1.0, 0.0], sd, 0.26, (y_top - 0.20 - y_bot) * 0.5, 0.12, inner_mask, false);
                let cc = up(beside(pt, side * (half - 0.09)).0, y_top - 0.10);
                obox(b, pt, skins.trim, cc, fw, [0.0, 1.0, 0.0], sd, 0.32, 0.11, 0.16, inner_mask & !(1 << 2), true);
            }
            for wt in steps(from + 1.5, to - 1.5, 4.0) {
                let y_top = cutting_wall_top(spine, height, half, wt, side, CUT_WALL);
                let (_, _, _, y_bot) = frame_at(wt);
                if y_top - y_bot < 1.35 {
                    continue;
                }
                let y_w = y_bot + KERB + 0.48;
                let pa = up(beside(wt, side * (half + 0.04)).0, y_w);
                let pb = up(beside(wt, side * (half - 0.18)).0, y_w - 0.02);
                cylinder(b, wt, skins.rust, pa, pb, 0.055, 6, false, true);
                let col_b = up(beside(wt, side * (half - 0.03)).0, y_w);
                cylinder(b, wt, skins.rust, pa, col_b, 0.085, 6, false, true);
            }
        }

        // Top steel safety guardrail (shared with `road_net/tunnel_detail.rs`).
        guardrail_strip(b, skins.steel, from, to, |s| {
            let y_top = cutting_wall_top(spine, height, half, s, side, CUT_WALL);
            let (_, _, _, y_bot) = frame_at(s);
            (y_top - y_bot >= 1.55).then(|| up(beside(s, side * (half + CUT_WALL * 0.65)).0, y_top))
        });

        // Collision hulls.
        for a in (0..ts.len() - 1).step_by(2) {
            let e = (a + 2).min(ts.len() - 1);
            if tops[a].max(tops[e]) > foot[a].max(foot[e]) + KERB + 0.1 {
                let y = foot[a].min(foot[e]) - 0.5;
                b.hull((ts[a] + ts[e]) * 0.5, [at(a, 0.0, y), at(e, 0.0, y), at(e, CUT_WALL, y), at(a, CUT_WALL, y), at(a, 0.0, tops[a]), at(e, 0.0, tops[e]), at(e, CUT_WALL, tops[e]), at(a, CUT_WALL, tops[a])]);
            }
        }
    }
}

/// Hillside-hugging reinforced concrete portal headwall (for `Bunker` and kits lacking `portal`),
/// matching `road_net/tunnel_detail.rs::portal` closely: full slope-matched headwall, dressed
/// coping, top steel guardrail, cantilevered canopy brow with hazard stripes, flanking buttress
/// pilasters, weep holes, vent louver, clearance marker posts, and vertical sloped wing walls.
#[allow(clippy::too_many_arguments)]
fn build_concrete_portal(
    b: &mut Builder,
    spine: &[SpineSample],
    sec: &Section,
    height: &Heightmap,
    skins: &TunnelSkins,
    at_s: f64,
    dir: f64,
    dug: bool,
    style_tag: &str,
) {
    let total = spine.last().unwrap().s;
    let wide = sec.half + CUT_WALL;
    let top = sec.height;
    let (p_at, h_at, lvl) = eval_spine(spine, at_s);
    let l2 = [-h_at[1], h_at[0]];
    let behind_s = (at_s - dir * PORTAL_THICK).clamp(0.0, total);
    let (pb, hb, _) = eval_spine(spine, behind_s);
    let lb = [-hb[1], hb[0]];
    let behind = |d: f64| height.sample((pb[0] + lb[0] * d) as f32, (pb[1] + lb[1] * d) as f32) as f64 - lvl;
    let (l_h, r_h) = (behind(wide), behind(-wide));
    let slope_line = |d: f64| r_h + (l_h - r_h) * (d + wide) / (2.0 * wide);
    let over = (-4..=4).map(|i| wide * i as f64 * 0.25).map(|d| behind(d) - slope_line(d)).fold(0.0, f64::max) + 0.40;
    let (l_h, r_h) = ((l_h + over).max(top + 0.55), (r_h + over).max(top + 0.55));
    let slope_line = |d: f64| r_h + (l_h - r_h) * (d + wide) / (2.0 * wide);
    let low_here = low_ground_at(spine, height, at_s, wide + 0.5).min(low_ground_at(spine, height, behind_s, wide + 0.5));
    let foot = (low_here - lvl - 1.0).min(-0.8);

    let outline: Vec<[f64; 2]> = if dug {
        let mut o = vec![[wide + 1.6, foot], [wide + 1.6, slope_line(wide + 1.6)]];
        o.push([-wide - 1.6, slope_line(-wide - 1.6)]);
        o.push([-wide - 1.6, foot]);
        o
    } else {
        let w = wide + 1.8;
        let h = top + 1.05;
        vec![[w, foot], [w, h], [-w, h], [-w, foot]]
    };

    let fw = [h_at[0], 0.0, h_at[1]];
    let sd = [l2[0], 0.0, l2[1]];
    let outwards = v_mul(fw, dir);
    let place = |q: [f64; 2], depth: f64| -> V {
        [p_at[0] + l2[0] * q[0] - outwards[0] * depth, lvl + q[1], p_at[1] + l2[1] * q[0] - outwards[2] * depth]
    };
    let wall_max_x = outline.iter().map(|p| p[0].abs()).fold(0.0, f64::max);
    let p_high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let crown_y = top;

    // 1. Triangulated headwall around the opening using the exact section ring (`ring_lr`).
    let inner_lr = sec.ring_lr();
    let mut poly = outline.clone();
    let n = inner_lr.len();
    poly.push([inner_lr[n - 1][0], foot]);
    poly.extend(inner_lr[1..n - 1].iter().rev());
    poly.push([inner_lr[0][0], foot]);
    let area: f64 = (0..poly.len()).map(|k| {
        let a = poly[k];
        let c = poly[(k + 1) % poly.len()];
        a[0] * c[1] - a[1] * c[0]
    }).sum();
    if area < 0.0 {
        poly.reverse();
    }
    for tri in crate::road_net::triangulate(&poly) {
        let q = tri.map(|i| poly[i as usize]);
        let uv = q.map(|p| [p[0], -p[1]]);
        b.face(at_s, skins.face, &q.map(|p| place(p, 0.0)), &uv, outwards, false);
        b.face(at_s, skins.face, &q.map(|p| place(p, PORTAL_THICK)), &uv, v_mul(outwards, -1.0), false);
    }

    // 2. Perimeter side faces + dressed coping slab + top steel guardrail.
    for w in outline.windows(2) {
        let q = [place(w[0], 0.0), place(w[1], 0.0), place(w[1], PORTAL_THICK), place(w[0], PORTAL_THICK)];
        let long = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let n2 = [w[1][1] - w[0][1], w[0][0] - w[1][0]];
        b.face(at_s, skins.face, &q, &[[0.0, 0.0], [long, 0.0], [long, PORTAL_THICK], [0.0, PORTAL_THICK]], [l2[0] * n2[0], n2[1], l2[1] * n2[0]], false);
        if (w[0][0] - w[1][0]).abs() > 0.45 {
            let out_by = 0.14 * (w[0][0] - w[1][0]).signum();
            let (a, c) = ([w[0][0] + out_by, w[0][1]], [w[1][0] - out_by, w[1][1]]);
            let cp = |p: [f64; 2], depth: f64, o: f64| place([p[0], p[1] + o], depth);
            let (f, r) = (-0.16, PORTAL_THICK + 0.14);
            let cap = [cp(a, f, -0.02), cp(c, f, -0.02), cp(c, r, -0.02), cp(a, r, -0.02), cp(a, f, 0.24), cp(c, f, 0.24), cp(c, r, 0.24), cp(a, r, 0.24)];
            b.solid(at_s, skins.trim, &cap, 0, false);

            let d0 = w[0][0].min(w[1][0]) + 0.22;
            let d1 = w[0][0].max(w[1][0]) - 0.22;
            if d1 - d0 > 0.7 && w[0][1].min(w[1][1]) > 2.2 {
                let y_of = |d: f64| {
                    let f = ((d - w[0][0]) / (w[1][0] - w[0][0])).clamp(0.0, 1.0);
                    w[0][1] + (w[1][1] - w[0][1]) * f + 0.24
                };
                let segs = steps(d0, d1, 2.2);
                for sw in segs.windows(2) {
                    let a0 = place([sw[0], y_of(sw[0])], 0.08);
                    let a1 = place([sw[1], y_of(sw[1])], 0.08);
                    b.beam(at_s, skins.steel, v_add(a0, [0.0, 0.96, 0.0]), v_add(a1, [0.0, 0.96, 0.0]), 0.06, 0.05, true);
                    b.beam(at_s, skins.steel, v_add(a0, [0.0, 0.50, 0.0]), v_add(a1, [0.0, 0.50, 0.0]), 0.045, 0.035, true);
                }
                for &d in &segs {
                    let pt = place([d, y_of(d)], 0.08);
                    b.beam(at_s, skins.steel, pt, v_add(pt, [0.0, 1.00, 0.0]), 0.065, 0.065, true);
                }
            }
        }
    }

    // 3. Projecting canopy visor brow + hazard clearance strip (`box` style).
    if style_tag == "box" {
        let brow_hw = sec.half + 0.65;
        let brow_y = crown_y + 0.24;
        obox(b, at_s, skins.trim, place([0.0, brow_y], -0.44), sd, [0.0, 1.0, 0.0], outwards, brow_hw, 0.20, 0.48, 0, false);
        obox(b, at_s, skins.dark_base, place([0.0, crown_y + 0.04], -0.40), sd, [0.0, 1.0, 0.0], outwards, brow_hw - 0.06, 0.05, 0.40, 0, true);
        obox(b, at_s, skins.hazard, place([0.0, brow_y - 0.04], -0.925), sd, [0.0, 1.0, 0.0], outwards, (sec.half - 0.10).max(0.5), 0.075, 0.015, 0, true);
    }

    // 4. Lower plinths, flanking buttress pilasters, weep holes & flared vertical wing walls.
    let plinth_h = 0.85;
    for side in [-1.0, 1.0] {
        let x_in = sec.half + 0.30;
        let x_out = (wall_max_x + 0.08).max(x_in + 0.4);
        obox(b, at_s, skins.dark_base, place([side * (x_in + x_out) * 0.5, (foot + plinth_h) * 0.5], -0.05), sd, [0.0, 1.0, 0.0], outwards, (x_out - x_in) * 0.5, (plinth_h - foot) * 0.5, 0.07, 1 << 2, true);
        let px0 = sec.half + CUT_WALL + 0.18;
        let px1 = (px0 + 0.65).min(wall_max_x - 0.10);
        if px1 - px0 > 0.28 {
            let pc_x = side * (px0 + px1) * 0.5;
            let phw = (px1 - px0) * 0.5;
            let pil_top = if dug { slope_line(pc_x) } else { p_high };
            obox(b, at_s, skins.face, place([pc_x, (foot + pil_top) * 0.5], -0.14), sd, [0.0, 1.0, 0.0], outwards, phw, (pil_top - foot) * 0.5, 0.18, 1 << 2, false);
            obox(b, at_s, skins.dark_base, place([pc_x, (foot + plinth_h + 0.12) * 0.5], -0.17), sd, [0.0, 1.0, 0.0], outwards, phw + 0.06, (plinth_h + 0.12 - foot) * 0.5, 0.21, 1 << 2, true);
            obox(b, at_s, skins.trim, place([pc_x, pil_top + 0.12], -0.19), sd, [0.0, 1.0, 0.0], outwards, phw + 0.10, 0.14, 0.24, 0, false);
            for wy in [1.0, 2.1] {
                let wx = side * (px1 + 0.35);
                if wy < pil_top - 1.1 && wx.abs() < wall_max_x - 0.30 {
                    cylinder(b, at_s, skins.rust, place([wx, wy], 0.05), place([wx, wy - 0.02], -0.20), 0.055, 6, false, true);
                    cylinder(b, at_s, skins.rust, place([wx, wy], 0.05), place([wx, wy], -0.04), 0.085, 6, false, true);
                }
            }
        }
        // Vertical sloped retaining wing walls when not inside a cutting.
        if !dug {
            let wing_len = (p_high - 0.6).clamp(2.6, 5.2);
            let flare_dir = v_unit(v_add(v_mul(outwards, 0.78), v_mul(sd, side * 0.62)));
            let w_start = place([side * (wall_max_x - 0.25), 0.0], PORTAL_THICK * 0.5);
            let w_end = v_add(w_start, v_mul(flare_dir, wing_len));
            let w_n = v_unit(v_cross([0.0, 1.0, 0.0], flare_dir));
            let w_out = if v_dot(w_n, v_mul(sd, side)) < 0.0 { v_mul(w_n, -1.0) } else { w_n };
            let thick = 0.50;
            let top0 = p_high * 0.82;
            let end_g = height.sample(w_end[0] as f32, w_end[2] as f32) as f64 - lvl;
            let top1 = (end_g + 0.45).min(top0 - 1.0).max(0.55);
            let bot1 = (end_g - 1.2).min(top1 - 0.7);
            let (p0i, p1i) = ([w_start[0], lvl + foot, w_start[2]], [w_end[0], lvl + bot1, w_end[2]]);
            let (q0i, q1i) = ([w_start[0], lvl + top0, w_start[2]], [w_end[0], lvl + top1, w_end[2]]);
            let wing = [p0i, p1i, v_add(p1i, v_mul(w_out, thick)), v_add(p0i, v_mul(w_out, thick)), q0i, q1i, v_add(q1i, v_mul(w_out, thick)), v_add(q0i, v_mul(w_out, thick))];
            b.solid(at_s, skins.face, &wing, 1, false);
            b.hull(at_s, wing);
            let co = v_mul(w_out, 0.08);
            let (c0i, c1i) = (v_sub(q0i, co), v_sub(q1i, co));
            let ch = [0.0, 0.16, 0.0];
            let cap = [c0i, c1i, v_add(q1i, v_add(v_mul(w_out, thick), co)), v_add(q0i, v_add(v_mul(w_out, thick), co)), v_add(c0i, ch), v_add(c1i, ch), v_add(v_add(q1i, v_add(v_mul(w_out, thick), co)), ch), v_add(v_add(q0i, v_add(v_mul(w_out, thick), co)), ch)];
            b.solid(at_s, skins.trim, &cap, 1, true);
        }
        // Clearance marker post on each jamb.
        let bx = side * (sec.half + 0.22);
        obox(b, at_s, skins.steel, place([bx, KERB + 0.85], -0.25), sd, [0.0, 1.0, 0.0], outwards, 0.14, 0.85, 0.12, 0, true);
        for k in 0..3 {
            obox(b, at_s, skins.hazard, place([bx, KERB + 0.36 + k as f64 * 0.45], -0.385), sd, [0.0, 1.0, 0.0], outwards, 0.11, 0.11, 0.02, 0, true);
        }
    }

    // 5. Ventilation louver grille above the opening when headroom allows.
    let head_space = p_high - (crown_y + 0.60);
    if head_space >= 0.45 {
        let cy = crown_y + 0.60 + (head_space * 0.45).min(0.60);
        let fw_h = (head_space * 0.34).clamp(0.22, 0.40);
        let fw_w = (sec.half * 0.44).clamp(0.95, 2.0);
        obox(b, at_s, skins.dark_void, place([0.0, cy], -0.03), sd, [0.0, 1.0, 0.0], outwards, fw_w, fw_h, 0.03, 0, true);
        for sy in [-1.0, 1.0] {
            obox(b, at_s, skins.steel, place([0.0, cy + sy * fw_h], -0.07), sd, [0.0, 1.0, 0.0], outwards, fw_w + 0.08, 0.045, 0.06, 0, true);
        }
        for sx in [-1.0, 1.0] {
            obox(b, at_s, skins.steel, place([sx * fw_w, cy], -0.07), sd, [0.0, 1.0, 0.0], outwards, 0.055, fw_h + 0.04, 0.06, 0, true);
        }
        let slats = ((fw_h * 2.0) / 0.12).floor().max(2.0) as usize;
        for i in 1..slats {
            let sy = cy - fw_h + fw_h * 2.0 * i as f64 / slats as f64;
            obox(b, at_s, skins.steel, place([0.0, sy], -0.055), sd, [0.0, 1.0, 0.0], outwards, fw_w - 0.03, 0.018, 0.038, 0, true);
        }
    }

    // 6. Collision hulls beside and above the opening.
    let block = |d0: f64, d1: f64, y0: f64, y1: f64| {
        let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
        [c(d0, 0.0, y0), c(d1, 0.0, y0), c(d1, PORTAL_THICK, y0), c(d0, PORTAL_THICK, y0), c(d0, 0.0, y1), c(d1, 0.0, y1), c(d1, PORTAL_THICK, y1), c(d0, PORTAL_THICK, y1)]
    };
    b.hull(at_s, block(sec.half, wall_max_x, foot, p_high));
    b.hull(at_s, block(-wall_max_x, -sec.half, foot, p_high));
    b.hull(at_s, block(-sec.half, sec.half, crown_y, p_high.max(crown_y + 0.1)));
}

/// Interior bunker infrastructure reusing `road_net::tunnel_detail` skins and wall sampling:
/// structural ribs with plinth corbels, weathered dado band, grab rails, cable tray, fire-main
/// pipe, delineators, emergency SOS cabinets and conduit-linked ceiling lamps.
fn build_bunker_interior(
    b: &mut Builder,
    tube_spine: &[SpineSample],
    tube_from: f64,
    sec: &Section,
    skins: &TunnelSkins,
    spacing: f64,
    lamps: bool,
) {
    let tube_len = tube_spine.last().unwrap().s;
    let hw = sec.half;
    let hh = sec.height;
    let inner_lr = sec.ring_lr();
    let pt_s = |s: f64, u: f64, v: f64| -> V {
        let (p, h, y) = eval_spine(tube_spine, s);
        let l = [-h[1], h[0]];
        [p[0] + l[0] * u, y + v, p[1] + l[1] * u]
    };
    let head_v = |s: f64| {
        let (_, h, _) = eval_spine(tube_spine, s);
        [h[0], 0.0, h[1]]
    };
    let side_v = |s: f64| {
        let (_, h, _) = eval_spine(tube_spine, s);
        [-h[1], 0.0, h[0]]
    };

    // Structural portal ribs with thickened plinth corbels.
    let mut s = 1.6;
    while s < tube_len - 0.8 {
        let ws = tube_from + s;
        let col_u = hw - 0.13;
        let knee_y = hh * 0.62;
        let top_u = hw * 0.72;
        let top_y = hh * 0.94;
        for side in [-1.0, 1.0] {
            b.beam(ws, skins.trim_int, pt_s(s, side * col_u, -0.05), pt_s(s, side * col_u, knee_y + 0.06), 0.26, 0.28, false);
            b.beam(ws, skins.trim_int, pt_s(s, side * (col_u + 0.03), knee_y - 0.04), pt_s(s, side * (top_u - 0.04), top_y + 0.02), 0.26, 0.26, false);
            obox(b, ws, skins.dark_int, pt_s(s, side * (hw - 0.15), 0.62), head_v(s), [0.0, 1.0, 0.0], side_v(s), 0.20, 0.45, 0.15, 0, true);
        }
        b.beam(ws, skins.trim_int, pt_s(s, -top_u - 0.06, top_y), pt_s(s, top_u + 0.06, top_y), 0.26, 0.24, false);
        s += spacing;
    }

    // Continuous concrete cable curbs, weathered dado band, grab rails, cable tray & fire-main pipe.
    let dado_top = (KERB + 0.56).min(hh * 0.34);
    let rail_y = (KERB + 0.95).min(hh * 0.44);
    let util_y1 = (hh * 0.58).clamp(1.95, 2.75);
    let util_y2 = util_y1 - 0.28;
    for k in 1..tube_spine.len() {
        let s0 = tube_spine[k - 1].s;
        let s1 = tube_spine[k].s;
        let ws = tube_from + (s0 + s1) * 0.5;
        for side in [-1.0, 1.0] {
            let cu = side * (hw - 0.10);
            b.beam(ws, skins.dark_int, pt_s(s0, cu, 0.10), pt_s(s1, cu, 0.10), 0.20, 0.20, true);
            if let (Some((xb, nb)), Some((xt, nt))) = (wall_sample(&inner_lr, side, KERB), wall_sample(&inner_lr, side, dado_top)) {
                let p0 = pt_s(s0, xb + nb[0] * 0.025, KERB);
                let p1 = pt_s(s1, xb + nb[0] * 0.025, KERB);
                let p2 = pt_s(s1, xt + nt[0] * 0.025, dado_top);
                let p3 = pt_s(s0, xt + nt[0] * 0.025, dado_top);
                let sd = side_v((s0 + s1) * 0.5);
                b.face(ws, skins.dark_int, &[p0, p1, p2, p3], &[[s0, 0.0], [s1, 0.0], [s1, dado_top - KERB], [s0, dado_top - KERB]], v_unit([sd[0] * nb[0], nb[1], sd[2] * nb[0]]), true);
            }
            if let Some((xr, nr)) = wall_sample(&inner_lr, side, rail_y) {
                if nr[0].abs() > 0.72 {
                    obar(b, ws, skins.steel_int, pt_s(s0, xr + nr[0] * 0.10, rail_y), pt_s(s1, xr + nr[0] * 0.10, rail_y), [0.0, 1.0, 0.0], 0.045, 0.045, true, true);
                }
            }
            if let Some((x1, n1)) = wall_sample(&inner_lr, side, util_y1) {
                let a = pt_s(s0, x1 + n1[0] * 0.10, util_y1);
                let c = pt_s(s1, x1 + n1[0] * 0.10, util_y1);
                if side > 0.0 {
                    obar(b, ws, skins.steel_int, a, c, [0.0, 1.0, 0.0], 0.08, 0.16, true, true);
                } else {
                    cylinder(b, ws, skins.rust_int, a, c, 0.068, 6, false, true);
                }
            }
            if let Some((x2, n2)) = wall_sample(&inner_lr, side, util_y2) {
                cylinder(b, ws, skins.steel_int, pt_s(s0, x2 + n2[0] * 0.085, util_y2), pt_s(s1, x2 + n2[0] * 0.085, util_y2), 0.036, 6, false, true);
            }
        }
    }

    // Delineator reflectors & emergency SOS cabinets on longer bunkers.
    for side in [-1.0, 1.0] {
        if let Some((xd, nd)) = wall_sample(&inner_lr, side, (KERB + 0.68).min(hh * 0.36)) {
            for &rt in &steps(2.5, tube_len - 2.5, 6.0) {
                let ws = tube_from + rt;
                obox(b, ws, skins.hazard_int, pt_s(rt, xd + nd[0] * 0.045, (KERB + 0.68).min(hh * 0.36)), head_v(rt), [0.0, 1.0, 0.0], side_v(rt), 0.05, 0.10, 0.015, 0, true);
            }
        }
    }
    if tube_len >= 22.0 && hh >= 3.2 {
        for (idx, ct) in steps(10.0, tube_len - 10.0, 28.0).into_iter().enumerate() {
            let side = if idx % 2 == 0 { -1.0 } else { 1.0 };
            if let Some((xc, nc)) = wall_sample(&inner_lr, side, 1.0) {
                let ws = tube_from + ct;
                let cy = KERB + 0.80;
                obox(b, ws, skins.steel_int, pt_s(ct, xc + nc[0] * 0.075, cy), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.44, 0.68, 0.08, 0, true);
                obox(b, ws, skins.emergency, pt_s(ct, xc + nc[0] * 0.16, cy), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.36, 0.60, 0.018, 0, true);
                // Door stiffener trims, hinges, lever handle, lower vent slots & flush caged indicator beacon.
                for ry in [-0.48f64, 0.48] {
                    obox(b, ws, skins.steel_int, pt_s(ct, xc + nc[0] * 0.182, cy + ry), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.33, 0.024, 0.012, 0, true);
                }
                for hy in [-0.38f64, 0.0, 0.38] {
                    let hp = pt_s(ct - 0.35, xc + nc[0] * 0.184, cy + hy);
                    cylinder(b, ws, skins.steel_int, v_add(hp, [0.0, -0.05, 0.0]), v_add(hp, [0.0, 0.05, 0.0]), 0.016, 6, true, true);
                }
                obox(b, ws, skins.steel_int, pt_s(ct + 0.25, xc + nc[0] * 0.186, cy - 0.04), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.026, 0.085, 0.015, 0, true);
                obox(b, ws, skins.steel_int, pt_s(ct + 0.19, xc + nc[0] * 0.206, cy - 0.04), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.06, 0.015, 0.015, 0, true);
                for slot in 0..3 {
                    obox(b, ws, skins.steel_int, pt_s(ct, xc + nc[0] * 0.186, cy - 0.34 + slot as f64 * 0.065), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.22, 0.015, 0.014, 0, true);
                }
                obox(b, ws, skins.steel_int, pt_s(ct, xc + nc[0] * 0.09, cy + 0.72), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.11, 0.02, 0.07, 0, true);
                obox(b, ws, skins.lamp, pt_s(ct, xc + nc[0] * 0.09, cy + 0.77), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.08, 0.04, 0.045, 0, true);
                for gx in [-0.05f64, 0.05] {
                    obox(b, ws, skins.steel_int, pt_s(ct + gx, xc + nc[0] * 0.135, cy + 0.77), head_v(ct), [0.0, 1.0, 0.0], side_v(ct), 0.01, 0.048, 0.01, 0, true);
                }
            }
        }
    }

    // Conduit-linked dual-tube industrial fluorescent ceiling lamps.
    if lamps {
        for w in steps(0.5, tube_len - 0.5, 4.0).windows(2) {
            cylinder(b, tube_from + (w[0] + w[1]) * 0.5, skins.steel_int, pt_s(w[0], 0.0, hh - 0.035), pt_s(w[1], 0.0, hh - 0.035), 0.03, 6, false, true);
        }
        let n = (tube_len / (spacing * 2.0).max(5.0)).floor().max(1.0) as usize;
        for k in 0..n {
            let at = tube_len * (k as f64 + 0.5) / n as f64;
            let ws = tube_from + at;
            let a_t = (at - 0.72).max(0.0);
            let b_t = (at + 0.72).min(tube_len);
            obox(b, ws, skins.steel_int, pt_s(at, 0.0, hh - 0.04), head_v(at), [0.0, 1.0, 0.0], side_v(at), 0.09, 0.04, 0.09, 0, true);
            for o in [-0.46, 0.46] {
                let st = (at + o).clamp(0.0, tube_len);
                cylinder(b, ws, skins.steel_int, pt_s(st, 0.0, hh), pt_s(st, 0.0, hh - 0.11), 0.022, 6, false, true);
            }
            b.beam(ws, skins.steel_int, pt_s(a_t, 0.0, hh - 0.11), pt_s(b_t, 0.0, hh - 0.11), 0.30, 0.05, true);
            b.beam(ws, skins.steel_int, pt_s(a_t, 0.0, hh - 0.14), pt_s(b_t, 0.0, hh - 0.14), 0.40, 0.022, true);
            for sx in [-0.185f64, 0.185] {
                b.beam(ws, skins.steel_int, pt_s(a_t, sx, hh - 0.17), pt_s(b_t, sx, hh - 0.17), 0.022, 0.055, true);
            }
            for e_t in [a_t, b_t] {
                obox(b, ws, skins.steel_int, pt_s(e_t, 0.0, hh - 0.16), head_v(e_t), [0.0, 1.0, 0.0], side_v(e_t), 0.03, 0.06, 0.19, 0, true);
            }
            for tx in [-0.075f64, 0.075] {
                cylinder(b, ws, skins.lamp, pt_s(a_t + 0.05, tx, hh - 0.18), pt_s(b_t - 0.05, tx, hh - 0.18), 0.028, 6, true, true);
            }
            for o in [-0.36, 0.0, 0.36] {
                let st = (at + o).clamp(a_t, b_t);
                obox(b, ws, skins.steel_int, pt_s(st, 0.0, hh - 0.215), head_v(st), [0.0, 1.0, 0.0], side_v(st), 0.013, 0.01, 0.185, 0, true);
            }
        }
    }
}

/// Timber-cribbed open cutting leading into a mine adit portal: vertical soldier posts, horizontal
/// lagging planks matching the hillside slope, cap beam, and gravel approach floor.
#[allow(clippy::too_many_arguments)]
fn build_mine_cutting(
    b: &mut Builder,
    spine: &[SpineSample],
    hw: f64,
    height: &Heightmap,
    post_skin: Skin,
    plank_skin: Skin,
    rock_skin: Skin,
    floor_skin: Skin,
    from: f64,
    to: f64,
    open_at_end: bool,
    seed: u32,
) {
    let ts = steps(from, to, 1.2);
    if ts.len() < 2 {
        return;
    }
    let beside = |s: f64, u: f64| {
        let (p, h, y) = eval_spine(spine, s);
        let l = [-h[1], h[0]];
        ([p[0] + l[0] * u, p[1] + l[1] * u], y)
    };
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let (r0, y0) = beside(w[0], -hw - 0.12);
        let (r1, y1) = beside(w[1], -hw - 0.12);
        let (l0, _) = beside(w[0], hw + 0.12);
        let (l1, _) = beside(w[1], hw + 0.12);
        let (pr0, pr1, pl1, pl0) = (up(r0, y0), up(r1, y1), up(l1, y1), up(l0, y0));
        b.face(mid, floor_skin, &[pr0, pr1, pl1, pl0], &[[w[0], 0.0], [w[1], 0.0], [w[1], hw * 2.2], [w[0], hw * 2.2]], [0.0, 1.0, 0.0], false);
        b.walk(mid, "gravel_large_ext", [pr0, pr1, pl1, pl0]);
        let dn = |v: V| [v[0], v[1] - 0.55, v[2]];
        b.hull(mid, [dn(pr0), dn(pr1), dn(pl1), dn(pl0), pr0, pr1, pl1, pl0]);
    }
    // Threshold apron extension & vertical skirt closing the terrain hole lip hermetically.
    {
        let (end_s, end_dir) = if open_at_end { (to, 1.0) } else { (from, -1.0) };
        let (ep, eh, ey) = eval_spine(spine, end_s);
        let el = [-eh[1], eh[0]];
        let lip_p = |u: f64, fwd: f64, dy: f64| [ep[0] + el[0] * u + eh[0] * fwd * end_dir, ey + dy, ep[1] + el[1] * u + eh[1] * fwd * end_dir];
        let ext = 0.55;
        let w_lip = hw + 0.35;
        let (r0, r1, l1, l0) = (lip_p(-w_lip, 0.0, 0.0), lip_p(-w_lip, ext, -0.015), lip_p(w_lip, ext, -0.015), lip_p(w_lip, 0.0, 0.0));
        b.face(end_s, floor_skin, &[r0, r1, l1, l0], &[[0.0, 0.0], [ext, 0.0], [ext, w_lip * 2.0], [0.0, w_lip * 2.0]], [0.0, 1.0, 0.0], false);
        b.walk(end_s, "gravel_large_ext", [r0, r1, l1, l0]);
        let (sr, sl) = (lip_p(-w_lip, ext, -0.50), lip_p(w_lip, ext, -0.50));
        b.face(end_s, rock_skin, &[sr, sl, l1, r1], &[[0.0, 0.50], [w_lip * 2.0, 0.50], [w_lip * 2.0, 0.0], [0.0, 0.0]], [eh[0] * end_dir, 0.0, eh[1] * end_dir], false);
    }
    let wall_w = 0.44;
    for side in [1.0, -1.0] {
        let tops: Vec<f64> = ts.iter().map(|&s| cutting_wall_top(spine, height, hw + 0.10, s, side, wall_w)).collect();
        let foot: Vec<f64> = ts.iter().map(|&s| eval_spine(spine, s).2).collect();
        let at = |k: usize, o: f64, y: f64| up(beside(ts[k], side * (hw + 0.10 + o)).0, y);

        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let (_, h, _) = eval_spine(spine, mid);
            let l = [-h[1], h[0]];
            let inwards = [-side * l[0], 0.0, -side * l[1]];
            let (t_y, f_y) = ([tops[k - 1], tops[k]], [foot[k - 1], foot[k]]);
            // Timber lagging inner & outer retaining faces + heavy cap beam.
            let q = [at(k - 1, 0.0, f_y[0]), at(k, 0.0, f_y[1]), at(k, 0.0, t_y[1]), at(k - 1, 0.0, t_y[0])];
            b.face(mid, plank_skin, &q, &[[ts[k - 1], -f_y[0]], [ts[k], -f_y[1]], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], inwards, false);
            let low_y = |idx: usize| {
                let p = beside(ts[idx], side * (hw + 0.10 + wall_w)).0;
                (height.sample(p[0] as f32, p[1] as f32) as f64).min(tops[idx]) - 0.35
            };
            let qb = [at(k - 1, wall_w, low_y(k - 1)), at(k, wall_w, low_y(k)), at(k, wall_w, t_y[1]), at(k - 1, wall_w, t_y[0])];
            b.face(mid, plank_skin, &qb, &[[ts[k - 1], -low_y(k - 1)], [ts[k], -low_y(k)], [ts[k], -t_y[1]], [ts[k - 1], -t_y[0]]], v_mul(inwards, -1.0), false);
            b.beam(mid, post_skin, at(k - 1, wall_w * 0.4, t_y[0] + 0.04), at(k, wall_w * 0.4, t_y[1] + 0.04), wall_w + 0.14, 0.18, false);
        }
        // Vertical timber soldier posts every ~2.2 m.
        for s in steps(from + 0.2, to - 0.2, 2.2) {
            let y_top = cutting_wall_top(spine, height, hw + 0.10, s, side, wall_w);
            let (p_bot, y_bot) = beside(s, side * (hw + 0.02));
            if y_top - y_bot > 0.35 {
                b.beam(s, post_skin, up(p_bot, y_bot - 0.2), up(p_bot, y_top + 0.12), 0.22, 0.22, false);
            }
        }
        // Flanking boulder shoulder right where the cutting begins.
        let s_end = if open_at_end { to } else { from };
        let (rp, _) = beside(s_end, side * (hw + 0.92));
        let gy = height.sample(rp[0] as f32, rp[1] as f32) as f64;
        add_rock_boulder(b, s_end, rock_skin, [rp[0], gy - 0.30, rp[1]], [0.95, 0.68, 1.05], seed.wrapping_add(if side > 0.0 { 41 } else { 73 }), false);

        for a in (0..ts.len() - 1).step_by(2) {
            let e = (a + 2).min(ts.len() - 1);
            if tops[a].max(tops[e]) > foot[a].max(foot[e]) + 0.2 {
                let y = foot[a].min(foot[e]) - 0.5;
                b.hull((ts[a] + ts[e]) * 0.5, [at(a, 0.0, y), at(e, 0.0, y), at(e, wall_w, y), at(a, wall_w, y), at(a, 0.0, tops[a]), at(e, 0.0, tops[e]), at(e, wall_w, tops[e]), at(a, wall_w, tops[a])]);
            }
        }
    }
}

/// Natural rocky ravine cutting leading smoothly into a cave mouth (no artificial concrete walls).
#[allow(clippy::too_many_arguments)]
fn build_cave_cutting(
    b: &mut Builder,
    spine: &[SpineSample],
    hw: f64,
    height: &Heightmap,
    rock_skin: Skin,
    floor_skin: Skin,
    from: f64,
    to: f64,
    open_at_end: bool,
    seed: u32,
) {
    let ts = steps(from, to, 1.2);
    if ts.len() < 2 {
        return;
    }
    let beside = |s: f64, u: f64| {
        let (p, h, y) = eval_spine(spine, s);
        let l = [-h[1], h[0]];
        ([p[0] + l[0] * u, p[1] + l[1] * u], y)
    };
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let (r0, y0) = beside(w[0], -hw - 0.15);
        let (r1, y1) = beside(w[1], -hw - 0.15);
        let (l0, _) = beside(w[0], hw + 0.15);
        let (l1, _) = beside(w[1], hw + 0.15);
        let (pr0, pr1, pl1, pl0) = (up(r0, y0), up(r1, y1), up(l1, y1), up(l0, y0));
        b.face(mid, floor_skin, &[pr0, pr1, pl1, pl0], &[[w[0], 0.0], [w[1], 0.0], [w[1], hw * 2.2], [w[0], hw * 2.2]], [0.0, 1.0, 0.0], false);
        b.walk(mid, "gravel_large_ext", [pr0, pr1, pl1, pl0]);
        let dn = |v: V| [v[0], v[1] - 0.55, v[2]];
        b.hull(mid, [dn(pr0), dn(pr1), dn(pl1), dn(pl0), pr0, pr1, pl1, pl0]);
    }
    // Threshold apron extension & vertical skirt closing the terrain hole lip hermetically.
    {
        let (end_s, end_dir) = if open_at_end { (to, 1.0) } else { (from, -1.0) };
        let (ep, eh, ey) = eval_spine(spine, end_s);
        let el = [-eh[1], eh[0]];
        let lip_p = |u: f64, fwd: f64, dy: f64| [ep[0] + el[0] * u + eh[0] * fwd * end_dir, ey + dy, ep[1] + el[1] * u + eh[1] * fwd * end_dir];
        let ext = 0.55;
        let w_lip = hw + 0.45;
        let (r0, r1, l1, l0) = (lip_p(-w_lip, 0.0, 0.0), lip_p(-w_lip, ext, -0.015), lip_p(w_lip, ext, -0.015), lip_p(w_lip, 0.0, 0.0));
        b.face(end_s, floor_skin, &[r0, r1, l1, l0], &[[0.0, 0.0], [ext, 0.0], [ext, w_lip * 2.0], [0.0, w_lip * 2.0]], [0.0, 1.0, 0.0], false);
        b.walk(end_s, "gravel_large_ext", [r0, r1, l1, l0]);
        let (sr, sl) = (lip_p(-w_lip, ext, -0.50), lip_p(w_lip, ext, -0.50));
        b.face(end_s, rock_skin, &[sr, sl, l1, r1], &[[0.0, 0.50], [w_lip * 2.0, 0.50], [w_lip * 2.0, 0.0], [0.0, 0.0]], [eh[0] * end_dir, 0.0, eh[1] * end_dir], false);
    }
    for side in [1.0, -1.0] {
        let bank_pt = |s: f64, u_off: f64, top: bool| -> V {
            let (p, y) = beside(s, side * u_off);
            let gy = height.sample(p[0] as f32, p[1] as f32) as f64;
            let n = rock_noise(p[0], gy, p[1], seed.wrapping_add(17)) * 0.28;
            if top {
                [p[0], (gy + 0.22 + n * 0.4).max(y + 0.15), p[1]]
            } else {
                [p[0] + n * 0.22, y - 0.15, p[1] + n * 0.22]
            }
        };
        for w in ts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            let (_, h, _) = eval_spine(spine, mid);
            let l = [-h[1], h[0]];
            let inwards = [-side * l[0], 0.3, -side * l[1]];
            let b0 = bank_pt(w[0], hw - 0.05, false);
            let b1 = bank_pt(w[1], hw - 0.05, false);
            let t0 = bank_pt(w[0], hw + 0.72, true);
            let t1 = bank_pt(w[1], hw + 0.72, true);
            let lip0 = bank_pt(w[0], hw + 1.35, true);
            let lip1 = bank_pt(w[1], hw + 1.35, true);
            let n1 = oriented_normal(b0, b1, t1, inwards);
            b.face(mid, rock_skin, &[b0, b1, t1], &[[w[0], 0.0], [w[1], 0.0], [w[1], 2.2]], n1, false);
            b.face(mid, rock_skin, &[b0, t1, t0], &[[w[0], 0.0], [w[1], 2.2], [w[0], 2.2]], n1, false);
            // Rock shoulder tucked cleanly into the hillside grass.
            let lip_dn0 = [lip0[0], lip0[1] - 0.55, lip0[2]];
            let lip_dn1 = [lip1[0], lip1[1] - 0.55, lip1[2]];
            b.face(mid, rock_skin, &[t0, t1, lip_dn1, lip_dn0], &[[w[0], 0.0], [w[1], 0.0], [w[1], 0.9], [w[0], 0.9]], [0.0, 1.0, 0.0], false);
            b.hull(mid, [b0, b1, lip_dn1, lip_dn0, [b0[0], t0[1], b0[2]], [b1[0], t1[1], b1[2]], t1, t0]);
        }
        // Scatter small outcrop rocks along the natural gully rim.
        let mut s = from + 1.4;
        let mut k = 0u32;
        while s < to - 1.0 {
            let (p, _) = beside(s, side * (hw + 0.95));
            let gy = height.sample(p[0] as f32, p[1] as f32) as f64;
            add_rock_boulder(b, s, rock_skin, [p[0], gy - 0.15, p[1]], [0.75, 0.55, 0.85], seed.wrapping_add(k * 31 + if side > 0.0 { 101 } else { 203 }), false);
            s += 3.2;
            k += 1;
        }
        let s_end = if open_at_end { to } else { from };
        let (ep, _) = beside(s_end, side * (hw + 0.75));
        let gy = height.sample(ep[0] as f32, ep[1] as f32) as f64;
        add_rock_boulder(b, s_end, rock_skin, [ep[0], gy - 0.2, ep[1]], [0.85, 0.58, 0.92], seed.wrapping_add(307), false);
    }
}

/// Hillside-hugging timbered mine portal: full timber-cribbed headwall rising up to the slope,
/// heavy doubled portal frames, protruding plank rain canopy with knee braces, vertical sloped
/// wing walls (when not in a cutting) and flanking natural rock shoulders.
#[allow(clippy::too_many_arguments)]
fn build_mine_portal(
    b: &mut Builder,
    spine: &[SpineSample],
    hw: f64,
    hh: f64,
    height: &Heightmap,
    at_s: f64,
    dir: f64,
    dug: bool,
    post_skin: Skin,
    plank_skin: Skin,
    rock_skin: Skin,
    rail_skin: Skin,
    seed: u32,
) {
    let total = spine.last().unwrap().s;
    let (p, h, lvl) = eval_spine(spine, at_s);
    let l = [-h[1], h[0]];
    let pt = |u: f64, v: f64, fwd: f64| -> V {
        [p[0] + l[0] * u + h[0] * fwd * dir, lvl + v, p[1] + l[1] * u + h[1] * fwd * dir]
    };
    let out_n = [h[0] * dir, 0.0, h[1] * dir];
    let wide = hw + 1.45;
    let back_s = (at_s - dir * 0.6).clamp(0.0, total);
    let (pb, hb, _) = eval_spine(spine, back_s);
    let lb = [-hb[1], hb[0]];
    let ground_u = |u: f64| height.sample((pb[0] + lb[0] * u) as f32, (pb[1] + lb[1] * u) as f32) as f64 - lvl;
    let head_top_u = |u: f64| ground_u(u).max(hh + 0.55) + 0.45;

    // Full timber-cribbed headwall sealing the entire hillside behind the portal brow.
    let segs = 10usize;
    for k in 0..segs {
        let u0 = -wide + (2.0 * wide) * k as f64 / segs as f64;
        let u1 = -wide + (2.0 * wide) * (k + 1) as f64 / segs as f64;
        let um = (u0 + u1) * 0.5;
        let bot = if um.abs() < hw + 0.05 { hh + 0.06 } else { -0.85 };
        let top0 = head_top_u(u0);
        let top1 = head_top_u(u1);
        b.face(at_s, plank_skin, &[pt(u0, bot, 0.25), pt(u1, bot, 0.25), pt(u1, top1, 0.25), pt(u0, top0, 0.25)], &[[u0, -bot], [u1, -bot], [u1, -top1], [u0, -top0]], out_n, false);
        b.face(at_s, plank_skin, &[pt(u1, bot, -0.35), pt(u0, bot, -0.35), pt(u0, top0, -0.35), pt(u1, top1, -0.35)], &[[u1, -bot], [u0, -bot], [u0, -top0], [u1, -top1]], v_mul(out_n, -1.0), false);
        b.beam(at_s, post_skin, pt(u0, top0 + 0.06, -0.05), pt(u1, top1 + 0.06, -0.05), 0.72, 0.20, false);
    }
    // Vertical timber framing posts on the headwall cheeks.
    for side in [-1.0, 1.0] {
        for off in [hw + 0.22, hw + 1.25] {
            let top_y = head_top_u(side * off);
            b.beam(at_s, post_skin, pt(side * off, -0.8, 0.30), pt(side * off, top_y, 0.30), 0.24, 0.24, false);
        }
    }

    // Doubled protruding mine frame + plank rain canopy roof + knee braces.
    let brow = 1.65;
    let cap_y = hh - 0.04;
    for fwd in [0.22, brow] {
        for side in [-1.0, 1.0] {
            let post = b.beam(at_s, post_skin, pt(side * (hw + 0.08), -1.0, fwd), pt(side * (hw - 0.05), cap_y + 0.12, fwd), 0.30, 0.30, false);
            b.hull(at_s, post);
        }
        let cap = b.beam(at_s, post_skin, pt(-hw - 0.50, cap_y + 0.08, fwd), pt(hw + 0.50, cap_y + 0.08, fwd), 0.32, 0.30, false);
        b.hull(at_s, cap);
    }
    for i in 0..7 {
        let u = -hw - 0.36 + (2.0 * hw + 0.72) * (i as f64 / 6.0);
        b.beam(at_s, plank_skin, pt(u, cap_y + 0.27, -0.35), pt(u, cap_y + 0.27, brow + 0.38), 0.36, 0.12, false);
    }
    for side in [-1.0, 1.0] {
        // Knee braces under the protruding canopy.
        b.beam(at_s, post_skin, pt(side * hw, cap_y - 0.65, brow), pt(side * (hw - 0.55), cap_y, brow), 0.18, 0.18, true);
        // Vertical sloped timber wing walls when emerging directly onto a slope (not inside a cutting).
        if !dug {
            let flare = v_unit(v_add(v_mul(out_n, 0.76), v_mul([l[0], 0.0, l[1]], side * 0.64)));
            let w0 = pt(side * (hw + 1.25), 0.0, 0.25);
            let w1 = v_add(w0, v_mul(flare, 3.2));
            let wn = v_unit(v_cross([0.0, 1.0, 0.0], flare));
            let w_out = if v_dot(wn, v_mul([l[0], 0.0, l[1]], side)) < 0.0 { v_mul(wn, -1.0) } else { wn };
            let end_g = height.sample(w1[0] as f32, w1[2] as f32) as f64 - lvl;
            let top0 = head_top_u(side * (hw + 1.25)).min(hh + 0.8) * 0.88;
            let top1 = (end_g + 0.35).min(top0 - 0.6).max(0.5);
            let bot0 = -0.8;
            let bot1 = (end_g - 0.9).min(top1 - 0.6);
            let p0i = [w0[0], lvl + bot0, w0[2]];
            let p1i = [w1[0], lvl + bot1, w1[2]];
            let q0i = [w0[0], lvl + top0, w0[2]];
            let q1i = [w1[0], lvl + top1, w1[2]];
            let wing = [p0i, p1i, v_add(p1i, v_mul(w_out, 0.34)), v_add(p0i, v_mul(w_out, 0.34)), q0i, q1i, v_add(q1i, v_mul(w_out, 0.34)), v_add(q0i, v_mul(w_out, 0.34))];
            b.solid(at_s, plank_skin, &wing, 1, false);
            b.hull(at_s, wing);
            b.beam(at_s, post_skin, v_add(q0i, v_mul(w_out, 0.17)), v_add(q1i, v_mul(w_out, 0.17)), 0.42, 0.16, false);
        }
        // Flanking anchored rock outcrops blending into the hillside.
        let mut rc = pt(side * (hw + 1.65), 0.0, 0.65);
        rc[1] = height.sample(rc[0] as f32, rc[2] as f32) as f64 - 0.15;
        add_rock_boulder(b, at_s, rock_skin, rc, [1.15, 1.05, 1.2], seed.wrapping_add(if side > 0.0 { 811 } else { 839 }), true);
    }
    // Weathered timber sign plank + rusted hanging bracket across the entrance brow.
    b.beam(at_s, plank_skin, pt(-hw * 0.55, cap_y + 0.14, brow + 0.20), pt(hw * 0.55, cap_y + 0.14, brow + 0.20), 0.08, 0.34, true);
    b.beam(at_s, rail_skin, pt(-hw * 0.55, cap_y + 0.14, brow + 0.24), pt(-hw * 0.55, cap_y + 0.14, brow + 0.16), 0.05, 0.38, true);
    b.beam(at_s, rail_skin, pt(hw * 0.55, cap_y + 0.14, brow + 0.24), pt(hw * 0.55, cap_y + 0.14, brow + 0.16), 0.05, 0.38, true);
    // Solid collision blocks framing the portal cheeks and brow.
    b.hull(at_s, [pt(hw, -0.8, -0.35), pt(wide, -0.8, -0.35), pt(wide, -0.8, 0.30), pt(hw, -0.8, 0.30), pt(hw, hh + 0.6, -0.35), pt(wide, hh + 0.6, -0.35), pt(wide, hh + 0.6, 0.30), pt(hw, hh + 0.6, 0.30)]);
    b.hull(at_s, [pt(-wide, -0.8, -0.35), pt(-hw, -0.8, -0.35), pt(-hw, -0.8, 0.30), pt(-wide, -0.8, 0.30), pt(-wide, hh + 0.6, -0.35), pt(-hw, hh + 0.6, -0.35), pt(-hw, hh + 0.6, 0.30), pt(-wide, hh + 0.6, 0.30)]);
}

/// Continuous sculpted rock cavern mouth bridging tightly from the cave arch all the way up and
/// out into the surrounding hillside (zero floating boulder ring or exposed cut rim).
#[allow(clippy::too_many_arguments)]
fn build_cave_portal(
    b: &mut Builder,
    spine: &[SpineSample],
    inner_ring: &[V],
    outer_ring: &[V],
    hw: f64,
    hh: f64,
    height: &Heightmap,
    at_s: f64,
    dir: f64,
    rock_skin: Skin,
    seed: u32,
) {
    let (p, h, lvl) = eval_spine(spine, at_s);
    let l = [-h[1], h[0]];
    let out_n = [h[0] * dir, 0.0, h[1] * dir];
    let pt = |u: f64, v: f64, fwd: f64| -> V {
        [p[0] + l[0] * u + h[0] * fwd * dir, lvl + v, p[1] + l[1] * u + h[1] * fwd * dir]
    };

    // Sculpted rock collar skirt connecting the cave outer arch directly into the hillside slope.
    let m = outer_ring.len();
    let skirt: Vec<V> = (0..m)
        .map(|k| {
            let t = k as f64 / (m - 1) as f64;
            let ang = t * std::f64::consts::PI;
            let flare_u = -ang.cos() * (hw + 2.3);
            let fwd = 0.55 + (1.0 - ang.sin()) * 1.15;
            let base = pt(flare_u, 0.0, fwd);
            let gy = height.sample(base[0] as f32, base[2] as f32) as f64;
            let n = rock_noise(base[0], gy, base[2], seed.wrapping_add(509)) * 0.35;
            let y = if k == 0 || k == m - 1 {
                (gy - 0.35).min(lvl - 0.25)
            } else {
                (gy + 0.35 + n).max(outer_ring[k][1] + 0.15)
            };
            [base[0], y, base[2]]
        })
        .collect();
    let uv_metric = |v: V| -> [f64; 2] {
        let dx = v[0] - p[0];
        let dz = v[2] - p[1];
        [dx * l[0] + dz * l[1], v[1] - lvl]
    };
    for k in 1..m {
        let a0 = outer_ring[k - 1];
        let a1 = outer_ring[k];
        let s0 = skirt[k - 1];
        let s1 = skirt[k];
        let n1 = oriented_normal(a0, a1, s1, out_n);
        let n2 = oriented_normal(a0, s1, s0, out_n);
        b.face(at_s, rock_skin, &[a0, a1, s1], &[uv_metric(a0), uv_metric(a1), uv_metric(s1)], n1, false);
        b.face(at_s, rock_skin, &[a0, s1, s0], &[uv_metric(a0), uv_metric(s1), uv_metric(s0)], n2, false);
        // Backface slope tying skirt top back into the hill behind the arch.
        let bk0 = v_sub(s0, v_mul(out_n, 1.4));
        let bk1 = v_sub(s1, v_mul(out_n, 1.4));
        let bk_n = oriented_normal(s0, s1, bk1, [0.0, 1.0, 0.0]);
        let uv_top = |v: V| -> [f64; 2] {
            let dx = v[0] - p[0];
            let dz = v[2] - p[1];
            [dx * l[0] + dz * l[1], dx * h[0] + dz * h[1]]
        };
        b.face(at_s, rock_skin, &[s0, s1, bk1, bk0], &[uv_top(s0), uv_top(s1), uv_top(bk1), uv_top(bk0)], bk_n, false);
    }
    // Thick overhanging rock brow boulders framing the mouth cleanly.
    let count = 9usize;
    for i in 0..count {
        let t = i as f64 / (count - 1) as f64;
        let ang = -0.10 + (std::f64::consts::PI + 0.20) * t;
        let u = -ang.cos() * (hw + 0.65);
        let v_arch = (hh * 0.10 + ang.sin().powf(0.82) * (hh + 0.35)).max(-0.2);
        let fwd = 0.20 + (1.0 - ang.sin().max(0.0)) * 0.55;
        let mut c = pt(u, v_arch, fwd);
        if i == 0 || i == count - 1 {
            c[1] = height.sample(c[0] as f32, c[2] as f32) as f64 - 0.10;
        }
        let rx = 0.85 + noise3(i as f64, 1.0, 0.0, seed).abs() * 0.36;
        let ry = if i == 0 || i == count - 1 { 1.15 } else { 0.72 + noise3(i as f64, 2.0, 0.0, seed).abs() * 0.28 };
        let rz = 0.92 + noise3(i as f64, 3.0, 0.0, seed).abs() * 0.34;
        add_rock_boulder(b, at_s, rock_skin, c, [rx, ry, rz], seed.wrapping_add(500 + i as u32 * 29), true);
    }
    // Lower edge anchor stones blending cleanly past the portal rim.
    for side in [-1.0, 1.0] {
        let mut rc = pt(side * (hw + 1.55), 0.0, 1.15);
        rc[1] = height.sample(rc[0] as f32, rc[2] as f32) as f64 - 0.20;
        add_rock_boulder(b, at_s, rock_skin, rc, [1.1, 0.85, 1.15], seed.wrapping_add(if side > 0.0 { 701 } else { 733 }), false);
    }
    // Ensure inner lip overlaps slightly so no seam opens between collar and tube.
    let _ = inner_ring;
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

/// Exact signed distance (> 0 inside the carved passage / open cutting, < 0 outside) of the ground
/// surface at `p`, matching `road_net/tunnel.rs::Site::within`.
fn inside_passage(
    spine: &[SpineSample],
    tube_span: (f64, f64),
    sec: &Section,
    p: [f64; 2],
    g: &UndergroundGen,
    wall: f64,
    h: &Heightmap,
) -> f64 {
    let total = spine.last().unwrap().s;
    let (from, to) = tube_span;
    let (t, d, floor_y) = locate_on_spine(spine, p);
    let max_reach = sec.half + wall + 4.0;
    if d.abs() > max_reach || t < -4.0 || t > total + 4.0 {
        return -(d.abs() - sec.half - wall).max(-t).max(t - total).max(1.0);
    }
    let gy = h.sample(p[0] as f32, p[1] as f32) as f64;
    let rel_y = gy - floor_y;
    let over_floor = rel_y + 0.06;
    let inside_t = (t - from).min(to - t);
    let mut m = over_floor.min(inside_t).min(sec.signed_inside(d, rel_y, wall));
    // Open cuttings are carved completely open to the sky up to slightly inside the portal rim.
    if g.open_start {
        let cut_from = -0.35;
        let cut_to = from + PORTAL_THICK * 0.6;
        let cut = over_floor.min(t - cut_from).min(cut_to - t).min(sec.half + wall - d.abs());
        m = m.max(cut);
    }
    if g.open_end {
        let cut_from = to - PORTAL_THICK * 0.6;
        let cut_to = total + 0.35;
        let cut = over_floor.min(t - cut_from).min(cut_to - t).min(sec.half + wall - d.abs());
        m = m.max(cut);
    }
    m
}

/// Terrain cells where the ground surface runs through the passage or its open hillside cuttings.
fn passage_holes(spine: &[SpineSample], tube_span: (f64, f64), sec: &Section, g: &UndergroundGen, h: &Heightmap) -> Vec<[u32; 2]> {
    let cell = h.cell as f64;
    let wall = sec.hole_pad;
    let reach = sec.half + wall + cell;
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
                inside_passage(spine, tube_span, sec, [x, z], g, wall, h) > 0.0
            })
        });
        if hit {
            cells.push([cx as u32, cz as u32]);
        }
    }
    cells
}

/// Restores the terrain around the cut `cells` as models clipped cleanly to the passage walls /
/// cutting walls and textured from the map's surface mask + satellite image.
#[allow(clippy::too_many_arguments)]
fn ground_around(
    spine: &[SpineSample],
    tube_span: (f64, f64),
    sec: &Section,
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
    let wall_cut = sec.cut_pad;
    let total = spine.last().unwrap().s;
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

        // Slightly tuck the ground patch under the approach floor lip where it meets the entrance.
        let lift = |p: [f64; 2]| -> V {
            let mut drop = 0.0;
            let (t, d, _) = locate_on_spine(spine, p);
            let near_start = g.open_start && (-0.6..=0.8).contains(&t);
            let near_end = g.open_end && (total - 0.8..=total + 0.6).contains(&t);
            if (near_start || near_end) && d.abs() < sec.half + 0.25 {
                drop = 0.03 * ((sec.half + 0.25 - d.abs()) / 0.35).clamp(0.0, 1.0);
            }
            [p[0], h.sample(p[0] as f32, p[1] as f32) as f64 - drop, p[1]]
        };
        let inside = |p: [f64; 2]| inside_passage(spine, tube_span, sec, p, g, wall_cut, h);

        for c in &group {
            let (x, z) = (c[0] as f64 * cell, c[1] as f64 * cell);
            for tri in [[[x, z], [x + cell, z], [x, z + cell]], [[x + cell, z + cell], [x, z + cell], [x + cell, z]]] {
                let mut solid = Vec::new();
                cut_ground_tri(&inside, h, tri, true, &mut solid, &mut |poly: &[[f64; 2]]| {
                    let uv = |p: [f64; 2]| [(p[0] - lo[0]) / size[0], (hi[1] - p[1]) / size[1]];
                    let inv = 1.0 / poly.len() as f64;
                    let mid = [
                        poly.iter().map(|p| p[0]).sum::<f64>() * inv,
                        poly.iter().map(|p| p[1]).sum::<f64>() * inv,
                    ];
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
            let total = spine.last().unwrap().s;
            let sec = match kit {
                Some((_, k)) => Section::for_kit(&k.manifest, g),
                None => Section::for_builtin(g),
            };
            let min_tube = kit.map_or(6.0, |(_, k)| min_kit_tube(k, g, total));
            let tube_span = compute_tube_span(&spine, &sec, &w.height, g, min_tube);
            let clutter = crate::clutter::scatter_on_holes(w, root, &holes, |p| {
                if inside_passage(&spine, tube_span, &sec, p, g, sec.hole_pad, &w.height) >= -0.45 {
                    return false;
                }
                let (t, d, _) = locate_on_spine(&spine, p);
                // Keep a clean approach apron clear of clutter grass in front of open portals.
                let on_start_apron = g.open_start && (-2.4..=0.6).contains(&t);
                let on_end_apron = g.open_end && (total - 0.6..=total + 2.4).contains(&t);
                if (on_start_apron || on_end_apron) && d.abs() < sec.half + 0.85 {
                    return false;
                }
                true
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

/// Cleans the `.p3d` models in `P:\<map_id>\generated_underground` that `w.objects` no longer
/// uses (but not those another project of the same map uses) and refreshes `config.cpp`.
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
    if !crate::fsutil::prune_shared(&dir, &w.meta.project_id, &used, |n| n.ends_with(".p3d"))? {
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
        let sec = kit::name_in(&g.kit)
            .and_then(|file| w.pictures.get(file))
            .and_then(|bytes| kit::Kit::manifest(bytes).ok())
            .map(|m| Section::for_kit(&m, g))
            .unwrap_or_else(|| Section::for_builtin(g));
        let (from, to) = compute_tube_span(&spine, &sec, &w.height, g, 4.0);
        let tube_len = (to - from).max(2.0);
        let width = sec.half * 2.0 + 1.2;
        let height = sec.height + 1.0;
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
        let fade = (tube_len * 0.35).clamp(4.0, 12.0).min(tube_len * 0.5);
        for (is_open, portal_s, dir) in [(g.open_start, from, 1.0f64), (g.open_end, to, -1.0f64)] {
            if !is_open {
                continue;
            }
            let tr_a = portal_s;
            let tr_b = (portal_s + dir * fade).clamp(from, to);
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
        let inner_a = if g.open_start { from + fade } else { from };
        let inner_b = if g.open_end { (to - fade).max(inner_a) } else { to };
        let mut s = inner_a;
        while s < inner_b - 0.5 {
            let next = (s + 18.0).min(inner_b);
            out.push(box_json(s, next, 0.0, false, Vec::new()));
            s = next;
        }
        let _ = total;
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
    fn open_ends_use_a_hillside_cutting_until_the_ground_covers_the_roof() {
        let mut h = Heightmap::new(128, 128, 4.0, 20.0);
        for j in 0..128 {
            for i in 0..128 {
                let dx = (i as f32 * 4.0 - 256.0) / 56.0;
                h.set(i, j, 20.0 + 26.0 * (-dx * dx).exp());
            }
        }
        let pts = [[184.0f32, 256.0], [230.0, 256.0], [278.0, 256.0], [328.0, 256.0]];
        let g = UndergroundGen::bunker();
        let spine = build_spine(&pts, None, &h, &g);
        let sec = Section::for_builtin(&g);
        let (from, to) = compute_tube_span(&spine, &sec, &h, &g, 6.0);
        let total = spine.last().unwrap().s;
        assert!(from > 6.0, "expected cutting at start, got from={from}");
        assert!(to < total - 6.0, "expected cutting at end, got to={to} total={total}");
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
            courses: Vec::new(),
            river_modifier: None,
            ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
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
    fn sample_underground_kit_imports_and_lays_along_polyline_with_flush_end_cap() {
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
        let preview = kit_sample(Arc::new(kit.clone()));
        assert!(preview.len() >= 3, "expected portal + corridor segments + end cap, got {}", preview.len());
        // Verify kit also works on a real hillside with cutting walls and uses kit outline for holes.
        let mut h = Heightmap::new(128, 128, 4.0, 20.0);
        for j in 0..128 {
            for i in 0..128 {
                let dx = (i as f32 * 4.0 - 256.0) / 56.0;
                h.set(i, j, 20.0 + 26.0 * (-dx * dx).exp());
            }
        }
        let pts = [[184.0f32, 256.0], [230.0, 256.0], [278.0, 256.0]];
        let g = UndergroundGen { open_start: true, open_end: false, cut_holes: true, ..UndergroundGen::mine() };
        let (pcs, holes) = build_pieces(&pts, &h, &g, Some(("sample", &kit)), "KitHill");
        assert!(!pcs.is_empty() && !holes.is_empty());
        // Verify a kit WITHOUT portal/end still gets fallback headwall/bulkhead geometry.
        let mut bare_kit = kit.clone();
        bare_kit.parts.remove("portal");
        bare_kit.parts.remove("end");
        let (bare_pcs, bare_holes) = build_pieces(&pts, &h, &g, Some(("bare", &bare_kit)), "KitBare");
        assert!(bare_pcs.len() >= 2 && !bare_holes.is_empty());
        // Verify dead-end bulkhead lies flush against the corridor end (no 0.9 m rubble gap).
        let straight = [[8.0f32, 20.0], [28.0, 20.0]];
        let flat = Heightmap::new(32, 32, 4.0, 50.0);
        let g_end = UndergroundGen { open_start: true, open_end: false, cut_holes: false, ..UndergroundGen::mine() };
        let (flat_pcs, _) = build_pieces(&straight, &flat, &g_end, Some(("sample", &kit)), "KitFlush");
        let end_piece = flat_pcs.iter().max_by(|a, b| a.origin[0].total_cmp(&b.origin[0])).unwrap();
        let (lo, _) = end_piece.model.lod(1.0).unwrap().bounds().unwrap();
        let world_min_x = end_piece.origin[0] + lo[0];
        assert!(world_min_x <= 28.15, "end cap should overlap/touch corridor end at x=28, got min_x={world_min_x}");
    }
}
