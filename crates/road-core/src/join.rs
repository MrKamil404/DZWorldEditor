//! Closing the gap between the open ends of two roads. Road pieces come in fixed lengths and
//! bends, so a chain of them rarely ends exactly where the other road begins. The search looks
//! for the chain that comes closest, taking away a few pieces of either road when that gives it
//! room, and what is still missing is shared out over all its joints: each piece moves by a
//! centimetre or two, or laps over the one before it, which cannot be seen.
use crate::{
    document::RoutingSettings,
    geometry::{Point, Port, add, mul, norm, rotate, sub},
    roads::{CatalogPart, PlacedPart, direction_at, endpoint, nearest_progress_within, place, placed_endpoint, startpoint},
};
use anyhow::Result;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

/// The most a joint may open, along the road or sideways, in metres.
const MOST_GAP: f64 = 0.05;
/// The most a piece may lap over the one before it, in metres.
const MOST_LAP: f64 = 0.3;
/// The most a joint may turn, in degrees.
const MOST_TURN: f64 = 0.4;
/// The stretch before the other road on which every way of reaching it counts, in metres; on the
/// way there a few are enough. A gap as long as this leaves room without taking pieces away.
const CLOSING: f64 = 100.0;
/// How far the new pieces may run beside the smooth line between the two ends.
const BESIDE: f64 = 3.0;

/// The end a road can go on from, once `removed` metres of its last pieces are taken away.
#[derive(Clone, Copy, Debug)]
pub struct OpenEnd {
    pub port: Port,
    pub removed: f64,
}

/// The ends road `parts` (without its end piece) can go on from: its last joint, and the ones
/// before it up to `most` metres back. The `k`-th has `k` pieces taken away. At least one piece
/// stays, and nothing is taken from beyond a bridge, where the pieces do not touch.
pub fn open_ends(parts: &[PlacedPart], catalog: &[CatalogPart], most: f64) -> Vec<OpenEnd> {
    let mut out = Vec::new();
    let mut removed = 0.0;
    for n in (1..=parts.len()).rev() {
        let Ok(port) = endpoint(&parts[..n], catalog) else { break };
        if let Some(next) = parts.get(n) {
            let Ok(entry) = startpoint(std::slice::from_ref(next), catalog) else { break };
            let Some(item) = catalog.iter().find(|c| c.path == next.model) else { break };
            removed += item.model.length;
            // A little more than a joint shared out may open or lap.
            if removed > most || norm(sub(entry.p, port.p)) > MOST_LAP * 1.5 { break; }
        }
        out.push(OpenEnd { port, removed });
    }
    out
}

/// The pieces that join two roads.
#[derive(Clone, Debug)]
pub struct Join {
    /// How many pieces to take away from the end of the first and the second road.
    pub back: (usize, usize),
    /// From the first road to the second; empty when their ends already meet.
    pub parts: Vec<PlacedPart>,
}

/// Finds the pieces of `family` between one of the open ends `a` and one of `b`.
pub fn join(a: &[OpenEnd], b: &[OpenEnd], family: &str, catalog: &[CatalogPart], s: &RoutingSettings) -> Option<Join> {
    let choices = choices(family, catalog, s.min_radius);
    let mut pairs: Vec<(usize, usize, f64)> = (0..a.len()).flat_map(|i| (0..b.len()).map(move |j| (i, j))).map(|(i, j)| (i, j, (a[i].removed + b[j].removed) * 0.1)).collect();
    pairs.sort_by(|x, y| x.2.total_cmp(&y.2));
    let mut best: Option<(f64, usize, usize, Vec<PlacedPart>)> = None;
    for (i, j, taken) in pairs {
        if best.is_some() && norm(sub(b[j].port.p, a[i].port.p)) > CLOSING { continue; }
        // Every pair after this one costs more than the best already does.
        if best.as_ref().is_some_and(|b| taken >= b.0) { break; }
        let most = best.as_ref().map_or(f64::INFINITY, |b| b.0 - taken);
        if let Some((cost, parts)) = between(a[i].port, b[j].port, &choices, s.min_radius, most) {
            best = Some((cost + taken, i, j, parts));
        }
    }
    best.map(|(_, i, j, parts)| Join { back: (i, j), parts })
}

/// Straights and curves of the road type, one of each shape: a crosswalk is not laid by itself.
fn choices<'a>(family: &str, catalog: &'a [CatalogPart], min_radius: f64) -> Vec<(&'a CatalogPart, f64)> {
    let mut out: Vec<(&CatalogPart, f64)> = Vec::new();
    for c in catalog.iter().filter(|c| c.family == family && [3, 4].contains(&c.category)) {
        let m = &c.model;
        let (Some(a), Some(b), None, None) = (m.ports[0], m.ports[1], m.ports[2], m.ports[3]) else { continue };
        let turn = angle(mul(a.outward, -1.), b.outward);
        if m.length < 0.1 || (turn.abs() > 1e-5 && m.length / turn.abs() < min_radius - 1e-6) { continue; }
        match out.iter_mut().find(|(o, t)| (o.model.length - m.length).abs() < 0.01 && (t.abs() - turn.abs()).abs() < 1e-4) {
            Some(same) if c.path.len() < same.0.path.len() => *same = (c, turn),
            Some(_) => {}
            None => out.push((c, turn)),
        }
    }
    out
}

/// The turn from direction `a` to direction `b`, left positive.
fn angle(a: Point, b: Point) -> f64 {
    (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1])
}

/// A smooth line that leaves `a` and runs into `b` head on; None when it would bend tighter than
/// `min_radius` or have to turn back.
fn smooth_line(a: Port, b: Port, min_radius: f64) -> Option<Vec<Point>> {
    let (from, to) = (a.outward, mul(b.outward, -1.));
    let chord = sub(b.p, a.p);
    let length = norm(chord);
    if length < 1.0 { return None; }
    let (first, last) = (angle(from, chord).abs(), angle(chord, to).abs());
    if first.max(last) > 1.75 { return None; }
    // The handles that make an arc of a circle of an even bend, and a third of a straight.
    let turn = (first + last).clamp(1e-3, 2.8);
    let handle = length * 2. / 3. * (turn / 4.).tan() / (turn / 2.).sin();
    let (c, d) = (add(a.p, mul(from, handle)), sub(b.p, mul(to, handle)));
    let n = (length / 1.5).ceil().clamp(16., 2000.) as usize;
    let line: Vec<Point> = (0..=n).map(|k| {
        let t = k as f64 / n as f64;
        let u = 1. - t;
        let w = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
        [0, 1].map(|i| w[0] * a.p[i] + w[1] * c[i] + w[2] * d[i] + w[3] * b.p[i])
    }).collect();
    let tight = line.windows(3).any(|w| {
        let (p, q) = (sub(w[1], w[0]), sub(w[2], w[1]));
        angle(p, q).abs() > (norm(p) + norm(q)) * 0.5 / (min_radius * 0.8)
    });
    (!tight).then_some(line)
}

/// What it costs to share `miss` (from the end of the chain to where it should end, on a road
/// heading `to`) and `turn` out over `joints`; None when that could be seen.
fn sharing(miss: Point, to: Point, turn: f64, joints: usize) -> Option<f64> {
    let n = joints as f64;
    let along = (miss[0] * to[0] + miss[1] * to[1]) / n;
    let side = (miss[0] * to[1] - miss[1] * to[0]).abs() / n;
    let turn = turn.abs().to_degrees() / n;
    if !(-MOST_LAP..=MOST_GAP).contains(&along) || side > MOST_GAP || turn > MOST_TURN { return None; }
    Some(along.max(0.) * 100. + (-along).max(0.) * 20. + side * 100. + turn * 10.)
}

/// The cheapest chain from `a` to `b` under `most`, and its cost.
fn between(a: Port, b: Port, choices: &[(&CatalogPart, f64)], min_radius: f64, most: f64) -> Option<(f64, Vec<PlacedPart>)> {
    let to = mul(b.outward, -1.);
    // The ends meet as they are.
    if let Some(cost) = sharing(sub(b.p, a.p), to, angle(a.outward, to), 1) {
        return (cost < most).then(|| (cost, Vec::new()));
    }
    let line = smooth_line(a, b, min_radius)?;
    let cumulative: Vec<f64> = std::iter::once(0.).chain(line.windows(2).scan(0., |walked, w| { *walked += norm(sub(w[1], w[0])); Some(*walked) })).collect();
    let length = *cumulative.last()?;
    let ahead = choices.iter().map(|c| c.0.model.length).fold(0., f64::max) + 10.;

    struct Node { parent: usize, piece: (usize, bool), at: Port, progress: f64, cost: f64, bend: f64, pieces: usize, joints: Point, alive: bool }
    let mut nodes = vec![Node { parent: usize::MAX, piece: (0, false), at: a, progress: 0., cost: 0., bend: 0., pieces: 0, joints: [0., 0.], alive: true }];
    // One chain is carried on for every small range of place and heading: the ends that can be
    // reached stay as varied as the pieces allow, and one of them fits.
    let mut cells: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut queue = BinaryHeap::from([Reverse((0i64, 0usize))]);
    let mut best: Option<(f64, usize)> = None;
    while let Some(Reverse((_, id))) = queue.pop() {
        if nodes.len() > 400_000 { break; }
        let Node { at, progress, cost, bend, pieces, joints, alive, .. } = nodes[id];
        if !alive || cost >= best.map_or(most, |b| b.0) { continue; }
        for (k, (item, own)) in choices.iter().enumerate() {
            for reverse in [false, true] {
                if reverse && own.abs() < 1e-5 { continue; }
                let Ok(next) = place(item, at, reverse).and_then(|p| placed_endpoint(&p, &item.model)) else { continue };
                let (off, reached) = nearest_progress_within(next.p, &line, &cumulative, progress - 1., progress + ahead);
                if off > BESIDE || reached <= progress + 0.01 { continue; }
                let (before, after) = (direction_at(&line, progress), direction_at(&line, reached));
                let heading = angle(next.outward, after).to_degrees();
                if heading.abs() > 25. { continue; }
                let bent = if reverse { -own } else { *own };
                let wanted = angle(before, after);
                let radius = item.model.length / bent.abs().max(1e-9);
                let mut step = off * off / 9. * (reached - progress) * 0.3
                    + (bent - wanted).abs().to_degrees() * 0.3
                    + heading * heading * 0.01
                    // Of two ways round, the gentler one.
                    + 600. * item.model.length / (radius * radius)
                    + 0.6;
                // Bends one way and back, unless the line itself does so.
                if bent.abs() > 0.012 && bend.abs() > 0.012 && bent.signum() != bend.signum() {
                    step += if bent * wanted > 0. && wanted.abs() > 0.004 { 0.5 } else { 3. };
                }
                let total = cost + step;
                if total >= best.map_or(most, |b| b.0) { continue; }
                let mut node = Node { parent: id, piece: (k, reverse), at: next, progress: reached, cost: total, bend: if bent.abs() > 0.012 { bent } else { bend }, pieces: pieces + 1, joints: add(joints, at.p), alive: true };
                // Turning every joint a little moves the end of the chain too, by how far each
                // of them is from it.
                let turn = angle(next.outward, to);
                let arm = sub(mul(next.p, (pieces + 1) as f64), node.joints);
                let miss = sub(sub(b.p, next.p), mul([-arm[1], arm[0]], turn / (pieces + 2) as f64));
                if let Some(extra) = sharing(miss, to, turn, pieces + 2)
                    && best.is_none_or(|b| total + extra < b.0) && total + extra < most
                {
                    best = Some((total + extra, nodes.len()));
                    node.alive = false;
                    nodes.push(node);
                    // The same chain may go on as well, for a better fit.
                    let last = nodes.last().unwrap();
                    node = Node { alive: true, ..*last };
                }
                if reached >= length - 1. { continue; }
                let side = {
                    let d = sub(next.p, a.p);
                    // Which side of the line the end is on, from the line's own point there.
                    let i = cumulative.partition_point(|c| *c <= reached).clamp(1, line.len() - 1) - 1;
                    let q = sub(add(line[i], mul(after, reached - cumulative[i])), a.p);
                    let e = sub(d, q);
                    off * (after[0] * e[1] - after[1] * e[0]).signum()
                };
                let fine = if length - reached > CLOSING { 3. } else { 1. };
                let key = ((reached / 2.) as i64, (side / 0.4 / fine).round() as i64, (heading / fine).round() as i64);
                if let Some(old) = cells.get(&key) {
                    if nodes[*old].cost <= total { continue; }
                    nodes[*old].alive = false;
                }
                cells.insert(key, nodes.len());
                queue.push(Reverse(((reached * 1000.) as i64, nodes.len())));
                nodes.push(node);
            }
        }
    }
    let (cost, last) = best?;
    let mut chain = Vec::new();
    let mut k = last;
    while nodes[k].parent != usize::MAX {
        chain.push(nodes[k].piece);
        k = nodes[k].parent;
    }
    chain.reverse();
    let pieces: Vec<(&CatalogPart, bool)> = chain.into_iter().map(|(k, r)| (choices[k].0, r)).collect();
    settle(&pieces, a, b).ok().map(|p| (cost, p))
}

/// Lays a chain that nearly reaches from `a` to `b` so that it does, every joint taking its share
/// of what is missing.
fn settle(chain: &[(&CatalogPart, bool)], a: Port, b: Port) -> Result<Vec<PlacedPart>> {
    let joints = (chain.len() + 1) as f64;
    let lay = |step: f64| -> Result<(Vec<PlacedPart>, Port)> {
        let mut at = a;
        let mut out = Vec::with_capacity(chain.len());
        for (item, reverse) in chain {
            at.outward = rotate(at.outward, step);
            let p = place(item, at, *reverse)?;
            at = placed_endpoint(&p, &item.model)?;
            out.push(p);
        }
        Ok((out, at))
    };
    let (_, end) = lay(0.)?;
    let (mut parts, end) = lay(angle(end.outward, mul(b.outward, -1.)) / joints)?;
    let miss = sub(b.p, end.p);
    for (k, p) in parts.iter_mut().enumerate() {
        p.position = add(p.position, mul(miss, (k + 1) as f64 / joints));
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::roads::fit;

    fn catalog() -> Vec<CatalogPart> {
        [("asf2_6.p3d", 3), ("asf2_6_crosswalk.p3d", 3), ("asf2_12.p3d", 3), ("asf2_25.p3d", 3), ("asf2_0 2000.p3d", 4), ("asf2_1 1000.p3d", 4), ("asf2_7 100.p3d", 4), ("asf2_10 100.p3d", 4), ("asf2_10 75.p3d", 4), ("asf2_15 75.p3d", 4), ("asf2_10 50.p3d", 4), ("asf2_22 50.p3d", 4), ("asf2_10 25.p3d", 4), ("asf2_30 25.p3d", 4), ("asf2_60 10.p3d", 4), ("asf2_6konec.p3d", 6)]
            .iter().map(|(n, c)| CatalogPart { path: n.to_string(), family: "asf2".into(), category: *c, index: 0, road_type_index: 0, model: crate::geometry::filename_model(n).unwrap() }).collect()
    }

    /// The pieces of a road along `line` without its end pieces, last one at the open end.
    fn road(line: &[Point], cat: &[CatalogPart]) -> Vec<PlacedPart> {
        let mut parts = fit(line, "asf2", cat, &RoutingSettings::default(), |_, _| true).unwrap();
        parts.pop();
        parts
    }

    /// Joins the ends of two roads and checks every joint from one to the other.
    fn check(a: &[Point], b: &[Point]) -> Join {
        let cat = catalog();
        let s = RoutingSettings::default();
        let (a, b) = (road(a, &cat), road(b, &cat));
        let began = std::time::Instant::now();
        let j = join(&open_ends(&a, &cat, 75.), &open_ends(&b, &cat, 75.), "asf2", &cat, &s).expect("no way to join them");
        eprintln!("back {:?}, {} pieces, {:?}: {:?}", j.back, j.parts.len(), began.elapsed(), j.parts.iter().map(|p| &p.model).collect::<Vec<_>>());
        let mut chain = a[a.len() - 1 - j.back.0..a.len() - j.back.0].to_vec();
        chain.extend(j.parts.iter().cloned());
        chain.extend(crate::roads::flip(&b[b.len() - 1 - j.back.1..b.len() - j.back.1]));
        for w in chain.windows(2) {
            let (end, start) = (endpoint(&w[..1], &cat).unwrap(), startpoint(&w[1..], &cat).unwrap());
            let miss = sub(start.p, end.p);
            let along = miss[0] * end.outward[0] + miss[1] * end.outward[1];
            let side = (miss[0] * end.outward[1] - miss[1] * end.outward[0]).abs();
            let turn = angle(end.outward, mul(start.outward, -1.)).to_degrees().abs();
            assert!(along < 0.1 && along > -0.4 && side < 0.12 && turn < 0.5, "along {along:.3} side {side:.3} turn {turn:.2} at {} {}", w[0].model, w[1].model);
        }
        assert!(!j.parts.iter().any(|p| p.model.contains("crosswalk") || p.model.contains("60 10")));
        j
    }

    #[test]
    fn roads_with_a_short_gap_between_them_are_joined() {
        // The gap of the roads in a line is no multiple of a piece.
        check(&[[0., 0.], [0., 200.]], &[[0., 400.], [0., 209.3]]);
        // One comes at an angle, as when two roads were drawn towards each other.
        check(&[[0., 0.], [0., 200.]], &[[80., 380.], [4., 212.]]);
        // Beside each other.
        check(&[[0., 0.], [0., 200.]], &[[5., 420.], [5., 215.]]);
    }

    #[test]
    fn roads_far_apart_and_round_a_corner_are_joined() {
        check(&[[0., 0.], [0., 200.]], &[[60., 700.], [60., 450.]]);
        check(&[[0., 0.], [0., 200.]], &[[300., 260.], [60., 260.]]);
        check(&[[0., 0.], [0., 200.]], &[[300., 220.], [20., 220.]]);
    }

    #[test]
    fn ends_that_overlap_or_meet_are_joined() {
        check(&[[0., 0.], [0., 200.]], &[[0., 400.], [0., 192.]]);
        let cat = catalog();
        let a = road(&[[0., 0.], [0., 200.]], &cat);
        let end = endpoint(&a, &cat).unwrap();
        let ends = [OpenEnd { port: end, removed: 0. }];
        let other = [OpenEnd { port: Port { p: end.p, outward: mul(end.outward, -1.) }, removed: 0. }];
        let j = join(&ends, &other, "asf2", &cat, &RoutingSettings::default()).unwrap();
        assert!(j.parts.is_empty() && j.back == (0, 0));
    }

    #[test]
    fn roads_that_run_the_same_way_are_not_joined() {
        let cat = catalog();
        let ends = |x: f64| open_ends(&road(&[[x, 0.], [x, 200.]], &cat), &cat, 75.);
        assert!(join(&ends(0.), &ends(10.), "asf2", &cat, &RoutingSettings::default()).is_none());
    }

    #[test]
    fn pieces_are_not_taken_from_beyond_a_bridge() {
        let cat = catalog();
        let mut parts = road(&[[0., 0.], [0., 100.]], &cat);
        let n = parts.len();
        parts.extend(road(&[[0., 140.], [0., 200.]], &cat).into_iter().skip(1));
        assert!(open_ends(&parts, &cat, 1000.).len() <= parts.len() - n);
    }
}
