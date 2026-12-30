//! The way of each road of the network across the land, searched within its grade and curves.
//!
//! Roads that go on into one another through a place are searched as one, so they pass it
//! without a bend. A road that ends on another one waits until that is laid, then meets it at
//! about a right angle. All that wait for nothing are searched at once.
//!
//! Motorways come first, since the exact way of one says where the ways over it stand: these are
//! put where the motorway lies on the ground nearest to where they were thought to be, and laid
//! at once. The roads to them then only have to get to their feet, and keep off the motorway.
use super::corridor::{beside as across, diamond, FOOT, SLIP};
use super::{Crossing, End, Plan, RoadClass, RoadKind, RoadsGen, Survey};
use crate::gen::{self, RouteRequest};
use crate::model_info::ModelDb;
use crate::owned::LaidRoad;
use crate::road_net::{bed::RoadGrade, motorway, route::{self, NewRoad, Path}, viaduct::{self, Over, Under}, RoadNet, RoadStyle};
use crate::world::{RoadGrading, World};
use crate::Job;
use anyhow::{bail, Result};
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use dayz_road_tool::routing;
use rayon::prelude::*;
use std::collections::HashMap;

/// Metres a road goes straight where it leaves another one.
const LEAD: f32 = 36.0;
/// Metres between two junctions on a road.
const APART: f32 = 45.0;

type Point = [f32; 2];

fn dist(a: Point, b: Point) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// A generated road of the network, to be laid with [`RoadNet::lay_road`].
#[derive(Clone, Debug)]
pub struct NetRoad {
    pub class: RoadClass,
    pub path: Path,
    /// How the ground under it is shaped.
    pub grade: Option<RoadGrade>,
    pub family: String,
    /// The path is the middle of a motorway.
    pub motorway: Option<motorway::Make>,
}

impl NetRoad {
    /// Lays the road in a network.
    pub fn lay(&self, net: &mut RoadNet, g: &RoadsGen) {
        let road = NewRoad { family: &self.family, bridge: g.bridge.clone(), tunnel: g.tunnel.clone(), grade: self.grade, motorway: None, rail: None };
        match &self.motorway {
            Some(make) => net.lay_motorway(&HashMap::new(), self.path.clone(), &road, make),
            None => net.lay_road(&HashMap::new(), self.path.clone(), &road),
        };
    }
}

/// The finished roads.
#[derive(Default)]
pub struct Made {
    /// The generated ones, in the order they are laid.
    pub net: Vec<NetRoad>,
    /// The generated roads of the map without the network and with it.
    pub nets: (RoadNet, RoadNet),
    /// Those of game parts, and the paths of the models their objects count in.
    pub game: Vec<LaidRoad>,
    pub models: Vec<String>,
    /// The middles of the roads no way was found for, and why.
    pub missing: Vec<(Point, String)>,
    /// Metres laid of each class.
    pub metres: [f32; 4],
    /// Roads that go over motorways.
    pub overs: Vec<Over>,
}

/// The road type of slip roads.
const SLIPS: &str = "asf3";

/// How the ground under the roads of a kind is shaped, for one found with climbs up to
/// `steepest` percent.
fn grade(kind: &RoadKind, steepest: f64) -> Option<RoadGrade> {
    let width = RoadStyle::builtin(&kind.family).width;
    (kind.earthworks > 0.0).then(|| RoadGrade { width: (width + 1.0).max(super::store::LEVEL), falloff: 10.0, grading: RoadGrading { max_grade: steepest as f32, smooth: 36.0, max_bank: 25.0, ..Default::default() }, off: false })
}

fn settings(kind: &RoadKind, class: RoadClass) -> RoutingSettings {
    let fast = class == RoadClass::Motorway;
    let base = if fast { motorway::routing() } else { RoutingSettings::default() };
    RoutingSettings {
        max_grade: kind.max_grade.max(1.0) as f64,
        min_radius: kind.min_radius.max(5.0) as f64,
        max_cut: kind.earthworks.max(0.0) as f64,
        max_fill: kind.earthworks.max(0.0) as f64,
        bridge_max: kind.bridge.max(0.0) as f64,
        bridge_height: if kind.bridge <= 0.0 { 0.0 } else if fast { 40.0 } else { 20.0 },
        bridge_over_forbidden: true,
        tunnel_max: kind.tunnel.max(0.0) as f64,
        ..base
    }
}

/// The middle of a motorway that is laid, and where it runs on bridges or in tunnels.
struct Fast {
    line: Vec<Point>,
    off_ground: Vec<(f32, f32)>,
    /// Metres along it where roads go over it.
    over: Vec<f32>,
}

/// Where the crossing `c` comes to stand: its middle on the motorway, the way to the left, and
/// which of `fast` it goes over.
fn place(c: &Crossing, interchange: bool, stops: &[Point], s: &Survey, fast: &[Fast], free: &dyn Fn(Point) -> bool) -> Option<(Point, Point, usize, f32)> {
    let (n, (_, want)) = fast.iter().enumerate().filter_map(|(n, f)| Some((n, gen::nearest_along(&f.line, c.at)?))).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0)).filter(|f| f.1 .0 < 700.0)?;
    let f = &fast[n];
    let long: f32 = f.line.windows(2).map(|p| dist(p[0], p[1])).sum();
    let room = if interchange { SLIP + 20.0 } else { 70.0 };
    // Slip roads need the motorway to run about straight; a bridge only that it does not turn there.
    let straight = |t: f32, by: f32| dist(gen::point_along(&f.line, t - by), gen::point_along(&f.line, t + by)) > by * 2.0 * 0.94;
    let at = (-36..=36).map(|k| want + k as f32 * 40.0).filter(|t| *t > room && *t < long - room && !f.off_ground.iter().any(|o| *t > o.0 - room && *t < o.1 + room) && f.over.iter().all(|o| (o - t).abs() > room + 120.0) && straight(*t, if interchange { SLIP } else { 60.0 })).filter_map(|t| {
        let (p, left) = across(&f.line, t);
        let feet = [FOOT, -FOOT].map(|d| [p[0] + left[0] * d, p[1] + left[1] * d]);
        // In a tight bend it could come back to the motorway.
        if !feet.iter().all(|q| free(*q) && fast.iter().all(|f| gen::nearest_along(&f.line, *q).is_none_or(|n| n.0 > FOOT * 0.85))) {
            return None;
        }
        let high = |q: Point| s.height.sample(q[0], q[1]);
        let mut rough: f32 = feet.iter().map(|q| (high(*q) - high(p)).abs()).sum();
        if interchange {
            // Slip roads run beside the motorway: it may not lie in a deep cutting there, nor
            // along a steep side.
            let (a, b) = (high(gen::point_along(&f.line, t - SLIP)), high(gen::point_along(&f.line, t + SLIP)));
            let off = |k: i32| {
                let u = k as f32 / 6.0;
                let (p, left) = across(&f.line, t + SLIP * u);
                let level = a + (b - a) * (u + 1.0) * 0.5;
                [-40.0, 0.0, 40.0].iter().map(|d| (high([p[0] + left[0] * d, p[1] + left[1] * d]) - level).abs()).fold(0.0, f32::max)
            };
            rough += (-6..=6).map(off).fold(0.0, f32::max) * 2.5;
        }
        // Roads were laid out to where it was thought to be.
        let moved = feet.iter().zip(c.feet).map(|(q, n)| dist(*q, stops[n])).sum::<f32>().min(feet.iter().zip([c.feet[1], c.feet[0]]).map(|(q, n)| dist(*q, stops[n])).sum());
        Some((rough + moved / 60.0, t))
    }).min_by(|a, b| a.0.total_cmp(&b.0))?.1;
    let (p, left) = across(&f.line, at);
    Some((p, left, n, at))
}

/// Ground other roads keep off: lines with how far from them, and areas.
#[derive(Default)]
struct Shut {
    lines: Vec<(Vec<[f64; 2]>, f64)>,
    areas: Vec<Vec<[f64; 2]>>,
}

fn wide(p: &Point) -> [f64; 2] {
    [p[0] as f64, p[1] as f64]
}

/// Roads of the plan that run on into one another, searched as one.
#[derive(Clone, Debug)]
struct Chain {
    class: RoadClass,
    roads: Vec<usize>,
    line: Vec<Point>,
    /// Where it runs through hills, from metre to metre along its line.
    tunnels: Vec<[f32; 2]>,
    /// The places it goes through on its way.
    through: Vec<usize>,
    ends: [End; 2],
}

/// The roads that begin or end in a place, with the way they leave it: (place, road, angle).
fn arms(plan: &Plan) -> Vec<(usize, usize, f32)> {
    let mut out = Vec::new();
    for (k, r) in plan.roads.iter().enumerate().filter(|(_, r)| !r.off && r.over.is_none() && r.line.len() > 1) {
        let long = r.length();
        for (e, end) in r.ends.iter().enumerate() {
            let End::Stop(n) = end else { continue };
            let at = |d: f32| gen::point_along(&r.line, if e == 0 { d } else { long - d });
            let (a, b) = (at(0.0), at(150.0));
            out.push((*n, k, (b[1] - a[1]).atan2(b[0] - a[0])));
        }
    }
    out
}

/// The same for whole chains: (place, chain, angle). One that goes through a place runs straight
/// through it; the angle it comes from stands first.
fn arms_of(plan: &Plan, chains: &[Chain]) -> Vec<(usize, usize, f32)> {
    let all = arms(plan);
    let mut out = Vec::new();
    for (c, chain) in chains.iter().enumerate() {
        let mine: Vec<_> = all.iter().filter(|a| chain.roads.contains(&a.1)).collect();
        for n in &chain.through {
            // In the order the chain runs.
            let mut two: Vec<_> = mine.iter().filter(|a| a.0 == *n).collect();
            two.sort_by_key(|a| chain.roads.iter().position(|r| *r == a.1));
            let [a, b] = two[..] else { continue };
            let (x, y) = (a.2.cos() - b.2.cos(), a.2.sin() - b.2.sin());
            out.extend([(*n, c, y.atan2(x)), (*n, c, (-y).atan2(-x))]);
        }
        out.extend(mine.iter().filter(|a| !chain.through.contains(&a.0)).map(|a| (a.0, c, a.2)));
    }
    out
}

/// The way a road leaves a place toward `toward`, turned away from the `others` where it would
/// run beside them; `None` where it need not turn.
fn spread(toward: f32, others: &[f32]) -> Option<f32> {
    use std::f32::consts::{PI, TAU};
    let apart = |a: f32| others.iter().map(|b| { let d = (a - b).abs() % TAU; d.min(TAU - d) }).fold(PI, f32::min);
    if apart(toward) > 1.05 {
        return None;
    }
    (1..=9).flat_map(|k| [k as f32 * 0.17, k as f32 * -0.17]).map(|t| toward + t).max_by(|a, b| {
        let good = |v: f32| apart(v).min(1.2) - (v - toward).abs() * 0.1;
        good(*a).total_cmp(&good(*b))
    })
}

fn chains(plan: &Plan) -> Vec<Chain> {
    // At each place the roads that face each other best go on into one another.
    let live: Vec<usize> = (0..plan.roads.len()).filter(|k| !plan.roads[*k].off && plan.roads[*k].over.is_none() && plan.roads[*k].line.len() > 1).collect();
    let mut next: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
    let all = arms(plan);
    for n in 0..plan.stops.len() {
        let arms: Vec<(usize, usize, f32)> = all.iter().filter(|a| a.0 == n).map(|a| (a.1, usize::from(plan.roads[a.1].ends[0] != End::Stop(n)), a.2)).collect();
        let mut pairs = Vec::new();
        for (i, a) in arms.iter().enumerate() {
            for b in &arms[i + 1..] {
                let (ra, rb) = (&plan.roads[a.0], &plan.roads[b.0]);
                let turn = (a.2 - b.2).abs() % std::f32::consts::TAU;
                let bend = (std::f32::consts::PI - turn).abs();
                if ra.class == rb.class && a.0 != b.0 && bend < 1.05 {
                    pairs.push((bend, (a.0, a.1), (b.0, b.1)));
                }
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, a, b) in pairs {
            if !next.contains_key(&a) && !next.contains_key(&b) {
                next.insert(a, b);
                next.insert(b, a);
            }
        }
    }
    let mut used = vec![false; plan.roads.len()];
    let mut out = Vec::new();
    for ring in [false, true] {
        for &k in &live {
            // A chain begins at a road's end that nothing goes on from, or anywhere on a ring.
            let Some(e) = [0, 1].into_iter().find(|e| ring || !next.contains_key(&(k, *e))).filter(|_| !used[k]) else { continue };
            let mut c = Chain { class: plan.roads[k].class, roads: Vec::new(), line: Vec::new(), tunnels: Vec::new(), through: Vec::new(), ends: [plan.roads[k].ends[e]; 2] };
            let mut at = Some((k, e));
            while let Some((k, e)) = at.filter(|a| !used[a.0]) {
                used[k] = true;
                let mut l = plan.roads[k].line.clone();
                let before: f32 = c.line.windows(2).map(|p| dist(p[0], p[1])).sum();
                let long = plan.roads[k].length();
                c.tunnels.extend(plan.roads[k].tunnels.iter().map(|t| if e == 1 { [before + long - t[1], before + long - t[0]] } else { [before + t[0], before + t[1]] }));
                if e == 1 {
                    l.reverse();
                }
                if !c.line.is_empty() {
                    if let End::Stop(n) = plan.roads[k].ends[e] {
                        c.through.push(n);
                    }
                    l.remove(0);
                }
                c.line.extend(l);
                c.roads.push(k);
                c.ends[1] = plan.roads[k].ends[1 - e];
                at = next.get(&(k, 1 - e)).copied();
            }
            out.push(c);
        }
    }
    out
}

/// A road that is laid, for those that end on it.
struct Laid {
    line: Vec<Point>,
    /// Where it runs on bridges or in tunnels, in metres along it.
    bridges: Vec<(f32, f32)>,
    generated: bool,
    half: f32,
    joins: Vec<Point>,
}

/// Where a road ends on another one, and the way it leaves it.
struct Join {
    at: Point,
    out: Point,
}

impl Laid {
    /// The best spot for a road that comes from `from` and was thought to end at `end`, where the
    /// ground is `free` round it.
    fn meet(&mut self, net: &RoadNet, styles: &HashMap<String, RoadStyle>, end: Point, from: Point, free: &dyn Fn(Point) -> bool) -> Option<Join> {
        let long: f32 = self.line.windows(2).map(|s| dist(s[0], s[1])).sum();
        let n = (long / 8.0).ceil().max(1.0) as usize;
        let mut best: Option<(f32, f32)> = None;
        for k in 0..=n {
            let t = long * k as f32 / n as f32;
            let p = gen::point_along(&self.line, t);
            if self.bridges.iter().any(|b| t > b.0 - 25.0 && t < b.1 + 25.0) {
                continue;
            }
            // Beside another junction the two would run into each other; at it is fine.
            let near = self.joins.iter().map(|j| dist(*j, p)).fold(f32::MAX, f32::min);
            if near > 1.0 && near < APART {
                continue;
            }
            let score = dist(p, from) + dist(p, end) * 0.7;
            if best.is_none_or(|b| score < b.0) && beside(&self.line, t, from).is_none_or(|out| [-14.0, 0.0, 14.0, LEAD].iter().all(|d| free([p[0] + out[0] * d, p[1] + out[1] * d]))) {
                best = Some((score, t));
            }
        }
        let t = best?.1;
        let mut at = gen::point_along(&self.line, t);
        if self.generated {
            // Exactly on the road as it is laid, and rather at a point it has already.
            at = match net.nearest_node(at, 14.0).and_then(|id| net.node(id)) {
                Some(n) => n.pos,
                None => net.road_at(styles, at, 14.0).map_or(at, |r| r.1),
            };
        }
        let out = beside(&self.line, t, from)?;
        self.joins.push(at);
        Some(Join { at, out })
    }
}

/// The way off a line at `t` metres along it, square to it, on the side `from` lies on.
fn beside(line: &[Point], t: f32, from: Point) -> Option<Point> {
    let (a, b) = (gen::point_along(line, (t - 6.0).max(0.0)), gen::point_along(line, t + 6.0));
    let (l, at) = (dist(a, b), gen::point_along(line, t));
    let out = [(b[1] - a[1]) / l, -(b[0] - a[0]) / l];
    let side = if out[0] * (from[0] - at[0]) + out[1] * (from[1] - at[1]) < 0.0 { -1.0 } else { 1.0 };
    (l > 0.01).then_some([out[0] * side, out[1] * side])
}

/// What a search is asked for.
struct Task {
    chain: usize,
    /// Points the road has to go through, and those it only should.
    points: Vec<(Point, bool)>,
    /// About where it runs.
    line: Vec<Point>,
    /// Where that is in hills, in metres along it.
    tunnels: Vec<[f32; 2]>,
}

enum Found {
    /// With the steepest climb it was found with.
    Net(Path, f64),
    /// The stretches of game parts, and from where to where the generated bridges and tunnels
    /// between them run; `true` for a tunnel.
    Game(Vec<RouteRequest>, Vec<(Point, Point, bool)>),
}

/// Searches and lays all roads of `plan`. `w` is a copy of the map for generators; objects are
/// only counted in it.
pub fn build(mut w: World, s: &Survey, plan: &Plan, g: &RoadsGen, db: &ModelDb, catalog: &[CatalogPart], job: &Job) -> Result<Made> {
    for class in RoadClass::ALL {
        let k = g.kind(class);
        if k.game_parts && plan.roads.iter().any(|r| r.class == class && !r.off) && !catalog.iter().any(|c| c.family == k.family) {
            bail!("There are no parts of the road type {}", k.family);
        }
    }
    w.height = s.height.clone();
    w.base = s.height.clone();
    let styles: HashMap<String, RoadStyle> = HashMap::new();
    let mut net = s.net.clone();
    let mut made = Made::default();
    let mut standing: Vec<Laid> = s.roads.iter().map(|r| Laid { line: r.line.clone(), bridges: Vec::new(), generated: r.generated, half: r.half, joins: Vec::new() }).collect();
    let mut game: Vec<(RoadClass, RouteRequest, [Option<Meet>; 2])> = Vec::new();
    let mut stops_now: Vec<Point> = Vec::new();
    let req = RouteRequest { terrain_route: true, ..Default::default() };
    gen::on_terrain(&w, &req, &s.water, job, |terrain, obstacles, cancel| {
        job.stage("Finding the way of the roads");
        // The end piece of a road of game parts reaches past its end, and may not leave the map.
        let tail = RoadClass::ALL.iter().map(|c| g.kind(*c)).filter(|k| k.game_parts).map(|k| gen::cap_tail(db, catalog, &k.family, r"dz\structures\roads\parts") as f32 + 8.0).fold(0.0, f32::max);
        let mut stops = free_stops(terrain, obstacles, plan, g, tail);
        let any = RoutingSettings { max_grade: 200.0, max_cut: 0.0, max_fill: 0.0, ..settings(&g.main, RoadClass::Main) };
        let free = |p: Point| routing::passable([p[0] as f64, p[1] as f64], terrain, &any, obstacles);
        let mut chains = chains(plan);
        let mut laid: Vec<Option<Laid>> = Vec::new();
        laid.resize_with(chains.len(), || None);
        let mut done = vec![false; chains.len()];
        let mut fast: Vec<Fast> = s.motorways.iter().map(|l| Fast { line: l.clone(), off_ground: off_ground(l, &s.under), over: Vec::new() }).collect();
        let mut shut = Shut::default();
        // Every existing airfield and runway is off-limits to generated roads and motorways.
        let airfield_areas: Vec<Vec<[f64; 2]>> = crate::airfield::existing_keepouts(&w)
            .into_iter()
            .map(|poly| poly.iter().map(wide).collect())
            .collect();
        shut.areas.extend(airfield_areas.iter().cloned());
        // A motorway keeps out of the places and airfields.
        let ring = |s: &super::Stop| (0..16).map(|k| k as f32 / 16.0 * std::f32::consts::TAU).map(|a| wide(&[s.pos[0] + a.cos() * s.radius, s.pos[1] + a.sin() * s.radius])).collect();
        let mut places = Shut { lines: Vec::new(), areas: plan.stops.iter().filter(|s| s.size.is_some()).map(ring).collect() };
        places.areas.extend(airfield_areas);
        // The way out from the foot of each way over a motorway.
        let mut out_of: HashMap<usize, Point> = HashMap::new();
        let mut crossed = false;
        loop {
            job.check()?;
            let motorway = (0..chains.len()).any(|c| !done[c] && chains[c].class == RoadClass::Motorway);
            if !motorway && !std::mem::replace(&mut crossed, true) {
                shut.lines.extend(fast.iter().map(|f| (f.line.iter().map(wide).collect(), 46.0)));
                let mut under = s.under.clone();
                under.retain(|u| u.game);
                under.extend(viaduct::motorways(&net, &styles));
                under.extend(game.iter().filter_map(|(_, r, _)| Some((r, r.motorway.as_ref()?))).flat_map(|(r, m)| sides(&dayz_road_tool::roads::centerline(&r.laid, catalog).iter().map(|p| [p[0] as f32, p[1] as f32]).collect::<Vec<_>>(), m, &r.family)));
                for road in plan.roads.iter().filter(|r| !r.off) {
                    let Some(c) = road.over.and_then(|c| plan.crossings.get(c)) else { continue };
                    let kind = g.kind(road.class);
                    // Where the motorway came to lie aside, both sides are one, and a road does.
                    let apart = {
                        let between = [stops[c.feet[0]], stops[c.feet[1]]];
                        fast.iter().any(|f| !gen::line_crossings(&between, std::slice::from_ref(&f.line)).is_empty() || between.iter().any(|p| gen::nearest_along(&f.line, *p).is_some_and(|n| n.0 < 90.0)))
                    };
                    let over_it = |interchange: bool| {
                        let (p, left, n, t) = place(c, interchange, &stops, s, &fast, &free)?;
                        let mut feet = [FOOT, -FOOT].map(|d| [p[0] + left[0] * d, p[1] + left[1] * d]);
                        if dist(feet[0], stops[c.feet[0]]) + dist(feet[1], stops[c.feet[1]]) > dist(feet[1], stops[c.feet[0]]) + dist(feet[0], stops[c.feet[1]]) {
                            feet.swap(0, 1);
                        }
                        let middles = [0.0, 0.5, 1.0].map(|k| [0, 1].map(|a| feet[0][a] + (feet[1][a] - feet[0][a]) * k));
                        let mut path = Path::along(middles.to_vec());
                        let mut over = path.go_over(&under);
                        (over.len() == 1).then(|| (interchange, p, left, n, t, feet, path, over.remove(0)))
                    };
                    let found = if c.interchange { over_it(true).or_else(|| over_it(false).filter(|_| apart)) } else if apart { over_it(false) } else { None };
                    let Some((interchange, p, left, n, t, feet, path, mut over)) = found else {
                        let k = plan.roads.iter().position(|r| std::ptr::eq(r, road)).unwrap_or(0);
                        if apart {
                            made.missing.push((c.at, "There is no room for a way over the motorway".into()));
                        } else {
                            chains.push(Chain { class: road.class, roads: vec![k], line: road.line.clone(), tunnels: Vec::new(), through: Vec::new(), ends: road.ends });
                            laid.push(None);
                            done.push(false);
                        }
                        continue;
                    };
                    fast[n].over.push(t);
                    for (k, foot) in feet.iter().enumerate() {
                        stops[c.feet[k]] = *foot;
                        let l = dist(*foot, p);
                        out_of.insert(c.feet[k], [(foot[0] - p[0]) / l, (foot[1] - p[1]) / l]);
                    }
                    // Its embankments are its own.
                    let inner = [0.22, 0.78].map(|k| [0, 1].map(|a| (feet[0][a] + (feet[1][a] - feet[0][a]) * k) as f64));
                    shut.lines.push((inner.to_vec(), 40.0));
                    let bed = grade(kind, kind.max_grade as f64).unwrap_or(RoadGrade { width: super::store::LEVEL, falloff: 10.0, ..Default::default() });
                    let long = 2.0 * FOOT;
                    let mut lay = |path: Path, family: &str, net: &mut RoadNet| {
                        let road = NetRoad { class: road.class, path, grade: Some(bed), family: family.into(), motorway: None };
                        road.lay(net, g);
                        made.net.push(road);
                    };
                    lay(path, &kind.family, &mut net);
                    if interchange {
                        shut.areas.push(diamond(p, left).iter().map(|q| wide(&[p[0] + (q[0] - p[0]) * 0.86, p[1] + (q[1] - p[1]) * 0.86])).collect());
                        let road = NewRoad { family: SLIPS, bridge: g.bridge.clone(), tunnel: g.tunnel.clone(), grade: Some(bed), motorway: None, rail: None };
                        for path in net.interchange(&styles, &under, &mut over, &road) {
                            made.net.push(NetRoad { class: RoadClass::Local, path, grade: Some(bed), family: SLIPS.into(), motorway: None });
                        }
                    }
                    made.metres[road.class as usize] += long;
                    made.overs.push(over);
                }
            }
            if done.iter().all(|d| *d) {
                break;
            }
            let of: HashMap<usize, usize> = chains.iter().enumerate().flat_map(|(n, c)| c.roads.iter().map(move |r| (*r, n))).collect();
            let waits = |c: usize| chains[c].ends.iter().any(|e| matches!(e, End::Road(r) if of.get(r).is_some_and(|p| *p != c && !done[*p])));
            let wave: Vec<usize> = (0..chains.len()).filter(|c| !done[*c] && !waits(*c) && (!motorway || chains[*c].class == RoadClass::Motorway)).collect();
            if wave.is_empty() {
                // Chains that wait for each other are taken apart: single roads never do.
                for c in 0..done.len() {
                    if !done[c] && chains[c].roads.len() > 1 {
                        take_apart(plan, &mut chains, &mut laid, &mut done, c);
                    }
                }
                if !done.iter().zip(&chains).any(|(d, c)| !d && c.roads.len() == 1) {
                    break;
                }
                continue;
            }
            let mut arms = arms_of(plan, &chains);
            arms.extend(out_of.iter().map(|(n, out)| (*n, usize::MAX, (-out[1]).atan2(-out[0]))));
            // Where the roads of this round end.
            let mut tasks = Vec::new();
            let mut meets: HashMap<usize, [Option<Meet>; 2]> = HashMap::new();
            for &c in &wave {
                let chain = &chains[c];
                let long: f32 = chain.line.windows(2).map(|p| dist(p[0], p[1])).sum();
                let mut points = Vec::new();
                let mut ends: [(Point, Option<Point>); 2] = [(chain.line[0], None), (*chain.line.last().unwrap(), None)];
                let mut meet = [None, None];
                for (k, end) in ends.iter_mut().enumerate() {
                    let from = gen::point_along(&chain.line, if k == 0 { long.min(160.0) } else { (long - 160.0).max(0.0) });
                    let parent = match chain.ends[k] {
                        End::Stop(n) => {
                            end.0 = stops[n];
                            meet[k] = Some(Meet::Stop(n));
                            let toward = (from[1] - end.0[1]).atan2(from[0] - end.0[0]);
                            let others: Vec<f32> = arms.iter().filter(|a| a.0 == n && a.1 != c).map(|a| a.2).collect();
                            end.1 = match out_of.get(&n) {
                                Some(out) => Some([end.0[0] + out[0] * LEAD * 1.6, end.0[1] + out[1] * LEAD * 1.6]),
                                None => spread(toward, &others).map(|a| [end.0[0] + a.cos() * LEAD, end.0[1] + a.sin() * LEAD]),
                            };
                            None
                        }
                        End::Road(r) => of.get(&r).filter(|p| **p != c).and_then(|p| laid[*p].as_mut()),
                        End::Standing(r) => standing.get_mut(r),
                        End::Open => None,
                    };
                    if let Some(p) = parent {
                        if let Some(j) = p.meet(&net, &styles, end.0, from, &free) {
                            let generated = !g.kind(chain.class).game_parts;
                            // A generated road beside one of game parts ends at its edge.
                            let back = if generated && !p.generated { (p.half - 0.8).max(0.0) } else { 0.0 };
                            meet[k] = Some(Meet::Road(j.at));
                            *end = ([j.at[0] + j.out[0] * back, j.at[1] + j.out[1] * back], Some([j.at[0] + j.out[0] * LEAD, j.at[1] + j.out[1] * LEAD]));
                        }
                    }
                }
                points.push((ends[0].0, true));
                points.extend(ends[0].1.map(|p| (p, false)));
                for n in &chain.through {
                    // Straight on through a place where other roads come in.
                    let own = arms.iter().find(|a| (a.0, a.1) == (*n, c)).map(|a| a.2).filter(|_| arms.iter().any(|a| a.0 == *n && a.1 != c));
                    let beside = |d: f32| own.map(|a| ([stops[*n][0] - a.cos() * d, stops[*n][1] - a.sin() * d], false));
                    // Far enough off that its curves reach them.
                    let lead = (g.kind(chain.class).min_radius * 1.6).max(LEAD);
                    points.extend(beside(-lead).into_iter().chain([(stops[*n], true)]).chain(beside(lead)));
                }
                points.extend(ends[1].1.map(|p| (p, false)));
                points.push((ends[1].0, true));
                points.dedup_by(|b, a| dist(a.0, b.0) < 8.0 && { a.1 |= b.1; true });
                meets.insert(c, meet);
                let mut line = vec![ends[0].0];
                line.extend(&chain.line);
                line.push(ends[1].0);
                let ahead = dist(ends[0].0, chain.line[0]);
                tasks.push(Task { chain: c, points, line, tunnels: chain.tunnels.iter().map(|t| t.map(|v| v + ahead)).collect() });
            }
            let found: Vec<(usize, Result<Found>)> = tasks.par_iter().map(|t| {
                (t.chain, search(terrain, obstacles, cancel, db, catalog, g, chains[t.chain].class, t, if motorway { &places } else { &shut }, chains[t.chain].roads.len() < 2))
            }).collect();
            for (c, f) in found {
                done[c] = true;
                if f.is_err() && chains[c].roads.len() > 1 {
                    // A single road without a way does not take the others with it.
                    take_apart(plan, &mut chains, &mut laid, &mut done, c);
                    continue;
                }
                let chain = &chains[c];
                let kind = g.kind(chain.class);
                let half = RoadStyle::builtin(&kind.family).width * 0.5;
                let road = match f {
                    Ok(Found::Net(path, steepest)) => {
                        let road = Laid { line: path.points.clone(), bridges: ranges(&path), generated: true, half, joins: vec![path.points[0], *path.points.last().unwrap()] };
                        if chain.class == RoadClass::Motorway {
                            // Main roads go on from an end that is not at the edge of the map.
                            let size = s.height.cols as f32 * s.height.cell;
                            for p in [path.points[0], path.points[path.points.len() - 1]] {
                                if p.iter().all(|v| *v > 60.0 && *v < size - 60.0) { net.add_node(p); }
                            }
                        }
                        let new = NetRoad { class: chain.class, path, grade: grade(kind, steepest), family: kind.family.clone(), motorway: (chain.class == RoadClass::Motorway).then(|| g.carriageways.clone()) };
                        new.lay(&mut net, g);
                        made.net.push(new);
                        road
                    }
                    Ok(Found::Game(reqs, spans)) => {
                        let (mut line, mut over): (Vec<Point>, Vec<(f32, f32)>) = (Vec::new(), Vec::new());
                        let mut meet = meets.remove(&c).unwrap_or_default();
                        let last = reqs.len() - 1;
                        for (n, req) in reqs.into_iter().enumerate() {
                            let l: Vec<Point> = dayz_road_tool::roads::centerline(&req.laid, catalog).iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
                            let (Some(first), Some(end)) = (l.first().copied(), l.last().copied()) else { continue };
                            if let Some(p) = line.last().copied() {
                                let run: f32 = line.windows(2).map(|p| dist(p[0], p[1])).sum();
                                over.push((run, run + dist(p, first)));
                            }
                            line.extend(l);
                            let ends = [if n == 0 { meet[0].take() } else { Some(Meet::Ground(first)) }, if n == last { meet[1].take() } else { Some(Meet::Ground(end)) }];
                            game.push((chain.class, req, ends));
                        }
                        for (a, b, tunnel) in spans {
                            let path = Path::built(a, b, tunnel);
                            let new = NetRoad { class: chain.class, path, grade: None, family: kind.family.clone(), motorway: (chain.class == RoadClass::Motorway).then(|| g.carriageways.clone()) };
                            new.lay(&mut net, g);
                            made.net.push(new);
                        }
                        let road = Laid { bridges: over, generated: false, half, joins: line.first().into_iter().chain(line.last()).copied().collect(), line };
                        road
                    }
                    Err(e) => {
                        made.missing.push((gen::point_along(&chain.line, chain.line.windows(2).map(|p| dist(p[0], p[1])).sum::<f32>() * 0.5), format!("{e:#}")));
                        continue;
                    }
                };
                if chain.class == RoadClass::Motorway {
                    fast.push(Fast { line: road.line.clone(), off_ground: road.bridges.clone(), over: Vec::new() });
                }
                made.metres[chain.class as usize] += road.line.windows(2).map(|p| dist(p[0], p[1])).sum::<f32>();
                laid[c] = Some(road);
            }
            job.set_progress(done.iter().filter(|d| **d).count() as f32 / done.len() as f32);
        }
        stops_now = stops;
        Ok(())
    })?;
    lay_parts(&mut w, &s.net, net, &stops_of_feet(plan, &stops_now), game, g, db, catalog, job, &mut made)?;
    Ok(made)
}

/// Where a motorway that was there lies on a bridge or in a tunnel: where it has no carriageway
/// on the ground.
fn off_ground(line: &[Point], under: &[Under]) -> Vec<(f32, f32)> {
    let long: f32 = line.windows(2).map(|p| dist(p[0], p[1])).sum();
    let n = (long / 20.0).ceil() as usize;
    let on = |t: f32| { let p = gen::point_along(line, t); under.iter().any(|u| gen::nearest_along(&u.line, p).is_some_and(|d| d.0 < 16.0)) };
    (0..n).map(|k| k as f32 * 20.0).filter(|t| !on(*t)).map(|t| (t - 10.0, t + 10.0)).collect()
}

/// The feet of the ways over motorways, by the numbers of their stops.
fn stops_of_feet(plan: &Plan, stops: &[Point]) -> Vec<(usize, Point)> {
    plan.crossings.iter().flat_map(|c| c.feet).filter_map(|n| Some((n, *stops.get(n)?))).collect()
}

/// The carriageways of a motorway of game parts beside its middle `line`.
fn sides(line: &[Point], m: &motorway::Motorway, family: &str) -> Vec<Under> {
    let half = RoadStyle::builtin(family).width * 0.5;
    [m.gap * 0.5, -m.gap * 0.5].map(|by| {
        let mut line = motorway::beside(line, by);
        if by < 0.0 { line.reverse(); }
        Under { line, half, game: true }
    }).into()
}

/// Makes single roads of chain `c` again.
fn take_apart(plan: &Plan, chains: &mut Vec<Chain>, laid: &mut Vec<Option<Laid>>, done: &mut Vec<bool>, c: usize) {
    done[c] = true;
    for r in std::mem::take(&mut chains[c].roads) {
        let road = &plan.roads[r];
        chains.push(Chain { class: road.class, roads: vec![r], line: road.line.clone(), tunnels: road.tunnels.clone(), through: Vec::new(), ends: road.ends });
        laid.push(None);
        done.push(false);
    }
}

/// What a road of game parts has to be level with at its end.
#[derive(Clone, Copy, Debug)]
enum Meet {
    Stop(usize),
    Road(Point),
    /// A generated bridge or tunnel, which stands on the ground there.
    Ground(Point),
}

/// Puts the roads of game parts together, level with the roads they meet, and raises the
/// generated ones over the motorways.
#[allow(clippy::too_many_arguments)]
fn lay_parts(w: &mut World, before: &RoadNet, mut net: RoadNet, feet: &[(usize, Point)], mut game: Vec<(RoadClass, RouteRequest, [Option<Meet>; 2])>, g: &RoadsGen, db: &ModelDb, catalog: &[CatalogPart], job: &Job, made: &mut Made) -> Result<()> {
    // Motorways first: how high they lie says how high the roads over them go.
    let (fast, slow): (Vec<_>, Vec<_>) = game.drain(..).partition(|r| r.0 == RoadClass::Motorway);
    if !(fast.is_empty() && slow.is_empty()) {
        job.stage("Laying the road parts");
    }
    let built = fast.into_iter().map(|(class, req, meets)| Ok((class, gen::build_route(w, db, &req, catalog, job)?, req, meets))).collect::<Result<Vec<_>>>()?;
    let level = |p: Point| built.iter().flat_map(|r| &r.1.profile).map(|q| (dist([q[0], q[1]], p), q[2])).filter(|q| q.0 < 30.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|q| q.1);
    if !built.is_empty() {
        // On the ground as it will be with them: a cutting reaches to the ends of the bridges.
        w.modifiers.clear();
        for (class, road, req, _) in built.iter().filter(|r| !r.1.profile.is_empty() && g.kind(r.0).earthworks > 0.0) {
            let width = RoadStyle::builtin(&req.family).width + req.motorway.as_ref().map_or(0.0, |m| m.gap + 2.0);
            let bank = super::store::bank(w.height.cell, width);
            let id = w.new_modifier_id();
            w.modifiers.extend(gen::road_modifier(&w.height, id, class.name(), &road.centerline, width + 1.0, bank.falloff, &road.decks, &bank.grading, &road.profile));
        }
        w.recompose(None);
        w.base = w.height.clone();
        w.modifiers.clear();
    }
    net.raise_over(&w.custom_roads, &made.overs, &w.height, &level);
    if !slow.is_empty() && !made.overs.is_empty() {
        // Roads of game parts end at the feet: the ground stays there as it is now, whatever they
        // do to it beside.
        // The same with the ends of the bridges, so they stay high enough.
        let hold = |net: &mut RoadNet, places: &[Point]| {
            let mut ground = w.height.clone();
            crate::road_net::bed::apply(&mut ground, &crate::road_net::bed::beds_with(net, &w.custom_roads, &w.height), w.height.full_rect());
            for p in places {
                if let Some(n) = net.nearest_node(*p, 1.5).and_then(|n| net.node_mut(n)) {
                    n.held = Some([n.pos[0], n.pos[1], ground.sample(n.pos[0], n.pos[1]) - n.raise]);
                }
            }
        };
        hold(&mut net, &feet.iter().map(|f| f.1).collect::<Vec<_>>());
        net.raise_over(&w.custom_roads, &made.overs, &w.height, &level);
        hold(&mut net, &made.overs.iter().flat_map(|o| o.ends).collect::<Vec<_>>());
    }
    made.nets = (before.clone(), net);
    if built.is_empty() && slow.is_empty() {
        return Ok(());
    }
    // Generated roads shape the ground first, so those that end on them meet them.
    let beds = crate::road_net::bed::beds_with(&made.nets.1, &w.custom_roads, &w.height);
    let all = w.height.full_rect();
    crate::road_net::bed::apply(&mut w.height, &beds, all);
    let mut at_stop: HashMap<usize, f32> = feet.iter().map(|(n, p)| (*n, w.height.sample(p[0], p[1]))).collect();
    let mut done: Vec<Vec<[f32; 3]>> = Vec::new();
    let mut count = [0usize; 4];
    for (class, built, req, meets) in built.into_iter().map(|(c, r, q, m)| (c, Some(r), q, m)).chain(slow.into_iter().map(|(c, q, m)| (c, None, q, m))) {
        job.check()?;
        let road = match built {
            Some(r) => r,
            None => gen::build_route(w, db, &req, catalog, job)?,
        };
        // Without earthworks the road lies on the land as it is.
        let mut profile = if g.kind(class).earthworks > 0.0 { road.profile.clone() } else { Vec::new() };
        if profile.len() > 1 {
            for (k, m) in meets.iter().enumerate() {
                let own = if k == 0 { profile[0] } else { profile[profile.len() - 1] };
                let want = match m {
                    Some(Meet::Stop(n)) => *at_stop.entry(*n).or_insert(own[2]),
                    Some(Meet::Road(p)) => done.iter().filter_map(|l| l.iter().map(|q| (dist([q[0], q[1]], *p), q[2])).min_by(|a, b| a.0.total_cmp(&b.0))).filter(|q| q.0 < 12.0).min_by(|a, b| a.0.total_cmp(&b.0)).map_or_else(|| w.height.sample(p[0], p[1]), |q| q.1),
                    Some(Meet::Ground(p)) => w.height.sample(p[0], p[1]),
                    None => continue,
                };
                // Level as far as the ground of the other road is, which would cover it.
                let width = RoadStyle::builtin(&req.family).width;
                bend_to(&mut profile, k == 1, want, (width + 1.0) * 0.5 + super::store::shoulder(w.height.cell, width), req.settings.max_grade as f32);
            }
            let width = RoadStyle::builtin(&req.family).width;
            level_with(&mut profile, &done, width + super::store::shoulder(w.height.cell, width), req.settings.max_grade as f32);
            done.push(profile.clone());
        }
        count[class as usize] += 1;
        let name = format!("{} {}", class.name(), count[class as usize]);
        made.game.push(LaidRoad { name, family: req.family.clone(), points: req.points, road, settings: req.settings, profile, width: RoadStyle::builtin(&req.family).width + req.motorway.as_ref().map_or(0.0, |m| m.gap + 2.0), motorway: req.motorway });
    }
    made.models = w.objects.models.iter().map(|m| m.path.clone()).collect();
    Ok(())
}

/// Brings one end of a designed line to the height `want`: level for the first `flat` metres,
/// then over a stretch long enough for it.
fn bend_to(profile: &mut [[f32; 3]], last: bool, want: f32, flat: f32, grade: f32) {
    let n = profile.len();
    let end = if last { n - 1 } else { 0 };
    let mut by = want - profile[end][2];
    let mut reach = 0.0;
    let mut run = 0.0;
    for k in 0..n {
        let i = if last { n - 1 - k } else { k };
        if k > 0 {
            let j = if last { i + 1 } else { i - 1 };
            run += dist([profile[i][0], profile[i][1]], [profile[j][0], profile[j][1]]);
        }
        if run <= flat {
            by = want - profile[i][2];
            reach = (by.abs() / (grade / 200.0).max(0.01)).max(30.0);
            profile[i][2] = want;
            continue;
        }
        let t = (1.0 - (run - flat) / reach).max(0.0);
        if t <= 0.0 {
            break;
        }
        profile[i][2] += by * t * t * (3.0 - 2.0 * t);
    }
}

/// Brings a designed line to the height of the roads `done` before where it runs within `near`
/// metres of them: the ground of the one would lie over the other else. Its ends stay.
fn level_with(profile: &mut [[f32; 3]], done: &[Vec<[f32; 3]>], near: f32, grade: f32) {
    let n = profile.len();
    let mut run = vec![0.0f32];
    for s in profile.windows(2) {
        run.push(run[run.len() - 1] + dist([s[0][0], s[0][1]], [s[1][0], s[1][1]]));
    }
    let long = run[n - 1];
    let (low, high) = profile.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
    let others: Vec<[f32; 3]> = done.iter().flatten().copied().filter(|q| (0..2).all(|a| q[a] > low[a] - near && q[a] < high[a] + near)).collect();
    // How much each point is moved by; None between them.
    let by: Vec<Option<f32>> = (0..n).map(|i| {
        if run[i] < near || long - run[i] < near {
            return Some(0.0);
        }
        let p = profile[i];
        others.iter().map(|q| (dist([q[0], q[1]], [p[0], p[1]]), q[2] - p[2])).filter(|q| q.0 < near).min_by(|a, b| a.0.total_cmp(&b.0)).map(|q| q.1)
    }).collect();
    if by.iter().flatten().all(|b| *b == 0.0) {
        return;
    }
    let set: Vec<usize> = (0..n).filter(|i| by[*i].is_some()).collect();
    for i in 0..n {
        let at = set.partition_point(|k| *k < i);
        let share = |k: usize| {
            let by = by[k].unwrap_or(0.0);
            let t = (1.0 - (run[i] - run[k]).abs() / (by.abs() / (grade / 200.0).max(0.01)).max(30.0)).max(0.0);
            by * t * t * (3.0 - 2.0 * t)
        };
        profile[i][2] += match (by[i], at.checked_sub(1).map(|k| set[k]), set.get(at)) {
            (Some(by), ..) => by,
            (_, Some(a), Some(&b)) => {
                let t = (run[i] - run[a]) / (run[b] - run[a]).max(0.01);
                share(a) * (1.0 - t) + share(b) * t
            }
            _ => 0.0,
        };
    }
}

/// Where a path runs on bridges or in tunnels, in metres along it.
fn ranges(path: &Path) -> Vec<(f32, f32)> {
    let mut run = vec![0.0];
    for s in path.points.windows(2) {
        run.push(run[run.len() - 1] + dist(s[0], s[1]));
    }
    path.bridges.iter().chain(&path.tunnels).map(|b| (run[b[0]], run[b[1]])).collect()
}

/// The middles of the places, moved out of water where they lie in it.
fn free_stops(terrain: &dayz_road_tool::terrain::Terrain, obstacles: &routing::Obstacles, plan: &Plan, g: &RoadsGen, edge: f32) -> Vec<Point> {
    let s = RoutingSettings { max_grade: 200.0, max_cut: 0.0, max_fill: 0.0, bridge_max: 0.0, tolerance: settings(&g.main, RoadClass::Main).tolerance + 1.0, ..Default::default() };
    let size = terrain.meta.cols as f32 * terrain.meta.cell as f32;
    plan.stops.iter().map(|stop| {
        let p = stop.pos.map(|v| v.clamp(edge, (size - edge).max(edge)));
        nudge(terrain, obstacles, &s, p, 160.0).unwrap_or(p)
    }).collect()
}

/// The nearest point to `p` a road can go through.
fn nudge(terrain: &dayz_road_tool::terrain::Terrain, obstacles: &routing::Obstacles, s: &RoutingSettings, p: Point, reach: f32) -> Option<Point> {
    let free = |p: Point| routing::passable([p[0] as f64, p[1] as f64], terrain, s, obstacles);
    if free(p) {
        return Some(p);
    }
    (1..=(reach / 8.0) as usize).flat_map(|r| (0..16).map(move |a| (r as f32 * 8.0, a as f32 * std::f32::consts::TAU / 16.0))).map(|(r, a)| [p[0] + a.cos() * r, p[1] + a.sin() * r]).find(|q| free(*q))
}

/// Whether a line runs across itself, as a road in a circle does, or comes back right beside
/// itself, where the ground of one part would cover the other.
pub(super) fn crosses_itself(line: &[[f64; 2]]) -> bool {
    let side = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    let mut run = vec![0.0];
    for s in line.windows(2) {
        run.push(run[run.len() - 1] + (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]));
    }
    (0..line.len().saturating_sub(1)).any(|i| {
        for j in i + 2..line.len() - 1 {
            let (a, b, c, d) = (line[i], line[i + 1], line[j], line[j + 1]);
            if side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0 || run[j] - run[i] > 150.0 && (a[0] - c[0]).hypot(a[1] - c[1]) < 18.0 {
                return true;
            }
        }
        false
    })
}

/// Looks for the way through `points`, with less and less asked of it where there is none.
fn search(terrain: &dayz_road_tool::terrain::Terrain, obstacles: &routing::Obstacles, cancel: &std::sync::atomic::AtomicBool, db: &ModelDb, catalog: &[CatalogPart], g: &RoadsGen, class: RoadClass, task: &Task, shut: &Shut, alone: bool) -> Result<Found> {
    let (points, coarse) = (&task.points, &task.line);
    let (kind, fast, game_bridges) = (g.kind(class), class == RoadClass::Motorway, g.game_bridges);
    let usual = settings(kind, class);
    let easier = RoutingSettings { max_grade: usual.max_grade * 1.35 + 1.0, min_radius: (usual.min_radius * 0.6).max(15.0), max_cut: usual.max_cut * 2.0 + 1.0, max_fill: usual.max_fill * 2.0 + 1.0, ..usual.clone() };
    // Rather a steep, narrow road than none; a motorway stays one all the same.
    let hard = if fast { RoutingSettings { min_radius: (usual.min_radius * 0.5).max(100.0), bridge_max: usual.bridge_max * 1.5, tunnel_max: usual.tunnel_max * 1.5, ..easier.clone() } } else { RoutingSettings { max_grade: easier.max_grade.max(16.0), min_radius: 20.0, max_cut: 14.0, max_fill: 14.0, bridge_max: usual.bridge_max * 1.5, ..usual.clone() } };
    let any = RoutingSettings { max_grade: 200.0, max_cut: 0.0, max_fill: 0.0, bridge_max: 0.0, ..usual.clone() };
    let last = points.len() - 1;
    // Points it only should pass are left out where they lie in water, or all of them.
    let all: Vec<(Point, bool)> = points.iter().enumerate().filter_map(|(k, (p, must))| if *must || k == 0 || k == last { Some((*p, true)) } else { nudge(terrain, obstacles, &any, *p, 60.0).map(|p| (p, false)) }).collect();
    let must: Vec<(Point, bool)> = points.iter().copied().filter(|p| p.1).collect();
    // A long way through hard land is found from one point of the coarse line to the next.
    let long: f32 = coarse.windows(2).map(|p| dist(p[0], p[1])).sum();
    let mut guided = all.clone();
    let guides = |every: f32| { let parts = (long / every).ceil().max(1.0) as usize; (1..parts).map(|k| long * k as f32 / parts as f32).filter(|t| !task.tunnels.iter().any(|h| *t > h[0] - 60.0 && *t < h[1] + 60.0)).filter_map(|t| { let p = gen::point_along(coarse, t); nudge(terrain, obstacles, &any, p, 60.0) }).map(|p| (p, false)).collect::<Vec<_>>() };
    let mut close = all.clone();
    if points.iter().filter(|p| p.1).count() == 2 {
        let at = if all.get(1).is_some_and(|p| !p.1) { 2 } else { 1 };
        guided.splice(at..at, guides(900.0));
        close.splice(at..at, guides(450.0));
    }
    // A motorway is too long to be found at once, and passes only where the land is gentle: from
    // the calmest spot of one stretch to that of the next.
    let calm = |every: f32| {
        let high = |p: Point| terrain.sample(wide(&p)).unwrap_or(0.0) as f32;
        let rough = |t: f32| {
            let (p, left) = across(coarse, t);
            let at = |l: f32, a: f32| high([p[0] + left[0] * l + left[1] * a, p[1] + left[1] * l - left[0] * a]);
            let h = at(0.0, 0.0);
            [(60.0, 0.0), (-60.0, 0.0), (0.0, 100.0), (0.0, -100.0), (0.0, 200.0), (0.0, -200.0)].iter().map(|(l, a)| (at(*l, *a) - h).abs()).sum::<f32>()
        };
        let parts = (long / every).round().max(1.0) as usize;
        let spots = (1..parts).filter_map(|k| {
            let middle = long * k as f32 / parts as f32;
            (-10..=10).map(|j| middle + every * j as f32 * 0.03).filter(|t| *t > 300.0 && *t < long - 300.0 && !task.tunnels.iter().any(|h| *t > h[0] - 200.0 && *t < h[1] + 200.0)).map(|t| (rough(t), t)).min_by(|a, b| a.0.total_cmp(&b.0))
        });
        let spots: Vec<(Point, bool)> = spots.filter_map(|(_, t)| nudge(terrain, obstacles, &any, gen::point_along(coarse, t), 60.0)).map(|p| (p, false)).collect();
        must.iter().take(1).copied().chain(spots).chain(must.iter().skip(1).copied()).collect::<Vec<_>>()
    };
    let calms = if fast { [1300.0, 2000.0, 3200.0].map(calm) } else { Default::default() };
    let coarse: Vec<[f64; 2]> = coarse.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let kit = route::any_bridge();
    // One attempt within `half` metres of the coarse line.
    let attempt = |points: &[(Point, bool)], s: &RoutingSettings, half: f64| -> Result<(Found, bool)> {
        let obstacles = &obstacles.beside(&coarse, half).keep_off(&shut.lines, &shut.areas);
        let kit = (s.bridge_max > 0.0).then_some(&kit);
        let line: Vec<Point> = points.iter().map(|p| p.0).collect();
        if kind.game_parts {
            let motorway = fast.then(|| g.carriageways.motorway(0, RoadStyle::builtin(&kind.family).width));
            let req = RouteRequest { family: kind.family.clone(), points: line, terrain_route: true, settings: s.clone(), motorway, ..Default::default() };
            let ways = |r: &[RouteRequest]| r.iter().flat_map(|r| dayz_road_tool::roads::centerline(&r.laid, catalog)).collect::<Vec<_>>();
            // Bridges of the game and tunnels do not go into one road: a tunnel has the say.
            let stretches = (!game_bridges || s.tunnel_max > 0.0).then(|| gen::search_stretches(terrain, obstacles, cancel, db, &req, catalog, kit.filter(|_| !game_bridges)));
            let (reqs, spans) = match stretches {
                Some(Err(e)) if !game_bridges => return Err(e),
                Some(Ok(found)) => found,
                _ => (vec![gen::search_road(terrain, obstacles, cancel, db, &req, catalog)?], Vec::new()),
            };
            let circle = crosses_itself(&ways(&reqs));
            return Ok((Found::Game(reqs, spans), circle));
        }
        let way: Vec<[f64; 2]> = line.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let (path, spans) = routing::find_spans_with(terrain, &way, s, obstacles, kit, cancel, routing::Effort::Quick)?;
        let clicked: Vec<Point> = points.iter().filter(|p| p.1).map(|p| p.0).collect();
        Ok((Found::Net(Path::found(&path, &clicked, &spans, s), s.max_grade), crosses_itself(&path)))
    };
    let log = std::env::var_os("NET_LOG").is_some();
    let tried = |points: &[(Point, bool)], s: &RoutingSettings, half: f64| {
        let t = std::time::Instant::now();
        // A road that turns a circle to get through a point is searched without those it need not pass.
        let r = match attempt(points, s, half) {
            Ok((found, true)) if points.len() > must.len() => attempt(&must, s, half).or(Ok((found, true))),
            r => r,
        };
        if log && (fast || t.elapsed().as_secs_f32() > 4.0) {
            println!("  {class:?} {long:.0} m, {} points, {:.1} %, {half:.0} m aside: {:.1} s {}", points.len(), s.max_grade, t.elapsed().as_secs_f32(), r.as_ref().map_or_else(|e| e.to_string(), |r| if r.1 { "a circle" } else { "ok" }.into()));
        }
        r
    };
    // Beside the coarse line, which goes round what is steep, then further away from it. Roads
    // searched together that find no way are searched again one by one.
    let first = if fast { tried(&calms[1], &usual, 400.0) } else { tried(&all, &usual, 260.0) };
    // One that turns a circle is better than none.
    let circled = std::sync::Mutex::new(None);
    let why = match first {
        Ok((found, true)) if alone => {
            *circled.lock().unwrap() = Some((0, found));
            None
        }
        Ok((found, _)) => return Ok(found),
        Err(e) if alone && !cancel.load(std::sync::atomic::Ordering::Relaxed) => Some(e),
        Err(e) => return Err(e),
    };
    let more = if fast {
        // Never far from where it was laid out: the ways over it and the roads to them are there.
        vec![(&calms[2], &usual, 450.0), (&calms[0], &usual, 450.0), (&calms[1], &easier, 450.0), (&calms[2], &easier, 450.0), (&calms[0], &easier, 450.0), (&calms[1], &hard, 450.0), (&calms[2], &hard, 600.0), (&all, &hard, 450.0)]
    } else {
        vec![(&all, &easier, 350.0), (&guided, &easier, 500.0), (&close, &hard, 400.0), (&must, &hard, 1200.0)]
    };
    let found = more.par_iter().enumerate().find_map_first(|(k, (points, s, half))| match tried(points, s, *half).ok()? {
        (found, false) => Some(found),
        (found, true) => {
            let mut best = circled.lock().unwrap();
            if best.as_ref().is_none_or(|b| b.0 > k + 1) {
                *best = Some((k + 1, found));
            }
            None
        }
    });
    found.or(circled.into_inner().unwrap().map(|b| b.1)).ok_or_else(|| why.unwrap_or_else(|| anyhow::anyhow!("No way was found")))
}
