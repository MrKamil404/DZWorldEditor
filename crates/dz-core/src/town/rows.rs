//! Rows of terraced houses along the streets.
//!
//! The houses of a row share their walls, so a street of a city is closed from corner to corner.
//! The corner houses stand first. What is free between them is then shared out: houses are chosen
//! whose widths add up to that length, so the last one meets the wall of the next corner house.
//! Where no choice fits, or a row is long, a way into the yards stays open that a cart could use:
//! never a slit between two walls.

use super::plots::{Builder, Joined, Placed, Room, BACK};
use super::streets::{along, length, nearest};
use super::{data, TownRole};
use crate::footprint::{Footprint, Point};
use crate::objects::Obj;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;

/// The narrowest and the widest way left between two houses that do not touch.
const WAY: [f32; 2] = [4.5, 7.5];
/// How far two neighbours may stand in one another, so that a row ends right at a wall.
const TIGHT: f32 = 0.3;
/// Metres a usual house is wide.
const USUAL: f32 = 12.0;

/// A side wall of a corner house that a row is joined to.
pub(super) struct Wall {
    pub street: usize,
    pub side: f32,
    /// Whether the row runs onwards along the street from here (1) or back (-1).
    pub way: f32,
    /// The front end of the wall, and the direction square to it, away from the house.
    pub at: Point,
    pub dir: Point,
    /// The middle of the corner house.
    pub house: Point,
}

/// What ends a stretch of a street that is free for houses.
#[derive(Clone, Copy, PartialEq)]
enum End {
    /// The wall of a corner house.
    Wall(usize),
    /// Something else stands there, and needs a way past it.
    Taken,
    /// A road, or the end of the land.
    Open,
}

struct Run {
    t: [f32; 2],
    ends: [End; 2],
}

/// A house to choose for a row.
#[derive(Clone, Copy)]
struct Choice {
    building: usize,
    width: f32,
    weight: f32,
}

/// Where a row goes, in metres along the line of the fronts.
#[derive(Clone, Copy)]
struct Stretch {
    from: f32,
    to: f32,
    /// Whether it has to touch what is at its start and at its end.
    joins: [bool; 2],
}

/// Houses whose widths add up to `len`, or to at most `less` below it, or to at most `more` above
/// it for each house. Neighbours differ where they can.
fn fill(list: &[Choice], len: f32, less: f32, more: f32, rng: &mut StdRng) -> Option<Vec<Choice>> {
    // So much is left to the choice that has to come out right.
    const REST: f32 = 45.0;
    for _ in 0..12 {
        let (mut row, mut left): (Vec<Choice>, f32) = (Vec::new(), len);
        while left > REST {
            let c = *list.choose_weighted(rng, |c| c.weight).ok()?;
            if list.len() > 2 && row.last().is_some_and(|l| l.building == c.building) {
                continue;
            }
            left -= c.width;
            row.push(c);
        }
        let mut found: Vec<([usize; 4], usize, f32)> = Vec::new();
        let mut look = |ks: [usize; 4], n: usize| {
            let sum: f32 = ks[..n].iter().map(|k| list[*k].width).sum();
            if sum < left - less || sum > left + more * (row.len() + n) as f32 {
                return;
            }
            let twice = (1..n).filter(|i| ks[*i] == ks[i - 1]).count() as i32;
            found.push((ks, n, ks[..n].iter().map(|k| list[*k].weight).product::<f32>() * 0.15f32.powi(twice)));
        };
        for a in 0..list.len() {
            look([a, 0, 0, 0], 1);
            for b in a..list.len() {
                look([a, b, 0, 0], 2);
                for c in b..list.len() {
                    look([a, b, c, 0], 3);
                    for d in c..list.len() {
                        look([a, b, c, d], 4);
                    }
                }
            }
        }
        let Ok((ks, n, _)) = found.choose_weighted(rng, |f| f.2) else { continue };
        row.extend(ks[..*n].iter().map(|k| list[*k]));
        let same = |row: &[Choice]| row.windows(2).filter(|w| w[0].building == w[1].building).count();
        let mut best = row.clone();
        for _ in 0..8 {
            row.shuffle(rng);
            if same(&row) < same(&best) {
                best = row.clone();
            }
        }
        return Some(best);
    }
    None
}

impl Builder<'_> {
    /// Rows of terraced houses that share their walls, the middle of the place first.
    pub fn place_terraces(&mut self, rng: &mut StdRng) {
        let mut order = Vec::new();
        for street in 0..self.net.streets.len() {
            for side in [1.0f32, -1.0] {
                order.push((self.zone_at(self.at(street, side, self.lengths[street] * 0.5, 12.0).0), street, side));
            }
        }
        order.sort_by_key(|o| (o.0, o.1));
        for (zone, street, side) in order {
            if !(0..3).any(|z| self.g.zones[z].terraces > 0.0 && self.lists.contains_key(&(TownRole::Terrace, z, self.road_kind(street)))) {
                continue;
            }
            let set = self.g.zones[zone].setback;
            let (near, far) = (set[0].min(set[1]), set[0].max(set[1]));
            let setback = rng.gen_range(near..=far);
            // Beside a corner house the row keeps to its line.
            let line = |b: &Self| if b.walls.iter().any(|w| w.street == street && w.side == side) { (near + far) * 0.5 } else { setback };
            let mut runs = self.free_runs(street, side, line(self));
            // A row that would reach a corner gets the corner house first.
            let ends: Vec<f32> = runs.iter().flat_map(|r| (0..2).filter(|k| r.ends[*k] == End::Open).map(|k| r.t[k])).collect();
            let mut more = false;
            for t in ends {
                if rng.gen::<f32>() < self.terraces_at(street, side, t) {
                    more |= self.corner_by(street, side, t, rng);
                }
            }
            if more {
                runs = self.free_runs(street, side, line(self));
            }
            let setback = line(self);
            for run in runs {
                self.fill_run(street, side, setback, &run, rng);
            }
        }
    }

    /// The share of terraced houses at a place on a street.
    fn terraces_at(&self, street: usize, side: f32, t: f32) -> f32 {
        let zone = self.zone_at(self.at(street, side, t, self.net.streets[street].half + 8.0).0);
        if self.lists.contains_key(&(TownRole::Terrace, zone, self.road_kind(street))) { self.g.zones[zone].terraces.clamp(0.0, 1.0) } else { 0.0 }
    }

    /// A point on the line of the fronts. It follows the street without its small corners.
    fn front_at(&self, street: usize, side: f32, t: f32, setback: f32) -> Point {
        let line = &self.net.streets[street].points;
        let (a, b) = (along(line, (t - 3.0).max(0.0)).0, along(line, t + 3.0).0);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.01);
        let (p, d) = (along(line, t).0, self.edge(street, t) + self.city_setback(street, t, setback));
        [p[0] + (b[1] - a[1]) / l * side * d, p[1] - (b[0] - a[0]) / l * side * d]
    }

    /// The ground a metre of a row takes at a place on a street, or past its end.
    fn slice(&self, street: usize, side: f32, t: f32, setback: f32) -> Footprint {
        const DEEP: f32 = 10.0;
        let on = t.clamp(0.0, self.lengths[street]);
        let (p, out) = self.at(street, side, on, self.edge(street, on) + self.city_setback(street, on, setback) + 0.3 + DEEP * 0.5);
        // Along the street lies square to the way out.
        let past = (t - on) * side;
        Footprint::new([p[0] - out[1] * past, p[1] + out[0] * past], out[0].atan2(out[1]).to_degrees(), [0.5, DEEP * 0.5])
    }

    /// How much of a stretch stays open at one of its ends, so that there is a way past what
    /// stands there.
    fn margin(&self, street: usize, side: f32, setback: f32, run: &Run, end: usize) -> f32 {
        let way = if end == 0 { -1.0 } else { 1.0 };
        match run.ends[end] {
            End::Wall(_) => 0.0,
            End::Taken => WAY[0] - 0.8,
            End::Open => (0..8).map(|k| k as f32 * 0.5).find(|d| self.site.solids.hit(&self.slice(street, side, run.t[end] + way * d, setback), 0.8)).map_or(0.0, |d| WAY[0] - 0.8 - d),
        }
    }

    /// What is in the way of a house at a place on a street, if anything is.
    fn in_way(&self, street: usize, side: f32, t: f32, setback: f32) -> Option<End> {
        if self.terraces_at(street, side, t) <= 0.0 {
            return Some(End::Open);
        }
        // No row runs round a sharp bend, or where a pavement ends.
        let line = &self.net.streets[street].points;
        let ways = [t - 6.0, t + 6.0].map(|t| along(line, t.clamp(0.0, self.lengths[street])).1);
        if ways[0][0] * ways[1][0] + ways[0][1] * ways[1][1] < 0.987 || (self.edge(street, t - 1.0) - self.edge(street, t + 1.0)).abs() > 0.5 {
            return Some(End::Taken);
        }
        let f = self.slice(street, side, t, setback);
        if !self.off_roads(&f, 0.3) || !self.off_walks(&f, 0.05) || !f.corners().iter().all(|p| self.area.contains(*p) && self.site.dry(self.w, *p)) {
            return Some(End::Open);
        }
        (self.site.solids.hit(&f, 0.8) || self.free.hit(&f, 0.0) || self.grounds.iter().any(|(_, g)| g.gap(&f) < 0.0)).then_some(End::Taken)
    }

    /// The stretches of a side of a street that are free for rows.
    fn free_runs(&self, street: usize, side: f32, setback: f32) -> Vec<Run> {
        let all = self.lengths[street];
        let steps = all.floor().max(1.0) as usize;
        let at = |k: usize| all * k as f32 / steps as f32;
        let states: Vec<Option<End>> = (0..=steps).map(|k| self.in_way(street, side, at(k), setback)).collect();
        let edge = |mut free: f32, mut taken: f32| {
            for _ in 0..5 {
                let mid = (free + taken) * 0.5;
                if self.in_way(street, side, mid, setback).is_none() { free = mid } else { taken = mid }
            }
            free
        };
        let mut out = Vec::new();
        let mut k = 0;
        while k <= steps {
            if states[k].is_some() {
                k += 1;
                continue;
            }
            let first = k;
            while k < steps && states[k + 1].is_none() {
                k += 1;
            }
            let mut run = Run { t: [at(first), at(k)], ends: [End::Open; 2] };
            if first > 0 {
                run.t[0] = edge(run.t[0], at(first - 1));
                run.ends[0] = states[first - 1].unwrap_or(End::Open);
            }
            if k < steps {
                run.t[1] = edge(run.t[1], at(k + 1));
                run.ends[1] = states[k + 1].unwrap_or(End::Open);
            }
            for (e, way) in [(0, 1.0), (1, -1.0)] {
                for (i, w) in self.walls.iter().enumerate().filter(|(_, w)| w.street == street && w.side == side && w.way == way) {
                    let t = self.wall_at(w, setback);
                    if (t - run.t[e]).abs() < 4.0 {
                        (run.t[e], run.ends[e]) = (t, End::Wall(i));
                    }
                }
            }
            out.push(run);
            k += 1;
        }
        out
    }

    /// How far along its street the line of the fronts meets the wall of a corner house.
    fn wall_at(&self, w: &Wall, setback: f32) -> f32 {
        let near = nearest(&self.net.streets[w.street].points, w.at).1;
        let past = |t: f32| { let p = self.front_at(w.street, w.side, t, setback); (p[0] - w.at[0]) * w.dir[0] + (p[1] - w.at[1]) * w.dir[1] };
        let (mut before, mut after) = (near - w.way * 5.0, near + w.way * 5.0);
        for _ in 0..12 {
            let mid = (before + after) * 0.5;
            if past(mid) < 0.0 { before = mid } else { after = mid }
        }
        (before + after) * 0.5
    }

    /// How far a side of a street is free from a wall on, up to `most` metres, and whether
    /// something stands there then.
    pub fn free_from(&self, w: &Wall, setback: f32, most: f32) -> (f32, bool) {
        let t = self.wall_at(w, setback);
        let mut far = 1.4;
        while far < most {
            let at = t + w.way * far;
            if at < 0.0 || at > self.lengths[w.street] {
                return (far, false);
            }
            if let Some(end) = self.in_way(w.street, w.side, at, setback) {
                return (far - 0.5, end == End::Taken);
            }
            far += 0.5;
        }
        (most, false)
    }

    /// The houses to choose from in a part of the place, on a kind of road.
    fn choices(&mut self, zone: usize, road: usize) -> Vec<Choice> {
        let list = self.lists.get(&(TownRole::Terrace, zone, road)).cloned().unwrap_or_default();
        list.into_iter().filter_map(|(building, weight)| {
            let [east, west, _] = self.joint(building)?;
            Some(Choice { building, width: east + west, weight })
        }).collect()
    }

    /// From the origin of a model to the walls it shares in the east and in the west, and how far
    /// behind the line of the row the origin stands.
    fn joint(&mut self, building: usize) -> Option<[f32; 3]> {
        let path = self.g.buildings[building].model.clone();
        let m = self.model(&path)?;
        let (hx, _) = m.info.footprint();
        let [cx, _, cz] = m.info.center;
        // The table counts from the middles of the models, objects stand by their origins.
        Some(match data::terrace(&path) {
            Some(j) => [j.east + cx, j.west - cx, j.north - cz],
            None => [(m.info.max[0] - 0.02).max(hx * 0.5), (-m.info.min[0] - 0.02).max(hx * 0.5), -m.info.min[2] - BACK],
        })
    }

    /// Shares a free stretch of a street out among rows, ways into the yards and land for others.
    fn fill_run(&mut self, street: usize, side: f32, setback: f32, run: &Run, rng: &mut StdRng) {
        let line = self.front_line(street, side, setback, run, 0.0);
        let wall = |e: End| matches!(e, End::Wall(_));
        let (mut s, end) = (self.margin(street, side, setback, run, 0), length(&line) - self.margin(street, side, setback, run, 1));
        let share = |b: &Self, s: f32| b.terraces_at(street, side, run.t[0] + s);
        let mut joined = wall(run.ends[0]);
        // A row that reaches a corner without its house would look cut off.
        let bare = [0, 1].map(|k| run.ends[k] == End::Open && self.corner_waits(street, side, run.t[k]));
        let end = if bare[1] { end - rng.gen_range(16.0..26.0) } else { end };
        let mut built = joined || !bare[0] && rng.gen::<f32>() < share(self, s);
        while end - s > 7.0 {
            if !built {
                let empty = rng.gen_range(18.0..40.0);
                if wall(run.ends[1]) && s + empty + WAY[0] + USUAL > end {
                    // The last corner house gets a neighbour or a few.
                    let from = (end - USUAL * rng.gen_range(1.5..4.0)).max(s);
                    self.put_row(street, side, setback, run, Stretch { from, to: end, joins: [false, true] }, rng);
                    return;
                }
                s += empty;
                built = rng.gen::<f32>() < share(self, s);
                joined = false;
                continue;
            }
            let most = if joined { 3 + (5.0 * share(self, s)) as usize } else { 8 };
            let want = USUAL * rng.gen_range(3..=most.max(3)) as f32;
            let rest = if wall(run.ends[1]) { WAY[1] + USUAL } else { WAY[1] + USUAL * 2.0 };
            let last = s + want + rest > end;
            // What is too little for another row is closed.
            let to = if last { end } else { s + want };
            let ended = self.put_row(street, side, setback, run, Stretch { from: s, to, joins: [joined, last && wall(run.ends[1])] }, rng);
            if last {
                return;
            }
            s = ended + rng.gen_range(WAY[0]..WAY[1]);
            joined = false;
            built = rng.gen::<f32>() < share(self, s);
        }
    }

    /// The line of the fronts along a stretch, `back` metres behind the usual one.
    fn front_line(&self, street: usize, side: f32, setback: f32, run: &Run, back: f32) -> Vec<Point> {
        let long = run.t[1] - run.t[0];
        let steps = (long / 2.0).ceil().max(1.0) as usize;
        (0..=steps).map(|k| {
            let t = run.t[0] + long * k as f32 / steps as f32;
            let (p, q) = (self.front_at(street, side, t, setback), along(&self.net.streets[street].points, t).0);
            let l = (p[0] - q[0]).hypot(p[1] - q[1]).max(0.01);
            [p[0] + (p[0] - q[0]) / l * back, p[1] + (p[1] - q[1]) / l * back]
        }).collect()
    }

    /// Whether a house fits beside a wall of a corner house that is about to be built.
    pub fn takes_house(&mut self, wall: usize, setback: f32, rng: &mut StdRng) -> bool {
        const LONG: f32 = 24.0;
        let w = &self.walls[wall];
        let (street, side, way) = (w.street, w.side, w.way);
        let t = self.wall_at(w, setback);
        let far = (t + way * LONG).clamp(0.0, self.lengths[street]);
        let (ends, joins) = if way > 0.0 { ([End::Wall(wall), End::Open], [true, false]) } else { ([End::Open, End::Wall(wall)], [false, true]) };
        let run = Run { t: [t.min(far), t.max(far)], ends };
        let long = length(&self.front_line(street, side, setback, &run, 0.0));
        self.plan_row(street, side, setback, &run, Stretch { from: 0.0, to: long, joins }, rng).iter().any(|r| !r.is_empty())
    }

    /// Builds a row on a stretch. Gives where on the line it ends.
    fn put_row(&mut self, street: usize, side: f32, setback: f32, run: &Run, at: Stretch, rng: &mut StdRng) -> f32 {
        let mut ended = at.from;
        for (k, row) in self.plan_row(street, side, setback, run, at, rng).into_iter().enumerate() {
            // One city house on its own looks cut off.
            if row.is_empty() || row.len() < 2 && !at.joins[k] {
                continue;
            }
            if k == 0 {
                ended = at.from + row.iter().map(|h| h.width).sum::<f32>();
            }
            self.put_joined(row, street, side, rng);
        }
        ended
    }

    /// The houses for a stretch: those from its start on, and those up to its end.
    fn plan_row(&mut self, street: usize, side: f32, setback: f32, run: &Run, at: Stretch, rng: &mut StdRng) -> [Vec<Joined>; 2] {
        let long = at.to - at.from;
        let middle = run.t[0] + (at.from + at.to) * 0.5;
        let zone = self.zone_at(self.at(street, side, middle, self.net.streets[street].half + 8.0).0);
        let list = self.choices(zone, self.road_kind(street));
        if list.is_empty() {
            return Default::default();
        }
        // How much shorter a row may be that does not have to end at a wall. With few kinds of
        // houses to choose from it takes more.
        let slack = |go: usize, usual: f32| if go < 4 { usual } else { usual.max(list.iter().map(|c| c.width).fold(f32::MAX, f32::min)) };
        // How many of the houses belong to its start when it stays open somewhere.
        let split = |row: Vec<Choice>, rng: &mut StdRng| { let k = if row.len() == 1 { rng.gen_range(0..=1) } else { rng.gen_range(1..row.len()) }; (row, k) };
        // Those that fitted best so far: from the start, and from the end of the stretch.
        let mut best: [Vec<Joined>; 2] = [Vec::new(), Vec::new()];
        for go in 0..14 {
            // `first` houses are counted from the start, the others from the end.
            let (row, first, closed) = match at.joins {
                [true, true] => match fill(&list, long, 0.05, TIGHT, rng).filter(|_| go < 9) {
                    Some(row) => { let n = row.len(); (row, n, true) }
                    None => {
                        let Some(row) = fill(&list, long - WAY[0], slack(go, 5.0), 0.0, rng) else { continue };
                        let (row, k) = split(row, rng);
                        (row, k, false)
                    }
                },
                [false, true] => { let Some(row) = fill(&list, long, slack(go, 4.0), 0.0, rng) else { continue }; (row, 0, false) }
                [_, false] => { let Some(row) = fill(&list, long, slack(go, 3.0), 0.0, rng) else { continue }; let n = row.len(); (row, n, false) }
            };
            let mut stood = Vec::new();
            for back in [0.0, 0.25, 0.5, 0.9] {
                let line = self.front_line(street, side, setback, run, back);
                stood = self.stand_row(&line, side, &row, first, at, closed);
                if stood.iter().all(|h| self.off_walks(&h.foot, 0.05) && self.off_roads(&h.foot, 0.3)) {
                    break;
                }
            }
            let walls: Vec<Point> = run.ends.iter().filter_map(|e| if let End::Wall(i) = e { Some(self.walls[*i].house) } else { None }).collect();
            let good: Vec<bool> = stood.iter().map(|h| self.fits_beside(&h.foot, &walls)).collect();
            let whole = good.iter().all(|g| *g);
            // Without a gap from each end on.
            let (from_start, from_end) = if closed || first > 0 && first < row.len() {
                (good.iter().take_while(|g| **g).count(), good.iter().rev().take_while(|g| **g).count())
            } else if first == 0 { (0, good.iter().rev().take_while(|g| **g).count()) } else { (good.iter().take_while(|g| **g).count(), 0) };
            let (a, b) = if whole { (first, row.len() - first) } else { (from_start.min(first), if closed { from_end } else { from_end.min(row.len() - first) }) };
            if a + b > best[0].len() + best[1].len() || whole {
                let end = stood.split_off(stood.len() - b);
                stood.truncate(a);
                best = [stood, end];
            }
            if whole {
                break;
            }
        }
        best
    }

    /// The houses of a row on the line of the fronts: the `first` ones from the start of the
    /// stretch on, the others up to its end. Closed, they reach from one to the other.
    fn stand_row(&mut self, line: &[Point], side: f32, row: &[Choice], first: usize, at: Stretch, closed: bool) -> Vec<Joined> {
        let whole = length(line);
        let to = if at.joins[1] { whole } else { at.to.min(whole) };
        let sum = |r: &[Choice]| r.iter().map(|c| c.width).sum::<f32>();
        let mut tight = if closed { (sum(row) - (to - at.from)) / row.len() as f32 } else { 0.0 };
        let mut out = Vec::new();
        // On a bend the way along the walls is a little longer than the line.
        for _ in 0..3 {
            out.clear();
            let mut s = at.from;
            let mut from = along(line, s).0;
            for (k, c) in row.iter().enumerate() {
                if k == first {
                    s = to - sum(&row[k..]);
                    from = along(line, s.max(0.0)).0;
                }
                let width = c.width - tight;
                // The far end of its front lies on the line again.
                let mut far = s + width;
                let mut p = along(line, far).0;
                for _ in 0..4 {
                    far += width - (p[0] - from[0]).hypot(p[1] - from[1]);
                    p = if far <= whole { along(line, far).0 } else { let (e, d) = along(line, whole); [e[0] + d[0] * (far - whole), e[1] + d[1] * (far - whole)] };
                }
                let l = (p[0] - from[0]).hypot(p[1] - from[1]).max(0.01);
                let dir = [(p[0] - from[0]) / l, (p[1] - from[1]) / l];
                if let Some(h) = self.stand_house(c, from, dir, [dir[1] * side, -dir[0] * side], width) {
                    out.push(h);
                }
                from = [from[0] + dir[0] * width, from[1] + dir[1] * width];
                s = far;
            }
            if !closed || (s - to).abs() < 0.02 {
                break;
            }
            tight += (s - to) / row.len() as f32;
        }
        out
    }

    /// One house of a row, with the start of its front at `from`.
    fn stand_house(&mut self, c: &Choice, from: Point, dir: Point, out: Point, width: f32) -> Option<Joined> {
        let [east, west, north] = self.joint(c.building)?;
        let m = self.model(&self.g.buildings[c.building].model.clone())?;
        // With the front to the south, east lies to the right of someone looking out of the
        // back: along the row when it lies on its left.
        let yaw = (-out[0]).atan2(-out[1]).to_degrees() - 180.0;
        let (sin, cos) = yaw.to_radians().sin_cos();
        let forward = cos * dir[0] - sin * dir[1] > 0.0;
        let along_row = if forward { west } else { east } - (c.width - width) * 0.5;
        let behind = BACK + north;
        let o = Obj { x: from[0] + dir[0] * along_row + out[0] * behind, z: from[1] + dir[1] * along_row + out[1] * behind, elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
        let foot = Footprint::of(&o, &m.info);
        Some(Joined { building: c.building, object: o, foot, width, middle: [from[0] + dir[0] * width * 0.5, from[1] + dir[1] * width * 0.5] })
    }

    /// Whether a house of a row fits. It joins the corner houses at `walls`, and may touch the
    /// first house of the other row there, behind the corner house. From any other building it
    /// keeps far enough for a way between them.
    fn fits_beside(&self, f: &Footprint, walls: &[Point]) -> bool {
        let f = f.grown(-0.05);
        let away = |o: &Footprint| walls.iter().map(|w| (w[0] - o.centre[0]).hypot(w[1] - o.centre[1])).fold(f32::MAX, f32::min);
        // How near it may come: nothing holds for a corner house it joins.
        let room = |p: &Placed| match away(&p.foot) {
            d if d < 0.01 => f32::MIN,
            d if d < 26.0 && p.role == TownRole::Terrace => -0.6,
            _ => WAY[0] - 1.0,
        };
        let own = |o: &Footprint| self.placed.iter().any(|p| p.foot.centre == o.centre && room(p) < 0.0);
        self.fits(&f, &Room { others: f32::MIN, road: 0.3, behind: 0.0 })
            && !self.placed.iter().any(|p| p.foot.gap(&f) < room(p))
            && !self.site.solids.near(&f, 0.8).any(|o| o.gap(&f) < 0.8 && !own(o))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn houses_are_chosen_to_fill_a_length() {
        let list: Vec<Choice> = data::TERRACES.iter().enumerate().map(|(building, (_, [e, w, _]))| Choice { building, width: e + w, weight: 1.0 }).collect();
        let mut rng = StdRng::seed_from_u64(3);
        let mut closed = 0;
        for k in 0..200 {
            let len = 16.0 + k as f32 * 0.7;
            let Some(row) = fill(&list, len, 0.05, TIGHT, &mut rng) else { continue };
            closed += 1;
            let sum: f32 = row.iter().map(|c| c.width).sum();
            assert!(sum > len - 0.06 && sum < len + TIGHT * row.len() as f32 + 0.01, "{len} m filled with {sum}");
        }
        assert!(closed > 185, "{closed} of 200 lengths closed");
        assert!(fill(&list, 6.0, 0.05, TIGHT, &mut rng).is_none());
    }
}
