//! Motorways: two one-way roads side by side with a strip of grass between them.
//!
//! Each carriageway is a road of its own (`asf1` as a rule, whose dashed middle line makes two
//! lanes) running the way its traffic goes, so the other one is always on its left. Both know
//! that they belong together ([`Motorway::pair`]), and what is changed on one is brought to the
//! other by [`RoadNet::follow_motorways`]. All else, such as slip roads, bridges, tunnels and the
//! ground under them, works as for any road. Older versions show two roads of their own.
//!
//! The crash barrier of the base game, `misc_crashbarrier.p3d`, is 7.05 m long. It runs from its
//! origin towards -X with the rail towards +Z, and the game lays it along the slope of the ground.
use super::route::{NewRoad, Path};
use super::signs::PlacedSign;
use super::{add, dot, left, len, mul, sub, Layout, NetEdge, RoadNet, RoadStyle, P};
use crate::terrain::Heightmap;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

const BARRIER: &str = r"dz\structures\residential\misc\misc_crashbarrier.p3d";
/// Metres from one barrier to the next: a little less than one is long.
const STEP: f64 = 7.0;
/// Metres from the edge of the road to a barrier.
const BESIDE: f64 = 0.7;
/// How far, in metres, a point may be from where the other carriageway should have it.
const NEAR: f32 = 2.5;
/// Metres over which the carriageways come together where a motorway becomes one road.
const TAPER: f32 = 90.0;

/// What a road that is a carriageway of a motorway knows about it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Motorway {
    /// The same for both carriageways.
    pub pair: u64,
    /// Metres from the middle of one carriageway to the middle of the other.
    pub gap: f32,
    /// Crash barriers on the side of the other carriageway.
    pub middle: bool,
    /// Crash barriers on the outer side.
    pub sides: bool,
    /// Those only where the ground beside the road is this many metres lower; 0 for everywhere.
    pub bank: f32,
}

impl Default for Motorway {
    fn default() -> Self {
        Motorway { pair: 0, gap: 16.0, middle: true, sides: true, bank: 1.5 }
    }
}

/// How new motorways are made.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Make {
    /// Metres of grass between the carriageways.
    pub strip: f32,
    pub middle: bool,
    pub sides: bool,
    pub bank: f32,
}

impl Default for Make {
    fn default() -> Self {
        let m = Motorway::default();
        Make { strip: 4.0, middle: m.middle, sides: m.sides, bank: m.bank }
    }
}

/// The road type of new carriageways.
pub const FAMILY: &str = "asf1";

/// How the line of a motorway is searched: gentle climbs and bends, and in return deeper cuttings,
/// higher embankments, longer bridges and tunnels than other roads.
pub fn routing() -> dayz_road_tool::document::RoutingSettings {
    dayz_road_tool::document::RoutingSettings {
        max_grade: 5.0, slope_weight: 3.0, cell: 30.0, min_radius: 250.0, tolerance: 14.0, max_cut: 12.0, max_fill: 12.0,
        bridge_height: 40.0, bridge_max: 500.0, bridge_over_forbidden: true, bridge_weight: 2.5, tunnel_max: 600.0, ..Default::default()
    }
}

impl Make {
    /// The strip two bridges or tunnels side by side need at least.
    pub const LEAST: f32 = 3.0;

    /// How the motorway `m`, with carriageways this wide, is made.
    pub fn of(m: &Motorway, width: f32) -> Make {
        Make { strip: m.gap - width, middle: m.middle, sides: m.sides, bank: m.bank }
    }

    pub fn motorway(&self, pair: u64, width: f32) -> Motorway {
        Motorway { pair, gap: width + self.strip.max(Self::LEAST), middle: self.middle, sides: self.sides, bank: self.bank }
    }
}

/// `line` moved `by` metres to the right of the way it runs, point by point.
pub fn beside(line: &[[f32; 2]], by: f32) -> Vec<[f32; 2]> {
    crate::gen::prepare_line(line, &crate::library::LineOptions { mode: crate::library::LineMode::Polyline, offset: by })
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Where a point goes `by` metres to the left on a line that comes from `before` and goes on to
/// `after`; none where it turns back, as at the end of a motorway.
fn left_of(p: [f32; 2], before: Option<[f32; 2]>, after: Option<[f32; 2]>, by: f32) -> Option<[f32; 2]> {
    let f = |p: [f32; 2]| [p[0] as f64, p[1] as f64];
    let way = |a: [f32; 2], b: [f32; 2]| { let d = sub(f(b), f(a)); let l = len(d); (l > 1e-3).then(|| mul(d, 1.0 / l)) };
    let (a, b) = (before.and_then(|q| way(q, p)), after.and_then(|q| way(p, q)));
    let (a, b) = (a.or(b)?, b.or(a)?);
    if dot(a, b) < 0.0 {
        return None;
    }
    let m = add(a, b);
    let m = mul(m, 1.0 / len(m));
    // Lengthened at a bend, so straight parts keep their distance.
    let q = add(f(p), mul(left(m), by as f64 / dot(m, a).max(0.5)));
    Some([q[0] as f32, q[1] as f32])
}

/// The points of the carriageways and how they are joined.
pub(super) struct Lines<'a> {
    net: &'a RoadNet,
    /// The motorway roads that come to a point and leave it.
    into: HashMap<u64, Vec<&'a NetEdge>>,
    out: HashMap<u64, Vec<&'a NetEdge>>,
    pos: HashMap<u64, [f32; 2]>,
}

impl<'a> Lines<'a> {
    pub(super) fn of(net: &'a RoadNet) -> Lines<'a> {
        let (mut into, mut out): (HashMap<u64, Vec<&NetEdge>>, HashMap<u64, Vec<&NetEdge>>) = Default::default();
        for e in net.edges.iter().filter(|e| e.motorway.is_some()) {
            into.entry(e.b).or_default().push(e);
            out.entry(e.a).or_default().push(e);
        }
        Lines { net, into, out, pos: net.nodes.iter().map(|n| (n.id, n.pos)).collect() }
    }

    /// The part of the same carriageway before point `n` and the one after it.
    fn at(&self, n: u64) -> [Option<&'a NetEdge>; 2] {
        [&self.into, &self.out].map(|m| m.get(&n).and_then(|l| l.first().copied()))
    }

    fn motorway(&self, n: u64) -> Option<&'a Motorway> {
        let [a, b] = self.at(n);
        a.or(b)?.motorway.as_ref()
    }

    /// Where the other carriageway should have its point beside point `n`.
    fn beside(&self, n: u64) -> Option<[f32; 2]> {
        let [a, b] = self.at(n);
        let gap = self.motorway(n)?.gap;
        left_of(*self.pos.get(&n)?, a.and_then(|e| self.pos.get(&e.a)).copied(), b.and_then(|e| self.pos.get(&e.b)).copied(), gap)
    }

    /// The point of the other carriageway beside point `n`.
    fn twin(&self, n: u64) -> Option<u64> {
        let (at, pair) = (self.beside(n)?, self.motorway(n)?.pair);
        let near = |id: &u64| self.pos.get(id).map_or(f32::MAX, |p| apart(*p, at));
        let ids = self.into.keys().chain(self.out.keys());
        ids.copied().filter(|id| *id != n && near(id) < NEAR && self.motorway(*id).is_some_and(|m| m.pair == pair)).min_by(|a, b| near(a).total_cmp(&near(b)))
    }

    /// The part of the other carriageway beside `e`.
    fn twin_part(&self, e: &NetEdge) -> Option<&'a NetEdge> {
        let (a, b) = (self.twin(e.a)?, self.twin(e.b)?);
        self.net.edges.iter().find(|x| x.a == b && x.b == a && x.motorway.is_some())
    }
}

/// What both carriageways have alike.
fn alike(e: &NetEdge) -> (&str, &Option<super::bridge::Bridge>, &Option<super::tunnel::Tunnel>, Option<super::bed::RoadGrade>, Option<&Motorway>) {
    (&e.family, &e.bridge, &e.tunnel, e.grade, e.motorway.as_ref())
}

fn make_alike(e: &mut NetEdge, like: &NetEdge) {
    (e.family, e.bridge, e.tunnel, e.grade, e.motorway) = (like.family.clone(), like.bridge.clone(), like.tunnel.clone(), like.grade, like.motorway.clone());
}

impl RoadNet {
    /// Lays a motorway along `path`, which is the middle of its grass strip. Where it begins or
    /// ends at the end of another motorway it goes on from it, and where that is on a road its
    /// carriageways come together there. Gives the last part of the right carriageway.
    pub fn lay_motorway(&mut self, styles: &HashMap<String, RoadStyle>, mut path: Path, road: &NewRoad, make: &Make) -> Option<u64> {
        path.keep_to_line(road.family);
        let at: HashMap<usize, usize> = path.fixed.iter().enumerate().map(|(new, old)| (*old, new)).collect();
        // A bridge begins and ends at points that are kept.
        let kept = |l: &[[usize; 2]]| l.iter().filter_map(|b| Some([*at.get(&b[0])?, *at.get(&b[1])?])).collect::<Vec<_>>();
        let (bridges, tunnels) = (kept(&path.bridges), kept(&path.tunnels));
        let mut axis: Vec<[f32; 2]> = path.fixed.iter().map(|k| path.points[*k]).collect();
        axis.dedup_by(|a, b| apart(*a, *b) < 0.5 && bridges.is_empty() && tunnels.is_empty());
        if axis.len() < 2 {
            return None;
        }
        let width = styles.get(road.family).map_or_else(|| RoadStyle::builtin(road.family).width, |s| s.width);
        let mut m = make.motorway(self.new_id(), width);
        let ends = [0, axis.len() - 1].map(|k| self.motorway_end(axis[k]));
        for (k, end) in ends.iter().enumerate() {
            if let Some((middle, _, other)) = end {
                let n = axis.len() - 1;
                axis[if k == 0 { 0 } else { n }] = *middle;
                // It is the same motorway then.
                (m.pair, m.gap) = (other.pair, other.gap);
            }
        }
        // Where it meets a road, the middle of the strip is a point of both carriageways.
        let meets = [0, axis.len() - 1].map(|k| ends[(k > 0) as usize].is_none() && (self.nearest_node(axis[k], 0.75).is_some() || self.road_at(styles, axis[k], 0.75).is_some()));
        let mut made = None;
        for right in [true, false] {
            let mut line = beside(&axis, if right { m.gap * 0.5 } else { -m.gap * 0.5 });
            let last = line.len() - 1;
            for (k, end) in ends.iter().enumerate() {
                let i = if k == 0 { 0 } else { last };
                if let Some((_, points, _)) = end {
                    line[i] = if apart(points[0], line[i]) < apart(points[1], line[i]) { points[0] } else { points[1] };
                }
            }
            let mut drop: HashSet<usize> = HashSet::new();
            for k in 0..2 {
                if !meets[k] { continue; }
                let i = if k == 0 { 0 } else { last };
                line[i] = axis[i];
                // Points close by would bend it back out to its own line.
                let inner: Vec<usize> = (1..last).filter(|j| apart(axis[*j], axis[i]) < TAPER && !bridges.iter().chain(&tunnels).any(|b| (b[0]..=b[1]).contains(j))).collect();
                if inner.len() < last - 1 { drop.extend(inner); }
            }
            let keep: Vec<usize> = (0..=last).filter(|i| !drop.contains(i)).collect();
            let new = |i: usize| keep.iter().position(|k| *k == i);
            let again = |l: &[[usize; 2]]| l.iter().filter_map(|b| Some([new(b[0])?, new(b[1])?])).collect::<Vec<_>>();
            let mut one = Path { bridges: again(&bridges), tunnels: again(&tunnels), ..Path::along(keep.iter().map(|k| line[*k]).collect()) };
            if !right {
                // Its traffic goes the other way.
                let n = one.points.len() - 1;
                one.points.reverse();
                for b in one.bridges.iter_mut().chain(&mut one.tunnels) {
                    *b = [n - b[1], n - b[0]];
                }
            }
            let last = self.lay_road(styles, one, &NewRoad { motorway: Some(m.clone()), ..road.clone() });
            if right { made = last; }
        }
        made
    }

    /// The end of a motorway at `p`: the middle of its strip there, the ends of its two
    /// carriageways, and what it is.
    pub fn motorway_end(&self, p: [f32; 2]) -> Option<([f32; 2], [[f32; 2]; 2], Motorway)> {
        let lines = Lines::of(self);
        let end = |n: &u64| lines.motorway(*n).filter(|_| lines.at(*n).iter().flatten().count() == 1);
        let near = |n: &u64| lines.pos.get(n).map_or(f32::MAX, |q| apart(*q, p));
        let ids: HashSet<u64> = lines.into.keys().chain(lines.out.keys()).copied().collect();
        let first = ids.into_iter().filter(|n| end(n).is_some_and(|m| near(n) < m.gap * 0.5 + 6.0)).min_by(|a, b| near(a).total_cmp(&near(b)).then(a.cmp(b)))?;
        let twin = lines.twin(first).filter(|t| end(t).is_some())?;
        let (a, b) = (*lines.pos.get(&first)?, *lines.pos.get(&twin)?);
        Some(([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], [a, b], end(&first)?.clone()))
    }

    /// The parts of the other carriageways beside `parts`.
    pub fn other_carriageway(&self, parts: &[u64]) -> Vec<u64> {
        if !parts.iter().any(|p| self.edge(*p).is_some_and(|e| e.motorway.is_some())) {
            return Vec::new();
        }
        let lines = Lines::of(self);
        parts.iter().filter_map(|p| Some(lines.twin_part(self.edge(*p).filter(|e| e.motorway.is_some())?)?.id)).filter(|e| !parts.contains(e)).collect()
    }

    /// Makes the motorway road `edge` is a part of as `m` says. The carriageway with `edge` stays
    /// where it is.
    pub fn set_motorway(&mut self, edge: u64, m: &Motorway) {
        let lines = Lines::of(self);
        let Some(e) = self.edge(edge).filter(|e| e.motorway.is_some()) else { return };
        // The points of this carriageway, both ways from here.
        let mut nodes: Vec<u64> = vec![e.a, e.b];
        for ahead in [false, true] {
            let mut at = if ahead { e.b } else { e.a };
            while let Some(next) = lines.at(at)[ahead as usize].map(|e| if ahead { e.b } else { e.a }).filter(|n| !nodes.contains(n)) {
                nodes.push(next);
                at = next;
            }
        }
        let twins: Vec<(u64, u64)> = nodes.iter().filter_map(|n| Some((*n, lines.twin(*n)?))).collect();
        let pair = e.motorway.as_ref().map(|m| m.pair);
        for e in &mut self.edges {
            if e.motorway.as_ref().is_some_and(|x| Some(x.pair) == pair) {
                e.motorway = Some(m.clone());
            }
        }
        let lines = Lines::of(self);
        let to: Vec<(u64, [f32; 2])> = twins.iter().filter_map(|(n, t)| Some((*t, lines.beside(*n)?))).collect();
        for (t, at) in to {
            if let Some(t) = self.node_mut(t) {
                t.pos = at;
            }
        }
    }

    /// The part of the other carriageway beside each part of a motorway.
    pub fn motorway_pairs(&self) -> HashMap<u64, u64> {
        let lines = Lines::of(self);
        if lines.into.is_empty() {
            return HashMap::new();
        }
        self.edges.iter().filter(|e| e.motorway.is_some()).filter_map(|e| Some((e.id, lines.twin_part(e)?.id))).collect()
    }

    /// Brings what was changed on one carriageway of a motorway since `before` to the other:
    /// points moved, raised, added or taken away, and how the road is made. What was changed on
    /// both stays as it is. True when something had to follow.
    pub fn follow_motorways(&mut self, before: &RoadNet) -> bool {
        if !self.edges.iter().chain(&before.edges).any(|e| e.motorway.is_some()) {
            return false;
        }
        let was = Lines::of(before);
        let raised = |n: &RoadNet| n.nodes.iter().map(|n| (n.id, (n.pos, n.raise))).collect::<HashMap<_, _>>();
        let (old, new) = (raised(before), raised(self));
        let changed: HashSet<u64> = new.iter().filter(|(id, v)| old.get(id) != Some(v)).map(|(id, _)| *id).collect();
        let mut done = false;

        // Points taken away. One that carries another road, such as a slip road, stays.
        for n in old.keys().filter(|n| !new.contains_key(n) && was.motorway(**n).is_some()) {
            let Some(t) = was.twin(*n).filter(|t| new.contains_key(t)) else { continue };
            if self.edges.iter().all(|e| (e.a != t && e.b != t) || e.motorway.is_some()) {
                self.remove_node(t);
                done = true;
            }
        }
        // Points moved: the next ones along the road follow the bend.
        let now = Lines::of(self);
        let mut moved: HashSet<u64> = HashSet::new();
        for n in &changed {
            if now.motorway(*n).is_some() {
                moved.insert(*n);
                moved.extend(now.at(*n)[0].map(|e| e.a));
                moved.extend(now.at(*n)[1].map(|e| e.b));
            }
        }
        let mut to: Vec<(u64, [f32; 2], f32)> = Vec::new();
        let mut added: Vec<(u64, [f32; 2])> = Vec::new();
        for n in moved {
            let Some(at) = now.beside(n) else { continue };
            match old.get(&n).map(|_| was.twin(n)) {
                Some(Some(t)) if !changed.contains(&t) && new.contains_key(&t) => to.push((t, at, new[&n].1)),
                None if now.twin(n).is_none() => added.push((n, at)),
                _ => {}
            }
        }
        added.sort_by_key(|a| a.0);
        for (t, at, raise) in to {
            if let Some(n) = self.node_mut(t).filter(|n| apart(n.pos, at) > 0.01 || n.raise != raise) {
                (n.pos, n.raise) = (at, raise);
                done = true;
            }
        }
        for (n, at) in added {
            done |= self.add_beside(n, at);
        }

        // How the road is made.
        let now = Lines::of(self);
        let made: HashMap<u64, &NetEdge> = before.edges.iter().map(|e| (e.id, e)).collect();
        let differs = |e: &NetEdge| made.get(&e.id).is_some_and(|b| alike(b) != alike(e));
        let like: Vec<(u64, NetEdge)> = self.edges.iter().filter(|e| e.motorway.is_some() && differs(e)).filter_map(|e| {
            let t = now.twin_part(e)?;
            (!differs(t) && alike(t) != alike(e)).then(|| (t.id, e.clone()))
        }).collect();
        for (t, e) in like {
            if let Some(t) = self.edges.iter_mut().find(|x| x.id == t) {
                make_alike(t, &e);
                done = true;
            }
        }
        done
    }

    /// Where the other carriageway should have a point beside point `n` of a motorway, if it has
    /// none.
    pub(super) fn beside_motorway(&self, n: u64) -> Option<[f32; 2]> {
        if !self.edges.iter().any(|e| (e.a == n || e.b == n) && e.motorway.is_some()) {
            return None;
        }
        let lines = Lines::of(self);
        lines.beside(n).filter(|_| lines.twin(n).is_none())
    }

    /// Gives the other carriageway a point at `at`, beside the new point `n`.
    pub(super) fn add_beside(&mut self, n: u64, at: [f32; 2]) -> bool {
        let lines = Lines::of(self);
        let [a, b] = lines.at(n);
        let (ta, tb) = (a.and_then(|e| lines.twin(e.a)), b.and_then(|e| lines.twin(e.b)));
        let raise = self.node(n).map_or(0.0, |n| n.raise);
        let through = ta.zip(tb).and_then(|(ta, tb)| self.edges.iter().find(|e| e.a == tb && e.b == ta && e.motorway.is_some())).map(|e| e.id);
        let made = match (through, ta, tb) {
            // In the middle of a part.
            (Some(e), ..) => self.split_edge(e, at),
            // Beyond an end.
            (None, Some(t), None) | (None, None, Some(t)) => {
                let Some(like) = a.or(b).cloned() else { return false };
                let new = self.add_node(at);
                let ends = if ta.is_some() { (new, t) } else { (t, new) };
                let Some(e) = self.connect(ends.0, ends.1, &like.family) else { return false };
                if let Some(e) = self.edges.iter_mut().find(|x| x.id == e) { make_alike(e, &like); }
                Some(new)
            }
            _ => None,
        };
        let Some(made) = made.and_then(|m| self.node_mut(m)) else { return false };
        made.raise = raise;
        true
    }
}

/// The carriageways of a network, each as its parts in the order the traffic passes them.
pub(super) fn walks<'a>(net: &'a RoadNet, lines: &Lines<'a>) -> Vec<Vec<&'a NetEdge>> {
    let pair = |e: &NetEdge| e.motorway.as_ref().map(|m| m.pair);
    let first = net.edges.iter().filter(|e| e.motorway.is_some() && lines.at(e.a)[0].is_none_or(|b| lines.beside(e.a).is_none() || pair(b) != pair(e)));
    first.map(|start| {
        let (mut out, mut e, mut seen) = (Vec::new(), Some(start), HashSet::new());
        while let Some(x) = e.filter(|x| seen.insert(x.id)) {
            out.push(x);
            e = lines.at(x.b)[1].filter(|_| lines.beside(x.b).is_some());
        }
        out
    }).collect()
}

/// The crash barriers of the motorways of a network. None stand on bridges and in tunnels, which
/// have sides of their own, nor where another road comes on to the carriageway.
pub fn barriers(net: &RoadNet, lay: &Layout, land: Option<&Heightmap>) -> Vec<PlacedSign> {
    if !net.edges.iter().any(|e| e.motorway.is_some()) {
        return Vec::new();
    }
    let lines = Lines::of(net);
    let shapes: HashMap<u64, &super::EdgeShape> = lay.edges.iter().map(|s| (s.edge, s)).collect();
    // Which roads are near a place, by the squares of the map motorways run through.
    const SQUARE: f64 = 50.0;
    let mut near: HashMap<(i32, i32), HashSet<u64>> = HashMap::new();
    let square = |p: P| ((p[0] / SQUARE).floor() as i32, (p[1] / SQUARE).floor() as i32);
    let around = |p: P| { let (i, j) = square(p); (0..9).map(move |k| (i + k % 3 - 1, j + k / 3 - 1)) };
    fn places(s: &super::EdgeShape) -> impl Iterator<Item = P> + '_ {
        let n = (s.curve.length() / 25.0).ceil().max(1.0) as usize;
        (0..=n).map(move |k| s.curve.at(s.curve.length() * k as f64 / n as f64).0)
    }
    for s in net.edges.iter().filter(|e| e.motorway.is_some()).filter_map(|e| shapes.get(&e.id)) {
        near.extend(places(s).flat_map(around).map(|q| (q, HashSet::new())));
    }
    for s in &lay.edges {
        for q in places(s).flat_map(around) {
            if let Some(l) = near.get_mut(&q) { l.insert(s.edge); }
        }
    }
    let mut out = Vec::new();
    for walk in walks(net, &lines) {
        // Each part and the metres before it.
        let (mut parts, mut long) = (Vec::new(), 0.0);
        for x in walk {
            let Some(s) = shapes.get(&x.id) else { break };
            parts.push((x, *s, long));
            long += s.curve.length();
        }
        let mine: HashSet<u64> = parts.iter().map(|p| p.0.id).collect();
        let at = |d: f64| {
            let k = parts.partition_point(|p| p.2 <= d).max(1) - 1;
            let (e, s, from) = parts[k];
            let (p, h) = s.curve.at((d - from).min(s.curve.length()));
            (e, s.half, p, h)
        };
        for d in 0..(long / STEP) as usize {
            let d = d as f64 * STEP;
            let ends = [at(d), at(d + STEP)];
            if ends.iter().any(|e| e.0.bridge.is_some() || e.0.tunnel.is_some()) { continue; }
            let Some(m) = &ends[0].0.motorway else { continue };
            for (inner, on) in [(true, m.middle), (false, m.sides)] {
                if !on { continue; }
                let side = |(_, half, p, h): &(&NetEdge, f64, P, P), more: f64| add(*p, mul(left(*h), if inner { half + BESIDE + more } else { -half - BESIDE - more }));
                let [a, b] = [side(&ends[0], 0.0), side(&ends[1], 0.0)];
                let taken = |p: P| near.get(&square(p)).is_some_and(|l| l.iter().filter(|e| !mine.contains(e)).filter_map(|e| shapes.get(e)).any(|s| s.curve.pts.windows(2).any(|w| {
                    let v = sub(w[1], w[0]);
                    let t = (dot(sub(p, w[0]), v) / dot(v, v).max(1e-9)).clamp(0.0, 1.0);
                    len(sub(p, add(w[0], mul(v, t)))) < s.half + 0.4
                })));
                if taken(a) || taken(b) || taken(mul(add(a, b), 0.5)) { continue; }
                if !inner && m.bank > 0.0 {
                    let high = |p: P| land.map_or(0.0, |l| l.sample(p[0] as f32, p[1] as f32));
                    if land.is_some() && ![0, 1].iter().any(|k| high(ends[*k].2) - high(side(&ends[*k], 7.0)) > m.bank) { continue; }
                }
                // It runs from its origin towards -X, its rail towards +Z: the road is there.
                let (from, to) = if inner { (a, b) } else { (b, a) };
                let v = sub(to, from);
                let yaw = v[1].atan2(-v[0]).to_degrees().rem_euclid(360.0);
                out.push(PlacedSign { model: BARRIER.into(), x: from[0] as f32, z: from[1] as f32, elevation: 0.0, yaw: yaw as f32 });
            }
        }
    }
    out
}

/// The crash barriers of a motorway made of the game's road parts, with their models. They stand
/// on the ground as it is with the road, and clear of the other roads of the map.
pub fn route_barriers(w: &crate::world::World, r: &crate::world::RoadRoute) -> Vec<(String, crate::objects::Obj)> {
    let Some(m) = &r.motorway else { return Vec::new() };
    let mut net = RoadNet::default();
    for line in r.lines() {
        for ground in &line.on_ground {
            let ids: Vec<u64> = crate::gen::simplify_line(ground, 0.3).into_iter().map(|p| net.add_node(p)).collect();
            for w in ids.windows(2) {
                if let Some(e) = net.connect(w[0], w[1], &r.family) {
                    net.edges.iter_mut().filter(|x| x.id == e).for_each(|x| x.motorway = Some(m.clone()));
                }
            }
        }
    }
    let styles = net.edges.first().map(|e| (e.family.clone(), RoadStyle::of_world(None, &w.custom_roads, &w.road_added, &e.family))).into_iter().collect();
    let found = barriers(&net, &super::layout(&net, &styles), Some(&w.height));
    // Other roads, with half their width.
    let around = |l: &[[f32; 2]]| l.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
    let own = around(&r.centerline);
    let near = |l: &[[f32; 2]]| { let b = around(l); b[0] < own[2] + 50.0 && b[2] > own[0] - 50.0 && b[1] < own[3] + 50.0 && b[3] > own[1] - 50.0 };
    let others: Vec<(Vec<[f32; 2]>, f32)> = w.road_lines().into_iter().filter(|o| o.id != r.id && near(&o.line)).map(|o| {
        let half = RoadStyle::of_world(None, &w.custom_roads, &w.road_added, &o.family).width * 0.5;
        (o.line, half + 0.4)
    }).collect();
    let free = |p: [f32; 2]| others.iter().all(|(l, half)| crate::gen::nearest_along(l, p).is_none_or(|d| d.0 > *half));
    found.into_iter().filter(|b| {
        let (s, c) = b.yaw.to_radians().sin_cos();
        [0.0, 3.5, 7.0].iter().all(|d| free([b.x - c * d, b.z + s * d]))
    }).map(|b| (b.model, crate::objects::Obj { x: b.x, z: b.z, elevation: b.elevation, yaw: b.yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 })).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(family: &str) -> NewRoad<'_> {
        NewRoad { family, bridge: Default::default(), tunnel: Default::default(), grade: Some(Default::default()), motorway: None, rail: None }
    }

    /// A motorway with a gentle bend and a bridge.
    fn one() -> RoadNet {
        let mut net = RoadNet::default();
        let points = vec![[100.0, 500.0], [400.0, 500.0], [500.0, 500.0], [800.0, 560.0], [1100.0, 700.0]];
        let path = Path { bridges: vec![[1, 2]], ..Path::along(points) };
        net.lay_motorway(&HashMap::new(), path, &road("asf1"), &Make::default()).unwrap();
        net
    }

    fn sorted(net: &RoadNet, id: u64) -> &NetEdge {
        net.edge(id).unwrap()
    }

    #[test]
    fn one_line_makes_two_roads_that_keep_their_distance() {
        let net = one();
        assert_eq!((net.edges.len(), net.nodes.len()), (8, 10));
        assert_eq!(net.edges.iter().filter(|e| e.bridge.is_some()).count(), 2);
        assert_eq!(net.whole_roads().len(), 2);
        let lay = super::super::layout(&net, &HashMap::new());
        for e in &net.edges {
            let t = net.edge(net.other_carriageway(&[e.id])[0]).unwrap();
            assert_eq!(net.other_carriageway(&[t.id]), [e.id]);
            let (s, o) = [e.id, t.id].map(|id| lay.edges.iter().find(|s| s.edge == id).unwrap()).into();
            for k in 0..=20 {
                let (p, h) = s.curve.at(s.curve.length() * k as f64 / 20.0);
                let (d, _) = (o.curve.nearest(p).0, ());
                assert!((d - 16.0).abs() < 1.0, "{d} m apart");
                // The other one is on the left of the way it runs: traffic keeps right.
                let (q, _) = o.curve.at(o.curve.length() * (20 - k) as f64 / 20.0);
                assert!(dot(sub(q, p), left(h)) > 10.0);
            }
        }
    }

    #[test]
    fn a_change_on_one_carriageway_comes_to_the_other() {
        let net = one();
        let gap = |net: &RoadNet| net.edges.iter().map(|e| { assert_eq!(net.other_carriageway(&[e.id]).len(), 1, "{e:?}"); }).count();
        // A point moved and raised.
        let mut moved = net.clone();
        let n = moved.nodes.iter_mut().find(|n| apart(n.pos, [800.0, 560.0]) < 10.0).unwrap();
        n.pos = [n.pos[0] + 5.0, n.pos[1] + 60.0];
        n.raise = 2.0;
        assert!(moved.follow_motorways(&net));
        assert_eq!(moved.nodes.iter().filter(|n| n.raise == 2.0).count(), 2);
        gap(&moved);
        assert!(!moved.clone().follow_motorways(&moved), "nothing more to follow");
        // Undone, both go back.
        let mut back = net.clone();
        assert!(!back.follow_motorways(&moved));
        assert_eq!(back, net);
        // A point put in, one taken away, the way it is made, and a longer end.
        let mut more = net.clone();
        let e = net.edges.iter().find(|e| e.bridge.is_none()).unwrap().clone();
        let mid = |e: &NetEdge| { let (a, b) = (net.node(e.a).unwrap().pos, net.node(e.b).unwrap().pos); [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5] };
        more.split_edge(e.id, mid(&e)).unwrap();
        assert!(more.follow_motorways(&net));
        assert_eq!(more.edges.len(), 10);
        gap(&more);
        let mut other = net.clone();
        other.edges.iter_mut().find(|x| x.id == e.id).unwrap().family = "asf2".into();
        assert!(other.follow_motorways(&net));
        assert_eq!(other.edges.iter().filter(|e| e.family == "asf2").count(), 2);
        let mut long = net.clone();
        let end = long.nodes.iter().find(|n| net.degree(n.id) == 1 && n.pos[0] > 1000.0).unwrap().clone();
        let last = net.edges.iter().find(|e| e.a == end.id || e.b == end.id).unwrap().clone();
        let far = long.add_node([end.pos[0] + 200.0, end.pos[1] + 100.0]);
        let (a, b) = if last.b == end.id { (end.id, far) } else { (far, end.id) };
        let new = long.connect(a, b, "asf1").unwrap();
        make_alike(long.edges.iter_mut().find(|e| e.id == new).unwrap(), &last);
        assert!(long.follow_motorways(&net));
        assert_eq!(long.edges.len(), 10);
        gap(&long);
        let mut wide = net.clone();
        let make = Make { strip: 10.0, sides: false, ..Default::default() };
        let pair = e.motorway.as_ref().unwrap().pair;
        wide.set_motorway(e.id, &make.motorway(pair, 12.0));
        gap(&wide);
        assert!(!wide.clone().follow_motorways(&net) && wide.edges.iter().all(|e| e.motorway.as_ref().is_some_and(|m| m.gap == 22.0 && !m.sides)));
        assert_eq!(Make::of(&make.motorway(pair, 12.0), 12.0), make);
        let mut short = net.clone();
        short.remove_node(end.id);
        assert!(short.follow_motorways(&net));
        assert_eq!(short.edges.len(), 6);
        let _ = sorted(&short, short.edges[0].id);
    }

    #[test]
    fn a_motorway_goes_on_from_another_and_comes_together_on_a_road() {
        let mut net = one();
        let (middle, _, m) = net.motorway_end([1100.0, 700.0]).unwrap();
        assert!(apart(middle, [1100.0, 700.0]) < 0.5);
        let nodes = net.nodes.len();
        // Drawn from a little beside the end, and on to a road.
        net.lay_road(&HashMap::new(), Path::along(vec![[1700.0, 700.0], [1700.0, 1200.0]]), &road("asf2")).unwrap();
        net.lay_motorway(&HashMap::new(), Path::along(vec![[1103.0, 702.0], [1400.0, 850.0], [1700.0, 950.0]]), &road("asf1"), &Make::default()).unwrap();
        assert_eq!(net.nodes.len(), nodes + 2 + 2 + 1);
        assert!(net.edges.iter().filter_map(|e| e.motorway.as_ref()).all(|x| x.pair == m.pair));
        let meet = net.nodes.iter().find(|n| apart(n.pos, [1700.0, 950.0]) < 1.0).unwrap();
        assert_eq!(net.degree(meet.id), 4, "both carriageways and both ways of the road");
        assert!(net.motorway_end([1700.0, 950.0]).is_none());
    }

    #[test]
    fn barriers_stand_along_it_but_not_on_bridges_or_where_a_road_joins() {
        let mut net = one();
        let count = |net: &RoadNet, land: Option<&Heightmap>| barriers(net, &super::super::layout(net, &HashMap::new()), land);
        let all = count(&net, None);
        // About 900 m off the bridge, on four sides.
        assert!((450..530).contains(&all.len()), "{}", all.len());
        for b in &all {
            assert!(!(402.0..498.0).contains(&b.x) || b.z > 520.0, "{b:?}");
        }
        // On flat land only those in the middle.
        let flat = Heightmap::new(200, 200, 10.0, 20.0);
        let middle = count(&net, Some(&flat));
        assert!(middle.len() * 2 <= all.len() + 6 && middle.len() * 2 + 6 >= all.len(), "{} of {}", middle.len(), all.len());
        // A road that comes to the right carriageway (the southern one here).
        let n = net.nodes.iter().find(|n| apart(n.pos, [800.0, 552.0]) < 4.0).unwrap().id;
        let far = net.add_node([900.0, 400.0]);
        net.connect(n, far, "asf3").unwrap();
        let open = count(&net, None);
        assert!(open.len() < all.len() && open.len() + 12 > all.len(), "{} of {}", open.len(), all.len());
    }

    /// A motorway of game parts over a hill, straight and with a bend. Skipped without the game's
    /// files.
    #[test]
    fn game_parts_make_two_roads_beside_one_line() {
        let drive = std::path::Path::new("P:\\");
        if !drive.join(r"DZ\structures\roads\parts").exists() { return; }
        let catalog = crate::gen::vanilla_road_catalog(drive);
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("Test", 256, 10.0), 20.0);
        let db = crate::model_info::ModelDb::new(drive);
        let points = vec![[300.0, 1000.0], [1100.0, 1000.0], [2000.0, 1500.0]];
        let make = Make { bank: 0.0, ..Default::default() };
        let m = make.motorway(0, 12.0);
        let req = crate::gen::RouteRequest { family: FAMILY.into(), points: points.clone(), settings: routing(), motorway: Some(m.clone()), ..Default::default() };
        let made = crate::gen::build_route(&mut w, &db, &req, &catalog, &Default::default()).unwrap();
        assert!(made.objects.len() > 120, "{}", made.objects.len());
        let far: Vec<f32> = made.objects.iter().map(|o| crate::gen::nearest_along(&made.centerline, [o.x, o.z]).unwrap().0).collect();
        // Parts are measured at their origins, which are on the middle line of their carriageway.
        println!("parts at {:.1} to {:.1} m", far.iter().copied().fold(f32::MAX, f32::min), far.iter().copied().fold(0.0, f32::max));
        assert!(far.iter().all(|d| (d - 8.0).abs() < 2.0), "{:?}", far.iter().filter(|d| (**d - 8.0).abs() >= 2.0).collect::<Vec<_>>());
        let route = crate::world::RoadRoute { name: "m".into(), family: FAMILY.into(), points, centerline: made.centerline, objects: vec![], id: 7, decks: made.decks, terrain_route: false, settings: routing(), grade: true, grade_width: 31.0, grade_falloff: 12.0, grading: Default::default(), profile: made.profile, modifier: None, parts: vec![], fitted: vec![], method: Default::default(), motorway: Some(m) };
        let old = serde_json::to_string(&crate::world::RoadRoute { motorway: None, ..route.clone() }).unwrap();
        assert!(!old.contains("motorway"));
        let barriers = route_barriers(&w, &route);
        assert!(barriers.len() > 900, "{}", barriers.len());
        w.routes.push(route);
        let lines = w.road_lines();
        assert_eq!(lines.len(), 2);
        // A road of its own across it takes its barriers away there.
        w.routes.push(crate::world::RoadRoute { id: 8, motorway: None, points: vec![], centerline: vec![[600.0, 800.0], [600.0, 1200.0]], decks: vec![], ..w.routes[0].clone() });
        let open = route_barriers(&w, &w.routes[0]);
        assert!(open.len() + 8 <= barriers.len() && open.len() + 24 > barriers.len(), "{} of {}", open.len(), barriers.len());
    }

    #[test]
    fn older_versions_open_a_project_with_a_motorway() {
        let net = one();
        let text = serde_json::to_string(&net).unwrap();
        assert_eq!(serde_json::from_str::<RoadNet>(&text).unwrap(), net);
        // They skip the field; a road without it is written as before.
        let mut plain = net.clone();
        plain.edges.iter_mut().for_each(|e| e.motorway = None);
        assert!(!serde_json::to_string(&plain).unwrap().contains("motorway"));
    }
}
