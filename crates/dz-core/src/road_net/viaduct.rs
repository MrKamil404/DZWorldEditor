//! Roads that go over a motorway, and the slip roads that join the two.
//!
//! A road drawn or searched across a motorway goes over it: [`Path::go_over`] puts a straight
//! bridge where it crosses, and [`RoadNet::raise_over`] raises the ground on both sides so the
//! bridge clears the motorway, with embankments [`RAMP`] metres long. An interchange is such a
//! bridge with four one-way slip roads ([`RoadNet::interchange`]): on each side of the motorway one
//! comes off the carriageway before the bridge to the foot of the embankment, and one goes from
//! there on to it behind the bridge.
use super::motorway::{walks, Lines};
use super::route::{NewRoad, Path};
use super::{add, cross, dot, left, len, mul, sub, RoadNet, RoadStyle, P};
use crate::terrain::Heightmap;
use std::collections::{HashMap, HashSet};

/// Metres free between a motorway and the bridge over it.
pub const CLEAR: f32 = 5.5;
/// Metres an embankment takes to come down.
pub const RAMP: f32 = 130.0;
/// Metres from the edge of the motorway to the end of the bridge: the bank of the embankment
/// comes down there.
const MARGIN: f64 = 24.0;
/// Metres a road runs straight before and behind the bridge.
const STRAIGHT: f64 = 20.0;
/// Metres along the motorway from the bridge to where a slip road leaves it.
const SLIP: f64 = 260.0;

/// A carriageway on the ground, running the way its traffic goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Under {
    pub line: Vec<[f32; 2]>,
    pub half: f32,
    /// Of game parts, not of the network.
    pub game: bool,
}

/// Where a road goes over a motorway.
#[derive(Clone, Debug, PartialEq)]
pub struct Over {
    /// Where the middles of the two carriageways are crossed.
    pub at: Vec<[f32; 2]>,
    /// The ends of the bridge.
    pub ends: [[f32; 2]; 2],
    /// Where its embankments have come down.
    pub feet: [[f32; 2]; 2],
    /// The ways of its slip roads, each with the line of the carriageway it joins.
    pub slips: Vec<[Vec<[f32; 2]>; 2]>,
}

fn f(p: [f32; 2]) -> P {
    [p[0] as f64, p[1] as f64]
}

fn point(p: P) -> [f32; 2] {
    [p[0] as f32, p[1] as f32]
}

/// Where two lines cross: how far along the first (in its segments), the sine of the angle between
/// them, and the place.
fn crossings(a: &[P], b: &[[f32; 2]]) -> Vec<(usize, f64, f64, P)> {
    let mut out = Vec::new();
    for w in b.windows(2) {
        let (p, q) = (f(w[0]), f(w[1]));
        for (k, s) in a.windows(2).enumerate() {
            if s[0][0].min(s[1][0]) > p[0].max(q[0]) || s[0][0].max(s[1][0]) < p[0].min(q[0]) || s[0][1].min(s[1][1]) > p[1].max(q[1]) || s[0][1].max(s[1][1]) < p[1].min(q[1]) {
                continue;
            }
            let (d, e) = (sub(s[1], s[0]), sub(q, p));
            let den = cross(d, e);
            if den.abs() < 1e-9 {
                continue;
            }
            let (t, u) = (cross(sub(p, s[0]), e) / den, cross(sub(p, s[0]), d) / den);
            if (0.0..1.0).contains(&t) && (0.0..1.0).contains(&u) {
                out.push((k, t, den.abs() / (len(d) * len(e)).max(1e-9), add(s[0], mul(d, t))));
            }
        }
    }
    out
}

/// The carriageways of the motorways of a network, where they are neither on bridges nor in
/// tunnels.
pub fn motorways(net: &RoadNet, styles: &HashMap<String, RoadStyle>) -> Vec<Under> {
    if !net.edges.iter().any(|e| e.motorway.is_some()) {
        return Vec::new();
    }
    let shapes = super::lines(net, styles).shapes;
    let shape: HashMap<u64, &super::EdgeShape> = shapes.iter().map(|s| (s.edge, s)).collect();
    let mut out = Vec::new();
    for walk in walks(net, &Lines::of(net)) {
        let mut line: Vec<[f32; 2]> = Vec::new();
        let mut half = 0.0;
        for e in walk {
            let on_ground = e.bridge.is_none() && e.tunnel.is_none();
            if let Some(s) = shape.get(&e.id).filter(|_| on_ground) {
                half = s.half as f32;
                line.extend(s.curve.pts.iter().map(|p| point(*p)));
                line.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01);
            } else if !line.is_empty() {
                out.push(Under { line: std::mem::take(&mut line), half, game: false });
            }
        }
        if line.len() > 1 {
            out.push(Under { line, half, game: false });
        }
    }
    out
}

/// The middles of the motorways of a network, each from end to end.
pub fn middles(net: &RoadNet, styles: &HashMap<String, RoadStyle>) -> Vec<Vec<[f32; 2]>> {
    if !net.edges.iter().any(|e| e.motorway.is_some()) {
        return Vec::new();
    }
    let shapes = super::lines(net, styles).shapes;
    let shape: HashMap<u64, &super::EdgeShape> = shapes.iter().map(|s| (s.edge, s)).collect();
    let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
    for walk in walks(net, &Lines::of(net)) {
        let gap = walk.first().and_then(|e| e.motorway.as_ref()).map_or(16.0, |m| m.gap);
        let mut line: Vec<[f32; 2]> = walk.iter().filter_map(|e| shape.get(&e.id)).flat_map(|s| s.curve.pts.iter().map(|p| point(*p))).collect();
        line.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01);
        if line.len() < 2 {
            continue;
        }
        let line = super::motorway::beside(&line, -gap * 0.5);
        // The other carriageway has the same middle.
        let half = crate::gen::point_along(&line, line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() * 0.5);
        if !out.iter().any(|l| crate::gen::nearest_along(l, half).is_some_and(|n| n.0 < gap * 0.5)) {
            out.push(line);
        }
    }
    out
}

/// The carriageways of a motorway of game parts that lie on the ground.
pub fn carriageways(r: &crate::world::RoadRoute, half: f32) -> Vec<Under> {
    r.lines().into_iter().flat_map(|l| l.on_ground).filter(|l| l.len() > 1).map(|line| Under { line, half, game: true }).collect()
}

impl crate::world::World {
    /// The carriageways of all motorways of the map that lie on the ground.
    pub fn motorways(&self) -> Vec<Under> {
        let width = |family: &str| RoadStyle::of_world(None, &self.custom_roads, &self.road_added, family).width;
        let styles = self.road_net.edges.iter().map(|e| (e.family.clone(), RoadStyle::of_world(None, &self.custom_roads, &self.road_added, &e.family))).collect();
        let mut out = motorways(&self.road_net, &styles);
        for r in self.routes.iter().filter(|r| r.motorway.is_some()) {
            out.extend(carriageways(r, width(&r.family) * 0.5));
        }
        out
    }

    /// Lays a road of the network. Where it crosses a motorway it goes over it on a viaduct, with
    /// slip roads of the road type `slips` when there is one. Gives a part of the road.
    pub fn lay_over(&mut self, styles: &HashMap<String, RoadStyle>, mut path: Path, road: &NewRoad, slips: Option<&str>) -> Option<u64> {
        let under = self.motorways();
        let mut over = path.go_over(&under);
        let made = self.road_net.lay_road(styles, path, road);
        if over.is_empty() {
            return made;
        }
        if let Some(family) = slips {
            let grade = road.grade.or(Some(super::bed::RoadGrade { width: 12.0, ..Default::default() }));
            let slip = NewRoad { family, bridge: road.bridge.clone(), tunnel: road.tunnel.clone(), grade, motorway: None, rail: None };
            for o in &mut over {
                self.road_net.interchange(styles, &under, o, &slip);
            }
        }
        // Motorways of game parts have shaped this ground already.
        let land = self.land_without(&[]);
        self.road_net.raise_over(&self.custom_roads, &over, &land, &|_| None);
        made
    }
}

impl Path {
    /// Takes the path over the motorways it crosses, on straight bridges.
    pub fn go_over(&mut self, under: &[Under]) -> Vec<Over> {
        let points: Vec<P> = self.points.iter().map(|p| f(*p)).collect();
        if points.len() < 2 || under.is_empty() {
            return Vec::new();
        }
        let mut run = vec![0.0];
        for s in points.windows(2) {
            run.push(run[run.len() - 1] + len(sub(s[1], s[0])));
        }
        let long = run[run.len() - 1];
        let at = |t: f64| {
            let k = run.partition_point(|r| *r <= t).clamp(1, run.len() - 1);
            let part = ((t - run[k - 1]) / (run[k] - run[k - 1]).max(1e-9)).clamp(0.0, 1.0);
            add(points[k - 1], mul(sub(points[k], points[k - 1]), part))
        };
        let metres = |l: &[[usize; 2]]| l.iter().map(|b| [run[b[0]], run[b[1]]]).collect::<Vec<_>>();
        let (mut bridges, tunnels) = (metres(&self.bridges), metres(&self.tunnels));
        // Where it crosses, metres along it, with the half width of the road there.
        let mut hits: Vec<(f64, f64, P)> = under.iter().flat_map(|u| crossings(&points, &u.line).into_iter().map(|(k, t, sine, p)| (run[k] + (run[k + 1] - run[k]) * t, u.half as f64 / sine.max(0.35), p, sine)).map(|(t, h, p, s)| (t, h + MARGIN / s.max(0.35), p)).collect::<Vec<_>>()).filter(|h| !tunnels.iter().any(|t| h.0 > t[0] && h.0 < t[1])).collect();
        hits.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut groups: Vec<Vec<(f64, f64, P)>> = Vec::new();
        for h in hits {
            match groups.last_mut().filter(|g| h.0 - g[g.len() - 1].0 < 90.0) {
                Some(g) => g.push(h),
                None => groups.push(vec![h]),
            }
        }
        if groups.is_empty() {
            return Vec::new();
        }
        // Every point with its metres along the way, so new ones find their place.
        let mut all: Vec<(f64, P, bool)> = points.iter().enumerate().map(|(k, p)| (run[k], *p, self.fixed.contains(&k))).collect();
        let mut out = Vec::new();
        for g in groups {
            let (mut a, mut b) = (g[0].0 - g[0].1, g[g.len() - 1].0 + g[g.len() - 1].1);
            // A bridge it has there already is made a part of this one.
            bridges.retain(|s| {
                let same = s[0] < b && s[1] > a;
                if same { (a, b) = (a.min(s[0]), b.max(s[1])); }
                !same
            });
            if a < 1.0 || b > long - 1.0 {
                continue;
            }
            let (c, d) = ((a - STRAIGHT).max(0.0), (b + STRAIGHT).min(long));
            let (from, to) = (at(c), at(d));
            let on = |t: f64| add(from, mul(sub(to, from), (t - c) / (d - c)));
            let (ea, eb) = (on(a), on(b));
            // The feet of its embankments, not past another bridge or tunnel.
            let low = bridges.iter().chain(&tunnels).map(|s| s[1]).filter(|t| *t <= a).fold(0.0, f64::max);
            let high = bridges.iter().chain(&tunnels).map(|s| s[0]).filter(|t| *t >= b).fold(long, f64::min);
            let (fa, fb) = ((a - RAMP as f64).max(low), (b + RAMP as f64).min(high));
            all.retain(|p| p.0 < c - 1.0 || p.0 > d + 1.0);
            all.extend([(c, from, true), (a, ea, true), (b, eb, true), (d, to, true)]);
            for t in [fa, fb] {
                if t < c - 1.0 || t > d + 1.0 {
                    all.push((t, at(t), true));
                }
            }
            all.sort_by(|x, y| x.0.total_cmp(&y.0));
            all.dedup_by(|y, x| (y.0 - x.0).abs() < 0.5 && { x.2 |= y.2; true });
            bridges.push([a, b]);
            out.push(Over { at: g.iter().map(|h| point(h.2)).collect(), ends: [point(ea), point(eb)], feet: [point(at(fa)), point(at(fb))], slips: Vec::new() });
        }
        bridges.sort_by(|a, b| a[0].total_cmp(&b[0]));
        let index = |t: f64| (0..all.len()).min_by(|a, b| (all[*a].0 - t).abs().total_cmp(&(all[*b].0 - t).abs())).unwrap_or(0);
        let indices = |l: &[[f64; 2]]| l.iter().map(|s| s.map(index)).collect::<Vec<_>>();
        (self.bridges, self.tunnels) = (indices(&bridges), indices(&tunnels));
        self.fixed = all.iter().enumerate().filter(|(_, p)| p.2).map(|(k, _)| k).collect();
        self.points = all.iter().map(|p| point(p.1)).collect();
        out
    }
}

impl RoadNet {
    /// Raises the roads that go `over` motorways, so their bridges clear what is under them.
    /// `land` is the ground without the roads of the network; `level` knows the height of
    /// motorways that are not in it.
    pub fn raise_over(&mut self, custom: &[crate::world::CustomRoad], over: &[Over], land: &Heightmap, level: &dyn Fn([f32; 2]) -> Option<f32>) {
        // Each with its two ends, the points of its embankments and their share of the height.
        let mut all: Vec<(&Over, f32, [Vec<(u64, f32)>; 2])> = Vec::new();
        for o in over {
            let [Some(a), Some(b)] = o.ends.map(|p| self.nearest_node(p, 1.5)) else { continue };
            let Some(bridge) = self.edges.iter().find(|e| [(e.a, e.b), (e.b, e.a)].contains(&(a, b)) && e.bridge.is_some()) else { continue };
            let depth = bridge.bridge.as_ref().map_or(1.2, |b| super::bridge::kind(&b.kind).depth());
            let id = bridge.id;
            let ways = [self.embankment(a, id), self.embankment(b, id)];
            all.push((o, depth, ways));
        }
        if all.is_empty() {
            return;
        }
        // Slip roads are level with the motorway where they run beside it, also in a cutting:
        // their points, each with the place on the motorway and its share of that height.
        let mut slips: Vec<(u64, [f32; 2], f32)> = Vec::new();
        for (slip, motorway) in over.iter().flat_map(|o| &o.slips).map(|s| (&s[0], &s[1])) {
            for n in &self.nodes {
                if crate::gen::nearest_along(slip, n.pos).is_none_or(|d| d.0 > 1.0) || self.edges.iter().any(|e| (e.a == n.id || e.b == n.id) && e.motorway.is_some()) {
                    continue;
                }
                let Some((d, t)) = crate::gen::nearest_along(motorway, n.pos).filter(|d| d.0 < 75.0) else { continue };
                let u = ((d - 30.0) / 45.0).clamp(0.0, 1.0);
                slips.push((n.id, crate::gen::point_along(motorway, t), 1.0 - u * u * (3.0 - 2.0 * u)));
            }
        }
        let touched: HashSet<u64> = all.iter().flat_map(|o| &o.2).flatten().map(|n| n.0).collect();
        for e in self.edges.iter_mut().filter(|e| touched.contains(&e.a) && touched.contains(&e.b) && e.bridge.is_none() && e.tunnel.is_none()) {
            e.grade.get_or_insert_with(|| super::bed::RoadGrade { width: 12.0, ..Default::default() }).off = false;
        }
        slips.retain(|s| !touched.contains(&s.0));
        for n in self.nodes.iter_mut().filter(|n| touched.contains(&n.id) || slips.iter().any(|s| s.0 == n.id)) {
            n.raise = 0.0;
        }
        for round in 0..3 {
            let mut ground = land.clone();
            super::bed::apply(&mut ground, &super::bed::beds_with(self, custom, land), land.full_rect());
            let mut by: HashMap<u64, f32> = HashMap::new();
            for (o, depth, ways) in &all {
                let under = o.at.iter().map(|p| level(*p).unwrap_or_else(|| ground.sample(p[0], p[1]))).fold(f32::MIN, f32::max);
                for (end, way) in o.ends.iter().zip(ways) {
                    let more = under + CLEAR + depth - ground.sample(end[0], end[1]);
                    for (n, share) in way {
                        if self.node(*n).is_some_and(|n| n.held().is_some()) {
                            continue;
                        }
                        let e = by.entry(*n).or_insert(f32::MIN);
                        *e = e.max(more * share);
                    }
                }
            }
            for n in &mut self.nodes {
                if let Some(more) = by.get(&n.id) {
                    n.raise = ((n.raise + more) * 100.0).round().max(0.0) / 100.0;
                }
            }
            if round == 0 {
                for (id, p, share) in &slips {
                    let parts = level(*p);
                    let want = parts.unwrap_or_else(|| ground.sample(p[0], p[1]));
                    if let Some(n) = self.node_mut(*id) {
                        if parts.is_some() && *share > 0.99 {
                            n.held = Some([n.pos[0], n.pos[1], want]);
                            continue;
                        }
                        n.raise = ((want - ground.sample(n.pos[0], n.pos[1])) * share * 100.0).round() / 100.0;
                    }
                }
            }
        }
    }

    /// The points of the road on from `node`, away from `bridge`, as far as an embankment
    /// reaches, each with its share of the height.
    fn embankment(&self, node: u64, bridge: u64) -> Vec<(u64, f32)> {
        let mut out = vec![(node, 1.0)];
        let (mut at, mut came, mut run) = (node, bridge, 0.0f32);
        loop {
            let Some(here) = self.node(at).map(|n| n.pos) else { break };
            let other = |e: &super::NetEdge| if e.a == at { e.b } else { e.a };
            let way = |e: &super::NetEdge| self.node(other(e)).map(|n| [n.pos[0] - here[0], n.pos[1] - here[1]]);
            let Some(back) = self.edge(came).and_then(way) else { break };
            // Straight on.
            let turn = |e: &super::NetEdge| way(e).map_or(1.0, |w| (w[0] * back[0] + w[1] * back[1]) / (w[0].hypot(w[1]) * back[0].hypot(back[1])).max(1e-3));
            let on = self.edges.iter().filter(|e| (e.a == at || e.b == at) && e.id != came && e.motorway.is_none() && e.bridge.is_none() && e.tunnel.is_none()).min_by(|x, y| turn(x).total_cmp(&turn(y)));
            let Some(e) = on else { break };
            run += way(e).map_or(0.0, |w| w[0].hypot(w[1]));
            (at, came) = (other(e), e.id);
            if run >= RAMP - 1.0 || out.iter().any(|n| n.0 == at) {
                break;
            }
            let t = run / RAMP;
            out.push((at, 1.0 - t * t * (3.0 - 2.0 * t)));
        }
        out
    }

    /// The way of one slip road between a road that goes `over` a motorway and the carriageway on
    /// the side of its end `k`: off the motorway before the bridge, or (`joins`) on to it behind.
    /// None where the motorway is on a bridge or in a tunnel there, or ends.
    fn slip_road(&self, styles: &HashMap<String, RoadStyle>, under: &[Under], over: &Over, half: f32, k: usize, joins: bool) -> Option<(Path, Vec<[f32; 2]>)> {
        let bridge = over.ends.map(f);
        let near = |u: &Under| crossings(&bridge, &u.line).first().map(|c| (len(sub(c.3, bridge[k])), c.3));
        let (u, (_, at)) = under.iter().filter_map(|u| Some((u, near(u)?))).min_by(|a, b| a.1 .0.total_cmp(&b.1 .0))?;
        let (_, t) = crate::gen::nearest_along(&u.line, point(at))?;
        let long: f32 = u.line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
        let mut d = if joins { t + SLIP as f32 } else { t - SLIP as f32 };
        if !u.game {
            // Rather at a point the carriageway has: the slip road across the motorway may have
            // made one here.
            let own = self.nearest_node(crate::gen::point_along(&u.line, d), 30.0).filter(|n| self.edges.iter().any(|e| (e.a == *n || e.b == *n) && e.motorway.is_some()));
            if let Some((_, there)) = own.and_then(|n| crate::gen::nearest_along(&u.line, self.node(n)?.pos)).filter(|n| n.0 < 1.0) {
                d = there;
            }
        }
        if d < 40.0 || d > long - 40.0 {
            return None;
        }
        let (a, b) = (f(crate::gen::point_along(&u.line, d - 2.0)), f(crate::gen::point_along(&u.line, d + 2.0)));
        let way = mul(sub(b, a), 1.0 / len(sub(b, a)).max(1e-6));
        let mut start = f(crate::gen::point_along(&u.line, d));
        let foot = f(over.feet[k]);
        let side = if dot(sub(foot, start), left(way)) > 0.0 { left(way) } else { mul(left(way), -1.0) };
        if u.game {
            // Beside a carriageway of game parts it begins at its edge.
            start = add(start, mul(side, (u.half + half) as f64 - 0.6));
        } else {
            self.road_at(styles, point(start), 2.0)?;
        }
        // Away from the motorway at a gentle angle, and along it into the other road.
        let ahead = if joins { mul(way, -1.0) } else { way };
        let far = len(sub(foot, start));
        let out = add(mul(ahead, 0.978), mul(side, 0.208));
        let (p1, p2) = (add(start, mul(out, far * 0.42)), sub(foot, mul(ahead, far * 0.34)));
        let mut points: Vec<[f32; 2]> = (0..=40).map(|i| {
            let t = i as f64 / 40.0;
            let u = 1.0 - t;
            point(add(add(mul(start, u * u * u), mul(p1, 3.0 * u * u * t)), add(mul(p2, 3.0 * u * t * t), mul(foot, t * t * t))))
        }).collect();
        // It runs the way its traffic goes.
        if joins {
            points.reverse();
        }
        let last = points.len() - 1;
        // Beside the motorway it has points close together, so it follows its height.
        let from = |p: &[f32; 2]| (p[0] - start[0] as f32).hypot(p[1] - start[1] as f32);
        let mut fixed: std::collections::BTreeSet<usize> = [0, last].into();
        for m in [25.0, 50.0, 75.0, 100.0, 130.0, 160.0] {
            fixed.extend((0..=last).min_by(|a, b| (from(&points[*a]) - m).abs().total_cmp(&(from(&points[*b]) - m).abs())));
        }
        let beside = (-20..=20).map(|k| crate::gen::point_along(&u.line, (d + k as f32 * 20.0).clamp(0.0, long))).collect();
        Some((Path { points, fixed, tolerance: 0.6, ..Default::default() }, beside))
    }

    /// Lays the slip roads that join the road that goes `over` a motorway to it, four where there
    /// is room. Gives their ways.
    pub fn interchange(&mut self, styles: &HashMap<String, RoadStyle>, under: &[Under], over: &mut Over, road: &NewRoad) -> Vec<Path> {
        let half = styles.get(road.family).map_or_else(|| RoadStyle::builtin(road.family).width, |s| s.width) * 0.5;
        let mut out = Vec::new();
        for (k, joins) in [(0, false), (0, true), (1, false), (1, true)] {
            if let Some((path, beside)) = self.slip_road(styles, under, over, half, k, joins) {
                self.lay_road(styles, path.clone(), road);
                over.slips.push([path.points.clone(), beside]);
                out.push(path);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::super::motorway::Make;
    use super::*;

    fn road(family: &str) -> NewRoad<'_> {
        NewRoad { family, bridge: Default::default(), tunnel: Default::default(), grade: Some(super::super::bed::RoadGrade { width: 12.0, ..Default::default() }), motorway: None, rail: None }
    }

    /// A motorway from west to east, and a road that crosses it, a little askew.
    fn crossed() -> (RoadNet, Vec<Over>) {
        let mut net = RoadNet::default();
        let styles = HashMap::new();
        net.lay_motorway(&styles, Path::along(vec![[100.0, 1000.0], [1000.0, 1000.0], [1900.0, 1000.0]]), &road("asf1"), &Make::default()).unwrap();
        let mut path = Path { joins: true, ..Path::along(vec![[950.0, 500.0], [980.0, 800.0], [1020.0, 1200.0], [1050.0, 1500.0]]) };
        let over = path.go_over(&motorways(&net, &styles));
        net.lay_road(&styles, path, &road("asf2")).unwrap();
        (net, over)
    }

    #[test]
    fn a_road_goes_over_a_motorway_high_enough() {
        let (mut net, over) = crossed();
        assert_eq!(over.len(), 1);
        assert_eq!(over[0].at.len(), 2);
        let bridges: Vec<_> = net.edges.iter().filter(|e| e.bridge.is_some()).collect();
        assert_eq!(bridges.len(), 1);
        assert!(net.nodes.iter().all(|n| net.degree(n.id) < 3), "they do not join");
        // Over hilly ground.
        let mut land = Heightmap::new(256, 256, 8.0, 50.0);
        for k in 0..land.data.len() {
            land.data[k] += ((k % 256) as f32 * 0.09).sin() * 3.0 + ((k / 256) as f32 * 0.13).cos() * 2.0;
        }
        net.raise_over(&[], &over, &land, &|_| None);
        let mut shaped = land.clone();
        let beds = super::super::bed::beds(&net, &land);
        super::super::bed::apply(&mut shaped, &beds, land.full_rect());
        let [a, b] = over[0].ends.map(|p| shaped.sample(p[0], p[1]));
        for (k, p) in over[0].at.iter().enumerate() {
            let t = (k as f32 + 1.0) / 3.0;
            let free = a + (b - a) * t - 1.2 - shaped.sample(p[0], p[1]);
            assert!((5.0..7.5).contains(&free), "{free} m free");
        }
        // The embankment does not reach the motorway, and climbs gently.
        for (e, p) in over[0].ends.iter().zip([over[0].at[0], over[0].at[1]]) {
            let d = [e[0] - p[0], e[1] - p[1]];
            let l = d[0].hypot(d[1]);
            let edge = [p[0] + d[0] / l * 7.0, p[1] + d[1] / l * 7.0];
            let (there, here) = (shaped.sample(edge[0], edge[1]), shaped.sample(p[0], p[1]));
            assert!((there - here).abs() < 1.0, "{there} beside {here}");
        }
        let lay = super::super::layout(&net, &HashMap::new());
        for s in lay.edges.iter().filter(|s| net.edge(s.edge).is_some_and(|e| e.family == "asf2" && e.bridge.is_none())) {
            let n = (s.curve.length() / 10.0) as usize;
            for k in 1..=n {
                let [p, q] = [k - 1, k].map(|k| s.curve.at(k as f64 * 10.0).0).map(|p| shaped.sample(p[0] as f32, p[1] as f32));
                assert!((q - p).abs() < 1.5, "{} % at {k}", (q - p).abs() * 10.0);
            }
        }
    }

    #[test]
    fn slip_roads_join_the_foot_of_the_embankment_and_the_motorway() {
        let (mut net, mut over) = crossed();
        let styles = HashMap::new();
        let under = motorways(&net, &styles);
        assert_eq!(under.len(), 2);
        assert_eq!(net.interchange(&styles, &under, &mut over[0], &road("asf3")).len(), 4);
        for p in over[0].feet {
            let n = net.nearest_node(p, 1.0).unwrap();
            assert_eq!(net.degree(n), 4, "the road and two slip roads");
        }
        // The carriageways still know each other: each new point has one beside it.
        for e in net.edges.iter().filter(|e| e.motorway.is_some()) {
            assert_eq!(net.other_carriageway(&[e.id]).len(), 1);
        }
        // Each runs with the traffic: off the motorway before the bridge, on to it behind.
        let slips: Vec<_> = net.whole_roads().into_iter().filter(|r| r.family == "asf3").collect();
        assert_eq!(slips.len(), 4);
        for s in &slips {
            let ends = [s.line[0], s.line[s.line.len() - 1]];
            let m = ends.iter().position(|p| (p[1] - 1000.0).abs() < 12.0).unwrap();
            let right = ends[m][1] < 1000.0;
            let ahead = if right { ends[m][0] > 1000.0 } else { ends[m][0] < 1000.0 };
            assert_eq!(m == 1, ahead, "{ends:?}");
        }
    }

    #[test]
    fn a_road_drawn_across_a_motorway_goes_over_it() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("test", 256, 8.0), 50.0);
        w.road_net.lay_motorway(&HashMap::new(), Path::along(vec![[100.0, 1000.0], [1000.0, 1000.0], [1900.0, 1000.0]]), &road("asf1"), &Make::default()).unwrap();
        w.lay_road_beds();
        let drawn = || Path { joins: true, ..Path::along(vec![[1000.0, 500.0], [1000.0, 1500.0]]) };
        let mut plain = w.clone();
        plain.lay_over(&HashMap::new(), drawn(), &road("asf2"), None).unwrap();
        plain.lay_road_beds();
        let bridge = plain.road_net.edges.iter().find(|e| e.bridge.is_some()).unwrap();
        for n in [bridge.a, bridge.b] {
            let p = plain.road_net.node(n).unwrap().pos;
            assert!((plain.height.sample(p[0], p[1]) - 50.0 - CLEAR - 1.2).abs() < 0.6);
        }
        assert!((plain.height.sample(1000.0, 1000.0) - 50.0).abs() < 0.1);
        w.lay_over(&HashMap::new(), drawn(), &road("asf2"), Some("asf3")).unwrap();
        assert_eq!(w.road_net.whole_roads().iter().filter(|r| r.family == "asf3").count(), 4);
    }

    #[test]
    fn a_bridge_the_search_found_is_made_longer_and_others_stay() {
        let under = [Under { line: vec![[0.0, 500.0], [1000.0, 500.0]], half: 6.0, game: false }, Under { line: vec![[1000.0, 516.0], [0.0, 516.0]], half: 6.0, game: true }];
        let points: Vec<[f32; 2]> = (0..=100).map(|k| [500.0, k as f32 * 10.0]).collect();
        let mut p = Path { points, fixed: [0, 20, 23, 49, 53, 100].into(), bridges: vec![[20, 23], [49, 53]], tolerance: 1.0, joins: true, ..Default::default() };
        let over = p.go_over(&under);
        assert_eq!(over.len(), 1);
        let at = |k: usize| p.points[k][1];
        assert_eq!(p.bridges.iter().map(|b| b.map(at)).collect::<Vec<_>>(), [[200.0, 230.0], [470.0, 546.0]]);
        assert_eq!(over[0].feet[0][1], 340.0);
        assert!(p.bridges.iter().flatten().all(|k| p.fixed.contains(k)));
        // In a tunnel under it nothing changes.
        let mut t = Path { points: vec![[500.0, 0.0], [500.0, 400.0], [500.0, 600.0], [500.0, 900.0]], fixed: (0..4).collect(), tunnels: vec![[1, 2]], ..Default::default() };
        let same = t.clone();
        assert!(t.go_over(&under).is_empty() && t == same);
    }
}
