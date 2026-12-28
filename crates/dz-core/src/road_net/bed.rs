//! The terrain under generated roads, shaped as under classic ones: levelled across the road,
//! evened out along it, with embankments and cuttings at its sides.
//!
//! The beds are worked out from the network and the ground every time, never saved, so they
//! follow both by themselves. Heights are evened out over the whole network, so roads meet at
//! one height where they join. Bridges and tunnels get no bed: the ground under and over them
//! stays. A bridge follows the ground its ends stand on, so it follows the beds too; a tunnel
//! and a road that is not graded keep their ground, and the beds come down to it.

use super::{RoadNet, RoadStyle};
use crate::{
    terrain::{Heightmap, Rect},
    world::{segment_distance, strip_height, LineBank, RoadGrading, World},
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// How the terrain under a road is shaped: the same settings as for a classic route.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadGrade {
    pub width: f32,
    pub falloff: f32,
    pub grading: RoadGrading,
    /// Switched off in the Outliner, as any terrain modifier can be: the settings stay.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

impl Default for RoadGrade {
    fn default() -> Self {
        RoadGrade { width: 9.0, falloff: 12.0, grading: RoadGrading::default(), off: false }
    }
}

/// Metres between the heights of a bed.
const SPACING: f64 = 4.0;

/// What a bed meets at an end.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// Nothing, or a bridge: the bed is rounded off there.
    Free,
    /// Other beds, which take over within so many metres.
    Joined(f32),
    /// A tunnel: the hill over it is left alone, but for the cells of the terrain its end lies in.
    Stop,
}

/// The levelled ground under one road.
#[derive(Clone, Debug, PartialEq)]
pub struct Bed {
    points: Vec<[f32; 2]>,
    heights: Vec<f32>,
    /// Half its width at each point: wider where a junction has rounded corners.
    half: Vec<f32>,
    bank: Option<LineBank>,
    /// How far from its edge it shapes the ground.
    falloff: f32,
    ends: [End; 2],
}

impl Bed {
    fn reach(&self) -> f32 {
        self.falloff + self.half.iter().fold(0.0, |a: f32, b| a.max(*b))
    }

    /// The part of the map it shapes.
    pub fn area(&self, h: &Heightmap) -> Option<Rect> {
        let b = self.points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let half = (b[2] - b[0]).max(b[3] - b[1]) * 0.5;
        h.rect_around((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5, half + self.reach())
    }
}

/// The beds of the graded roads of `net` on `ground`.
pub fn beds(net: &RoadNet, ground: &Heightmap) -> Vec<Bed> {
    beds_with(net, &[], ground)
}

/// Like [`beds`], also respecting custom road widths defined in the project.
pub fn beds_with(net: &RoadNet, custom: &[crate::world::CustomRoad], ground: &Heightmap) -> Vec<Bed> {
    let graded = |e: &super::NetEdge| e.grade.filter(|g| !g.off && e.bridge.is_none() && e.tunnel.is_none());
    if !net.edges.iter().any(|e| graded(e).is_some()) {
        return Vec::new();
    }
    // Widths as the editor knows them, so the ground is the same without the game's files.
    let styles: HashMap<String, RoadStyle> = net
        .edges
        .iter()
        .map(|e| (e.family.clone(), RoadStyle::of_world(None, custom, &[], &e.family)))
        .collect();
    let lines = super::lines(net, &styles);
    // Every height of the network once; those at nodes are shared by the roads that meet there.
    let (mut at, mut raised): (Vec<[f32; 2]>, Vec<f64>) = (Vec::new(), Vec::new());
    let mut nodes: HashMap<u64, usize> = HashMap::new();
    let mut roads = Vec::new();
    for s in &lines.shapes {
        let Some((e, g)) = net.edge(s.edge).and_then(|e| Some((e, graded(e)?))) else { continue };
        let n = (s.length() / SPACING).ceil().max(1.0) as usize;
        let chain: Vec<usize> = (0..=n)
            .map(|k| {
                let mut new = || {
                    let p = s.curve.at(s.length() * k as f64 / n as f64).0;
                    at.push([p[0] as f32, p[1] as f32]);
                    raised.push(g.grading.raise as f64);
                    at.len() - 1
                };
                match k {
                    0 => *nodes.entry(e.a).or_insert_with(new),
                    k if k == n => *nodes.entry(e.b).or_insert_with(new),
                    _ => new(),
                }
            })
            .collect();
        roads.push((e, g, s, chain));
    }
    // Nodes where the ground has to stay: at tunnels and roads that are not graded.
    let mut kept = vec![false; at.len()];
    let mut tunnels = std::collections::BTreeSet::new();
    for e in &net.edges {
        for node in [e.a, e.b] {
            if e.tunnel.is_some() {
                tunnels.insert(node);
            }
            if let Some(&i) = nodes.get(&node).filter(|_| e.bridge.is_none() && graded(e).is_none()) {
                kept[i] = true;
                raised[i] = 0.0;
            }
        }
    }
    let mut h: Vec<f64> = at.iter().zip(&raised).map(|(p, r)| ground.sample(p[0], p[1]) as f64 + r).collect();
    for (id, i) in &nodes {
        if let Some(y) = net.node(*id).and_then(|n| n.held()) {
            (h[*i], kept[*i]) = (y as f64, true);
        }
    }
    smooth(&mut h, &kept, &roads.iter().map(|(_, g, _, c)| (g.grading.smooth as f64, c.as_slice())).collect::<Vec<_>>());
    let links: Vec<(usize, usize, f64)> = roads
        .iter()
        .filter(|(_, g, _, _)| g.grading.max_grade > 0.0)
        .flat_map(|(_, g, s, c)| c.windows(2).map(move |w| (w[0], w[1], s.length() / (c.len() - 1) as f64 * g.grading.max_grade as f64 / 100.0)))
        .collect();
    limit_climb(&mut h, &kept, &links);
    // What nodes are raised by, coming down (or up) to the next ones.
    let raise = |id: u64| net.node(id).map_or(0.0, |n| n.raise as f64);
    for (id, i) in &nodes {
        h[*i] += raise(*id);
    }
    for (e, _, _, chain) in &roads {
        let (a, b, n) = (raise(e.a), raise(e.b), chain.len() - 1);
        for (k, i) in chain.iter().enumerate().take(n).skip(1) {
            let t = k as f64 / n as f64;
            h[*i] += a + (b - a) * t * t * (3.0 - 2.0 * t);
        }
    }

    roads
        .into_iter()
        .map(|(e, g, s, chain)| {
            let grading = &g.grading;
            // Never so narrow that the slope beside it, which begins at a height of the terrain
            // and not at the edge, reaches over the road.
            let least = s.half as f32 + ground.cell * 0.75 - if grading.embankment { LineBank::of(grading).shoulder } else { 0.0 };
            let half = (g.width * 0.5 + if grading.embankment { 0.0 } else { grading.shoulder }).max(least);
            let ditch = if grading.ditch_depth > 0.0 { grading.ditch_width } else { 0.0 };
            let corner = |node: u64| if net.degree(node) >= 3 { net.node(node).map_or(0.0, |n| n.corners.iter().map(|c| c.radius).fold(n.corner, f32::max)) } else { 0.0 };
            let (ca, cb) = (corner(e.a), corner(e.b));
            let n = chain.len() - 1;
            // Rounded corners reach out about a third of their radius beside both roads.
            let wider = |from: f64, c: f32| c * 0.35 * (1.0 - (from as f32 - half - c * 0.5).max(0.0) / c.max(0.1)).clamp(0.0, 1.0);
            let end = |node: u64, c: f32| {
                if tunnels.contains(&node) {
                    End::Stop
                } else if net.edges.iter().any(|x| x.id != e.id && (x.a == node || x.b == node) && graded(x).is_some()) {
                    End::Joined(if c > 0.0 { half + c } else { 0.5 })
                } else {
                    End::Free
                }
            };
            Bed {
                points: chain.iter().map(|i| at[*i]).collect(),
                heights: chain.iter().map(|i| h[*i] as f32).collect(),
                half: (0..=n)
                    .map(|k| {
                        let d = s.length() * k as f64 / n as f64;
                        half + wider(d, ca).max(wider(s.length() - d, cb))
                    })
                    .collect(),
                bank: grading.embankment.then(|| LineBank::of(grading)),
                falloff: if grading.embankment { grading.shoulder + ditch + grading.max_bank } else { g.falloff },
                ends: [end(e.a, ca), end(e.b, cb)],
            }
        })
        .collect()
}

/// Evens the heights out along the roads, each with its own distance; a height where roads meet
/// follows all of them. The ends of the network and what is `kept` stay.
fn smooth(h: &mut [f64], kept: &[bool], roads: &[(f64, &[usize])]) {
    // A pass spreads a height over about its spacing; the spread grows with the root of the passes.
    let passes: Vec<usize> = roads.iter().map(|(m, _)| (2.0 * (m / SPACING).powi(2)).round().clamp(0.0, 2400.0) as usize).collect();
    let mut next = vec![(0.0, 0u32); h.len()];
    for pass in 0..passes.iter().copied().max().unwrap_or(0) {
        next.fill((0.0, 0));
        for (_, (_, chain)) in roads.iter().enumerate().filter(|(k, _)| passes[*k] > pass) {
            for w in chain.windows(2) {
                for (i, j) in [(w[0], w[1]), (w[1], w[0])] {
                    next[i].0 += h[j];
                    next[i].1 += 1;
                }
            }
        }
        for (i, (sum, n)) in next.iter().enumerate() {
            if *n >= 2 && !kept[i] {
                h[i] = (h[i] + sum / *n as f64) * 0.5;
            }
        }
    }
}

/// Keeps every climb within what the links (two heights and the most they may differ) allow,
/// halfway between only filling and only cutting.
fn limit_climb(h: &mut [f64], kept: &[bool], links: &[(usize, usize, f64)]) {
    if links.is_empty() {
        return;
    }
    // The lowest height each place can have when nothing may climb more than that from the others.
    let spread = |mut v: Vec<f64>| {
        for _ in 0..500 {
            let mut changed = false;
            let mut step = |&(a, b, c): &(usize, usize, f64)| {
                for (i, j) in [(a, b), (b, a)] {
                    if v[i] > v[j] + c + 1e-6 {
                        v[i] = v[j] + c;
                        changed = true;
                    }
                }
            };
            links.iter().for_each(&mut step);
            links.iter().rev().for_each(&mut step);
            if !changed {
                break;
            }
        }
        v
    };
    let low = spread(h.to_vec());
    let high: Vec<f64> = spread(h.iter().map(|v| -v).collect()).into_iter().map(|v| -v).collect();
    let pins = |sign: f64| spread(h.iter().zip(kept).map(|(v, k)| if *k { sign * v } else { f64::MAX }).collect());
    let (most, least) = (pins(1.0), pins(-1.0));
    for i in 0..h.len() {
        if !kept[i] {
            h[i] = ((low[i] + high[i]) * 0.5).min(most[i]).max(-least[i]);
        }
    }
}

/// What the beds make of one place.
#[derive(Clone, Copy, Default)]
struct Cell {
    /// The level of the beds it lies on, each by its share.
    level: f64,
    share: f64,
    /// The highest embankment and the deepest cutting over it, and how far from their beds.
    fill: Option<(f32, f32)>,
    cut: Option<(f32, f32)>,
}

/// Lays the beds over `height` within `area`.
pub fn apply(height: &mut Heightmap, beds: &[Bed], area: Rect) {
    const TILE: usize = 32;
    let near: Vec<(&Bed, Rect)> = beds
        .iter()
        .filter_map(|b| {
            let r = b.area(height)?;
            let r = Rect { x0: r.x0.max(area.x0), y0: r.y0.max(area.y0), x1: r.x1.min(area.x1), y1: r.y1.min(area.y1) };
            (r.x0 <= r.x1 && r.y0 <= r.y1).then_some((b, r))
        })
        .collect();
    if near.is_empty() {
        return;
    }
    // Sparse 32x32 tile storage avoids allocating a full-map union bounding box when distant roads are graded.
    let mut cells: HashMap<(usize, usize), Box<[Cell; TILE * TILE]>> = HashMap::new();
    let cell = height.cell;
    for (bed, r) in near {
        let reach = bed.reach();
        // Sparse per-bed distance tiles: avoids allocating huge rectangles for long diagonal roads.
        let mut best: HashMap<(usize, usize), Box<[(f32, f32, f32, f32); TILE * TILE]>> = HashMap::new();
        for k in 0..bed.points.len() - 1 {
            let (a, b) = (bed.points[k], bed.points[k + 1]);
            let range = |a: f32, b: f32, min: usize, max: usize| (((a.min(b) - reach) / cell).floor().max(min as f32) as usize, ((a.max(b) + reach) / cell).ceil().min(max as f32) as usize);
            let ((i0, i1), (j0, j1)) = (range(a[0], b[0], r.x0, r.x1), range(a[1], b[1], r.y0, r.y1));
            for j in j0..=j1 {
                let (ty, ly) = (j / TILE, j % TILE);
                for i in i0..=i1 {
                    let (d, t) = segment_distance(a, b, i as f32 * cell, j as f32 * cell);
                    if d >= reach {
                        continue;
                    }
                    let (tx, lx) = (i / TILE, i % TILE);
                    let tile = best.entry((tx, ty)).or_insert_with(|| Box::new([(f32::MAX, 0.0, 0.0, 0.0); TILE * TILE]));
                    let slot = &mut tile[ly * TILE + lx];
                    if d < slot.0 {
                        let mix = |v: &[f32]| v[k] + (v[k + 1] - v[k]) * t;
                        *slot = (d, mix(&bed.heights), mix(&bed.half), k as f32 + t);
                    }
                }
            }
        }
        let last = bed.points.len() as f32 - 1.0;
        let spacing = (bed.points[1][0] - bed.points[0][0]).hypot(bed.points[1][1] - bed.points[0][1]);
        // How far past the end `a` of the line, which comes there from `b`.
        let past = |a: [f32; 2], b: [f32; 2], i: usize, j: usize| {
            let (x, y) = (a[0] - b[0], a[1] - b[1]);
            ((i as f32 * cell - a[0]) * x + (j as f32 * cell - a[1]) * y) / x.hypot(y).max(1e-3)
        };
        let n = bed.points.len() - 1;
        for ((tx, ty), tile) in best {
            let c_tile = cells.entry((tx, ty)).or_insert_with(|| Box::new([Cell::default(); TILE * TILE]));
            for ly in 0..TILE {
                let j = ty * TILE + ly;
                if j < r.y0 || j > r.y1 {
                    continue;
                }
                for lx in 0..TILE {
                    let i = tx * TILE + lx;
                    if i < r.x0 || i > r.x1 {
                        continue;
                    }
                    let (d, mut level, half, along) = tile[ly * TILE + lx];
                    if d >= half + bed.falloff {
                        continue;
                    }
                    let c = &mut c_tile[ly * TILE + lx];
                    // The ground between two heights is a slope: one left alone right behind the end
                    // would lift it through the road in front of the tunnel. So the bed goes on a
                    // little, climbing as it did.
                    let ends = [(bed.ends[0], along <= 0.0, 0, 1), (bed.ends[1], along >= last, n, n - 1)];
                    if let Some((_, _, a, b)) = ends.into_iter().find(|(e, here, ..)| *e == End::Stop && *here) {
                        let over = past(bed.points[a], bed.points[b], i, j);
                        if over > cell * 1.5 {
                            // Ground lower than the end of the road is filled up beside the tunnel's
                            // walls; the hill is left alone.
                            let v = height.at(i, j);
                            let beside = (d * d - over * over).max(0.0).sqrt();
                            let left = ((half + bed.falloff - over) / (bed.falloff * 0.5).max(1.0)).clamp(0.0, 1.0);
                            let new = v + (strip_height(v, level, beside, half, bed.falloff, &bed.bank) - v) * left;
                            if new > v && c.fill.is_none_or(|f| new > f.0) {
                                c.fill = Some((new, d));
                            }
                            continue;
                        }
                        level += (bed.heights[a] - bed.heights[b]) / spacing.max(1e-3) * over.max(0.0);
                    }
                    let edge = half + bed.bank.map_or(0.0, |b| b.shoulder);
                    if d <= edge {
                        let fade = |e: End, from: f32| if let End::Joined(m) = e { (from * spacing / m).min(1.0) } else { 1.0 };
                        let share = ((edge - d + 0.01) * (fade(bed.ends[0], along).min(fade(bed.ends[1], last - along)) + 1e-3)) as f64;
                        c.level += level as f64 * share;
                        c.share += share;
                        continue;
                    }
                    let v = height.at(i, j);
                    let new = strip_height(v, level, d, half, bed.falloff, &bed.bank);
                    let run = d - edge;
                    if new > v && c.fill.is_none_or(|f| new > f.0) {
                        c.fill = Some((new, run));
                    } else if new < v && c.cut.is_none_or(|f| new < f.0) {
                        c.cut = Some((new, run));
                    }
                }
            }
        }
    }
    for ((tx, ty), tile) in cells {
        for ly in 0..TILE {
            let j = ty * TILE + ly;
            if j < area.y0 || j > area.y1 {
                continue;
            }
            for lx in 0..TILE {
                let i = tx * TILE + lx;
                if i < area.x0 || i > area.x1 {
                    continue;
                }
                let c = &tile[ly * TILE + lx];
                let new = match (c.share > 0.0, c.fill, c.cut) {
                    (true, ..) => (c.level / c.share) as f32,
                    // Between an embankment and a cutting: more of the one that is nearer.
                    (_, Some((f, a)), Some((u, b))) => (f * b + u * a) / (a + b).max(1e-3),
                    (_, Some((v, _)), None) | (_, None, Some((v, _))) => v,
                    _ => continue,
                };
                height.set(i, j, new);
            }
        }
    }
}

impl RoadNet {
    /// The roads that go on from road `edge` to the next junctions (or ends) on both sides, and it.
    pub fn whole_road(&self, edge: u64) -> Vec<u64> {
        let mut out = vec![edge];
        let mut k = 0;
        while k < out.len() {
            let Some(e) = self.edge(out[k]) else { break };
            for node in [e.a, e.b] {
                if self.degree(node) == 2 {
                    out.extend(self.edges.iter().find(|x| (x.a == node || x.b == node) && !out.contains(&x.id)).map(|x| x.id));
                }
            }
            k += 1;
        }
        out
    }

    /// Shapes the terrain under the whole road `edge` is part of, or leaves it alone.
    pub fn set_grade(&mut self, edge: u64, grade: Option<RoadGrade>) {
        let road = self.whole_road(edge);
        self.edges.iter_mut().filter(|e| road.contains(&e.id)).for_each(|e| e.grade = grade);
    }
}

impl World {
    /// Works out the beds of the generated roads again and lays them on the terrain. Returns the
    /// part of the terrain that changed, if any did.
    pub fn lay_road_beds(&mut self) -> Option<Rect> {
        let new = beds_with(&self.road_net, &self.custom_roads, &self.ground());
        // The beds that are gone, changed or new.
        let changed = |a: &[Bed], b: &[Bed]| a.iter().enumerate().filter(|(k, x)| b.get(*k) != Some(*x)).filter_map(|(_, x)| x.area(&self.base)).reduce(|a, b| a.union(b));
        let area = [changed(&self.road_beds, &new), changed(&new, &self.road_beds)].into_iter().flatten().reduce(|a, b| a.union(b));
        self.road_beds = new;
        if area.is_some() {
            self.recompose(area);
        }
        area
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::WorldMeta;

    /// A map of 128 cells of 4 m with hills, and a road across them.
    fn hills() -> (World, Vec<u64>) {
        let mut w = World::new(WorldMeta::new("Beds", 128, 4.0), 20.0);
        for j in 0..128 {
            for i in 0..128 {
                let (x, z) = (i as f32 * 4.0, j as f32 * 4.0);
                w.base.set(i, j, 40.0 + 5.0 * (x / 25.0).sin() + 4.0 * (z / 18.0).cos() + 0.05 * z);
            }
        }
        w.recompose(None);
        let n = &mut w.road_net;
        let p: Vec<u64> = [[60.0, 250.0], [160.0, 250.0], [250.0, 260.0], [400.0, 250.0], [250.0, 400.0]].iter().map(|p| n.add_node(*p)).collect();
        let e = [(0, 1), (1, 2), (2, 3), (2, 4)].iter().map(|(a, b)| n.connect(p[*a], p[*b], "asf2").unwrap()).collect();
        (w, e)
    }

    /// How uneven the ground is across the road, at the most.
    fn tilt(w: &World, net: &RoadNet, edge: u64) -> f32 {
        let lay = super::super::layout(net, &Default::default());
        let s = lay.edges.iter().find(|s| s.edge == edge).unwrap();
        let o = s.outline();
        (0..o.len() / 2).map(|k| (o[k], o[o.len() - 1 - k])).map(|(l, r)| (w.height.sample(l[0], l[1]) - w.height.sample(r[0], r[1])).abs()).fold(0.0, f32::max)
    }

    /// Beside a tunnel whose entrance is raised, low ground is filled up and the hill stays.
    #[test]
    fn the_ground_goes_on_beside_a_raised_tunnel_entrance() {
        let mut w = World::new(WorldMeta::new("Beds", 128, 4.0), 20.0);
        for j in 0..128 {
            for i in 66..128 {
                w.base.set(i, j, 40.0);
            }
        }
        let n = &mut w.road_net;
        let p = [100.0, 240.0, 400.0].map(|x| n.add_node([x, 256.0]));
        n.connect(p[0], p[1], "asf2").unwrap();
        let t = n.connect(p[1], p[2], "asf2").unwrap();
        n.set_built(t, None, Some(Default::default()));
        n.raise_nodes(&[p[1]], 3.0, RoadGrade::default());
        w.lay_road_beds();
        assert!((w.height.sample(249.0, 256.0) - 23.0).abs() < 0.6, "{}", w.height.sample(249.0, 256.0));
        assert_eq!(w.height.sample(272.0, 256.0), 40.0);
    }

    #[test]
    fn raised_nodes_lift_the_ground_and_come_down_to_the_next() {
        let (mut w, e) = hills();
        let net = &mut w.road_net;
        let node = net.edge(e[0]).unwrap().b;
        net.set_grade(e[0], Some(Default::default()));
        w.lay_road_beds();
        let before = w.height.clone();
        w.road_net.raise_nodes(&[node], 2.0, Default::default());
        w.lay_road_beds();
        let up = |x: f32| w.height.sample(x, 250.0) - before.sample(x, 250.0);
        assert!((up(160.0) - 2.0).abs() < 0.1 && up(60.0).abs() < 0.05 && up(110.0) > 0.5, "{} {} {}", up(160.0), up(60.0), up(110.0));
        // Switched off, the ground is as without it; the sculpted terrain never changes.
        for e in &mut w.road_net.edges {
            e.grade = e.grade.map(|g| RoadGrade { off: true, ..g });
        }
        w.lay_road_beds();
        assert_eq!(w.height.data, w.base.data);
    }

    #[test]
    fn graded_roads_lie_level_and_meet_at_one_height() {
        let (mut w, e) = hills();
        let before = w.height.data.clone();
        assert!(w.lay_road_beds().is_none());
        let bare = tilt(&w, &w.road_net.clone(), e[3]);
        let grade = RoadGrade { width: 12.0, ..Default::default() };
        for e in &e {
            w.road_net.set_grade(*e, Some(grade));
        }
        assert!(w.lay_road_beds().is_some());
        let net = w.road_net.clone();
        for e in &e {
            assert!(tilt(&w, &net, *e) < 0.5 && bare > 1.0, "{} of {bare}", tilt(&w, &net, *e));
        }
        // No steps in the ground where the roads meet.
        for k in 0..60 {
            let a = k as f32 * 6.0_f32.to_radians();
            let at = |r: f32| w.height.sample(250.0 + a.cos() * r, 260.0 + a.sin() * r);
            for r in 0..12 {
                assert!((at(r as f32) - at(r as f32 + 1.0)).abs() < 0.9, "{a} {r}");
            }
        }
        // Nothing changes the second time, and without grading the ground is as it was.
        assert!(w.lay_road_beds().is_none());
        for e in &e {
            w.road_net.set_grade(*e, None);
        }
        assert!(w.lay_road_beds().is_some());
        assert_eq!(w.height.data, before);
    }

    #[test]
    fn the_hill_over_a_tunnel_and_the_valley_under_a_bridge_stay() {
        let (mut w, e) = hills();
        w.road_net.set_grade(e[0], Some(Default::default()));
        w.road_net.set_built(e[1], None, Some(Default::default()));
        let before = w.height.clone();
        w.lay_road_beds();
        for x in (172..240).step_by(4) {
            assert_eq!(w.height.sample(x as f32, 254.0), before.sample(x as f32, 254.0));
        }
        // The road comes to the tunnel at the height of the ground there.
        assert!((w.height.sample(160.0, 250.0) - before.sample(160.0, 250.0)).abs() < 0.7);
        // Level across up to the very end, so the hill does not come through the road there.
        for x in 150..=160 {
            let across = |h: &Heightmap| (h.sample(x as f32, 245.5) - h.sample(x as f32, 254.5)).abs();
            assert!(across(&w.height) < 0.15 && across(&before) > 0.5, "{x}: {} of {}", across(&w.height), across(&before));
        }
        w.road_net.set_built(e[1], Some(Default::default()), None);
        w.lay_road_beds();
        assert!((w.height.sample(205.0, 254.0) - before.sample(205.0, 254.0)).abs() < 0.01);
    }

    #[test]
    fn climbs_stay_within_the_limit() {
        let (mut w, e) = hills();
        let steepest = |w: &World| {
            (0..24).map(|k| 270.0 + k as f32 * 5.0).map(|z| (w.height.sample(250.0, z + 5.0) - w.height.sample(250.0, z)).abs() / 5.0).fold(0.0, f32::max)
        };
        assert!(steepest(&w) > 0.12);
        let grade = RoadGrade { grading: RoadGrading { max_grade: 5.0, smooth: 10.0, ..Default::default() }, ..Default::default() };
        for e in &e {
            w.road_net.set_grade(*e, Some(grade));
        }
        w.lay_road_beds();
        assert!(steepest(&w) < 0.06, "{}", steepest(&w));
    }
}
