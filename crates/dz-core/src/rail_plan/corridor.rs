//! Coarse-grid corridor planner for railways.
//!
//! Uses 16-direction Dijkstra over a coarse grid (up to 640×640 cells), tuned for rail:
//! low climb tolerance, preference for sharing corridors, avoidance of roads and motorways,
//! and optional extension to reachable map edges. On island maps surrounded by sea, unreachable
//! map edges are skipped cleanly instead of failing.
use super::{active_stations, RailEnd, RailLine, RailPlan, RailStop, RailSurvey, RailwaysGen};
use crate::town::TownSize;
use crate::Job;
use anyhow::{bail, Result};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

const CELL: f32 = 40.0;
const MAX_SIDE: usize = 640;
const EDGE: f32 = 90.0;
const LEAST: f32 = 120.0;
const MOTORWAY_SHUT: f32 = 62.0;

const STEPS: [(i32, i32); 16] = [
    (1, 0), (0, 1), (-1, 0), (0, -1),
    (1, 1), (-1, 1), (-1, -1), (1, -1),
    (2, 1), (1, 2), (-1, 2), (-2, 1),
    (-2, -1), (-1, -2), (1, -2), (2, -1),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    Nothing,
    Line(usize),
}

struct Grid {
    side: usize,
    cell: f32,
    high: Vec<f32>,
    cost: Vec<f32>,
    wet: Vec<f32>,
    road: Vec<bool>,
    shut: Vec<bool>,
    on: Vec<On>,
    stop: Vec<Option<usize>>,
}

fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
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

struct Search {
    grade: f32,
    bridge: f32,
    tunnel: f32,
    along: f32,
    road_penalty: f32,
}

impl Grid {
    fn read(s: &RailSurvey, stops: &[RailStop]) -> Grid {
        let size = s.height.cols as f32 * s.height.cell;
        let side = ((size / CELL).ceil() as usize).clamp(8, MAX_SIDE);
        let cell = size / side as f32;
        let at = |k: usize| [((k % side) as f32 + 0.5) * cell, ((k / side) as f32 + 0.5) * cell];
        let part = |p: [f32; 2], i: usize| [p[0] + ((i % 4) as f32 - 1.5) * cell * 0.25, p[1] + ((i / 4) as f32 - 1.5) * cell * 0.25];
        let high: Vec<f32> = (0..side * side).map(|k| { let p = at(k); s.height.sample(p[0], p[1]) }).collect();
        let dry: Vec<bool> = (0..side * side)
            .map(|k| {
                let p = at(k);
                (0..16).all(|i| {
                    let q = part(p, i);
                    s.height.sample(q[0], q[1]) >= s.sea && !s.water.contains(q[0], q[1])
                })
            })
            .collect();
        // Distance to nearest dry cell for bridge-length checks.
        let mut wet = vec![f32::MAX; side * side];
        let mut heap = BinaryHeap::new();
        for (k, &is_dry) in dry.iter().enumerate() {
            if is_dry {
                wet[k] = 0.0;
                heap.push(Reverse(Open(0.0, k)));
            }
        }
        while let Some(Reverse(Open(d, k))) = heap.pop() {
            if d > wet[k] {
                continue;
            }
            let (i, j) = ((k % side) as i32, (k / side) as i32);
            for (x, y) in [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)] {
                let (ni, nj) = (i + x, j + y);
                if ni < 0 || nj < 0 || ni >= side as i32 || nj >= side as i32 {
                    continue;
                }
                let m = nj as usize * side + ni as usize;
                let nd = d + ((x * x + y * y) as f32).sqrt() * cell;
                if nd < wet[m] {
                    wet[m] = nd;
                    heap.push(Reverse(Open(nd, m)));
                }
            }
        }
        let mut g = Grid {
            side,
            cell,
            high,
            cost: vec![1.0; side * side],
            wet,
            road: vec![false; side * side],
            shut: vec![false; side * side],
            on: vec![On::Nothing; side * side],
            stop: vec![None; side * side],
        };
        for k in 0..side * side {
            let p = at(k);
            let (i, j) = (k % side, k / side);
            let d = |a: usize, b: usize| (g.high[a] - g.high[b]).abs() / (2.0 * cell);
            let tilt = if i > 0 && j > 0 && i + 1 < side && j + 1 < side {
                d(k + 1, k - 1).hypot(d(k + side, k - side))
            } else {
                0.0
            };
            g.cost[k] += (tilt * 4.0).min(3.5);
            if !dry[k] {
                g.cost[k] += 7.0;
            }
            if p[0].min(p[1]).min(size - p[0]).min(size - p[1]) < EDGE {
                g.cost[k] += 3.0;
            }
        }
        for (p, r) in &s.buildings {
            let n = ((r + 6.0) / cell).ceil() as i32;
            let (i, j) = g.ij(*p);
            for (x, y) in (-n..=n).flat_map(|y| (-n..=n).map(move |x| (x, y))) {
                let Some(k) = g.index(i + x, j + y) else { continue };
                let q = at(k);
                if (q[0] - p[0]).abs().max((q[1] - p[1]).abs()) < r + cell * 0.5 {
                    g.cost[k] = g.cost[k].max(8.0);
                }
            }
        }
        for r in &s.roads {
            for k in g.cells_of(&r.line) {
                g.road[k] = true;
            }
        }
        for line in &s.motorways {
            for k in g.near(line, MOTORWAY_SHUT) {
                g.shut[k] = true;
            }
        }
        for (n, stop) in stops.iter().enumerate() {
            let k = g.cell_at(stop.pos);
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

    fn cell_at(&self, p: [f32; 2]) -> usize {
        let (i, j) = self.ij(p);
        j as usize * self.side + i as usize
    }

    fn middle(&self, k: usize) -> [f32; 2] {
        [((k % self.side) as f32 + 0.5) * self.cell, ((k / self.side) as f32 + 0.5) * self.cell]
    }

    fn cells_of(&self, line: &[[f32; 2]]) -> Vec<usize> {
        let mut out = Vec::new();
        for s in line.windows(2) {
            let n = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / (self.cell * 0.4)).ceil().max(1.0) as usize;
            out.extend((0..=n).map(|k| {
                let t = k as f32 / n as f32;
                self.cell_at([s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t])
            }));
        }
        out.dedup();
        out
    }

    fn near(&self, line: &[[f32; 2]], r: f32) -> Vec<usize> {
        let mut out = HashSet::new();
        for s in line.windows(2) {
            let lo = self.ij([s[0][0].min(s[1][0]) - r, s[0][1].min(s[1][1]) - r]);
            let hi = self.ij([s[0][0].max(s[1][0]) + r, s[0][1].max(s[1][1]) + r]);
            out.extend(
                (lo.1..=hi.1)
                    .flat_map(|j| (lo.0..=hi.0).map(move |i| (i, j)))
                    .filter_map(|(i, j)| self.index(i, j))
                    .filter(|k| crate::footprint::to_segment(self.middle(*k), s[0], s[1]).0 <= r),
            );
        }
        let mut out: Vec<usize> = out.into_iter().collect();
        out.sort_unstable();
        out
    }

    fn step(&self, a: usize, b: usize, long: f32, s: &Search) -> Option<f32> {
        if self.shut[a] || self.shut[b] {
            return None;
        }
        if self.on[a] != On::Nothing && self.on[b] != On::Nothing {
            return Some(long * s.along);
        }
        if self.wet[a].max(self.wet[b]) > 0.0 && self.wet[a].max(self.wet[b]) > s.bridge * 0.5 + self.cell * 0.5 {
            return None;
        }
        let climb = (self.high[b] - self.high[a]).abs() / long / s.grade;
        let dry = self.wet[a].min(self.wet[b]) <= 0.0;
        let hill = if !dry {
            0.0
        } else if climb <= 1.0 {
            2.0 * climb * climb
        } else {
            2.0 + 7.5 * (climb - 1.0)
        };
        let road = if self.road[b] { s.road_penalty * 2.5 } else { 0.0 };
        Some(long * ((self.cost[a] + self.cost[b]) * 0.5 + hill + road))
    }

    fn way(&self, from: &[(usize, f32)], to: impl Fn(usize) -> bool, toward: Option<usize>, s: &Search) -> Option<(Vec<usize>, f32)> {
        let n = self.side * self.side;
        let (mut best, mut back) = (vec![f32::MAX; n], vec![u32::MAX; n]);
        let mut done = vec![false; n];
        let left = |k: usize| {
            toward.map_or(0.0, |t| {
                let (a, b) = (self.middle(k), self.middle(t));
                (a[0] - b[0]).hypot(a[1] - b[1]) * s.along.min(1.0)
            })
        };
        let mut open = BinaryHeap::new();
        for &(k, c) in from {
            if c < best[k] {
                best[k] = c;
                open.push(Reverse(Open(c + left(k), k)));
            }
        }
        while let Some(Reverse(Open(_, k))) = open.pop() {
            if std::mem::replace(&mut done[k], true) {
                continue;
            }
            if to(k) {
                let mut path = vec![k];
                while back[*path.last().unwrap()] != u32::MAX {
                    path.push(back[*path.last().unwrap()] as usize);
                }
                path.reverse();
                return Some((path, best[k]));
            }
            let (i, j) = ((k % self.side) as i32, (k / self.side) as i32);
            for (x, y) in STEPS {
                let Some(m) = self.index(i + x, j + y).filter(|m| !done[*m]) else { continue };
                let long = ((x * x + y * y) as f32).sqrt() * self.cell;
                let Some(c) = self.step(k, m, long, s) else { continue };
                let over = if x.abs() + y.abs() == 3 {
                    let (ax, ay) = (x.signum(), y.signum());
                    self.index(i + ax, j + ay).is_some_and(|mid| self.wet[mid] > 0.0 && s.bridge <= 0.0)
                } else {
                    false
                };
                if over {
                    continue;
                }
                let nc = best[k] + c;
                if nc < best[m] {
                    best[m] = nc;
                    back[m] = k as u32;
                    open.push(Reverse(Open(nc + left(m), m)));
                }
            }
            // Tunnel leap through a ridge when allowed.
            if s.tunnel > self.cell * 2.5 {
                let max_cells = (s.tunnel / self.cell).floor().min(20.0) as i32;
                let dirs = [(1, 0), (0, 1), (-1, 0), (0, -1), (1, 1), (-1, 1), (-1, -1), (1, -1)];
                for (dx, dy) in dirs {
                    let step_len = ((dx * dx + dy * dy) as f32).sqrt() * self.cell;
                    for dist_c in 3..=max_cells {
                        if dist_c as f32 * step_len > s.tunnel {
                            break;
                        }
                        let Some(m) = self.index(i + dx * dist_c, j + dy * dist_c).filter(|m| !done[*m]) else { break };
                        if self.wet[m] > 0.0 || self.shut[m] {
                            continue;
                        }
                        let climb = (self.high[m] - self.high[k]).abs() / (dist_c as f32 * step_len);
                        if climb > s.grade * 1.4 {
                            continue;
                        }
                        let mid_high = (1..dist_c)
                            .filter_map(|t| self.index(i + dx * t, j + dy * t))
                            .map(|c| self.high[c])
                            .fold(f32::MIN, f32::max);
                        let end_high = self.high[k].max(self.high[m]);
                        if mid_high - end_high < 12.0 {
                            continue;
                        }
                        let nc = best[k] + dist_c as f32 * step_len * 4.5;
                        if nc < best[m] {
                            best[m] = nc;
                            back[m] = k as u32;
                            open.push(Reverse(Open(nc + left(m), m)));
                        }
                        break;
                    }
                }
            }
        }
        None
    }

    fn along_lines(&self, from: usize, to: usize) -> Option<f32> {
        let mut best = std::collections::HashMap::new();
        let mut open = BinaryHeap::new();
        best.insert(from, 0.0f32);
        open.push(Reverse(Open(0.0, from)));
        while let Some(Reverse(Open(d, k))) = open.pop() {
            if k == to {
                return Some(d);
            }
            if best.get(&k).is_some_and(|b| d > *b) {
                continue;
            }
            let (i, j) = ((k % self.side) as i32, (k / self.side) as i32);
            for (x, y) in STEPS {
                let Some(m) = self.index(i + x, j + y) else { continue };
                if self.on[m] == On::Nothing {
                    continue;
                }
                let nd = d + ((x * x + y * y) as f32).sqrt() * self.cell;
                if best.get(&m).is_none_or(|b| nd < *b) {
                    best.insert(m, nd);
                    open.push(Reverse(Open(nd, m)));
                }
            }
        }
        None
    }
}

struct Net<'a> {
    grid: Grid,
    g: &'a RailwaysGen,
    plan: RailPlan,
    cells: Vec<usize>,
    in_net: HashSet<usize>,
    joined: Vec<bool>,
}

impl Net<'_> {
    fn search(&self) -> Search {
        Search {
            grade: (self.g.max_grade / 100.0).max(0.015),
            bridge: self.g.bridge.max(0.0),
            tunnel: self.g.tunnel.max(0.0),
            along: 1.0 - 0.85 * self.g.together.clamp(0.0, 1.0),
            road_penalty: self.g.avoid_roads.clamp(0.0, 1.0),
        }
    }

    fn make_line(&self, cells: &[usize], ends: [RailEnd; 2], added: Option<usize>) -> Option<RailLine> {
        let mut points = vec![self.grid.middle(*cells.first()?)];
        let mut through: Vec<[[f32; 2]; 2]> = Vec::new();
        for k in &cells[1..] {
            let (p, q) = (*points.last().unwrap(), self.grid.middle(*k));
            let d = apart(p, q);
            if d > self.grid.cell * 2.5 {
                through.push([p, q]);
            }
            let n = (d / self.grid.cell / 1.5).floor().max(1.0) as usize;
            points.extend((1..=n).map(|i| [0, 1].map(|a| p[a] + (q[a] - p[a]) * i as f32 / n as f32)));
        }
        let last = points.len() - 1;
        for (end, k) in [(ends[0], 0), (ends[1], last)] {
            if let RailEnd::Stop(n) = end {
                points[k] = self.plan.stops[n].pos;
            }
        }
        let line = smooth(&points);
        let tunnels = through
            .iter()
            .filter_map(|t| {
                let [a, b] = t.map(|p| crate::gen::nearest_along(&line, p).map(|n| n.1));
                Some([a?, b?])
            })
            .filter(|t| t[0] < t[1])
            .collect();
        Some(RailLine { line, ends, off: false, added, tunnels })
    }

    fn add(&mut self, cells: &[usize], added: Option<usize>) {
        let mut from = 0;
        let mut pieces: Vec<(usize, usize)> = Vec::new();
        for k in 1..cells.len() {
            let on = |idx: usize| self.grid.on[cells[idx]] != On::Nothing;
            if on(k - 1) && on(k) {
                from = k;
            } else if on(k) || self.grid.stop[cells[k]].is_some() || k + 1 == cells.len() {
                pieces.push((from, k));
                from = k;
            }
        }
        for (a, b) in pieces {
            let ends = [cells[a], cells[b]].map(|k| match (self.grid.stop[k], self.grid.on[k]) {
                (Some(n), _) => RailEnd::Stop(n),
                (_, On::Line(n)) => RailEnd::Line(n),
                _ => RailEnd::Open,
            });
            let is_stop = |e: RailEnd| matches!(e, RailEnd::Stop(_));
            let Some(line) = self.make_line(&cells[a..=b], ends, added).filter(|r| r.length() >= LEAST || is_stop(ends[0]) || is_stop(ends[1])) else {
                continue;
            };
            let n = self.plan.lines.len();
            for k in self.grid.cells_of(&line.line).into_iter().chain(cells[a..=b].iter().copied()) {
                if self.grid.on[k] == On::Nothing {
                    self.grid.on[k] = On::Line(n);
                }
            }
            self.plan.lines.push(line);
        }
        for &k in cells {
            if self.in_net.insert(k) {
                self.cells.push(k);
            }
            if let Some(n) = self.grid.stop[k] {
                self.joined[n] = true;
            }
        }
    }

    fn join(&mut self, stops: &[usize], job: &Job) -> Result<()> {
        let s = self.search();
        let mut left: HashSet<usize> = stops.iter().copied().filter(|n| !self.joined[*n]).map(|n| self.grid.cell_at(self.plan.stops[n].pos)).collect();
        let ranks: Vec<u8> = self.plan.stops.iter().map(|st| match st.size {
            Some(TownSize::City) => 0,
            Some(TownSize::SmallTown) => 1,
            Some(TownSize::Village) => 2,
            Some(TownSize::Hamlet) => 3,
            None => 4,
        }).collect();
        if self.cells.is_empty() {
            let Some(first) = stops.iter().copied().min_by_key(|n| (ranks[*n], *n)).map(|n| self.grid.cell_at(self.plan.stops[n].pos)) else {
                return Ok(());
            };
            self.add(&[first], None);
        }
        left.retain(|k| !self.in_net.contains(k));
        while !left.is_empty() {
            job.check()?;
            let from: Vec<(usize, f32)> = self.cells.iter().map(|k| (*k, if self.grid.stop[*k].is_some() { 0.0 } else { 350.0 })).collect();
            let Some((cells, _)) = self.grid.way(&from, |k| left.contains(&k), None, &s) else {
                // Start a separate rail network on the next disconnected landmass.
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
            self.add(&cells, None);
            left.retain(|k| !self.in_net.contains(k));
        }
        Ok(())
    }

    fn shorten(&mut self, stops: &[usize], detour: f32, job: &Job) -> Result<()> {
        let stop_pos: Vec<[f32; 2]> = self.plan.stops.iter().map(|s| s.pos).collect();
        let far = |a: usize, b: usize| apart(stop_pos[a], stop_pos[b]);
        let mut pairs = Vec::new();
        for a in stops {
            let mut near: Vec<usize> = stops.iter().copied().filter(|b| b != a).collect();
            near.sort_by(|x, y| far(*a, *x).total_cmp(&far(*a, *y)));
            pairs.extend(near.iter().take(3).map(|b| ((*a).min(*b), (*a).max(*b), far(*a, *b))));
        }
        pairs.sort_by(|a, b| a.2.total_cmp(&b.2).then((a.0, a.1).cmp(&(b.0, b.1))));
        pairs.dedup_by_key(|p| (p.0, p.1));
        let s = self.search();
        for (a, b, straight) in pairs {
            job.check()?;
            let [ka, kb] = [a, b].map(|n| self.grid.cell_at(stop_pos[n]));
            let Some(now) = self.grid.along_lines(ka, kb).filter(|d| *d > straight * detour + 300.0) else {
                continue;
            };
            let Some((cells, _)) = self.grid.way(&[(ka, 0.0)], |k| k == kb, Some(kb), &s) else {
                continue;
            };
            let long: f32 = cells.windows(2).map(|w| apart(self.grid.middle(w[0]), self.grid.middle(w[1]))).sum();
            if long * 1.25 < now {
                self.add(&cells, None);
            }
        }
        Ok(())
    }
}

fn smooth(line: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut out = line.to_vec();
    for _ in 0..4 {
        let old = out.clone();
        for k in 1..old.len().saturating_sub(1) {
            out[k] = [0, 1].map(|a| old[k - 1][a] * 0.25 + old[k][a] * 0.5 + old[k + 1][a] * 0.25);
        }
    }
    crate::gen::simplify_line(&out, 4.0)
}

/// Finds up to `count` dry, gently sloped map-edge exit points near the outer settlements.
fn exits(grid: &Grid, stops: &[RailStop], max_grade_pct: f32, count: u32) -> Vec<[f32; 2]> {
    if count == 0 {
        return Vec::new();
    }
    let size = grid.side as f32 * grid.cell;
    let anchors: Vec<[f32; 2]> = stops
        .iter()
        .filter(|s| matches!(s.size, Some(TownSize::City | TownSize::SmallTown)))
        .map(|s| s.pos)
        .collect();
    let fallback: Vec<[f32; 2]> = if anchors.is_empty() {
        stops.iter().filter(|s| s.size.is_some()).map(|s| s.pos).collect()
    } else {
        anchors
    };
    let grade_limit = (max_grade_pct / 100.0).max(0.02) * 1.5;
    let mut found: Vec<([f32; 2], f32)> = Vec::new();
    for n in (1..grid.side.saturating_sub(1)).step_by(2) {
        for k in [n, (grid.side - 1) * grid.side + n, n * grid.side, n * grid.side + grid.side - 1] {
            if grid.shut[k] {
                continue;
            }
            let p = grid.middle(k);
            let inward = [(size * 0.5 - p[0]).signum(), (size * 0.5 - p[1]).signum()];
            let along_x = k / grid.side == 0 || k / grid.side == grid.side - 1;
            let at = |d: f32| grid.cell_at(if along_x { [p[0], p[1] + inward[1] * d] } else { [p[0] + inward[0] * d, p[1]] });
            let cells: Vec<usize> = (0..12).map(|i| at(i as f32 * grid.cell)).collect();
            if cells.iter().any(|c| grid.wet[*c] > 0.0 || grid.shut[*c]) {
                continue;
            }
            let steep = cells
                .windows(2)
                .map(|w| (grid.high[w[1]] - grid.high[w[0]]).abs() / grid.cell)
                .fold(0.0, f32::max);
            if steep > grade_limit * 2.5 {
                continue;
            }
            let near = fallback.iter().map(|q| apart(p, *q)).fold(size, f32::min);
            found.push((p, near + (steep - grade_limit).max(0.0) * 50_000.0 + grid.high[k] * 5.0));
        }
    }
    found.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut out: Vec<[f32; 2]> = Vec::new();
    for sep in [0.6, 0.4, 0.25] {
        for &(p, _) in &found {
            if out.len() < count as usize && out.iter().all(|q| apart(p, *q) > size * sep) {
                out.push(p);
            }
        }
    }
    out.into_iter()
        .map(|p| {
            let d = [p[0], p[1], size - p[0], size - p[1]];
            let k = (0..4).min_by(|a, b| d[*a].total_cmp(&d[*b])).unwrap_or(0);
            let mut q = p;
            q[k % 2] = if k < 2 { 6.0 } else { size - 6.0 };
            q
        })
        .collect()
}

/// Shifts a settlement stop outward from its centre so the track skirts the town edge on flat,
/// dry land rather than cutting right through the main square.
fn edge_stop_pos(s: &RailSurvey, center: [f32; 2], radius: f32, map_center: [f32; 2]) -> [f32; 2] {
    let size = s.height.cols as f32 * s.height.cell;
    let base_angle = (map_center[1] - center[1]).atan2(map_center[0] - center[0]);
    let offset = (radius * 0.45).clamp(40.0, 220.0);
    let mut best = center;
    let mut best_score = f32::MAX;
    for k in 0..12 {
        let a = base_angle + k as f32 * std::f32::consts::TAU / 12.0;
        let p = [center[0] + a.cos() * offset, center[1] + a.sin() * offset];
        if p[0] < 40.0 || p[1] < 40.0 || p[0] > size - 40.0 || p[1] > size - 40.0 {
            continue;
        }
        let h = s.height.sample(p[0], p[1]);
        if h < s.sea + 0.5 || s.water.contains(p[0], p[1]) {
            continue;
        }
        let slope = s.height.slope(p[0], p[1]);
        let bldg_pen: f32 = s.buildings.iter().filter(|(bp, br)| apart(*bp, p) < br + 25.0).count() as f32 * 10.0;
        let score = slope + bldg_pen + (k as f32 * 0.15);
        if score < best_score {
            best_score = score;
            best = p;
        }
    }
    best
}

pub(super) fn lay_out(s: &RailSurvey, g: &RailwaysGen, job: &Job) -> Result<RailPlan> {
    job.stage("Laying out the railways");
    let size = s.height.cols as f32 * s.height.cell;
    let map_center = [size * 0.5, size * 0.5];
    let mut stops: Vec<RailStop> = s
        .all_stops
        .iter()
        .filter(|st| g.matches_place(&st.name, st.size))
        .map(|st| {
            let moved = g
                .stop_moves
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(&st.name))
                .map(|(_, p)| *p);
            let pos = moved.unwrap_or_else(|| {
                if g.through_center {
                    st.pos
                } else {
                    edge_stop_pos(s, st.pos, st.radius, map_center)
                }
            });
            RailStop {
                name: st.name.clone(),
                pos,
                center: st.pos,
                radius: st.radius,
                size: Some(st.size),
            }
        })
        .collect();
    if stops.is_empty() && g.added.is_empty() {
        bail!("No settlements match the railway settings");
    }
    let mut grid = Grid::read(s, &stops);
    let mut edge_count = 0usize;
    if g.to_edges && g.exits > 0 && s.area.is_empty() {
        for (k, p) in exits(&grid, &stops, g.max_grade, g.exits).into_iter().enumerate() {
            let c = grid.cell_at(p);
            if grid.stop[c].is_none() {
                grid.stop[c] = Some(stops.len());
                stops.push(RailStop {
                    name: format!("{}", k + 1),
                    pos: p,
                    center: p,
                    radius: 0.0,
                    size: None,
                });
                edge_count += 1;
            }
        }
    }
    let all_indices: Vec<usize> = (0..stops.len()).collect();
    let town_indices: Vec<usize> = stops.iter().enumerate().filter(|(_, s)| s.size.is_some()).map(|(i, _)| i).collect();
    let joined = vec![false; stops.len()];
    let mut net = Net {
        grid,
        g,
        plan: RailPlan { stops, edge_count, ..Default::default() },
        cells: Vec::new(),
        in_net: HashSet::new(),
        joined,
    };
    if !s.area.is_empty() && s.connect_outside {
        for r in &s.rails {
            for k in net.grid.cells_of(&r.line) {
                if !net.grid.shut[k] && net.in_net.insert(k) {
                    net.cells.push(k);
                }
            }
        }
    }
    if !all_indices.is_empty() {
        net.join(&all_indices, job)?;
        if town_indices.len() > 1 {
            net.shorten(&town_indices, g.detour.max(1.1), job)?;
        }
    }
    for (k, a) in g.added.iter().enumerate() {
        let [from, to] = [a.from, a.to].map(|p| net.grid.cell_at(p));
        let search = net.search();
        if let Some((cells, _)) = net.grid.way(&[(from, 0.0)], |c| c == to, Some(to), &search) {
            net.add(&cells, Some(k));
        }
    }
    let mut plan = net.plan;
    plan.cut_off = (0..plan.stops.len())
        .filter(|n| !net.joined[*n] && plan.stops[*n].size.is_some())
        .collect();
    // Only count edge exits that were actually connected.
    plan.edge_count = (0..plan.stops.len())
        .filter(|n| net.joined[*n] && plan.stops[*n].size.is_none())
        .count();
    plan.stations = active_stations(&plan, g);
    Ok(plan)
}
