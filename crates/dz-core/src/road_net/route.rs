//! New generated roads: along the points as they were clicked, or found across the terrain
//! with the search classic roads are found with. Either way the road becomes points of the
//! network, as few as keep it on its line, so it is edited like any other.

use super::{add, bed::RoadGrade, bridge::Bridge, cross, len, mul, sub, tunnel::Tunnel, EdgeShape, RoadNet, RoadStyle, P};
use crate::{
    gen::{self, InlandWater, RouteRequest},
    world::World,
    Job,
};
use anyhow::Result;
use std::collections::{BTreeSet, HashMap};

/// The line of a new road.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub points: Vec<[f32; 2]>,
    /// Those of them that become points of the network whatever the line does there.
    pub fixed: BTreeSet<usize>,
    /// Where it runs on a bridge, from which point to which.
    pub bridges: Vec<[usize; 2]>,
    /// The same where it runs through a tunnel.
    pub tunnels: Vec<[usize; 2]>,
    /// It joins the roads on the ground it crosses.
    pub joins: bool,
    /// How far the road may leave the line, m.
    pub tolerance: f64,
}

impl Path {
    /// Straight from one clicked point to the next.
    pub fn along(points: Vec<[f32; 2]>) -> Path {
        Path { fixed: (0..points.len()).collect(), points, ..Default::default() }
    }

    /// Straight from `a` to `b`, all of it on a bridge or, with `tunnel`, through a hill.
    pub(crate) fn built(a: [f32; 2], b: [f32; 2], tunnel: bool) -> Path {
        let all = vec![[0, 1]];
        let (bridges, tunnels) = if tunnel { (Vec::new(), all) } else { (all, Vec::new()) };
        Path { points: vec![a, b], fixed: [0, 1].into(), bridges, tunnels, joins: false, tolerance: 1.0 }
    }

    /// A searched line through the clicked points, with the ends of its bridges and tunnels.
    pub(crate) fn found(line: &[P], clicked: &[[f32; 2]], spans: &[(P, P, usize)], s: &dayz_road_tool::document::RoutingSettings) -> Path {
        // Half of what the search left free beside the line.
        let mut out = Path { joins: true, tolerance: (s.tolerance * 0.5).clamp(0.4, 4.0), ..Default::default() };
        let marks: Vec<P> = clicked.iter().map(|p| [p[0] as f64, p[1] as f64]).chain(spans.iter().flat_map(|s| [s.0, s.1])).collect();
        for (k, p) in line.iter().enumerate() {
            if k > 0 {
                // Close points, to see where the road would leave the line.
                let from = line[k - 1];
                let n = (len(sub(*p, from)) / 4.0).ceil().max(1.0) as usize;
                out.points.extend((1..n).map(|i| add(from, mul(sub(*p, from), i as f64 / n as f64))).map(|q| [q[0] as f32, q[1] as f32]));
            }
            if k == 0 || k + 1 == line.len() || marks.iter().any(|m| len(sub(*m, *p)) < 0.01) {
                out.fixed.insert(out.points.len());
            }
            out.points.push([p[0] as f32, p[1] as f32]);
        }
        let at = |p: P| (0..out.points.len()).min_by(|a, b| {
            let d = |k: &usize| len(sub([out.points[*k][0] as f64, out.points[*k][1] as f64], p));
            d(a).total_cmp(&d(b))
        });
        let built = |tunnel: bool| spans.iter().filter(|s| (s.2 == dayz_road_tool::routing::TUNNEL) == tunnel).filter_map(|s| Some([at(s.0)?, at(s.1)?])).filter(|s| s[0] < s[1]).collect::<Vec<_>>();
        (out.bridges, out.tunnels) = (built(false), built(true));
        // And a point a few metres before and after, so the road comes onto a bridge straight and
        // does not bend on it.
        let last = out.points.len() - 1;
        out.fixed.extend(out.bridges.iter().chain(&out.tunnels).flat_map(|b| [b[0].saturating_sub(2), b[0], b[1], (b[1] + 2).min(last)]).collect::<Vec<_>>());
        out
    }

    fn on_bridge(&self, from: usize, to: usize) -> bool {
        self.bridges.iter().any(|b| from >= b[0] && to <= b[1])
    }

    fn in_tunnel(&self, from: usize, to: usize) -> bool {
        self.tunnels.iter().any(|b| from >= b[0] && to <= b[1])
    }
}

/// A bridge of any length can be made, as high as the settings let it be.
pub(crate) fn any_bridge() -> dayz_road_tool::rails::BridgeKit {
    dayz_road_tool::rails::BridgeKit { model: String::new(), start: [0.0, 0.0], end: [0.0, 6.0], deck: 0.0, pier: 200.0, max_pieces: usize::MAX }
}

/// The line of a road through the points of `req`: searched across the terrain within its
/// settings when it says so, or else along them, with bridges over the gaps and the `water` it
/// meets. `w` need hold no objects.
pub fn find(w: &World, req: &RouteRequest, water: &InlandWater, job: &Job) -> Result<Path> {
    use dayz_road_tool::routing;
    let kit = any_bridge();
    let line: Vec<P> = req.points.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let s = &req.settings;
    if req.terrain_route {
        return gen::on_terrain(w, req, water, job, |terrain, obstacles, cancel| {
            let kit = (s.bridge_max > 0.0 && s.bridge_height > 0.0).then_some(&kit);
            // Bridges first; where they make it fail it is tried without.
            let found = routing::find_spans(terrain, &line, s, obstacles, kit, cancel);
            let (path, spans) = match found {
                Err(_) if kit.is_some() => routing::find_spans(terrain, &line, s, obstacles, None, cancel)?,
                f => f?,
            };
            Ok(Path::found(&path, &req.points, &spans, s))
        });
    }
    let ground = |p: P| w.height.sample(p[0] as f32, p[1] as f32);
    let wet = |p: P| ground(p) < w.meta.sea_level || water.contains(p[0] as f32, p[1] as f32);
    let (points, spans) = routing::waypoint_spans(&line, |p| ground(p) as f64, wet, &kit, s);
    let mut path = Path::found(&points, &req.points, &spans, s);
    // The clicked line is followed as a road drawn live follows it: through its points only.
    let keep: Vec<usize> = path.fixed.iter().copied().collect();
    let new = |k: usize| keep.binary_search(&k).unwrap_or(0);
    path.bridges = path.bridges.iter().map(|b| [new(b[0]), new(b[1])]).collect();
    path.tunnels = path.tunnels.iter().map(|t| [new(t[0]), new(t[1])]).collect();
    path.points = keep.iter().map(|k| path.points[*k]).collect();
    path.fixed = (0..path.points.len()).collect();
    Ok(path)
}

/// What new roads are made as.
#[derive(Clone)]
pub struct NewRoad<'a> {
    pub family: &'a str,
    pub bridge: Bridge,
    pub tunnel: Tunnel,
    pub grade: Option<RoadGrade>,
    /// Set for the carriageways of a motorway, by [`RoadNet::lay_motorway`].
    pub motorway: Option<super::motorway::Motorway>,
    /// Per-track customization for `Rail_Track*` families.
    pub rail: Option<super::rail::Rail>,
}

impl RoadNet {
    /// Lays a road along `path`: where a point of it lies on a node or a road it joins it.
    /// Returns the last piece of it.
    pub fn lay_road(&mut self, styles: &HashMap<String, RoadStyle>, mut path: Path, road: &NewRoad) -> Option<u64> {
        if path.joins {
            self.cross_roads(styles, &mut path);
        }
        path.keep_to_line(road.family);
        let keep: Vec<usize> = path.fixed.iter().copied().collect();
        let (mut last, mut made): (Option<(u64, usize)>, Option<u64>) = (None, None);
        for k in keep {
            let p = path.points[k];
            // Points the line needs to bend do not join what happens to be there.
            let id = match self.nearest_node(p, 0.75) {
                Some(id) => id,
                None => match self.road_at(styles, p, 0.75).and_then(|(e, q)| self.split_edge(e, q)) {
                    Some(id) => {
                        // Both carriageways of a motorway keep the same points.
                        if let Some(at) = self.beside_motorway(id) {
                            self.add_beside(id, at);
                        }
                        id
                    }
                    None => self.add_node(p),
                },
            };
            if let Some((l, from)) = last.filter(|l| l.0 != id) {
                if let Some(e) = self.connect(l, id, road.family) {
                    let new = self.edges.iter_mut().find(|x| x.id == e)?;
                    new.grade = road.grade;
                    new.motorway = road.motorway.clone();
                    new.rail = road.rail.clone();
                    new.bridge = path.on_bridge(from, k).then(|| road.bridge.clone());
                    new.tunnel = path.in_tunnel(from, k).then(|| road.tunnel.clone());
                    made = Some(e);
                }
            }
            last = Some((id, k));
        }
        made
    }

    /// The road nearest `p` within `max` metres of its middle, and the point of it nearest `p`.
    pub(crate) fn road_at(&self, styles: &HashMap<String, RoadStyle>, p: [f32; 2], max: f64) -> Option<(u64, [f32; 2])> {
        let p = [p[0] as f64, p[1] as f64];
        // Only roads that can reach it: laying out the whole network for every point would take long.
        let near = self.near(p, p, 60.0);
        let lines = super::lines(&near, styles);
        let mut best: Option<(u64, P, f64)> = None;
        for s in &lines.shapes {
            for w in s.curve.pts.windows(2) {
                let ab = sub(w[1], w[0]);
                let t = (super::dot(sub(p, w[0]), ab) / super::dot(ab, ab).max(1e-12)).clamp(0.0, 1.0);
                let q = add(w[0], mul(ab, t));
                let d = len(sub(q, p));
                if d <= max && best.is_none_or(|b| d < b.2) {
                    best = Some((s.edge, q, d));
                }
            }
        }
        best.map(|b| (b.0, [b.1[0] as f32, b.1[1] as f32]))
    }

    /// The roads whose ends leave them room to come within `by` metres of the box `a` to `b`,
    /// with the roads they meet, which decide how they bend.
    fn near(&self, a: P, b: P, by: f64) -> RoadNet {
        let pos: HashMap<u64, P> = self.nodes.iter().map(|n| (n.id, [n.pos[0] as f64, n.pos[1] as f64])).collect();
        let reach = |e: &super::NetEdge| {
            let (Some(p), Some(q)) = (pos.get(&e.a), pos.get(&e.b)) else { return false };
            let m = by + 0.3 * len(sub(*q, *p));
            (0..2).all(|k| p[k].min(q[k]) - m <= a[k].max(b[k]) && p[k].max(q[k]) + m >= a[k].min(b[k]))
        };
        let close: BTreeSet<u64> = self.edges.iter().filter(|e| reach(e)).flat_map(|e| [e.a, e.b]).collect();
        let edges: Vec<_> = self.edges.iter().filter(|e| close.contains(&e.a) || close.contains(&e.b)).cloned().collect();
        let used: BTreeSet<u64> = edges.iter().flat_map(|e| [e.a, e.b]).collect();
        RoadNet { nodes: self.nodes.iter().filter(|n| used.contains(&n.id)).cloned().collect(), edges, next_id: self.next_id, custom_markings: self.custom_markings.clone(), custom_entry_lines: self.custom_entry_lines.clone(), custom_signs: self.custom_signs.clone() }
    }

    /// Puts a point into `path` wherever it crosses a road on the ground, so they join there.
    fn cross_roads(&self, styles: &HashMap<String, RoadStyle>, path: &mut Path) {
        let Some(first) = path.points.first().map(|p| [p[0] as f64, p[1] as f64]) else { return };
        let (lo, hi) = path.points.iter().fold((first, first), |(lo, hi), p| {
            let (x, z) = (p[0] as f64, p[1] as f64);
            ([lo[0].min(x), lo[1].min(z)], [hi[0].max(x), hi[1].max(z)])
        });
        let near = self.near(lo, hi, 30.0);
        let lines = super::lines(&near, styles);
        let ground: Vec<&EdgeShape> = lines.shapes.iter().filter(|s| near.edge(s.edge).is_some_and(|e| e.bridge.is_none() && e.tunnel.is_none())).collect();
        let mut hits: Vec<(usize, f64, P)> = Vec::new();
        for k in 1..path.points.len() {
            if path.on_bridge(k - 1, k) || path.in_tunnel(k - 1, k) {
                continue;
            }
            let (a, b) = (path.points[k - 1], path.points[k]);
            let (a, b) = ([a[0] as f64, a[1] as f64], [b[0] as f64, b[1] as f64]);
            for w in ground.iter().flat_map(|s| s.curve.pts.windows(2)) {
                let (d, e) = (sub(b, a), sub(w[1], w[0]));
                let den = cross(d, e);
                if den.abs() < 1e-9 {
                    continue;
                }
                let (t, u) = (cross(sub(w[0], a), e) / den, cross(sub(w[0], a), d) / den);
                if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u) {
                    hits.push((k, t, add(a, mul(d, t))));
                }
            }
        }
        hits.sort_by(|a, b| (a.0, a.1).partial_cmp(&(b.0, b.1)).unwrap_or(std::cmp::Ordering::Equal));
        // Too close to one another they would make junctions running into each other.
        let mut joined: Vec<P> = path.fixed.iter().map(|k| path.points[*k]).map(|p| [p[0] as f64, p[1] as f64]).filter(|p| self.joins_at(styles, *p)).collect();
        let mut added = 0;
        for (k, _, p) in hits {
            if joined.iter().any(|j| len(sub(*j, p)) < 12.0) {
                continue;
            }
            joined.push(p);
            // A node close by is joined instead of making another beside it.
            let p = [p[0] as f32, p[1] as f32];
            let p = self.nearest_node(p, 10.0).and_then(|id| self.node(id)).map_or(p, |n| n.pos);
            let k = k + added;
            path.points.insert(k, p);
            let moved = |i: usize| if i >= k { i + 1 } else { i };
            path.fixed = path.fixed.iter().map(|i| moved(*i)).chain([k]).collect();
            path.bridges.iter_mut().chain(&mut path.tunnels).for_each(|b| *b = [moved(b[0]), moved(b[1])]);
            added += 1;
        }
    }

    fn joins_at(&self, styles: &HashMap<String, RoadStyle>, p: P) -> bool {
        let p = [p[0] as f32, p[1] as f32];
        self.nearest_node(p, 0.75).is_some() || self.road_at(styles, p, 0.75).is_some()
    }
}

impl Path {
    /// Takes in more of the line's points, until the road through them stays on the line.
    pub(super) fn keep_to_line(&mut self, family: &str) {
        for _ in 0..24 {
            let keep: Vec<usize> = self.fixed.iter().copied().collect();
            let mut net = RoadNet::default();
            let ids: Vec<u64> = keep.iter().map(|k| net.add_node(self.points[*k])).collect();
            for w in ids.windows(2) {
                net.connect(w[0], w[1], family);
            }
            let styles = HashMap::new();
            let lines = super::lines(&net, &styles);
            let mut more = Vec::new();
            for s in &lines.shapes {
                let Some(i) = net.edge(s.edge).and_then(|e| ids.iter().position(|id| *id == e.a)) else { continue };
                let off = |k: &usize| s.curve.nearest([self.points[*k][0] as f64, self.points[*k][1] as f64]).0;
                let worst = (keep[i] + 1..keep[i + 1]).map(|k| (k, off(&k))).max_by(|a, b| a.1.total_cmp(&b.1));
                // Half way along, where that is about as bad: points come out evenly.
                if let Some((k, _)) = worst.filter(|w| w.1 > self.tolerance) {
                    let middle = (keep[i] + keep[i + 1]) / 2;
                    more.push(if middle > keep[i] && off(&middle) > self.tolerance * 0.6 { middle } else { k });
                }
            }
            if more.is_empty() {
                return;
            }
            self.fixed.extend(more);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    /// A map of 512 m, flat but for a ridge across it with a pass in the north, and a gorge.
    fn land(gorge: bool) -> World {
        let mut w = World::new(WorldMeta::new("Route", 128, 4.0), 20.0);
        for j in 0..128 {
            for i in 0..128 {
                let (x, z) = (i as f32 * 4.0, j as f32 * 4.0);
                let ridge = 60.0 * (-((x - 256.0) / 40.0).powi(2)).exp() * (1.0 - (-((z - 420.0) / 50.0).powi(2)).exp());
                let deep = if (x - 256.0).abs() < 16.0 { 12.0 } else { 0.0 };
                w.base.set(i, j, 60.0 + if gorge { -deep } else { ridge });
            }
        }
        w.recompose(None);
        w
    }

    fn request(points: &[[f32; 2]], terrain_route: bool) -> RouteRequest {
        RouteRequest { motorway: None, family: "asf2".into(), points: points.to_vec(), terrain_route, settings: Default::default(), forbidden: Vec::new(), roads: Vec::new(), start: None, laid: Vec::new(), decks: Vec::new(), ..Default::default() }
    }

    fn new_road() -> NewRoad<'static> {
        NewRoad { family: "asf2", bridge: Default::default(), tunnel: Default::default(), grade: Some(Default::default()), motorway: None, rail: None }
    }

    #[test]
    fn a_road_is_found_round_a_hill_and_laid_along_the_line_found() {
        let w = land(false);
        let path = find(&w, &request(&[[60.0, 250.0], [450.0, 250.0]], true), &Default::default(), &Job::default()).unwrap();
        assert!(path.points.iter().any(|p| p[1] > 330.0), "through the pass");
        let mut net = RoadNet::default();
        net.lay_road(&HashMap::new(), path.clone(), &new_road()).unwrap();
        // Few points, and a road that stays on the line and within the grade.
        assert!(net.nodes.len() > 3 && net.nodes.len() < path.points.len() / 4, "{} of {}", net.nodes.len(), path.points.len());
        let lay = super::super::layout(&net, &HashMap::new());
        for p in &path.points {
            let d = lay.edges.iter().map(|e| e.curve.nearest([p[0] as f64, p[1] as f64]).0).fold(f64::MAX, f64::min);
            assert!(d <= path.tolerance + 0.1, "{p:?} {d}");
        }
        assert!(net.edges.iter().all(|e| e.grade.is_some() && e.bridge.is_none()));
    }

    #[test]
    fn gorges_get_bridges_on_either_way_of_laying_a_road() {
        let w = land(true);
        for searched in [false, true] {
            let path = find(&w, &request(&[[100.0, 250.0], [400.0, 250.0]], searched), &Default::default(), &Job::default()).unwrap();
            let mut net = RoadNet::default();
            net.lay_road(&HashMap::new(), path, &new_road());
            let on: Vec<_> = net.edges.iter().filter(|e| e.bridge.is_some()).collect();
            assert!(!on.is_empty() && on.len() < net.edges.len(), "{searched}");
            let x = |id: u64| net.node(id).unwrap().pos[0];
            let ends = on.iter().flat_map(|e| [x(e.a), x(e.b)]).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
            assert!(ends.0 > 200.0 && ends.0 < 246.0 && ends.1 > 266.0 && ends.1 < 312.0, "{ends:?}");
        }
    }

    #[test]
    fn a_found_road_joins_the_roads_it_crosses_and_a_drawn_one_only_where_its_points_are() {
        let mut base = RoadNet::default();
        let (a, b) = (base.add_node([100.0, 0.0]), base.add_node([100.0, 200.0]));
        base.connect(a, b, "asf2");
        let points = vec![[0.0, 90.0], [200.0, 110.0]];
        let mut drawn = base.clone();
        drawn.lay_road(&HashMap::new(), Path::along(points.clone()), &new_road());
        assert_eq!((drawn.nodes.len(), drawn.edges.len()), (4, 2));
        let mut found = base.clone();
        found.lay_road(&HashMap::new(), Path { joins: true, ..Path::along(points) }, &new_road());
        assert_eq!((found.nodes.len(), found.edges.len()), (5, 4));
        let m = found.nearest_node([100.0, 100.0], 1.0).unwrap();
        assert_eq!(found.degree(m), 4);
    }
}
