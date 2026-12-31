//! Places for caves and mine adits: foots of hillsides a passage can be driven into.
//!
//! The passage itself is made by the Underground generator along a line that begins at the mouth
//! and goes into the hill. That generator opens a cutting up to where the hill covers the roof,
//! so the ground has to be level before the mouth, about even across it, and rise fast behind
//! it; from there on the hill has to stay higher than the roof all along the line.
use super::fields::Survey;
use super::{apply_edit_tracked, find_override, SiteEdit, SiteOverride};
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::shapes::{MapShape, ShapeKind, ShapeLayer};
use crate::underground::{UndergroundGen, UndergroundStyle};
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

type P = [f32; 2];

/// How many caves and adits there are, and where.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Digs {
    pub caves: u32,
    pub mines: u32,
    /// Metres they go into the hill, from and to.
    pub length: [f32; 2],
    /// Metres between two of them.
    pub apart: f32,
    pub seed: u64,
    /// Those there are stay where they are, as someone has changed them.
    pub keep: bool,
    /// The shape layer of their lines; empty before there is one.
    pub layer: String,
    /// The generators that make them, one each.
    pub made: Vec<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edits: Vec<SiteEdit>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<SiteOverride<UndergroundGen>>,
}

impl Default for Digs {
    fn default() -> Self {
        Self { caves: 3, mines: 2, length: [50.0, 110.0], apart: 500.0, seed: 1, keep: false, layer: String::new(), made: Vec::new(), edits: Vec::new(), overrides: Vec::new() }
    }
}

/// A line into a hill.
#[derive(Clone, Debug, PartialEq)]
pub struct Dig {
    pub mine: bool,
    /// The first point is the mouth.
    pub line: Vec<P>,
    pub orig: P,
    pub off: bool,
}

/// Rock left over the roof, m.
const COVER: f32 = 2.5;
/// Metres behind the mouth within which the hill has to cover the roof.
const MOUTH: f32 = 16.0;
/// Minimum distance kept from the map borders, m.
pub const MAP_MARGIN: f32 = 60.0;
/// Minimum clearance kept between non-adjacent passage segments, m.
pub const TUNNEL_CLEAR: f32 = 22.0;

fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn cross(a: P, b: P) -> f32 {
    a[0] * b[1] - a[1] * b[0]
}

fn dist_sq(a: P, b: P) -> f32 {
    let dx = a[0] - b[0];
    let dz = a[1] - b[1];
    dx * dx + dz * dz
}

fn point_seg_dist_sq(p: P, a: P, b: P) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let l2 = dot(ab, ab);
    if l2 <= 1e-6 {
        return dist_sq(p, a);
    }
    let t = (dot([p[0] - a[0], p[1] - a[1]], ab) / l2).clamp(0.0, 1.0);
    let q = [a[0] + ab[0] * t, a[1] + ab[1] * t];
    dist_sq(p, q)
}

/// Shortest 2D distance between segments `a-b` and `c-d` (0 if they cross or overlap).
pub(crate) fn seg_seg_dist(a: P, b: P, c: P, d: P) -> f32 {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let cd = [d[0] - c[0], d[1] - c[1]];
    let ac = [c[0] - a[0], c[1] - a[1]];
    let ad = [d[0] - a[0], d[1] - a[1]];
    let ca = [-ac[0], -ac[1]];
    let cb = [b[0] - c[0], b[1] - c[1]];
    let o1 = cross(ab, ac);
    let o2 = cross(ab, ad);
    let o3 = cross(cd, ca);
    let o4 = cross(cd, cb);
    if (o1 > 0.0) != (o2 > 0.0) && (o3 > 0.0) != (o4 > 0.0) {
        return 0.0;
    }
    point_seg_dist_sq(a, c, d)
        .min(point_seg_dist_sq(b, c, d))
        .min(point_seg_dist_sq(c, a, b))
        .min(point_seg_dist_sq(d, a, b))
        .sqrt()
}

fn segments_clear(a: P, b: P, existing: &[Dig], min_clear: f32) -> bool {
    for dig in existing {
        for seg in dig.line.windows(2) {
            if seg_seg_dist(a, b, seg[0], seg[1]) < min_clear {
                return false;
            }
        }
    }
    true
}

fn self_clear(line: &[P], next: P, min_clear: f32) -> bool {
    let Some(&last) = line.last() else { return true };
    // Skip the two segments right behind `last` so sharp bends do not block themselves.
    let end = line.len().saturating_sub(2);
    for seg in line[..end].windows(2) {
        if seg_seg_dist(last, next, seg[0], seg[1]) < min_clear {
            return false;
        }
    }
    true
}

/// Finds places for all of `d`; fewer where the land has not enough of them.
pub fn sites(land: &Survey, d: &Digs, job: &Job) -> Result<Vec<Dig>> {
    job.stage("Looking for hillsides to dig into");
    let size = land.height.cols as f32 * land.height.cell;
    let (side, barred) = land.keep_out.raster(size);
    let in_bounds = |p: P| p.iter().all(|v| *v >= MAP_MARGIN && *v <= size - MAP_MARGIN);
    let free = |p: P| {
        let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
        in_bounds(p) && land.contains(p) && !barred[at(p[1]) * side + at(p[0])]
    };
    let h = |p: P| land.height.sample(p[0], p[1]);
    let on = |p: P, d: P, by: f32| [p[0] + d[0] * by, p[1] + d[1] * by];
    let n = (size / STEP) as usize;
    // The cave is the higher one, so what it fits into an adit does too.
    let roof = UndergroundGen::cave().height;
    let mouths: Vec<(f32, P, P)> = (0..n * n).into_par_iter().filter_map(|k| {
        let mut rng = StdRng::seed_from_u64(d.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k as u64);
        let p = [((k % n) as f32 + rng.gen::<f32>()) * STEP, ((k / n) as f32 + rng.gen::<f32>()) * STEP];
        let (at, normal) = (h(p), land.height.normal(p[0], p[1]));
        let l = normal[0].hypot(normal[2]);
        if at < land.sea + 6.0 || l < 0.12 {
            return None;
        }
        // Up the hill.
        let into = [-normal[0] / l, -normal[2] / l];
        let across = [into[1], -into[0]];
        let level = [6.0f32, 12.0].iter().all(|b| (-5.0..1.0).contains(&(h(on(p, into, -b)) - at)));
        let even = [-5.0f32, 5.0].iter().all(|b| (h(on(p, across, *b)) - at).abs() < 1.8);
        let covered = h(on(p, into, MOUTH)) - at >= roof + COVER;
        if !(level && even && covered && free(p) && free(on(p, into, -10.0))) {
            return None;
        }
        // Not right in a place, where it would come up under the houses.
        if land.places.iter().any(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) < s.radius) {
            return None;
        }
        let road = land.keep_out.roads.iter().flatten().map(|q| (q[0] - p[0]).hypot(q[1] - p[1])).fold(f32::MAX, f32::min);
        Some((rng.gen::<f32>() + if road < 350.0 { 0.5 } else { 0.0 }, p, into))
    }).collect();
    job.check()?;
    let mut mouths = mouths;
    mouths.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1[0].total_cmp(&b.1[0])));
    let mut out: Vec<Dig> = Vec::new();
    let mut used = vec![false; d.edits.len()];
    let mut matched: Vec<bool> = Vec::new();
    let shift_line = |line: &mut [P], target: P| {
        let mut dx = target[0] - line[0][0];
        let mut dz = target[1] - line[0][1];
        if dx != 0.0 || dz != 0.0 {
            let (mut min_x, mut max_x, mut min_z, mut max_z) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            for pt in line.iter() {
                min_x = min_x.min(pt[0]);
                max_x = max_x.max(pt[0]);
                min_z = min_z.min(pt[1]);
                max_z = max_z.max(pt[1]);
            }
            let lo = MAP_MARGIN;
            let hi = (size - MAP_MARGIN).max(lo);
            dx = dx.clamp(lo - min_x, hi - max_x);
            dz = dz.clamp(lo - min_z, hi - max_z);
            for pt in line.iter_mut() {
                pt[0] += dx;
                pt[1] += dz;
            }
        }
    };
    let (mut caves, mut mines) = (d.caves, d.mines);
    let mut rng = StdRng::seed_from_u64(d.seed ^ 0xd165);
    for (_, p, into) in mouths {
        if caves + mines == 0 {
            break;
        }
        if out.iter().any(|o| (o.line[0][0] - p[0]).hypot(o.line[0][1] - p[1]) < d.apart) {
            continue;
        }
        let mouth_end = on(p, into, MOUTH);
        if !free(mouth_end) || !segments_clear(p, mouth_end, &out, TUNNEL_CLEAR) {
            continue;
        }
        let mine = caves == 0 || mines > 0 && out.last().is_some_and(|o| !o.mine);
        let g = if mine { UndergroundGen::mine() } else { UndergroundGen::cave() };
        let (from, to) = (d.length[0].min(d.length[1]).max(25.0), d.length[1].max(d.length[0]).max(25.0));
        let want = rng.gen_range(from..=to);
        // An adit runs nearly straight, a cave winds.
        let turn = if mine { 9.0f32 } else { 32.0 };
        let turn_rad = turn.to_radians();
        let line = (0..12).filter_map(|_| {
            let (mut line, mut way, mut long) = (vec![p, mouth_end], into[0].atan2(into[1]), MOUTH);
            let floor = |s: f32| h(p) + g.grade / 100.0 * s;
            while long < want {
                let step = (want - long).clamp(10.0, 18.0);
                let jitter = rng.gen_range(-turn..=turn).to_radians();
                let last = line[line.len() - 1];
                let near_edge = last[0] < 180.0 || last[0] > size - 180.0 || last[1] < 180.0 || last[1] > size - 180.0;
                let mut bias = 0.0f32;
                if near_edge {
                    let to_center = (size * 0.5 - last[0]).atan2(size * 0.5 - last[1]);
                    let diff = (to_center - way + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
                    bias = diff.clamp(-0.35, 0.35);
                }
                let candidates = [
                    jitter + bias,
                    jitter + bias + turn_rad * 0.6,
                    jitter + bias - turn_rad * 0.6,
                    jitter + bias + turn_rad * 1.4,
                    jitter + bias - turn_rad * 1.4,
                    turn_rad * 2.2,
                    -turn_rad * 2.2,
                ];
                let chosen = candidates.into_iter().find_map(|delta| {
                    let cand = way + delta;
                    let next = on(last, [cand.sin(), cand.cos()], step);
                    let fits = [0.5f32, 1.0].iter().all(|t| {
                        let q = [last[0] + (next[0] - last[0]) * t, last[1] + (next[1] - last[1]) * t];
                        free(q) && h(q) >= floor(long + step * t) + g.height + COVER
                    });
                    (fits && self_clear(&line, next, TUNNEL_CLEAR) && segments_clear(last, next, &out, TUNNEL_CLEAR))
                        .then_some((cand, next))
                });
                let Some((next_way, next)) = chosen else {
                    break;
                };
                way = next_way;
                line.push(next);
                long += step;
            }
            (long >= from).then_some((long, line))
        }).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, mut line)) = line {
            let orig = line[0];
            let (moved, off, hit) = apply_edit_tracked(&d.edits, &mut used, orig);
            shift_line(&mut line, moved);
            out.push(Dig { mine, line, orig, off });
            matched.push(hit);
            *(if mine { &mut mines } else { &mut caves }) -= 1;
        }
    }
    for (ei, e) in d.edits.iter().enumerate() {
        if used[ei] || e.off {
            continue;
        }
        let Some(moved) = e.moved else { continue };
        if let Some(idx) = matched.iter().rposition(|m| !*m) {
            shift_line(&mut out[idx].line, moved);
            out[idx].orig = e.orig;
            out[idx].off = false;
            matched[idx] = true;
        }
    }
    for dig in &mut out {
        if let Some(ov) = find_override(&d.overrides, dig.orig) {
            dig.mine = ov.settings.style == UndergroundStyle::Mine;
        }
    }
    Ok(out)
}

/// Metres between the spots looked at.
const STEP: f32 = 12.0;

/// The ground before the mouths there are, which is no land for fields. New places are looked
/// for without it, so that the same settings find the same ones again.
pub fn mouths(w: &World, d: &Digs) -> Vec<Vec<P>> {
    w.shape_layers.iter().filter(|l| !d.layer.is_empty() && l.name == d.layer).flat_map(|l| &l.shapes).filter(|s| s.kind == ShapeKind::Polygon).map(|s| s.points.clone()).collect()
}

/// Puts the lines on their layer and a generator on each, instead of those of `d` before. The
/// ground before the mouths is marked for the forests to keep off. Gives the new generators.
pub fn put(w: &mut World, d: &mut Digs, digs: &[Dig], name: impl Fn(bool, usize) -> String) -> Vec<u64> {
    if d.layer.is_empty() {
        let taken = |n: &str| w.shape_layers.iter().any(|l| l.name == n);
        d.layer = std::iter::once("Caves and adits".to_string()).chain((2..).map(|k| format!("Caves and adits {k}"))).find(|n| !taken(n)).unwrap_or_default();
    }
    let mut existing: Vec<(u64, String, P, UndergroundGen)> = w
        .generators
        .iter()
        .filter(|g| d.made.contains(&g.id))
        .filter_map(|g| {
            let (GenTarget::Shape { layer, index }, GeneratorKind::Underground(ug)) = (&g.target, &g.kind) else { return None };
            let p = w
                .shape_layers
                .iter()
                .find(|l| l.name == *layer)
                .and_then(|l| l.shapes.get(*index))
                .and_then(|s| s.points.first().copied())?;
            Some((g.id, g.name.clone(), p, ug.clone()))
        })
        .collect();
    let active: Vec<&Dig> = digs.iter().filter(|d| !d.off).collect();
    let shape = |kind, points| MapShape { kind, points, attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None };
    let mut shapes: Vec<MapShape> = active.iter().map(|d| shape(ShapeKind::Polyline, d.line.clone())).collect();
    shapes.extend(active.iter().map(|d| {
        let (a, b) = (d.line[0], d.line[1]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.01);
        let into = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let at = |along: f32, across: f32| [a[0] + into[0] * along + into[1] * across, a[1] + into[1] * along - into[0] * across];
        shape(ShapeKind::Polygon, vec![at(-14.0, -7.0), at(-14.0, 7.0), at(MOUTH, 6.0), at(MOUTH, -6.0)])
    }));
    match w.shape_layers.iter_mut().find(|l| l.name == d.layer) {
        Some(l) => l.shapes = shapes,
        None => w.shape_layers.push(ShapeLayer { name: d.layer.clone(), visible: true, shapes }),
    }
    let mut count = [0usize; 2];
    let mut new_made = Vec::with_capacity(active.len());
    for (index, dig) in active.iter().enumerate() {
        count[dig.mine as usize] += 1;
        let ov = find_override(&d.overrides, dig.orig);
        let mouth = dig.line[0];
        let prev_idx = existing
            .iter()
            .enumerate()
            .filter_map(|(j, (_, _, ep, _))| {
                let dist = (ep[0] - mouth[0]).hypot(ep[1] - mouth[1]).min((ep[0] - dig.orig[0]).hypot(ep[1] - dig.orig[1]));
                (dist <= 80.0).then_some((j, dist))
            })
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(j, _)| j);
        let matched = prev_idx.map(|j| existing.remove(j));
        let gen = if let Some(ov) = ov {
            ov.settings.clone()
        } else if let Some((_, _, _, ref prev_gen)) = matched {
            prev_gen.clone()
        } else {
            let seed = (d.seed as u32).wrapping_mul(31).wrapping_add(index as u32 + 1);
            UndergroundGen { seed, ..if dig.mine { UndergroundGen::mine() } else { UndergroundGen::cave() } }
        };
        let target = GenTarget::Shape { layer: d.layer.clone(), index };
        if let Some((old_id, old_name, _, _)) = matched {
            if let Some(inst) = w.generators.iter_mut().find(|g| g.id == old_id) {
                inst.name = ov.and_then(|o| o.name.clone()).unwrap_or(old_name);
                inst.target = target;
                inst.kind = GeneratorKind::Underground(gen);
                new_made.push(old_id);
                continue;
            }
        }
        let id = new_id();
        let label = ov.and_then(|o| o.name.clone()).unwrap_or_else(|| name(dig.mine, count[dig.mine as usize]));
        w.generators.push(GeneratorInstance::new(id, label, GeneratorKind::Underground(gen), target));
        new_made.push(id);
    }
    let old_made = std::mem::replace(&mut d.made, new_made);
    w.generators.retain(|g| !old_made.contains(&g.id) || d.made.contains(&g.id));
    d.made.clone()
}
