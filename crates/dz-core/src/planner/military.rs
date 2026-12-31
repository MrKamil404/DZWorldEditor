//! Places for military bases, outposts and radar complexes found by the planner.
//!
//! Each chosen site becomes an independent [`GeneratorKind::Military`] generator with a
//! [`GenTarget::Point`] target and a protective keep-out polygon on its shape layer.

use super::fields::Survey;
use super::{apply_edit_tracked, find_override, SiteEdit, SiteOverride};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::military::{MilitaryGen, MilitaryPurpose, MilitarySize, MilitaryStyle};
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
fn default_apart() -> f32 { 1800.0 }
fn default_slope() -> f32 { 7.0 }
fn default_seed() -> u64 { 1 }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct MilitaryPlan {
    #[serde(default = "default_one")]
    pub bases: u32,
    #[serde(default = "default_two")]
    pub outposts: u32,
    pub complexes: u32,
    pub style: MilitaryStyle,
    #[serde(default = "default_apart")]
    pub apart: f32,
    #[serde(default = "default_slope")]
    pub max_slope: f32,
    #[serde(default = "default_seed")]
    pub seed: u64,
    pub keep: bool,
    pub layer: String,
    pub made: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<SiteEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<SiteOverride<MilitaryGen>>,
}

impl Default for MilitaryPlan {
    fn default() -> Self {
        Self {
            bases: 1,
            outposts: 2,
            complexes: 0,
            style: MilitaryStyle::Chernarus,
            apart: 1800.0,
            max_slope: 7.0,
            seed: 1,
            keep: false,
            layer: String::new(),
            made: Vec::new(),
            edits: Vec::new(),
            overrides: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MilitarySite {
    pub size: MilitarySize,
    pub purpose: MilitaryPurpose,
    pub pos: P,
    pub orig: P,
    pub radius: f32,
    pub seed: u64,
    pub off: bool,
}

impl MilitarySite {
    pub fn outline(&self) -> Vec<P> {
        let r = self.radius;
        (0..12)
            .map(|i| {
                let (s, c) = (i as f32 / 12.0 * TAU).sin_cos();
                [self.pos[0] + s * r, self.pos[1] + c * r]
            })
            .collect()
    }
}

pub fn sites(land: &Survey, cfg: &MilitaryPlan, job: &Job) -> Result<Vec<MilitarySite>> {
    job.stage("Looking for sites for military bases");
    let total = cfg.bases + cfg.outposts + cfg.complexes;
    if total == 0 {
        return Ok(Vec::new());
    }
    let size_m = land.height.cols as f32 * land.height.cell;
    let margin = 80.0f32.min(size_m * 0.06);
    let step = (size_m / 48.0).clamp(60.0, 180.0);
    let n = (size_m / step) as usize;
    let (rside, barred) = land.keep_out.raster_with_cell(size_m, 4.0);
    let free = |p: P| {
        if p[0] < margin || p[1] < margin || p[0] > size_m - margin || p[1] > size_m - margin || !land.contains(p) {
            return false;
        }
        let i = ((p[0] / 4.0).round().max(0.0) as usize).min(rside - 1);
        let j = ((p[1] / 4.0).round().max(0.0) as usize).min(rside - 1);
        !barred[j * rside + i]
    };

    let mut cands: Vec<(f32, P)> = (0..n * n)
        .into_par_iter()
        .filter_map(|k| {
            let mut rng = StdRng::seed_from_u64(cfg.seed.wrapping_mul(0x517C_C1B7_2722_0A95) ^ k as u64);
            let p = [
                ((k % n) as f32 + rng.gen_range(0.2..0.8)) * step,
                ((k / n) as f32 + rng.gen_range(0.2..0.8)) * step,
            ];
            if !free(p) {
                return None;
            }
            let hc = land.height.sample(p[0], p[1]);
            if hc < land.sea + 4.0 {
                return None;
            }
            if land.places.iter().any(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) < s.radius + 180.0) {
                return None;
            }
            let mut max_s = land.height.slope(p[0], p[1]);
            for a in 0..8 {
                let (sn, cs) = (a as f32 / 8.0 * TAU).sin_cos();
                let q = [p[0] + sn * 65.0, p[1] + cs * 65.0];
                if !free(q) || land.height.sample(q[0], q[1]) < land.sea + 2.0 {
                    return None;
                }
                max_s = max_s.max(land.height.slope(q[0], q[1]));
            }
            if max_s > cfg.max_slope {
                return None;
            }
            let road_d = land
                .keep_out
                .roads
                .iter()
                .flatten()
                .map(|q| (q[0] - p[0]).hypot(q[1] - p[1]))
                .fold(size_m, f32::min);
            // Slightly prefer flat sites reasonably near roads with some randomness.
            let score = (cfg.max_slope - max_s) * 2.5 + (1.0 - (road_d / 1200.0).min(1.0)) * 4.0 + rng.gen::<f32>() * 2.0;
            Some((score, p))
        })
        .collect();

    job.check()?;
    cands.sort_by(|a, b| b.0.total_cmp(&a.0));

    let mut left = [
        (cfg.complexes, MilitarySize::Complex, MilitaryPurpose::Garrison),
        (cfg.bases, MilitarySize::Base, MilitaryPurpose::Garrison),
        (cfg.outposts, MilitarySize::Outpost, MilitaryPurpose::FieldCamp),
    ];
    let mut out: Vec<MilitarySite> = Vec::new();
    let mut used = vec![false; cfg.edits.len()];
    let mut matched: Vec<bool> = Vec::new();
    for &(_, p) in &cands {
        let Some(slot) = left.iter_mut().find(|l| l.0 > 0) else { break };
        if out.iter().any(|o| (o.orig[0] - p[0]).hypot(o.orig[1] - p[1]) < cfg.apart) {
            continue;
        }
        let radius = MilitaryGen::default_radius(slot.1, slot.2);
        let site_seed = cfg.seed.wrapping_mul(41).wrapping_add(out.len() as u64 + 1);
        let (pos, off, hit) = apply_edit_tracked(&cfg.edits, &mut used, p);
        out.push(MilitarySite {
            size: slot.1,
            purpose: slot.2,
            pos,
            orig: p,
            radius,
            seed: site_seed,
            off,
        });
        matched.push(hit);
        slot.0 -= 1;
    }
    for (ei, e) in cfg.edits.iter().enumerate() {
        if used[ei] || e.off {
            continue;
        }
        let Some(moved) = e.moved else { continue };
        if let Some(idx) = matched.iter().rposition(|m| !*m) {
            out[idx].pos = moved;
            out[idx].orig = e.orig;
            out[idx].off = false;
            matched[idx] = true;
        } else if let Some(slot) = left.iter_mut().find(|l| l.0 > 0) {
            let radius = MilitaryGen::default_radius(slot.1, slot.2);
            let site_seed = cfg.seed.wrapping_mul(41).wrapping_add(out.len() as u64 + 1);
            out.push(MilitarySite {
                size: slot.1,
                purpose: slot.2,
                pos: moved,
                orig: e.orig,
                radius,
                seed: site_seed,
                off: false,
            });
            matched.push(true);
            slot.0 -= 1;
        }
    }
    for site in &mut out {
        if let Some(ov) = find_override(&cfg.overrides, site.orig) {
            site.size = ov.settings.size;
            site.purpose = ov.settings.purpose;
            site.radius = ov.settings.radius;
            site.seed = ov.settings.seed;
        }
    }
    Ok(out)
}

pub fn keep_out_areas(w: &World, cfg: &MilitaryPlan) -> Vec<Vec<P>> {
    w.shape_layers
        .iter()
        .filter(|l| !cfg.layer.is_empty() && l.name == cfg.layer)
        .flat_map(|l| &l.shapes)
        .filter(|s| s.kind == ShapeKind::Polygon)
        .map(|s| s.points.clone())
        .collect()
}

pub fn put(
    w: &mut World,
    cfg: &mut MilitaryPlan,
    found: &[MilitarySite],
    name: impl Fn(MilitarySize, usize) -> String,
) -> Vec<u64> {
    if cfg.layer.is_empty() {
        let taken = |n: &str| w.shape_layers.iter().any(|l| l.name == n);
        cfg.layer = std::iter::once("Military bases".to_string())
            .chain((2..).map(|k| format!("Military bases {k}")))
            .find(|n| !taken(n))
            .unwrap_or_default();
    }
    let mut existing: Vec<(u64, String, P, MilitaryGen)> = w
        .generators
        .iter()
        .filter(|g| cfg.made.contains(&g.id))
        .filter_map(|g| {
            let (GenTarget::Point(p), GeneratorKind::Military(mil)) = (&g.target, &g.kind) else { return None };
            Some((g.id, g.name.clone(), *p, (**mil).clone()))
        })
        .collect();
    let active: Vec<&MilitarySite> = found.iter().filter(|s| !s.off).collect();
    let shapes: Vec<MapShape> = active
        .iter()
        .map(|s| MapShape {
            kind: ShapeKind::Polygon,
            points: s.outline(),
            attributes: Vec::new(),
            holes: Vec::new(),
            heights: Vec::new(),
            spline: None,
        })
        .collect();
    match w.shape_layers.iter_mut().find(|l| l.name == cfg.layer) {
        Some(l) => l.shapes = shapes,
        None => w.shape_layers.push(ShapeLayer {
            name: cfg.layer.clone(),
            visible: true,
            shapes,
        }),
    }
    let mut count = [0usize; 3];
    let mut new_made = Vec::with_capacity(active.len());
    for s in active {
        let slot = match s.size {
            MilitarySize::Outpost => 0,
            MilitarySize::Base => 1,
            MilitarySize::Complex => 2,
        };
        count[slot] += 1;
        let ov = find_override(&cfg.overrides, s.orig);
        let prev_idx = existing
            .iter()
            .enumerate()
            .filter_map(|(j, (_, _, ep, _))| {
                let d = (ep[0] - s.pos[0]).hypot(ep[1] - s.pos[1]).min((ep[0] - s.orig[0]).hypot(ep[1] - s.orig[1]));
                (d <= 80.0).then_some((j, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(j, _)| j);
        let matched = prev_idx.map(|j| existing.remove(j));
        let gen = if let Some(ov) = ov {
            ov.settings.clone()
        } else if let Some((_, _, _, ref prev_gen)) = matched {
            if prev_gen.style == cfg.style {
                prev_gen.clone()
            } else {
                let mut g = MilitaryGen::preset(cfg.style, s.size, s.purpose);
                g.seed = s.seed;
                g
            }
        } else {
            let mut g = MilitaryGen::preset(cfg.style, s.size, s.purpose);
            g.seed = s.seed;
            g
        };
        if let Some((old_id, old_name, _, _)) = matched {
            if let Some(inst) = w.generators.iter_mut().find(|g| g.id == old_id) {
                inst.name = ov.and_then(|o| o.name.clone()).unwrap_or(old_name);
                inst.target = GenTarget::Point(s.pos);
                inst.kind = GeneratorKind::Military(Box::new(gen));
                new_made.push(old_id);
                continue;
            }
        }
        let id = new_id();
        let label = ov.and_then(|o| o.name.clone()).unwrap_or_else(|| name(s.size, count[slot]));
        w.generators.push(GeneratorInstance::new(
            id,
            label,
            GeneratorKind::Military(Box::new(gen)),
            GenTarget::Point(s.pos),
        ));
        new_made.push(id);
    }
    let old_made = std::mem::replace(&mut cfg.made, new_made);
    w.generators.retain(|g| !old_made.contains(&g.id) || cfg.made.contains(&g.id));
    cfg.made.clone()
}
