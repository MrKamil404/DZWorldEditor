//! Places for airfields found by the planner: flat strips clear of water, settlements and roads.
//!
//! Each chosen site becomes an independent [`GeneratorKind::Airfield`] generator with a
//! [`GenTarget::Point`] target and a protective keep-out polygon on its shape layer so forests,
//! fields and caves steer clear of the runway and approach corridors.

use super::fields::Survey;
use super::{apply_edit_tracked, find_override, SiteEdit, SiteOverride};
use crate::airfield::{AirfieldGen, AirfieldKind, AirfieldSize, AirfieldStyle};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::shapes::{MapShape, ShapeKind, ShapeLayer};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

type P = [f32; 2];

fn default_one() -> u32 { 1 }
fn default_apart() -> f32 { 2500.0 }
fn default_slope() -> f32 { 4.5 }
fn default_seed() -> u64 { 1 }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Airfields {
    #[serde(default = "default_one")]
    pub military: u32,
    #[serde(default = "default_one")]
    pub civilian: u32,
    pub style: AirfieldStyle,
    #[serde(default = "default_apart")]
    pub apart: f32,
    #[serde(default = "default_slope")]
    pub max_slope: f32,
    #[serde(default = "default_seed")]
    pub seed: u64,
    /// Existing airfields stay where they are after manual moves or edits.
    pub keep: bool,
    pub layer: String,
    pub made: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<SiteEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<SiteOverride<AirfieldGen>>,
}

impl Default for Airfields {
    fn default() -> Self {
        Self {
            military: 1,
            civilian: 1,
            style: AirfieldStyle::Chernarus,
            apart: 2500.0,
            max_slope: 4.5,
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
pub struct AirfieldSite {
    pub kind: AirfieldKind,
    pub size: AirfieldSize,
    pub pos: P,
    pub orig: P,
    pub heading: f32,
    pub length: f32,
    pub width: f32,
    pub seed: u64,
    /// `+1.0` = apron on right side of heading, `-1.0` = mirrored to left side.
    pub side: f32,
    pub off: bool,
}

impl AirfieldSite {
    pub fn outline(&self, extra_end: f32, extra_side: f32) -> Vec<P> {
        let margin = extra_end.max(extra_side);
        let preset = AirfieldGen {
            kind: self.kind,
            size: self.size,
            runway_length: self.length,
            runway_width: self.width,
            seed: self.seed,
            ..AirfieldGen::preset(self.kind, AirfieldStyle::Chernarus, self.size)
        };
        let frame = crate::runway::RunwayFrame::new(self.pos, self.heading, self.side);
        preset.perimeter_polygon(&frame, margin)
    }
}

fn fits_map(land: &Survey, site: &AirfieldSite, size_m: f32, margin: f32, free: impl Fn(P) -> bool) -> bool {
    let poly = site.outline(95.0, 28.0);
    if !poly.iter().all(|&c| {
        c[0] >= margin
            && c[1] >= margin
            && c[0] <= size_m - margin
            && c[1] <= size_m - margin
            && land.height.sample(c[0], c[1]) >= land.sea + 1.0
    }) {
        return false;
    }
    // Check a full 2D grid inside the non-rectangular airfield polygon so no road crosses the apron or terminal.
    let (mut min_x, mut max_x, mut min_z, mut max_z) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
    for &p in &poly {
        min_x = min_x.min(p[0]);
        max_x = max_x.max(p[0]);
        min_z = min_z.min(p[1]);
        max_z = max_z.max(p[1]);
    }
    let step = 30.0f32;
    let mut z = min_z;
    while z <= max_z {
        let mut x = min_x;
        while x <= max_x {
            if crate::shapes::point_in_polygon(&poly, x, z) {
                if !free([x, z]) || land.height.sample(x, z) < land.sea + 1.0 {
                    return false;
                }
            }
            x += step;
        }
        z += step;
    }
    true
}

/// Finds flat sites for all requested military and civilian airfields.
pub fn sites(land: &Survey, cfg: &Airfields, job: &Job) -> Result<Vec<AirfieldSite>> {
    job.stage("Looking for flat ground for airfields");
    if cfg.military == 0 && cfg.civilian == 0 {
        return Ok(Vec::new());
    }
    let size_m = land.height.cols as f32 * land.height.cell;
    let margin = 60.0f32.min(size_m * 0.05);
    let step = (size_m / 44.0).clamp(80.0, 220.0);
    let n = (size_m / step) as usize;
    let (rside, barred) = land.keep_out.raster_with_cell(size_m, 4.0);
    let free = |p: P| {
        if p[0] < 60.0 || p[1] < 60.0 || p[0] > size_m - 60.0 || p[1] > size_m - 60.0 || !land.contains(p) {
            return false;
        }
        let i = ((p[0] / 4.0).round().max(0.0) as usize).min(rside - 1);
        let j = ((p[1] / 4.0).round().max(0.0) as usize).min(rside - 1);
        !barred[j * rside + i]
    };

    let candidates: Vec<(f32, P, f32, f32)> = (0..n * n)
        .into_par_iter()
        .filter_map(|k| {
            let mut rng = StdRng::seed_from_u64(cfg.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k as u64);
            let p = [((k % n) as f32 + rng.gen_range(0.2..0.8)) * step, ((k / n) as f32 + rng.gen_range(0.2..0.8)) * step];
            let border = 380.0f32.min(size_m * 0.16);
            if p[0] < border || p[1] < border || p[0] > size_m - border || p[1] > size_m - border {
                return None;
            }
            let h0 = land.height.sample(p[0], p[1]);
            if h0 < land.sea + 4.0 {
                return None;
            }
            // Reject spots sitting right on top of a settlement.
            if land.places.iter().any(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) < s.radius + 260.0) {
                return None;
            }
            if !free(p) {
                return None;
            }
            // Test 6 orientations (every 30°) for flatness along a 700 m corridor.
            let mut best_deg = 0.0f32;
            let mut best_slope = f32::MAX;
            for dir_k in 0..6 {
                let deg = dir_k as f32 * 30.0;
                let (s, c) = deg.to_radians().sin_cos();
                let mut ok = true;
                let mut lo = f32::MAX;
                let mut hi = f32::MIN;
                for m in -4..=4 {
                    let u = m as f32 * 85.0;
                    let q = [p[0] + u * s, p[1] + u * c];
                    let h = land.height.sample(q[0], q[1]);
                    if h < land.sea + 2.0 || !free(q) {
                        ok = false;
                        break;
                    }
                    lo = lo.min(h);
                    hi = hi.max(h);
                }
                if !ok {
                    continue;
                }
                let slope_deg = ((hi - lo) / 680.0).atan().to_degrees();
                if slope_deg < best_slope {
                    best_slope = slope_deg;
                    best_deg = deg;
                }
            }
            if best_slope > cfg.max_slope {
                return None;
            }
            let nearest_place = land.places.iter().map(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) - s.radius).fold(f32::MAX, f32::min);
            // Flatness dominates; tiny deterministic jitter breaks ties on perfectly flat maps.
            let score = -best_slope * 10.0 + (nearest_place.min(1800.0) / 1800.0) * 1.5 + rng.gen::<f32>() * 0.5;
            Some((score, p, best_deg, nearest_place))
        })
        .collect();

    job.check()?;
    let mut mil_left = cfg.military;
    let mut civ_left = cfg.civilian;
    let mut out: Vec<AirfieldSite> = Vec::new();

    // Pick military airfields first (prefer inland / further from towns).
    let mut mil_cands = candidates.clone();
    mil_cands.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (_, p, heading, _) in &mil_cands {
        if mil_left == 0 {
            break;
        }
        if out.iter().any(|o| (o.pos[0] - p[0]).hypot(o.pos[1] - p[1]) < cfg.apart) {
            continue;
        }
        let size = if size_m >= 6000.0 { AirfieldSize::Major } else { AirfieldSize::Base };
        let preset = AirfieldGen::preset(AirfieldKind::Military, cfg.style, size);
        let site_seed = cfg.seed.wrapping_mul(31).wrapping_add(out.len() as u64 + 1);
        let side = AirfieldGen { seed: site_seed, ..preset.clone() }.apron_side_sign();
        let site = AirfieldSite { kind: AirfieldKind::Military, size, pos: *p, orig: *p, heading: *heading, length: preset.runway_length, width: preset.runway_width, seed: site_seed, side, off: false };
        if !fits_map(land, &site, size_m, margin, free) {
            continue;
        }
        out.push(site);
        mil_left -= 1;
    }

    // Pick civilian airfields (prefer closer to settlements).
    let mut civ_cands = candidates;
    civ_cands.sort_by(|a, b| {
        let sa = a.0 - (a.3.min(2000.0) / 2000.0) * 3.0;
        let sb = b.0 - (b.3.min(2000.0) / 2000.0) * 3.0;
        sb.total_cmp(&sa)
    });
    for (_, p, heading, _) in &civ_cands {
        if civ_left == 0 {
            break;
        }
        if out.iter().any(|o| (o.pos[0] - p[0]).hypot(o.pos[1] - p[1]) < cfg.apart) {
            continue;
        }
        let size = AirfieldSize::Regional;
        let preset = AirfieldGen::preset(AirfieldKind::Civilian, cfg.style, size);
        let site_seed = cfg.seed.wrapping_mul(31).wrapping_add(out.len() as u64 + 1);
        let side = AirfieldGen { seed: site_seed, ..preset.clone() }.apron_side_sign();
        let site = AirfieldSite { kind: AirfieldKind::Civilian, size, pos: *p, orig: *p, heading: *heading, length: preset.runway_length, width: preset.runway_width, seed: site_seed, side, off: false };
        if !fits_map(land, &site, size_m, margin, free) {
            continue;
        }
        out.push(site);
        civ_left -= 1;
    }

    let mut used = vec![false; cfg.edits.len()];
    let mut matched = vec![false; out.len()];
    for (i, site) in out.iter_mut().enumerate() {
        let (pos, off, hit) = apply_edit_tracked(&cfg.edits, &mut used, site.orig);
        site.pos = pos;
        site.off = off;
        matched[i] = hit;
    }
    let best_heading = |p: P| -> f32 {
        let mut best_deg = 0.0f32;
        let mut best_range = f32::MAX;
        for dir_k in 0..6 {
            let deg = dir_k as f32 * 30.0;
            let (s, c) = deg.to_radians().sin_cos();
            let mut lo = f32::MAX;
            let mut hi = f32::MIN;
            for m in -4..=4 {
                let u = m as f32 * 85.0;
                let h = land.height.sample(p[0] + u * s, p[1] + u * c);
                lo = lo.min(h);
                hi = hi.max(h);
            }
            if hi - lo < best_range {
                best_range = hi - lo;
                best_deg = deg;
            }
        }
        best_deg
    };
    let max_sites = (cfg.military + cfg.civilian) as usize;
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
        } else if out.len() < max_sites {
            let mil_count = out.iter().filter(|s| s.kind == AirfieldKind::Military).count() as u32;
            let kind = if mil_count < cfg.military { AirfieldKind::Military } else { AirfieldKind::Civilian };
            let size = if kind == AirfieldKind::Military {
                if size_m >= 6000.0 { AirfieldSize::Major } else { AirfieldSize::Base }
            } else {
                AirfieldSize::Regional
            };
            let preset = AirfieldGen::preset(kind, cfg.style, size);
            let site_seed = cfg.seed.wrapping_mul(31).wrapping_add(out.len() as u64 + 1);
            let side = AirfieldGen { seed: site_seed, ..preset.clone() }.apron_side_sign();
            out.push(AirfieldSite { kind, size, pos: moved, orig: e.orig, heading, length: preset.runway_length, width: preset.runway_width, seed: site_seed, side, off: false });
            matched.push(true);
        }
    }
    for site in &mut out {
        if let Some(ov) = find_override(&cfg.overrides, site.orig) {
            site.kind = ov.settings.kind;
            site.size = ov.settings.size;
            site.length = ov.settings.runway_length;
            site.width = ov.settings.runway_width;
            site.seed = ov.settings.seed;
            site.side = ov.settings.apron_side_sign();
            if let Some(h) = ov.settings.heading {
                site.heading = h;
            }
        }
    }
    Ok(out)
}

/// Protective polygons kept clear by fields, caves and biomes.
pub fn keep_out_areas(w: &World, cfg: &Airfields) -> Vec<Vec<P>> {
    w.shape_layers
        .iter()
        .filter(|l| !cfg.layer.is_empty() && l.name == cfg.layer)
        .flat_map(|l| &l.shapes)
        .filter(|s| s.kind == ShapeKind::Polygon)
        .map(|s| s.points.clone())
        .collect()
}

/// Writes airfield keep-out polygons and creates or updates one generator instance per site,
/// preserving custom per-site settings and existing generator edits.
pub fn put(w: &mut World, cfg: &mut Airfields, found: &[AirfieldSite], name: impl Fn(AirfieldKind, usize) -> String) -> Vec<u64> {
    if cfg.layer.is_empty() {
        let taken = |n: &str| w.shape_layers.iter().any(|l| l.name == n);
        cfg.layer = std::iter::once("Airfields".to_string()).chain((2..).map(|k| format!("Airfields {k}"))).find(|n| !taken(n)).unwrap_or_default();
    }
    let mut existing: Vec<(u64, String, P, AirfieldGen)> = w
        .generators
        .iter()
        .filter(|g| cfg.made.contains(&g.id))
        .filter_map(|g| {
            let (GenTarget::Point(p), GeneratorKind::Airfield(af)) = (&g.target, &g.kind) else { return None };
            Some((g.id, g.name.clone(), *p, (**af).clone()))
        })
        .collect();
    let active: Vec<&AirfieldSite> = found.iter().filter(|s| !s.off).collect();
    let shapes: Vec<MapShape> = active
        .iter()
        .map(|s| MapShape { kind: ShapeKind::Polygon, points: s.outline(95.0, 28.0), attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None })
        .collect();
    match w.shape_layers.iter_mut().find(|l| l.name == cfg.layer) {
        Some(l) => l.shapes = shapes,
        None => w.shape_layers.push(ShapeLayer { name: cfg.layer.clone(), visible: true, shapes }),
    }
    let mut count = [0usize; 2];
    let mut new_made = Vec::with_capacity(active.len());
    for s in active {
        let slot = usize::from(s.kind == AirfieldKind::Military);
        count[slot] += 1;
        let ov = find_override(&cfg.overrides, s.orig);
        let prev_idx = existing
            .iter()
            .enumerate()
            .filter_map(|(i, (_, _, ep, _))| {
                let d = (ep[0] - s.pos[0]).hypot(ep[1] - s.pos[1]).min((ep[0] - s.orig[0]).hypot(ep[1] - s.orig[1]));
                (d <= 80.0).then_some((i, d))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let matched = prev_idx.map(|i| existing.remove(i));
        let mut gen = if let Some(ov) = ov {
            let mut g = ov.settings.clone();
            g.heading = g.heading.or(Some(s.heading));
            g
        } else if let Some((_, _, _, ref prev_gen)) = matched {
            if prev_gen.style == cfg.style {
                prev_gen.clone()
            } else {
                let mut g = AirfieldGen::preset(s.kind, cfg.style, s.size);
                g.seed = s.seed;
                g.heading = Some(s.heading);
                g
            }
        } else {
            let mut g = AirfieldGen::preset(s.kind, cfg.style, s.size);
            g.seed = s.seed;
            g.heading = Some(s.heading);
            g
        };
        gen.heading = gen.heading.or(Some(s.heading));
        if let Some((old_id, old_name, _, _)) = matched {
            if let Some(inst) = w.generators.iter_mut().find(|g| g.id == old_id) {
                inst.name = ov.and_then(|o| o.name.clone()).unwrap_or(old_name);
                inst.target = GenTarget::Point(s.pos);
                inst.kind = GeneratorKind::Airfield(Box::new(gen));
                new_made.push(old_id);
                continue;
            }
        }
        let id = new_id();
        let label = ov.and_then(|o| o.name.clone()).unwrap_or_else(|| name(s.kind, count[slot]));
        w.generators.push(GeneratorInstance::new(id, label, GeneratorKind::Airfield(Box::new(gen)), GenTarget::Point(s.pos)));
        new_made.push(id);
    }
    let old_made = std::mem::replace(&mut cfg.made, new_made);
    w.generators.retain(|g| !old_made.contains(&g.id) || cfg.made.contains(&g.id));
    cfg.made.clone()
}
