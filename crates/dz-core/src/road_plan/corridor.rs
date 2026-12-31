//! The network on a coarse grid: which places are joined, and about where the roads run.
//!
//! Every road is the cheapest way over the cells of the grid. Steep ground, water that needs a
//! bridge and buildings cost more, and cells that have a road already cost less, so roads join
//! and run on together. A place is joined to whatever part of the network is the nearest, so
//! junctions come about between places as well as in them.
//!
//! The cells of a motorway and beside it are shut for all other roads. The ways over it are laid
//! right after it, as roads of their own from foot to foot; what no road uses in the end is taken
//! away again.
use super::{Crossing, End, Plan, Road, RoadClass, RoadsGen, Stop, Survey};
use crate::town::TownSize;
use crate::Job;
use anyhow::{bail, Result};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

/// Metres a cell is wide, on a map small enough.
const CELL: f32 = 40.0;
/// Most cells a side.
const MAX_SIDE: usize = 640;
/// Metres from the edge of the map a road keeps, but where it leaves it.
const EDGE: f32 = 90.0;
/// How far, in metres, a road goes round to run through a place it would pass by.
const PASS: f32 = 60.0;
/// Shorter pieces off the roads there are, in metres, are no roads of their own.
const LEAST: f32 = 130.0;

/// Metres from the middle of a motorway to the foot of a way over it.
pub(super) const FOOT: f32 = 166.0;
/// Metres along the motorway from an interchange to where its slip roads end, and a little more.
pub(super) const SLIP: f32 = 310.0;
/// Metres beside a motorway or a way over it where no other road runs.
const SHUT: f32 = 58.0;
/// Most metres from a town to its interchange.
const REACH: f32 = 3500.0;
/// Metres between two interchanges at least, and between two ways over a motorway at most.
const BETWEEN: f32 = 1400.0;
const APART: f32 = 2400.0;

/// The steps from a cell to the next ones: the eight round it, and eight between those, so a road
/// can run in sixteen directions.
const STEPS: [(i32, i32); 16] = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1), (2, 1), (1, 2), (-1, 2), (-2, 1), (-2, -1), (-1, -2), (1, -2), (2, -1)];

/// What holds the way through a cell: no road, a road of the network, or one that was there.
#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Nothing,
    Road(usize),
    Standing(usize),
}

pub(super) struct Grid {
    pub side: usize,
    pub cell: f32,
    high: Vec<f32>,
    /// How much a metre through the cell costs, on level ground with no road.
    cost: Vec<f32>,
    /// Metres to the nearest dry cell.
    wet: Vec<f32>,
    on: Vec<On>,
    /// The place whose middle lies in the cell.
    stop: Vec<Option<usize>>,
    /// Beside a motorway or on a way over it: only that way itself goes through.
    shut: Vec<bool>,
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

fn long_of(line: &[[f32; 2]]) -> f32 {
    line.windows(2).map(|s| apart(s[0], s[1])).sum()
}

/// The middle of a motorway `t` metres along it, and the way to its left.
pub(super) fn beside(line: &[[f32; 2]], t: f32) -> ([f32; 2], [f32; 2]) {
    let (a, b) = (crate::gen::point_along(line, (t - 40.0).max(0.0)), crate::gen::point_along(line, t + 40.0));
    let l = apart(a, b).max(1e-3);
    (crate::gen::point_along(line, t), [-(b[1] - a[1]) / l, (b[0] - a[0]) / l])
}

/// The ground an interchange takes up: from foot to foot and along the motorway.
pub(super) fn diamond(at: [f32; 2], left: [f32; 2]) -> [[f32; 2]; 4] {
    let by = |l: f32, a: f32| [at[0] + left[0] * l + left[1] * a, at[1] + left[1] * l - left[0] * a];
    [by(FOOT, 0.0), by(0.0, SLIP), by(-FOOT, 0.0), by(0.0, -SLIP)]
}

/// How a road looks for its way.
#[derive(Clone, Copy)]
struct Search {
    grade: f32,
    bridge: f32,
    tunnel: f32,
    /// What a metre on a road there is costs against one of new road.
    along: f32,
}

#[derive(PartialEq)]
struct Open(f32, usize);
impl Eq for Open {}
impl PartialOrd for Open {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Open {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0).then(self.1.cmp(&o.1))
    }
}

impl Grid {
    pub fn read(s: &Survey, stops: &[Stop]) -> Grid {
        let size = s.height.cols as f32 * s.height.cell;
        let side = ((size / CELL).ceil() as usize).clamp(8, MAX_SIDE);
        let cell = size / side as f32;
        let at = |k: usize| [((k % side) as f32 + 0.5) * cell, ((k / side) as f32 + 0.5) * cell];
        // Water is looked for in more than one spot of a cell, or narrow rivers would be missed.
        let part = |p: [f32; 2], i: usize| [p[0] + ((i % 4) as f32 - 1.5) * cell * 0.25, p[1] + ((i / 4) as f32 - 1.5) * cell * 0.25];
        use rayon::prelude::*;
        let mut read: Vec<(f32, bool)> = (0..side * side).into_par_iter().map(|k| {
            let p = at(k);
            let h: f32 = [[0.0, 0.0], [-0.3, 0.0], [0.3, 0.0], [0.0, -0.3], [0.0, 0.3]].iter().map(|d| s.height.sample(p[0] + d[0] * cell, p[1] + d[1] * cell)).sum::<f32>() / 5.0;
            let wet = (0..16).any(|i| { let q = part(p, i); s.height.sample(q[0], q[1]) < s.sea + 0.5 });
            (h, wet)
        }).collect();
        let to = |v: f32| ((v / cell).max(0.0) as usize).min(side - 1);
        for area in s.water.polygons() {
            let area: Vec<[f32; 2]> = area.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
            for e in area.iter().zip(area.iter().cycle().skip(1)) {
                let n = ((e.1[0] - e.0[0]).hypot(e.1[1] - e.0[1]) / (cell * 0.25)).ceil().max(1.0) as usize;
                for k in 0..=n {
                    let t = k as f32 / n as f32;
                    read[to(e.0[1] + (e.1[1] - e.0[1]) * t) * side + to(e.0[0] + (e.1[0] - e.0[0]) * t)].1 = true;
                }
            }
            let b = area.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
            let (j0, j1) = (to(b[1]), to(b[3]));
            let n = area.len();
            let mut xs: Vec<f32> = Vec::new();
            for j in j0..=j1 {
                let z = (j as f32 + 0.5) * cell;
                xs.clear();
                let mut prev = area[n - 1];
                for &cur in &area {
                    let (az, bz) = (prev[1], cur[1]);
                    if (az > z) != (bz > z) {
                        let t = (z - az) / (bz - az);
                        xs.push(prev[0] + (cur[0] - prev[0]) * t);
                    }
                    prev = cur;
                }
                if xs.len() < 2 {
                    continue;
                }
                xs.sort_unstable_by(|a, b| a.total_cmp(b));
                for pair in xs.chunks_exact(2) {
                    let i0 = ((pair[0] / cell - 0.5).ceil().max(0.0) as usize).min(side - 1);
                    let i1 = ((pair[1] / cell - 0.5).floor().max(0.0) as usize).min(side - 1);
                    if i0 <= i1 && pair[1] >= 0.0 {
                        for i in i0..=i1 {
                            read[j * side + i].1 = true;
                        }
                    }
                }
            }
        }
        let high: Vec<f32> = read.iter().map(|r| r.0).collect();
        let dry: Vec<bool> = read.iter().map(|r| !r.1).collect();
        let wet: Vec<f32> = if dry.iter().any(|d| *d) { crate::analysis::distance_field(&dry, side, side, cell) } else { vec![f32::MAX; side * side] };
        let mut g = Grid { side, cell, high, cost: vec![1.0; side * side], wet, on: vec![On::Nothing; side * side], stop: vec![None; side * side], shut: vec![false; side * side] };
        for k in 0..side * side {
            let p = at(k);
            // Ground that slopes across the road needs cuttings and banks.
            let (i, j) = (k % side, k / side);
            let d = |a: usize, b: usize| (g.high[a] - g.high[b]).abs() / (2.0 * cell);
            let tilt = if i > 0 && j > 0 && i + 1 < side && j + 1 < side { d(k + 1, k - 1).hypot(d(k + side, k - side)) } else { 0.0 };
            g.cost[k] += (tilt * 2.5).min(2.0);
            if !dry[k] {
                g.cost[k] += 5.0;
            }
            if p[0].min(p[1]).min(size - p[0]).min(size - p[1]) < EDGE {
                g.cost[k] += 4.0;
            }
        }
        for (p, r) in &s.buildings {
            let n = ((r + 4.0) / cell).ceil() as i32;
            let (i, j) = g.ij(*p);
            for (x, y) in (-n..=n).flat_map(|y| (-n..=n).map(move |x| (x, y))) {
                let Some(k) = g.index(i + x, j + y) else { continue };
                let q = at(k);
                if (q[0] - p[0]).abs().max((q[1] - p[1]).abs()) < r + cell * 0.5 {
                    g.cost[k] = g.cost[k].max(6.0);
                }
            }
        }
        for (n, r) in s.roads.iter().enumerate() {
            for k in g.cells_of(&r.line) {
                g.on[k] = On::Standing(n);
            }
        }
        for (n, s) in stops.iter().enumerate() {
            let k = g.cell_at(s.pos);
            g.stop[k] = Some(n);
        }
        if !s.area.is_empty() {
            let buf = if s.connect_outside { 220.0 } else { 0.0 };
            for k in 0..side * side {
                let p = at(k);
                let inside = crate::planner::in_polygons(&s.area, p)
                    || (buf > 0.0 && crate::planner::dist_to_polygons(&s.area, p) <= buf);
                if !inside {
                    g.shut[k] = true;
                }
            }
        }
        g
    }

    fn ij(&self, p: [f32; 2]) -> (i32, i32) {
        let c = |v: f32| ((v / self.cell) as i32).clamp(0, self.side as i32 - 1);
        (c(p[0]), c(p[1]))
    }

    fn index(&self, i: i32, j: i32) -> Option<usize> {
        let n = self.side as i32;
        (i >= 0 && j >= 0 && i < n && j < n).then(|| (j * n + i) as usize)
    }

    pub fn cell_at(&self, p: [f32; 2]) -> usize {
        let (i, j) = self.ij(p);
        j as usize * self.side + i as usize
    }

    pub fn middle(&self, k: usize) -> [f32; 2] {
        [((k % self.side) as f32 + 0.5) * self.cell, ((k / self.side) as f32 + 0.5) * self.cell]
    }

    fn cells_of(&self, line: &[[f32; 2]]) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::new();
        for s in line.windows(2) {
            let n = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / (self.cell * 0.4)).ceil().max(1.0) as usize;
            out.extend((0..=n).map(|k| { let t = k as f32 / n as f32; self.cell_at([s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t]) }));
        }
        out.dedup();
        out
    }

    /// Whether a road may go from cell `a` to `b` as far as motorways are concerned.
    fn open(&self, a: usize, b: usize) -> bool {
        !(self.shut[a] || self.shut[b]) || (matches!(self.on[a], On::Road(_)) && self.on[a] == self.on[b])
    }

    /// The cells whose middle is within `r` metres of a line.
    fn near(&self, line: &[[f32; 2]], r: f32) -> Vec<usize> {
        let mut out = HashSet::new();
        for s in line.windows(2) {
            let (lo, hi) = (self.ij([s[0][0].min(s[1][0]) - r, s[0][1].min(s[1][1]) - r]), self.ij([s[0][0].max(s[1][0]) + r, s[0][1].max(s[1][1]) + r]));
            out.extend((lo.1..=hi.1).flat_map(|j| (lo.0..=hi.0).map(move |i| (i, j))).filter_map(|(i, j)| self.index(i, j)).filter(|k| crate::footprint::to_segment(self.middle(*k), s[0], s[1]).0 <= r));
        }
        let mut out: Vec<usize> = out.into_iter().collect();
        out.sort_unstable();
        out
    }

    /// What it costs to go from cell `a` one step on to `b`, or nothing where no road can.
    fn step(&self, a: usize, b: usize, long: f32, s: &Search) -> Option<f32> {
        if !self.open(a, b) {
            return None;
        }
        if self.on[a] != On::Nothing && self.on[b] != On::Nothing {
            return Some(long * s.along);
        }
        if self.wet[a].max(self.wet[b]) > s.bridge * 0.5 + self.cell * 0.5 && self.wet[a].max(self.wet[b]) > 0.0 {
            return None;
        }
        let climb = (self.high[b] - self.high[a]).abs() / long / s.grade;
        // A bridge does not climb with the ground under it.
        let dry = self.wet[a].min(self.wet[b]) <= 0.0;
        let hill = if !dry { 0.0 } else if climb <= 1.0 { 1.5 * climb * climb } else { 1.5 + 5.0 * (climb - 1.0) };
        Some(long * ((self.cost[a] + self.cost[b]) * 0.5 + hill))
    }

    /// The cheapest way from any of the cells `from`, each with what it costs to begin there, to
    /// the first cell `to` accepts. `toward` hurries the search to one cell.
    fn way(&self, from: &[(usize, f32)], to: impl Fn(usize) -> bool, toward: Option<usize>, s: &Search) -> Option<(Vec<usize>, f32)> {
        let n = self.side * self.side;
        let (mut best, mut back) = (vec![f32::MAX; n], vec![u32::MAX; n]);
        let mut done = vec![false; n];
        let left = |k: usize| toward.map_or(0.0, |t| { let (a, b) = (self.middle(k), self.middle(t)); (a[0] - b[0]).hypot(a[1] - b[1]) * s.along.min(1.0) });
        let mut open = BinaryHeap::new();
        for (k, c) in from {
            if *c < best[*k] {
                best[*k] = *c;
                open.push(Reverse(Open(c + left(*k), *k)));
            }
        }
        while let Some(Reverse(Open(_, k))) = open.pop() {
            if std::mem::replace(&mut done[k], true) {
                continue;
            }
            if to(k) {
                let mut path = vec![k];
                while back[path[path.len() - 1]] != u32::MAX {
                    path.push(back[path[path.len() - 1]] as usize);
                }
                path.reverse();
                return Some((path, best[k]));
            }
            let (i, j) = ((k % self.side) as i32, (k / self.side) as i32);
            for (x, y) in STEPS {
                let Some(m) = self.index(i + x, j + y).filter(|m| !done[*m]) else { continue };
                let long = ((x * x + y * y) as f32).sqrt() * self.cell;
                let Some(c) = self.step(k, m, long, s) else { continue };
                // A longer step passes over cells of its own.
                let over = if x.abs() + y.abs() == 3 {
                    let (p, q) = (self.index(i + x.signum(), j + y.signum()), if x.abs() == 2 { self.index(i + x.signum(), j) } else { self.index(i, j + y.signum()) });
                    let (Some(p), Some(q)) = (p, q) else { continue };
                    let worst = self.cost[p].max(self.cost[q]) - (self.cost[k] + self.cost[m]) * 0.5;
                    if self.on[k] != On::Nothing && self.on[m] != On::Nothing { 0.0 } else { worst.max(0.0) * long * 0.4 }
                } else {
                    0.0
                };
                let c = best[k] + c + over;
                if c < best[m] {
                    best[m] = c;
                    back[m] = k as u32;
                    open.push(Reverse(Open(c + left(m), m)));
                }
            }
            if s.tunnel >= self.cell * 2.0 {
                for (x, y) in &STEPS[..8] {
                    let Some((m, c)) = self.through(k, *x, *y, s).filter(|m| !done[m.0]) else { continue };
                    let c = best[k] + c;
                    if c < best[m] {
                        best[m] = c;
                        back[m] = k as u32;
                        open.push(Reverse(Open(c + left(m), m)));
                    }
                }
            }
        }
        None
    }

    /// The way straight through the hill from cell `k` in direction (`x`, `y`): the cell where it
    /// comes out, and what it costs.
    fn through(&self, k: usize, x: i32, y: i32, s: &Search) -> Option<(usize, f32)> {
        let (i, j) = ((k % self.side) as i32, (k / self.side) as i32);
        let long = ((x * x + y * y) as f32).sqrt() * self.cell;
        let at = |n: i32| self.index(i + x * n, j + y * n).filter(|m| self.wet[*m] <= 0.0 && !self.shut[*m]);
        if self.on[k] != On::Nothing || self.wet[k] > 0.0 || self.shut[k] || self.high[at(1)?] - self.high[k] < s.grade * 1.3 * long {
            return None;
        }
        let mut top = 0.0f32;
        for n in 2..=(s.tunnel / long) as i32 {
            let m = at(n)?;
            if self.on[m] != On::Nothing {
                return None;
            }
            let run = long * n as f32;
            if (self.high[m] - self.high[k]).abs() <= s.grade * run {
                let over = |q: i32| at(q).map(|c| self.high[c] - self.high[k] - (self.high[m] - self.high[k]) * q as f32 / n as f32);
                top = (1..n).filter_map(over).fold(top, f32::max);
                return (top > 14.0).then_some((m, run * 5.0 + 300.0));
            }
        }
        None
    }

    /// How far it is along the roads there are, in metres, from cell `a` to `b`.
    fn along_roads(&self, a: usize, b: usize) -> Option<f32> {
        let mut best: std::collections::HashMap<usize, f32> = [(a, 0.0)].into();
        let mut open = BinaryHeap::from([Reverse(Open(0.0, a))]);
        while let Some(Reverse(Open(c, k))) = open.pop() {
            if k == b {
                return Some(c);
            }
            if c > best[&k] {
                continue;
            }
            let (i, j) = ((k % self.side) as i32, (k / self.side) as i32);
            for (x, y) in STEPS {
                let Some(m) = self.index(i + x, j + y).filter(|m| self.on[*m] != On::Nothing && self.open(k, *m)) else { continue };
                let c = c + ((x * x + y * y) as f32).sqrt() * self.cell;
                if best.get(&m).is_none_or(|b| c < *b) {
                    best.insert(m, c);
                    open.push(Reverse(Open(c, m)));
                }
            }
        }
        None
    }
}

/// The network while it grows.
struct Net<'a> {
    grid: Grid,
    g: &'a RoadsGen,
    plan: Plan,
    /// The cells of the network.
    cells: Vec<usize>,
    in_net: HashSet<usize>,
    joined: Vec<bool>,
}

impl Net<'_> {
    fn search(&self, class: RoadClass) -> Search {
        let k = self.g.kind(class);
        Search { grade: (k.max_grade / 100.0).max(0.02), bridge: k.bridge, tunnel: k.tunnel, along: 1.0 - 0.8 * self.g.together.clamp(0.0, 1.0) }
    }

    /// The road over `cells`, without the steps of the grid.
    fn road(&self, cells: &[usize], class: RoadClass, ends: [End; 2], added: Option<usize>) -> Option<Road> {
        let mut points = vec![self.grid.middle(*cells.first()?)];
        // Cells far apart have a tunnel between them.
        let mut through: Vec<[[f32; 2]; 2]> = Vec::new();
        for k in &cells[1..] {
            let (p, q) = (points[points.len() - 1], self.grid.middle(*k));
            let n = (apart(p, q) / self.grid.cell / 1.5).floor().max(1.0) as usize;
            if apart(p, q) > self.grid.cell * 2.5 {
                through.push([p, q]);
            }
            points.extend((1..=n).map(|i| [0, 1].map(|a| p[a] + (q[a] - p[a]) * i as f32 / n as f32)));
        }
        let last = points.len() - 1;
        for (end, k) in [(ends[0], 0), (ends[1], last)] {
            if let End::Stop(n) = end {
                points[k] = self.plan.stops[n].pos;
            }
        }
        let line = smooth(&points);
        let tunnels = through.iter().filter_map(|t| { let [a, b] = t.map(|p| crate::gen::nearest_along(&line, p).map(|n| n.1)); Some([a?, b?]) }).filter(|t| t[0] < t[1]).collect();
        Some(Road { class, line, ends, off: false, added, tunnels, over: None })
    }

    /// Lays the motorway between the stops `ends`, past the places and near the big ones.
    fn motorway(&mut self, ends: [usize; 2]) {
        let usual = self.grid.cost.clone();
        let big: Vec<[f32; 2]> = self.plan.stops.iter().filter(|s| matches!(s.size, Some(TownSize::City | TownSize::SmallTown))).map(|s| s.pos).collect();
        for k in 0..self.grid.cost.len() {
            let p = self.grid.middle(k);
            let past = self.plan.stops.iter().filter(|s| s.size.is_some()).map(|s| apart(s.pos, p) - s.radius * 1.2).fold(f32::MAX, f32::min);
            let far = big.iter().map(|q| apart(*q, p)).fold(f32::MAX, f32::min);
            self.grid.cost[k] += (1.0 - past / 260.0).clamp(0.0, 1.0) * 14.0 + if big.is_empty() { 0.0 } else { ((far - 900.0) / 3000.0).clamp(0.0, 1.0) * 0.8 };
        }
        let [a, b] = ends.map(|n| self.grid.cell_at(self.plan.stops[n].pos));
        let s = Search { along: 1.0, ..self.search(RoadClass::Motorway) };
        let found = self.grid.way(&[(a, 0.0)], |k| k == b, Some(b), &s);
        self.grid.cost = usual;
        let Some(road) = found.and_then(|(cells, _)| self.road(&cells, RoadClass::Motorway, ends.map(End::Stop), None)) else { return };
        self.plan.roads.push(road);
        ends.into_iter().for_each(|n| self.joined[n] = true);
    }

    /// The best spot for a way over the motorway `line` near `want` metres along it, at most `by`
    /// metres away and clear of those `taken`.
    fn spot(&self, line: &[[f32; 2]], tunnels: &[[f32; 2]], want: f32, by: f32, taken: &[(f32, bool)], interchange: bool) -> Option<f32> {
        let long = long_of(line);
        let size = self.grid.side as f32 * self.grid.cell;
        let room = if interchange { SLIP + 40.0 } else { 120.0 };
        let clear = |t: f32| taken.iter().all(|(o, big)| (t - o).abs() > room + if *big { SLIP + 40.0 } else { 120.0 });
        let n = (by / 40.0) as i32;
        (-n..=n).map(|k| want + k as f32 * 40.0).filter(|t| *t > room + 60.0 && *t < long - room - 60.0 && clear(*t)).filter(|t| !tunnels.iter().any(|h| *t > h[0] - room && *t < h[1] + room)).filter_map(|t| {
            // The motorway lies on the ground there.
            let dry = (-2..=2).all(|k| { let p = crate::gen::point_along(line, t + k as f32 * room * 0.5); self.grid.wet[self.grid.cell_at(p)] <= 0.0 });
            let (p, left) = beside(line, t);
            let at = |d: f32| [p[0] + left[0] * d, p[1] + left[1] * d];
            let feet = [at(FOOT), at(-FOOT)];
            let inside = feet.iter().all(|f| f.iter().all(|v| *v > 60.0 && *v < size - 60.0));
            let free = |f: &[f32; 2]| { let k = self.grid.cell_at(*f); !self.grid.shut[k] && self.grid.stop[k].is_none() && self.plan.stops.iter().all(|s| s.size.is_none() || apart(s.pos, *f) > s.radius * 0.8) };
            if !(dry && inside && feet.iter().all(free)) || self.grid.cell_at(feet[0]) == self.grid.cell_at(feet[1]) {
                return None;
            }
            let way: Vec<usize> = (-8..=8).map(|k| self.grid.cell_at(at(FOOT * k as f32 / 8.0))).collect();
            if way.iter().any(|k| self.grid.wet[*k] > 0.0 || self.grid.cost[*k] >= 6.0) {
                return None;
            }
            let high = |q: [f32; 2]| self.grid.high[self.grid.cell_at(q)];
            let rough = feet.iter().map(|f| (high(*f) - high(p)).abs()).sum::<f32>();
            Some((rough + (t - want).abs() / 40.0, t))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|s| s.0 < 90.0).map(|s| s.1)
    }

    /// Lays the ways over the motorway `line`: interchanges near the towns, and viaducts where
    /// it is far to the next one.
    fn over(&mut self, line: &[[f32; 2]], tunnels: &[[f32; 2]], interchanges: bool) {
        for k in self.grid.near(line, SHUT) {
            self.grid.shut[k] = true;
        }
        let long = long_of(line);
        let mut taken: Vec<(f32, bool)> = Vec::new();
        let rank = |s: TownSize| match s { TownSize::Hamlet => 0, TownSize::Village => 1, TownSize::SmallTown => 2, TownSize::City => 3 };
        let mut towns: Vec<(u8, f32, f32)> = self.plan.stops.iter().filter(|s| interchanges && s.size.is_some_and(|z| rank(z) >= rank(self.g.interchanges))).filter_map(|s| { let n = crate::gen::nearest_along(line, s.pos)?; Some((rank(s.size?), n.0, n.1)) }).filter(|t| t.1 < REACH).collect();
        towns.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.total_cmp(&b.1)));
        for (_, _, t) in towns {
            // Two towns share one.
            if taken.iter().any(|o| (o.0 - t).abs() < BETWEEN) {
                continue;
            }
            if let Some(t) = self.spot(line, tunnels, t, 900.0, &taken, true) {
                taken.push((t, true));
            }
        }
        let mut gaps: Vec<(f32, f32)> = Vec::new();
        let mut stops: Vec<f32> = [0.0, long].into_iter().chain(taken.iter().map(|t| t.0)).collect();
        stops.sort_by(f32::total_cmp);
        gaps.extend(stops.windows(2).map(|w| (w[0], w[1])));
        while let Some((a, b)) = gaps.pop() {
            if b - a < APART {
                continue;
            }
            if let Some(t) = self.spot(line, tunnels, (a + b) * 0.5, (b - a) * 0.3, &taken, false) {
                taken.push((t, false));
                gaps.extend([(a, t), (t, b)]);
            }
        }
        for (t, interchange) in taken {
            let (at, left) = beside(line, t);
            let ends = [FOOT, -FOOT].map(|d| [at[0] + left[0] * d, at[1] + left[1] * d]);
            let number = self.plan.crossings.len();
            let feet = ends.map(|p| {
                let n = self.plan.stops.len();
                self.plan.stops.push(Stop { name: String::new(), pos: p, radius: 0.0, size: None });
                self.joined.push(false);
                let k = self.grid.cell_at(p);
                self.grid.stop[k] = Some(n);
                n
            });
            let way: Vec<[f32; 2]> = (0..=8).map(|k| [0, 1].map(|a| ends[0][a] + (ends[1][a] - ends[0][a]) * k as f32 / 8.0)).collect();
            let open = ends.map(|p| self.grid.cell_at(p));
            let mut shut = self.grid.near(&crate::gen::cut_line(&way, 70.0, FOOT * 2.0 - 70.0), SHUT);
            if interchange {
                let area = diamond(at, left);
                let around = self.grid.near(&[at, at], SLIP);
                shut.extend(around.into_iter().filter(|k| { let p = self.grid.middle(*k); crate::shapes::point_in_polygon(&area, p[0], p[1]) && ends.iter().all(|e| apart(*e, p) > 50.0) }));
            }
            let n = self.plan.roads.len();
            for k in self.grid.cells_of(&way) {
                self.grid.on[k] = On::Road(n);
                shut.push(k);
            }
            for k in shut {
                self.grid.shut[k] = !open.contains(&k);
            }
            self.plan.roads.push(Road { class: RoadClass::Main, line: way, ends: feet.map(End::Stop), off: false, added: None, tunnels: Vec::new(), over: Some(number) });
            self.plan.crossings.push(Crossing { at, feet, interchange });
        }
    }

    /// Takes away the ways over a motorway that nothing uses: a viaduct is one only with a road on
    /// both sides.
    fn drop_unused(&mut self) {
        let plan = &mut self.plan;
        let used = |n: usize| plan.roads.iter().any(|r| r.over.is_none() && r.ends.contains(&End::Stop(n)));
        let keep: Vec<bool> = plan.crossings.iter().map(|c| { let n = c.feet.iter().filter(|f| used(**f)).count(); n == 2 || (c.interchange && n == 1) }).collect();
        if keep.iter().all(|k| *k) {
            return;
        }
        let count = |l: &[bool]| l.iter().scan(0, |n, k| { let at = *n; *n += usize::from(*k); Some(at) }).collect::<Vec<usize>>();
        let stays: Vec<bool> = plan.roads.iter().map(|r| r.over.is_none_or(|c| keep[c])).collect();
        let (crossing, road) = (count(&keep), count(&stays));
        let mut k = 0;
        plan.roads.retain(|_| { k += 1; stays[k - 1] });
        for r in &mut plan.roads {
            r.over = r.over.map(|c| crossing[c]);
            for e in &mut r.ends {
                if let End::Road(n) = e { *n = road[*n]; }
            }
        }
        let mut k = 0;
        plan.crossings.retain(|_| { k += 1; keep[k - 1] });
    }

    /// Adds the way over `cells` as roads: those pieces of it that have no road yet, cut where
    /// it runs through a place.
    fn add(&mut self, cells: &[usize], class: RoadClass, added: Option<usize>) {
        let mut from = 0;
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        for k in 1..cells.len() {
            let on = |k: usize| self.grid.on[cells[k]] != On::Nothing;
            if on(k - 1) && on(k) {
                from = k;
            } else if on(k) || self.grid.stop[cells[k]].is_some() || k + 1 == cells.len() {
                pieces.push((from, k));
                from = k;
            }
        }
        for (a, b) in pieces {
            let ends = [cells[a], cells[b]].map(|k| match (self.grid.stop[k], self.grid.on[k]) {
                // The road through the place is what others end on.
                (_, On::Standing(n)) => End::Standing(n),
                (Some(n), _) => End::Stop(n),
                (_, On::Road(n)) => End::Road(n),
                _ => End::Open,
            });
            let place = |e: End| matches!(e, End::Stop(_));
            let Some(road) = self.road(&cells[a..=b], class, ends, added).filter(|r| r.length() >= LEAST || place(ends[0]) || place(ends[1])) else { continue };
            let n = self.plan.roads.len();
            for k in self.grid.cells_of(&road.line).into_iter().chain(cells[a..=b].iter().copied()) {
                if self.grid.on[k] == On::Nothing {
                    self.grid.on[k] = On::Road(n);
                }
            }
            self.plan.roads.push(road);
        }
        for k in cells {
            if self.in_net.insert(*k) {
                self.cells.push(*k);
            }
            if let Some(n) = self.grid.stop[*k] {
                self.joined[n] = true;
            }
        }
    }

    /// Bends a way so that it runs through the places it would pass closely.
    fn through_places(&self, mut cells: Vec<usize>, s: &Search) -> Vec<usize> {
        for (n, stop) in self.plan.stops.iter().enumerate().filter(|(_, s)| s.size.is_some()) {
            let at = self.grid.cell_at(stop.pos);
            if cells.contains(&at) || self.joined[n] {
                continue;
            }
            let d = |k: usize| { let p = self.grid.middle(cells[k]); (p[0] - stop.pos[0]).hypot(p[1] - stop.pos[1]) };
            let Some(near) = (0..cells.len()).min_by(|a, b| d(*a).total_cmp(&d(*b))) else { continue };
            if d(near) > stop.radius * 0.6 + PASS {
                continue;
            }
            let reach = (stop.radius * 1.3 / self.grid.cell).ceil() as usize + 3;
            let (a, b) = (near.saturating_sub(reach), (near + reach).min(cells.len() - 1));
            // It ends beside the place: that is no way through it.
            if near == 0 || near + 1 == cells.len() {
                continue;
            }
            let to = self.grid.way(&[(cells[a], 0.0)], |k| k == at, Some(at), s);
            let on = self.grid.way(&[(at, 0.0)], |k| k == cells[b], Some(cells[b]), s);
            if let (Some((to, _)), Some((on, _))) = (to, on) {
                let new: Vec<usize> = cells[..a].iter().copied().chain(to).chain(on.into_iter().skip(1)).chain(cells[b + 1..].iter().copied()).collect();
                // There and back again on the same way is no way through either.
                let twice: HashSet<usize> = new.iter().copied().collect();
                if twice.len() + 3 >= new.len() {
                    cells = new;
                }
            }
        }
        cells
    }

    /// Joins the places `stops` to the network, the nearest one first.
    /// When a landmass is separated by water too wide to bridge, a new component is seeded on the
    /// largest remaining disconnected stop so every landmass gets its own road network.
    fn join(&mut self, stops: &[usize], class: RoadClass, job: &Job) -> Result<()> {
        let s = self.search(class);
        let mut left: HashSet<usize> = stops.iter().copied().filter(|n| !self.joined[*n]).map(|n| self.grid.cell_at(self.plan.stops[n].pos)).collect();
        let ranks: Vec<u8> = self.plan.stops.iter().map(|st| match st.size {
            Some(TownSize::City) => 0,
            Some(TownSize::SmallTown) => 1,
            Some(TownSize::Village) => 2,
            Some(TownSize::Hamlet) => 3,
            None => 4,
        }).collect();
        if self.cells.is_empty() {
            let Some(first) = stops.iter().copied().min_by_key(|n| (ranks[*n], *n)).map(|n| self.grid.cell_at(self.plan.stops[n].pos)) else { return Ok(()) };
            self.add(&[first], class, None);
        }
        left.retain(|k| !self.in_net.contains(k));
        while !left.is_empty() {
            job.check()?;
            // Roads rather begin in a place than half way between two.
            let begin = match class { RoadClass::Main | RoadClass::Motorway => 500.0, RoadClass::Local => 120.0, RoadClass::Field => 0.0 };
            let from: Vec<(usize, f32)> = self.cells.iter().map(|k| (*k, if self.grid.stop[*k].is_some() { 0.0 } else { begin })).collect();
            let Some((cells, _)) = self.grid.way(&from, |k| left.contains(&k), None, &s) else {
                // Start a separate network on the next disconnected landmass.
                let Some(next) = stops
                    .iter()
                    .copied()
                    .filter(|n| left.contains(&self.grid.cell_at(self.plan.stops[*n].pos)))
                    .min_by_key(|n| (ranks[*n], *n))
                    .map(|n| self.grid.cell_at(self.plan.stops[n].pos))
                else {
                    break;
                };
                if self.in_net.insert(next) {
                    self.cells.push(next);
                }
                left.remove(&next);
                continue;
            };
            let cells = self.through_places(cells, &s);
            self.add(&cells, class, None);
            left.retain(|k| !self.in_net.contains(k));
        }
        Ok(())
    }

    /// Joins neighbours among `stops` whose way along the roads is much longer than the straight
    /// line, where a new road would really make it shorter.
    fn shorten(&mut self, stops: &[usize], class: RoadClass, detour: f32, job: &Job) -> Result<()> {
        let pos = |n: usize| self.plan.stops[n].pos;
        let far = |a: usize, b: usize| { let (p, q) = (pos(a), pos(b)); (p[0] - q[0]).hypot(p[1] - q[1]) };
        let mut pairs: Vec<(usize, usize, f32)> = Vec::new();
        for a in stops {
            let mut near: Vec<usize> = stops.iter().copied().filter(|b| b != a).collect();
            near.sort_by(|x, y| far(*a, *x).total_cmp(&far(*a, *y)));
            pairs.extend(near.iter().take(4).map(|b| ((*a).min(*b), (*a).max(*b), far(*a, *b))));
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2).then((a.0, a.1).cmp(&(b.0, b.1))));
        pairs.dedup_by_key(|p| (p.0, p.1));
        let s = self.search(class);
        for (a, b, straight) in pairs {
            job.check()?;
            let [ka, kb] = [a, b].map(|n| self.grid.cell_at(self.plan.stops[n].pos));
            let Some(now) = self.grid.along_roads(ka, kb).filter(|d| *d > straight * detour + 200.0) else { continue };
            let Some((cells, _)) = self.grid.way(&[(ka, 0.0)], |k| k == kb, Some(kb), &s) else { continue };
            let long: f32 = cells.windows(2).map(|w| { let (p, q) = (self.grid.middle(w[0]), self.grid.middle(w[1])); (p[0] - q[0]).hypot(p[1] - q[1]) }).sum();
            if long * 1.25 < now {
                self.add(&cells, class, None);
            }
        }
        Ok(())
    }
}

/// A line over cells as a road would run: without the steps of the grid.
fn smooth(line: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut out = line.to_vec();
    for _ in 0..3 {
        let old = out.clone();
        for k in 1..old.len().saturating_sub(1) {
            out[k] = [0, 1].map(|a| old[k - 1][a] * 0.25 + old[k][a] * 0.5 + old[k + 1][a] * 0.25);
        }
    }
    crate::gen::simplify_line(&out, 4.0)
}

/// Where roads leave the map: at its edges, where the land lets them, near a way to the towns and
/// far from one another.
fn exits(grid: &Grid, stops: &[Stop], count: u32) -> Vec<[f32; 2]> {
    let size = grid.side as f32 * grid.cell;
    let middle = stops.iter().filter(|s| matches!(s.size, Some(TownSize::City | TownSize::SmallTown))).map(|s| s.pos).collect::<Vec<_>>();
    let mut found: Vec<([f32; 2], f32)> = Vec::new();
    for n in (1..grid.side - 1).step_by(2) {
        for k in [n, (grid.side - 1) * grid.side + n, n * grid.side, n * grid.side + grid.side - 1] {
            let p = grid.middle(k);
            // A stretch of dry, passable land behind it.
            let inward = [(size * 0.5 - p[0]).signum(), (size * 0.5 - p[1]).signum()];
            let along_x = k / grid.side == 0 || k / grid.side == grid.side - 1;
            let at = |d: f32| grid.cell_at(if along_x { [p[0], p[1] + inward[1] * d] } else { [p[0] + inward[0] * d, p[1]] });
            let cells: Vec<usize> = (0..12).map(|i| at(i as f32 * grid.cell)).collect();
            if cells.iter().any(|k| grid.wet[*k] > 0.0) {
                continue;
            }
            let steep = cells.windows(2).map(|w| (grid.high[w[1]] - grid.high[w[0]]).abs() / grid.cell).fold(0.0, f32::max);
            let near = middle.iter().map(|q| (p[0] - q[0]).hypot(p[1] - q[1])).fold(size, f32::min);
            found.push((p, near + (steep - 0.08).max(0.0) * 40_000.0 + grid.high[k] * 4.0));
        }
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<[f32; 2]> = Vec::new();
    for apart in [0.6, 0.4, 0.25] {
        for (p, _) in &found {
            if out.len() < count as usize && out.iter().all(|q| (p[0] - q[0]).hypot(p[1] - q[1]) > size * apart) {
                out.push(*p);
            }
        }
    }
    // Right at the edge, so nobody sees the road end.
    out.iter().map(|p| {
        let d = [p[0], p[1], size - p[0], size - p[1]];
        let k = (0..4).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(0);
        let mut q = *p;
        q[k % 2] = if k < 2 { 6.0 } else { size - 6.0 };
        q
    }).collect()
}

/// Lays out the whole network.
pub(super) fn lay_out(s: &Survey, g: &RoadsGen, job: &Job) -> Result<Plan> {
    job.stage("Laying out the roads");
    let mut stops = s.stops.clone();
    if stops.is_empty() && g.added.is_empty() {
        bail!("There are no places to join. Add a settlement network, towns or key points first");
    }
    // A place that has a road is joined where that road runs.
    for stop in &mut stops {
        let near = s.roads.iter().filter_map(|r| { let (d, along, ..) = crate::gen::nearest_along(&r.line, stop.pos)?; Some((d, crate::gen::point_along(&r.line, along))) }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, p)) = near.filter(|n| n.0 < stop.radius * 0.8) {
            stop.pos = p;
        }
    }
    let mut grid = Grid::read(s, &stops);
    // A motorway runs from one edge of the map to another. Where only one or none can be reached,
    // it begins or ends beside a town, on a main road.
    let size = grid.side as f32 * grid.cell;
    let mut fast: Vec<([f32; 2], bool)> = Vec::new();
    if g.motorway.on && s.area.is_empty() {
        fast = exits(&grid, &stops, 2).into_iter().map(|p| (p, true)).collect();
        while fast.len() < 2 {
            let from = fast.first().map(|f| f.0);
            let towns = stops.iter().filter(|s| matches!(s.size, Some(TownSize::City | TownSize::SmallTown)));
            let far = |s: &&Stop| from.map_or_else(|| stops.iter().map(|o| apart(o.pos, s.pos)).fold(0.0, f32::max), |f| apart(f, s.pos));
            let Some(town) = towns.max_by(|a, b| far(a).total_cmp(&far(b))).filter(|s| far(s) > 3000.0) else { break };
            let toward = from.unwrap_or([size * 0.5; 2]);
            let l = apart(toward, town.pos).max(1.0);
            let off = town.radius * 1.2 + 300.0;
            fast.push(([0, 1].map(|k| town.pos[k] + (toward[k] - town.pos[k]) / l * off), false));
        }
    }
    let exit_count = if s.area.is_empty() { g.exits } else { 0 };
    let wanted = if fast.is_empty() { exit_count } else { exit_count + 2 };
    let out = exits(&grid, &stops, wanted).into_iter().filter(|p| fast.iter().all(|f| apart(f.0, *p) > 1200.0)).take(exit_count as usize);
    for (k, p) in out.enumerate() {
        let c = grid.cell_at(p);
        if grid.stop[c].is_none() {
            grid.stop[c] = Some(stops.len());
            stops.push(Stop { name: format!("{}", k + 1), pos: p, radius: 0.0, size: None });
        }
    }
    let of = |f: &dyn Fn(Option<TownSize>) -> bool| -> Vec<usize> { (0..stops.len()).filter(|n| f(stops[*n].size)).collect() };
    let main = of(&|z| matches!(z, None | Some(TownSize::City | TownSize::SmallTown)));
    let villages = of(&|z| z == Some(TownSize::Village));
    let hamlets = of(&|z| z == Some(TownSize::Hamlet));
    let first_fast = stops.len();
    if fast.len() == 2 {
        for (p, _) in &fast {
            let k = grid.cell_at(*p);
            grid.stop[k].get_or_insert(stops.len());
            stops.push(Stop { name: String::new(), pos: *p, radius: 0.0, size: None });
        }
    }
    let joined = vec![false; stops.len()];
    let mut net = Net { grid, g, plan: Plan { stops, ..Default::default() }, cells: Vec::new(), in_net: HashSet::new(), joined };
    if !s.area.is_empty() && s.connect_outside {
        for k in 0..net.grid.on.len() {
            if matches!(net.grid.on[k], On::Standing(_)) && !net.grid.shut[k] && net.in_net.insert(k) {
                net.cells.push(k);
            }
        }
    }
    for line in &s.motorways {
        net.over(line, &[], true);
    }
    let mut more: Vec<usize> = Vec::new();
    if fast.len() == 2 {
        net.motorway([first_fast, first_fast + 1]);
        if let Some(r) = net.plan.roads.iter().rfind(|r| r.class == RoadClass::Motorway).cloned() {
            net.over(&r.line, &r.tunnels, true);
            // Main roads go on from its ends inside the map.
            more.extend((0..2).filter(|k| !fast[*k].1).map(|k| first_fast + k));
            more.iter().for_each(|n| net.joined[*n] = false);
        }
    }
    // The foot of each interchange that is nearer to a town.
    let towns: Vec<[f32; 2]> = net.plan.stops.iter().filter(|s| s.size.is_some()).map(|s| s.pos).collect();
    let near = |p: [f32; 2]| towns.iter().map(|q| apart(p, *q)).fold(f32::MAX, f32::min);
    more.extend(net.plan.crossings.iter().filter(|c| c.interchange).filter_map(|c| c.feet.into_iter().min_by(|a, b| near(net.plan.stops[*a].pos).total_cmp(&near(net.plan.stops[*b].pos)))));
    // With no two towns the villages have the main road among them.
    let (mut first, rest) = if main.len() > 1 { (main, villages) } else { (main.into_iter().chain(villages).collect(), Vec::new()) };
    let towns = first.clone();
    first.extend(more);
    net.join(&first, RoadClass::Main, job)?;
    net.shorten(&towns, RoadClass::Main, g.detour.max(1.1), job)?;
    net.join(&rest, RoadClass::Local, job)?;
    net.shorten(&rest, RoadClass::Local, g.detour.max(1.1) * 1.25, job)?;
    net.join(&hamlets, RoadClass::Field, job)?;
    for (k, a) in g.added.iter().enumerate() {
        let [from, to] = [a.from, a.to].map(|p| net.grid.cell_at(p));
        let search = net.search(a.class);
        if let Some((cells, _)) = net.grid.way(&[(from, 0.0)], |k| k == to, Some(to), &search) {
            net.add(&cells, a.class, Some(k));
        }
    }
    net.drop_unused();
    let mut plan = net.plan;
    plan.cut_off = (0..plan.stops.len()).filter(|n| !net.joined[*n] && !plan.stops[*n].name.is_empty()).collect();
    Ok(plan)
}
