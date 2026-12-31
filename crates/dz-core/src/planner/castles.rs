//! Places for castles and hilltop ruins found by the planner: prominent hilltops clear of water,
//! settlements, roads and airfields.
//!
//! Each chosen hilltop becomes an independent [`GeneratorKind::Castle`] generator with a
//! [`GenTarget::Point`] target and a keep-out polygon on its shape layer so fields and forests
//! frame the ruins instead of burying the courtyard.

use super::fields::Survey;
use super::{apply_edit_tracked, SiteEdit};
use crate::castle::{CastleGen, CastleSize, CastleStyle};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::shapes::{MapShape, ShapeKind, ShapeLayer};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

type P = [f32; 2];

fn default_one() -> u32 { 1 }
fn default_two() -> u32 { 2 }
fn default_prom() -> f32 { 10.0 }
fn default_apart() -> f32 { 1400.0 }
fn default_seed() -> u64 { 1 }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Castles {
    #[serde(default = "default_one")]
    pub citadels: u32,
    #[serde(default = "default_two")]
    pub keeps: u32,
    #[serde(default = "default_two")]
    pub ruins: u32,
    pub style: CastleStyle,
    /// Minimum height above the surrounding 85 m ring (metres).
    #[serde(default = "default_prom")]
    pub min_prominence: f32,
    #[serde(default = "default_apart")]
    pub apart: f32,
    #[serde(default = "default_seed")]
    pub seed: u64,
    pub keep: bool,
    pub layer: String,
    pub made: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<SiteEdit>,
}

impl Default for Castles {
    fn default() -> Self {
        Self {
            citadels: 1,
            keeps: 2,
            ruins: 2,
            style: CastleStyle::Chernarus,
            min_prominence: 10.0,
            apart: 1400.0,
            seed: 1,
            keep: false,
            layer: String::new(),
            made: Vec::new(),
            edits: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CastleSite {
    pub size: CastleSize,
    pub pos: P,
    pub orig: P,
    pub heading: f32,
    pub prominence: f32,
    pub off: bool,
}

impl CastleSite {
    pub fn outline(&self) -> Vec<P> {
        let r = match self.size { CastleSize::Citadel => 78.0, CastleSize::Keep => 54.0, CastleSize::Ruin => 42.0 };
        (0..12)
            .map(|i| {
                let (s, c) = (i as f32 / 12.0 * TAU).sin_cos();
                [self.pos[0] + s * r, self.pos[1] + c * r]
            })
            .collect()
    }
}

pub fn sites(land: &Survey, cfg: &Castles, job: &Job) -> Result<Vec<CastleSite>> {
    job.stage("Looking for hilltops for castles");
    let total = cfg.citadels + cfg.keeps + cfg.ruins;
    if total == 0 {
        return Ok(Vec::new());
    }
    let size_m = land.height.cols as f32 * land.height.cell;
    let step = (size_m / 64.0).clamp(32.0, 72.0);
    let n = (size_m / step) as usize;
    let (rside, barred) = land.keep_out.raster_with_cell(size_m, 4.0);
    let free = |p: P| {
        if p[0] < 90.0 || p[1] < 90.0 || p[0] > size_m - 90.0 || p[1] > size_m - 90.0 {
            return false;
        }
        let i = ((p[0] / 4.0).round().max(0.0) as usize).min(rside - 1);
        let j = ((p[1] / 4.0).round().max(0.0) as usize).min(rside - 1);
        !barred[j * rside + i]
    };

    let mut peaks: Vec<(f32, P, f32)> = (0..n * n)
        .into_par_iter()
        .filter_map(|k| {
            let mut rng = StdRng::seed_from_u64(cfg.seed.wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ k as u64);
            let p = [((k % n) as f32 + rng.gen_range(0.25..0.75)) * step, ((k / n) as f32 + rng.gen_range(0.25..0.75)) * step];
            if !free(p) {
                return None;
            }
            let hc = land.height.sample(p[0], p[1]);
            if hc < land.sea + 12.0 {
                return None;
            }
            if land.places.iter().any(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) < s.radius + 120.0) {
                return None;
            }
            // Prominence vs 85 m ring (matching WRP survey metric).
            let mut ring_sum = 0.0f32;
            let mut higher = false;
            let samples = 16usize;
            for i in 0..samples {
                let (s, c) = (i as f32 / samples as f32 * TAU).sin_cos();
                let hr = land.height.sample(p[0] + s * 85.0, p[1] + c * 85.0);
                ring_sum += hr;
                if land.height.sample(p[0] + s * 32.0, p[1] + c * 32.0) > hc + 2.5 {
                    higher = true;
                }
            }
            if higher {
                return None;
            }
            let prom = hc - ring_sum / samples as f32;
            if prom < cfg.min_prominence {
                return None;
            }
            // Gentlest downward slope azimuth for gate placement.
            let mut best_deg = 0.0f32;
            let mut best_drop = f32::MAX;
            for dk in 0..12 {
                let deg = dk as f32 * 30.0;
                let (s, c) = deg.to_radians().sin_cos();
                let h0 = land.height.sample(p[0] + s * 34.0, p[1] + c * 34.0);
                let h1 = land.height.sample(p[0] + s * 90.0, p[1] + c * 90.0);
                let drop = h0 - h1;
                if drop < best_drop {
                    best_drop = drop;
                    best_deg = deg;
                }
            }
            Some((prom, p, best_deg))
        })
        .collect();

    job.check()?;
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0));

    let (mut c_left, mut k_left, mut r_left) = (cfg.citadels, cfg.keeps, cfg.ruins);
    let mut out: Vec<CastleSite> = Vec::new();
    let mut used = vec![false; cfg.edits.len()];
    let mut matched: Vec<bool> = Vec::new();
    for (prom, p, heading) in peaks {
        if c_left + k_left + r_left == 0 {
            break;
        }
        if out.iter().any(|o| (o.orig[0] - p[0]).hypot(o.orig[1] - p[1]) < cfg.apart) {
            continue;
        }
        let size = if c_left > 0 {
            c_left -= 1;
            CastleSize::Citadel
        } else if k_left > 0 {
            k_left -= 1;
            CastleSize::Keep
        } else {
            r_left -= 1;
            CastleSize::Ruin
        };
        let (pos, off, hit) = apply_edit_tracked(&cfg.edits, &mut used, p);
        out.push(CastleSite { size, pos, orig: p, heading, prominence: prom, off });
        matched.push(hit);
    }
    let best_heading = |p: P| -> f32 {
        let mut best_deg = 0.0f32;
        let mut best_drop = f32::MAX;
        for dk in 0..12 {
            let deg = dk as f32 * 30.0;
            let (s, c) = deg.to_radians().sin_cos();
            let h0 = land.height.sample(p[0] + s * 34.0, p[1] + c * 34.0);
            let h1 = land.height.sample(p[0] + s * 90.0, p[1] + c * 90.0);
            let drop = h0 - h1;
            if drop < best_drop {
                best_drop = drop;
                best_deg = deg;
            }
        }
        best_deg
    };
    for (ei, e) in cfg.edits.iter().enumerate() {
        if used[ei] || e.off {
            continue;
        }
        let Some(moved) = e.moved else { continue };
        let heading = best_heading(moved);
        if let Some(slot) = matched.iter().rposition(|m| !*m) {
            out[slot].pos = moved;
            out[slot].orig = e.orig;
            out[slot].heading = heading;
            out[slot].off = false;
            matched[slot] = true;
        } else if out.len() < total as usize {
            let size = if c_left > 0 {
                c_left -= 1;
                CastleSize::Citadel
            } else if k_left > 0 {
                k_left -= 1;
                CastleSize::Keep
            } else {
                r_left = r_left.saturating_sub(1);
                CastleSize::Ruin
            };
            out.push(CastleSite { size, pos: moved, orig: e.orig, heading, prominence: 0.0, off: false });
            matched.push(true);
        }
    }
    Ok(out)
}

pub fn keep_out_areas(w: &World, cfg: &Castles) -> Vec<Vec<P>> {
    w.shape_layers
        .iter()
        .filter(|l| !cfg.layer.is_empty() && l.name == cfg.layer)
        .flat_map(|l| &l.shapes)
        .filter(|s| s.kind == ShapeKind::Polygon)
        .map(|s| s.points.clone())
        .collect()
}

pub fn put(w: &mut World, cfg: &mut Castles, found: &[CastleSite], name: impl Fn(CastleSize, usize) -> String) -> Vec<u64> {
    if cfg.layer.is_empty() {
        let taken = |n: &str| w.shape_layers.iter().any(|l| l.name == n);
        cfg.layer = std::iter::once("Castles".to_string()).chain((2..).map(|k| format!("Castles {k}"))).find(|n| !taken(n)).unwrap_or_default();
    }
    w.generators.retain(|g| !cfg.made.contains(&g.id));
    let active: Vec<&CastleSite> = found.iter().filter(|s| !s.off).collect();
    let shapes: Vec<MapShape> = active
        .iter()
        .map(|s| MapShape { kind: ShapeKind::Polygon, points: s.outline(), attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None })
        .collect();
    match w.shape_layers.iter_mut().find(|l| l.name == cfg.layer) {
        Some(l) => l.shapes = shapes,
        None => w.shape_layers.push(ShapeLayer { name: cfg.layer.clone(), visible: true, shapes }),
    }
    let mut count = [0usize; 3];
    cfg.made = active
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let slot = match s.size { CastleSize::Citadel => 0, CastleSize::Keep => 1, CastleSize::Ruin => 2 };
            count[slot] += 1;
            let mut gen = CastleGen::preset(cfg.style, s.size);
            gen.seed = cfg.seed.wrapping_mul(37).wrapping_add(i as u64 + 1);
            gen.heading = Some(s.heading);
            let id = new_id();
            w.generators.push(GeneratorInstance::new(id, name(s.size, count[slot]), GeneratorKind::Castle(Box::new(gen)), GenTarget::Point(s.pos)));
            id
        })
        .collect();
    cfg.made.clone()
}
