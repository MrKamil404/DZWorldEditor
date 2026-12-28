//! Places for caves and mine adits: foots of hillsides a passage can be driven into.
//!
//! The passage itself is made by the Underground generator along a line that begins at the mouth
//! and goes into the hill. That generator opens a cutting up to where the hill covers the roof,
//! so the ground has to be level before the mouth, about even across it, and rise fast behind
//! it; from there on the hill has to stay higher than the roof all along the line.
use super::fields::Survey;
use crate::library::{new_id, GenTarget, GeneratorInstance, GeneratorKind};
use crate::shapes::{MapShape, ShapeKind, ShapeLayer};
use crate::underground::UndergroundGen;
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
}

impl Default for Digs {
    fn default() -> Self {
        Self { caves: 3, mines: 2, length: [50.0, 110.0], apart: 500.0, seed: 1, keep: false, layer: String::new(), made: Vec::new() }
    }
}

/// A line into a hill.
#[derive(Clone, Debug, PartialEq)]
pub struct Dig {
    pub mine: bool,
    /// The first point is the mouth.
    pub line: Vec<P>,
}

/// Rock left over the roof, m.
const COVER: f32 = 2.5;
/// Metres behind the mouth within which the hill has to cover the roof.
const MOUTH: f32 = 16.0;

/// Finds places for all of `d`; fewer where the land has not enough of them.
pub fn sites(land: &Survey, d: &Digs, job: &Job) -> Result<Vec<Dig>> {
    job.stage("Looking for hillsides to dig into");
    let size = land.height.cols as f32 * land.height.cell;
    let (side, barred) = land.keep_out.raster(size);
    let free = |p: P| {
        let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
        p.iter().all(|v| *v > 40.0 && *v < size - 40.0) && !barred[at(p[1]) * side + at(p[0])]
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
    let (mut caves, mut mines) = (d.caves, d.mines);
    let mut rng = StdRng::seed_from_u64(d.seed ^ 0xd165);
    for (_, p, into) in mouths {
        if caves + mines == 0 {
            break;
        }
        if out.iter().any(|o| (o.line[0][0] - p[0]).hypot(o.line[0][1] - p[1]) < d.apart) {
            continue;
        }
        let mine = caves == 0 || mines > 0 && out.last().is_some_and(|o| !o.mine);
        let g = if mine { UndergroundGen::mine() } else { UndergroundGen::cave() };
        let (from, to) = (d.length[0].min(d.length[1]).max(25.0), d.length[1].max(d.length[0]).max(25.0));
        let want = rng.gen_range(from..=to);
        // An adit runs nearly straight, a cave winds.
        let turn = if mine { 9.0f32 } else { 32.0 };
        let line = (0..12).filter_map(|_| {
            let (mut line, mut way, mut long) = (vec![p, on(p, into, MOUTH)], into[0].atan2(into[1]), MOUTH);
            while long < want {
                let step = (want - long).clamp(8.0, 14.0);
                way += rng.gen_range(-turn..=turn).to_radians();
                let last = line[line.len() - 1];
                let next = on(last, [way.sin(), way.cos()], step);
                let floor = |s: f32| h(p) + g.grade / 100.0 * s;
                let fits = [0.5f32, 1.0].iter().all(|t| { let q = [last[0] + (next[0] - last[0]) * t, last[1] + (next[1] - last[1]) * t]; free(q) && h(q) >= floor(long + step * t) + g.height + COVER });
                if !fits {
                    break;
                }
                line.push(next);
                long += step;
            }
            (long >= from).then_some((long, line))
        }).max_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, line)) = line {
            out.push(Dig { mine, line });
            *(if mine { &mut mines } else { &mut caves }) -= 1;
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
    w.generators.retain(|g| !d.made.contains(&g.id));
    let shape = |kind, points| MapShape { kind, points, attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None };
    let mut shapes: Vec<MapShape> = digs.iter().map(|d| shape(ShapeKind::Polyline, d.line.clone())).collect();
    shapes.extend(digs.iter().map(|d| {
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
    d.made = digs.iter().enumerate().map(|(index, dig)| {
        count[dig.mine as usize] += 1;
        let seed = (d.seed as u32).wrapping_mul(31).wrapping_add(index as u32 + 1);
        let g = UndergroundGen { seed, ..if dig.mine { UndergroundGen::mine() } else { UndergroundGen::cave() } };
        let id = new_id();
        w.generators.push(GeneratorInstance::new(id, name(dig.mine, count[dig.mine as usize]), GeneratorKind::Underground(g), GenTarget::Shape { layer: d.layer.clone(), index }));
        id
    }).collect();
    d.made.clone()
}
