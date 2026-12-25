//! The streets of a place: where they run, and laying them from the game's road parts.
//!
//! The main street comes first: the roads already there, or a new one through the middle that
//! climbs as little as it can. Side streets start from it and grow step by step; each looks for
//! an even way, keeps its distance from the others, and joins one that it meets squarely enough.
use super::plots::Site;
use super::{Area, TownGen, TownLayout, TownRoad};
use crate::footprint::{to_segment, Point};
use crate::gen;
use crate::model_info::ModelDb;
use crate::world::World;
use crate::Job;
use anyhow::{bail, Result};
use dayz_road_tool::document::RoutingSettings;
use dayz_road_tool::roads::CatalogPart;
use rand::rngs::StdRng;
use rand::Rng;

pub(super) struct Street {
    pub points: Vec<Point>,
    /// 0 for a main street, 1 for a side street, 2 for a lane.
    pub level: u8,
    pub family: String,
    /// Metres from the middle of the road to its edge.
    pub half: f32,
    /// It was on the map before.
    pub there: bool,
    /// The streets it starts from and ends at.
    pub from: Option<usize>,
    pub to: Option<usize>,
}

impl Street {
    pub fn length(&self) -> f32 {
        length(&self.points)
    }
}

#[derive(Default)]
pub(super) struct Net {
    pub streets: Vec<Street>,
}

pub(super) fn length(line: &[Point]) -> f32 {
    line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum()
}

/// The point `t` metres along a line and the direction there.
pub(super) fn along(line: &[Point], t: f32) -> (Point, Point) {
    let mut left = t.max(0.0);
    let mut last = (line.first().copied().unwrap_or_default(), [0.0, 1.0]);
    for s in line.windows(2) {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let l = dx.hypot(dz);
        if l < 1e-4 {
            continue;
        }
        let d = [dx / l, dz / l];
        if left <= l {
            return ([s[0][0] + d[0] * left, s[0][1] + d[1] * left], d);
        }
        left -= l;
        last = (s[1], d);
    }
    last
}

/// The first `t` metres of a line.
fn cut(line: &[Point], t: f32) -> Vec<Point> {
    let mut run = 0.0;
    let mut out = vec![line[0]];
    for s in line.windows(2) {
        run += (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        if run >= t - 0.5 {
            break;
        }
        out.push(s[1]);
    }
    out.push(along(line, t).0);
    out
}

/// The nearest point of a line: how far it is, how far along the line, and where.
pub(super) fn nearest(line: &[Point], p: Point) -> (f32, f32, Point) {
    let mut best = (f32::MAX, 0.0, p);
    let mut run = 0.0;
    for s in line.windows(2) {
        let l = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
        let (d, t) = to_segment(p, s[0], s[1]);
        if d < best.0 {
            best = (d, run + l * t, [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t]);
        }
        run += l;
    }
    best
}

fn bearing(d: Point) -> f32 {
    d[0].atan2(d[1])
}

/// The smaller angle between two directions, 0..π.
fn turn(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(std::f32::consts::TAU);
    d.min(std::f32::consts::TAU - d)
}

/// The angle two lines cross at, 0..π/2.
fn crossing(a: f32, b: f32) -> f32 {
    let d = turn(a, b);
    d.min(std::f32::consts::PI - d)
}

/// The name of a road type as the catalog spells it.
fn family<'a>(catalog: &'a [CatalogPart], name: &str) -> Option<&'a str> {
    catalog.iter().find(|c| c.family.eq_ignore_ascii_case(name.trim())).map(|c| c.family.as_str())
}

/// Half the width of a road of type `family`, from its longest straight part.
pub(super) fn half_width(catalog: &[CatalogPart], family: &str) -> f32 {
    catalog.iter().filter(|c| c.family.eq_ignore_ascii_case(family)).filter_map(|c| {
        let (a, b) = (c.model.ports[0]?, c.model.ports[1]?);
        let (dx, dz) = (b.p[0] - a.p[0], b.p[1] - a.p[1]);
        let l = dx.hypot(dz);
        // Straight parts only: both ends look along the same line.
        if l < 5.0 || a.outward[0] * b.outward[0] + a.outward[1] * b.outward[1] > -0.999 {
            return None;
        }
        let wide = c.model.triangles.iter().flatten().map(|p| ((p[0] - a.p[0]) * dz - (p[1] - a.p[1]) * dx).abs() / l).fold(0.0, f64::max);
        Some((l, wide as f32))
    }).filter(|(_, w)| *w > 0.5).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(3.5, |(_, w)| w)
}

const STEP: f32 = 10.0;

struct Grower<'a> {
    w: &'a World,
    area: &'a Area,
    g: &'a TownGen,
    site: &'a Site,
    streets: Vec<Street>,
    /// Metres two streets keep apart unless they meet.
    apart: f32,
}

/// Where a street that is being grown ended.
struct Grown {
    points: Vec<Point>,
    joined: Option<usize>,
}

impl Grower<'_> {
    fn climb(&self, a: Point, b: Point) -> f32 {
        (self.w.height.sample(b[0], b[1]) - self.w.height.sample(a[0], a[1])).abs() / (b[0] - a[0]).hypot(b[1] - a[1]).max(0.1) * 100.0
    }

    /// The street nearest to a point, leaving out those of `skip`.
    fn near(&self, p: Point, skip: &[usize]) -> Option<(usize, f32, f32, Point)> {
        self.streets.iter().enumerate().filter(|(i, _)| !skip.contains(i)).map(|(i, s)| { let (d, t, q) = nearest(&s.points, p); (i, d, t, q) }).min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Whether a street can meet street `i` at `t` metres along it, coming in direction `dir`:
    /// squarely enough and not right beside another junction.
    fn can_join(&self, i: usize, t: f32, dir: f32) -> bool {
        let s = &self.streets[i];
        let (_, d) = along(&s.points, t);
        if crossing(bearing(d), dir) < 55f32.to_radians() {
            return false;
        }
        let ends = !s.there && (t < 14.0 || t > s.length() - 14.0) && (s.from.is_some() || s.to.is_some());
        !ends && self.meetings(i).iter().all(|(_, j, _)| (j - t).abs() > 22.0)
    }

    /// The streets that meet street `i`: which, how far along it, and on which side of it (1 on
    /// the right, -1 on the left).
    fn meetings(&self, i: usize) -> Vec<(usize, f32, f32)> {
        let line = &self.streets[i].points;
        let at = |p: Point, next: Point| {
            let (_, t, _) = nearest(line, p);
            let (_, d) = along(line, t);
            (t, if (next[0] - p[0]) * d[1] - (next[1] - p[1]) * d[0] >= 0.0 { 1.0 } else { -1.0 })
        };
        self.streets.iter().enumerate().flat_map(|(k, s)| {
            let n = s.points.len();
            let a = (s.from == Some(i)).then(|| at(s.points[0], s.points[1]));
            let b = (s.to == Some(i)).then(|| at(s.points[n - 1], s.points[n - 2]));
            a.into_iter().chain(b).map(move |(t, side)| (k, t, side))
        }).collect()
    }

    /// Grows a street from `from` towards `aim` (radians from north), up to `reach` metres.
    /// `skip` are the streets it starts from. Leaving the area is allowed on the way to `goal`.
    fn grow(&self, from: Point, aim: f32, reach: f32, winding: f32, skip: &[usize], goal: Option<Point>, rng: &mut StdRng) -> Grown {
        let phase: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
        let wave: f32 = rng.gen_range(110.0..220.0);
        let max = self.g.streets.max_grade.max(1.0);
        let (mut points, mut p, mut a, mut run) = (vec![from], from, aim, 0.0f32);
        while run < reach {
            let want = match goal {
                Some(q) => bearing([q[0] - p[0], q[1] - p[1]]),
                None => aim + ((run / wave * std::f32::consts::TAU + phase).sin() - phase.sin() * (1.0 - run / reach).max(0.0)) * winding * 0.45,
            };
            // The first step leaves the other street squarely.
            let bends: &[f32] = if run < STEP * 1.5 && goal.is_none() { &[0.0] } else { &[0.0, -2.5, 2.5, -5.0, 5.0, -8.0, 8.0, -11.0, 11.0] };
            let next = bends.iter().filter_map(|k| {
                let b = a + k.to_radians();
                let q = [p[0] + b.sin() * STEP, p[1] + b.cos() * STEP];
                if !(goal.is_some() || self.area.contains(q)) || !self.site.open(self.w, q, 6.0) {
                    return None;
                }
                let grade = self.climb(p, q);
                if grade > max * 1.3 {
                    return None;
                }
                Some((turn(b, want).to_degrees() / 8.0 + (grade / max).powi(2) * 2.5 + k.abs() * 0.03, b, q))
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, b, q)) = next else { break };
            // The streets it starts from count again once it is away from them.
            let skip = if run < self.apart * 1.5 { skip } else { &[] };
            if let Some((i, d, t, at)) = self.near(q, skip) {
                let to = [at[0] - p[0], at[1] - p[1]];
                let far = to[0].hypot(to[1]);
                if d < self.apart * 0.9 && far > 0.5 && turn(bearing(to), b) < 60f32.to_radians() && run + far > 30.0 && self.can_join(i, t, bearing(to)) && self.way_open(p, at) {
                    // A short last leg would bend too sharply for the road parts.
                    if far < 15.0 && points.len() > 2 {
                        points.pop();
                    }
                    points.push(at);
                    return Grown { points, joined: Some(i) };
                }
                if d < self.apart * 0.62 {
                    break;
                }
            }
            points.push(q);
            (p, a) = (q, b);
            run += STEP;
            if let Some(q) = goal {
                if (q[0] - p[0]).hypot(q[1] - p[1]) < STEP * 1.5 {
                    break;
                }
            }
        }
        Grown { points, joined: None }
    }

    /// Whether a straight stretch can carry a street.
    fn way_open(&self, a: Point, b: Point) -> bool {
        let l = (b[0] - a[0]).hypot(b[1] - a[1]);
        let steps = (l / 5.0).ceil().max(1.0) as usize;
        let at = |k: usize| { let t = k as f32 / steps as f32; [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t] };
        (0..=steps).all(|k| self.site.open(self.w, at(k), 4.0)) && self.climb(a, b) <= self.g.streets.max_grade * 1.3
    }

    /// The direction that carries a street far out both ways with the least climbing.
    fn best_heading(&self, rng: &mut StdRng) -> f32 {
        if let Some(h) = self.g.streets.heading {
            return h.to_radians();
        }
        let c = self.area.centre;
        (0..24).map(|k| {
            let a = k as f32 / 24.0 * std::f32::consts::PI;
            let mut score = rng.gen_range(0.0..0.12);
            for side in [0.0, std::f32::consts::PI] {
                let (s, c2) = (a + side).sin_cos();
                let mut p = c;
                let mut far = 0.0;
                let mut cost = 0.0;
                while far < self.area.radius {
                    let q = [p[0] + s * 20.0, p[1] + c2 * 20.0];
                    if !self.area.contains(q) || !self.site.open(self.w, q, 6.0) {
                        break;
                    }
                    cost += (self.climb(p, q) / self.g.streets.max_grade.max(1.0)).powi(2).min(4.0) * 20.0;
                    p = q;
                    far += 20.0;
                }
                score += (far - cost * 0.8) / self.area.radius.max(1.0);
            }
            (score, a)
        }).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0.0, |b| b.1)
    }

    /// How freely the blocks grew, 0 for a layout drawn with a ruler.
    fn free(&self) -> f32 {
        if self.g.streets.layout == TownLayout::Grid { 1.0 - self.g.streets.regular.clamp(0.0, 1.0) } else { 1.0 }
    }

    /// More main roads that leave the place, from near its middle on.
    fn lead_out(&mut self, rng: &mut StdRng) {
        let s = &self.g.streets;
        for k in 0..s.exits.clamp(2, 6) - 2 {
            // One on each side of the main street first.
            let side = if k % 2 == 0 { 1.0f32 } else { -1.0 };
            for _ in 0..12 {
                let main = &self.streets[0];
                let mid = nearest(&main.points, self.area.centre).1;
                let near = (k / 2) as f32 * s.block + rng.gen_range(0.0..s.block * 0.6);
                let t = mid + near * if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                if t < 25.0 || t > main.length() - 25.0 || self.meetings(0).iter().any(|(_, j, _)| (j - t).abs() < 30.0) {
                    continue;
                }
                let (at, d) = along(&main.points, t);
                let aim = bearing(d) + std::f32::consts::FRAC_PI_2 * side + rng.gen_range(-0.5..0.5) * self.free();
                let grown = self.grow(at, aim, self.area.radius * 1.2, s.curves * 0.8, &[0], None, rng);
                if length(&grown.points) < self.area.radius * 0.45 {
                    continue;
                }
                self.streets.push(Street { points: grown.points, level: 0, family: s.main_road.clone(), half: 0.0, there: false, from: Some(0), to: grown.joined });
                break;
            }
        }
    }

    /// Short blind streets into land that is far from the others.
    fn alleys(&mut self, rng: &mut StdRng) {
        let s = &self.g.streets;
        if s.layout == TownLayout::Linear || self.free() < 0.15 || s.dead_ends <= 0.0 {
            return;
        }
        for i in 0..self.streets.len() {
            let line = self.streets[i].points.clone();
            let total = length(&line);
            for side in [1.0f32, -1.0] {
                let mut t = rng.gen_range(30.0..90.0);
                while t < total - 28.0 {
                    let (at, d) = along(&line, t);
                    let here = t;
                    t += rng.gen_range(50.0..130.0);
                    let zone = self.g.zone(self.area.out(at));
                    // The yards behind the terraced houses in the middle stay whole.
                    if rng.gen::<f32>() > s.dead_ends * self.free() * [0.3, 1.0, 0.8][zone] || !self.area.contains(at) || self.meetings(i).iter().any(|(_, j, _)| (j - here).abs() < 26.0) {
                        continue;
                    }
                    let aim = bearing(d) + std::f32::consts::FRAC_PI_2 * side + rng.gen_range(-0.25..0.25);
                    let mut points = self.grow(at, aim, rng.gen_range(50.0..120.0), s.curves, &[i], None, rng);
                    if points.joined.is_some() {
                        // It ends well before the next street, with room for a house between.
                        let long = length(&points.points);
                        points.points = if long > 85.0 { cut(&points.points, long - 38.0) } else { Vec::new() };
                    }
                    let points = points.points;
                    if points.len() < 2 || length(&points) < 40.0 {
                        continue;
                    }
                    let lane = rng.gen::<f32>() < 0.25 + s.lanes;
                    self.streets.push(Street { points, level: if lane { 2 } else { 1 }, family: if lane { &s.lane_road } else { &s.side_road }.clone(), half: 0.0, there: false, from: Some(i), to: None });
                }
            }
        }
    }

    /// Side streets of street `i`.
    fn branch(&mut self, i: usize, rng: &mut StdRng) -> Vec<usize> {
        let s = &self.g.streets;
        let (total, level, line) = (self.streets[i].length(), self.streets[i].level, self.streets[i].points.clone());
        let grid = s.layout == TownLayout::Grid;
        if s.layout == TownLayout::Linear && level > 0 || level >= if grid { 6 } else { 2 } {
            return Vec::new();
        }
        let block = s.block.max(self.apart);
        // Blocks drawn with a ruler start straight across from one another and are all alike;
        // the less so, the more freely the place grew.
        let free = self.free();
        let ruled = grid && free < 0.15;
        // Freely grown blocks get wider towards the edge of the place.
        let wider = |t: f32| if grid { 1.0 + free * (0.05 + 0.75 * self.area.out(along(&line, t.clamp(0.0, total)).0).clamp(0.0, 1.0)) } else { 1.0 };
        // Both ways from the middle of a main street, else from the start of the street.
        let middle = if level == 0 { nearest(&line, self.area.centre).1 } else { 0.0 };
        let mut spots: Vec<(f32, f32)> = Vec::new();
        for side in [1.0f32, -1.0] {
            for way in [1.0f32, -1.0] {
                let loose = if grid { 0.04 + free * 0.46 } else { 0.32 };
                let mut t = middle + way * if level == 0 { if way > 0.0 { if ruled || side > 0.0 { 0.0 } else { block * rng.gen_range(0.2..0.6) } } else { block * if ruled { 1.0 } else { rng.gen_range(0.7..1.3) } } } else { block * if ruled { 1.0 } else { rng.gen_range(0.6..1.2) } };
                while t >= 0.0 && t <= total - 18.0 {
                    if t > 18.0 || level == 0 && t >= 0.0 {
                        spots.push((t.max(20.0), side));
                    }
                    t += way * block * wider(t) * (1.0 + rng.gen_range(-loose..=loose));
                }
                if level > 0 {
                    break;
                }
            }
        }
        if !ruled {
            // Most streets of a place that grew meet in a T: of 100 junctions 9 to 15 are
            // crossroads.
            let first: Vec<f32> = spots.iter().filter(|s| s.1 > 0.0).map(|s| s.0).collect();
            for s in spots.iter_mut().filter(|s| s.1 < 0.0) {
                if let Some(t) = first.iter().copied().min_by(|a, b| (a - s.0).abs().total_cmp(&(b - s.0).abs())).filter(|t| (t - s.0).abs() < block * 0.5) {
                    if rng.gen_bool(if grid { 0.7 } else { 0.35 }) {
                        s.0 = t;
                    }
                }
            }
        }
        // The middle fills up first.
        spots.sort_by(|a, b| { let out = |t: f32| self.area.out(along(&line, t).0); out(a.0).total_cmp(&out(b.0)) });
        let mut made = Vec::new();
        for (t, side) in spots {
            let chance = s.branches * if s.layout == TownLayout::Linear { 0.6 } else { 1.0 };
            let (skip_roll, lane_roll) = (rng.gen::<f32>(), rng.gen::<f32>());
            if skip_roll > chance {
                continue;
            }
            let (at, d) = along(&line, t);
            // Another street may start straight across the road, but not a few metres off.
            let met = self.meetings(i);
            if !self.area.contains(at) || met.iter().any(|(_, j, other)| (j - t).abs() < 24.0 && !((j - t).abs() < 3.0 && *other != side)) {
                continue;
            }
            let skip: Vec<usize> = met.iter().filter(|(_, j, _)| (j - t).abs() < 3.0).map(|(k, _, _)| *k).chain([i]).collect();
            let square = std::f32::consts::FRAC_PI_2 * side;
            // Most streets still leave the other one nearly square, so corner houses fit there.
            let slant = if grid { let u = rng.gen_range(-1.0f32..1.0); rng.gen_range(-0.03..0.03) + u * u.abs() * 0.55 * free } else { rng.gen_range(-0.28..0.28) * s.curves.clamp(0.0, 1.0) };
            let aim = bearing(d) + square + slant;
            let reach = s.length * if grid { 1.0 - free * rng.gen_range(0.0..0.8) } else if level == 0 { rng.gen_range(0.45..1.0) } else { rng.gen_range(0.3..0.7) };
            let mut grown = self.grow(at, aim, reach, s.curves * if grid { 0.25 + free * 0.75 } else { 1.0 }, &skip, None, rng);
            if grown.joined.is_none() && grown.points.len() > 3 {
                self.lead_on(&mut grown, i);
            }
            let long = length(&grown.points);
            let least = if s.layout == TownLayout::Linear { 40.0 } else { 45.0 };
            if long < least {
                continue;
            }
            // Away from the main street more of them are lanes.
            let lane = lane_roll < if level > 0 && !grid { 1.0 - (1.0 - s.lanes).powi(2) } else { s.lanes };
            let (level, family) = if lane { (2, &s.lane_road) } else { ((level + 1).min(if grid { 5 } else { 1 }), &s.side_road) };
            self.streets.push(Street { points: grown.points, level, family: family.clone(), half: 0.0, there: false, from: Some(i), to: grown.joined });
            made.push(self.streets.len() - 1);
        }
        made
    }

    /// Takes away dead ends down to the share asked for: a street that ends in the open is cut
    /// back to its last junction, and goes away altogether when it has none.
    fn close_ends(&mut self, rng: &mut StdRng) {
        let share = self.g.streets.dead_ends;
        let mut gone = vec![false; self.streets.len()];
        // The last ones grown first: a street is cut back once what met it is settled.
        for i in (0..self.streets.len()).rev() {
            let s = &self.streets[i];
            if s.there || s.level == 0 || s.to.is_some() || rng.gen::<f32>() < share {
                continue;
            }
            let last = self.meetings(i).into_iter().filter(|(k, _, _)| !gone[*k] && Some(*k) != self.streets[i].from).map(|(_, t, _)| t).fold(0.0, f32::max);
            if last < 25.0 {
                gone[i] = true;
            } else if last + 20.0 < self.streets[i].length() {
                self.streets[i].points = cut(&self.streets[i].points, last + 7.0);
            }
        }
        let mut left = 0;
        let moved: Vec<Option<usize>> = gone.iter().map(|g| (!g).then(|| { left += 1; left - 1 })).collect();
        let mut keep = gone.iter().map(|g| !g);
        self.streets.retain(|_| keep.next().unwrap());
        for s in &mut self.streets {
            (s.from, s.to) = (s.from.and_then(|k| moved[k]), s.to.and_then(|k| moved[k]));
        }
    }

    /// Leads a street that ended in the open on to another one near its end.
    fn lead_on(&self, grown: &mut Grown, from: usize) {
        let n = grown.points.len();
        let (p, before) = (grown.points[n - 1], grown.points[n - 2]);
        let dir = bearing([p[0] - before[0], p[1] - before[1]]);
        let found = self.streets.iter().enumerate().filter(|(i, _)| *i != from).filter_map(|(i, s)| {
            let (d, t, at) = nearest(&s.points, p);
            let to = bearing([at[0] - p[0], at[1] - p[1]]);
            (d > 12.0 && d < self.g.streets.block * 0.9 && turn(to, dir) < 50f32.to_radians() && self.can_join(i, t, to) && self.way_open(p, at)).then_some((d, i, at))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i, at)) = found {
            grown.points.push(at);
            grown.joined = Some(i);
        }
    }
}

/// The stretches of a line inside the area, each at least `least` metres long.
fn inside(line: &[Point], area: &Area, least: f32) -> Vec<Vec<Point>> {
    let total = length(line);
    let steps = (total / 5.0).ceil().max(1.0) as usize;
    let mut out: Vec<Vec<Point>> = Vec::new();
    let mut run: Vec<Point> = Vec::new();
    for k in 0..=steps {
        let p = along(line, total * k as f32 / steps as f32).0;
        if area.contains(p) {
            run.push(p);
        } else if !run.is_empty() {
            out.push(std::mem::take(&mut run));
        }
    }
    out.push(run);
    out.retain(|l| l.len() > 1 && length(l) >= least);
    out
}

/// Draws the streets of a place.
pub(super) fn plan(w: &World, area: &Area, g: &TownGen, catalog: &[CatalogPart], site: &Site, rng: &mut StdRng) -> Result<Net> {
    let s = &g.streets;
    let roads: Vec<crate::world::RoadLine> = w.road_lines().into_iter().filter(|r| !dayz_road_tool::rails::is_track_family(&r.family)).collect();
    let deep = g.plots.depth[0].max(18.0);
    let mut grower = Grower { w, area, g, site, streets: Vec::new(), apart: (deep * 1.55).clamp(34.0, 90.0) };
    if s.use_roads {
        for r in &roads {
            for points in r.on_ground.iter().flat_map(|l| inside(l, area, 50.0)) {
                grower.streets.push(Street { points, level: 0, family: r.family.clone(), half: 0.0, there: true, from: None, to: None });
            }
        }
        // The one nearest the middle is the main street; the rest are side streets already laid.
        grower.streets.sort_by(|a, b| nearest(&a.points, area.centre).0.total_cmp(&nearest(&b.points, area.centre).0));
        for s in grower.streets.iter_mut().skip(1) {
            s.level = 1;
        }
    }
    if grower.streets.is_empty() {
        let heading = grower.best_heading(rng);
        let reach = area.radius * if s.layout == TownLayout::Grid { 1.0 } else { rng.gen_range(0.85..1.0) };
        let winding = s.curves * (0.3 + 0.5 * grower.free());
        // One way and the other from the middle, nearly along the same line.
        let one = grower.grow(area.centre, heading, reach, winding, &[], None, rng).points;
        let bend = if s.heading.is_none() { rng.gen_range(-0.3..0.3) * grower.free() * s.curves.clamp(0.0, 1.0) } else { 0.0 };
        let other = grower.grow(area.centre, heading + std::f32::consts::PI + bend, reach, winding, &[], None, rng).points;
        let mut points: Vec<Point> = one.into_iter().rev().chain(other.into_iter().skip(1)).collect();
        if length(&points) < 60.0 {
            bail!("There is no even, dry ground for a street here");
        }
        let mut joined = None;
        if s.link > 0.0 {
            joined = link(&grower, &mut points, &roads, rng);
        }
        grower.streets.push(Street { points, level: 0, family: s.main_road.clone(), half: 0.0, there: false, from: None, to: None });
        if let Some(line) = joined {
            // Only its place matters: no houses are put along it outside the area.
            let family = roads.iter().find(|r| r.line == line).map(|r| r.family.clone()).unwrap_or_default();
            grower.streets.push(Street { points: line, level: 0, family, half: 0.0, there: true, from: None, to: None });
            grower.streets[0].to = Some(1);
        }
        grower.lead_out(rng);
    }
    let mut queue: std::collections::VecDeque<usize> = (0..grower.streets.len()).collect();
    while let Some(i) = queue.pop_front() {
        if grower.streets.len() > 400 {
            break;
        }
        queue.extend(grower.branch(i, rng));
    }
    grower.close_ends(rng);
    grower.alleys(rng);
    let mut streets = grower.streets;
    for s in &mut streets {
        if let (false, Some(f)) = (s.there, family(catalog, &s.family)) {
            s.family = f.to_string();
        }
        s.half = half_width(catalog, &s.family);
    }
    Ok(Net { streets })
}

/// Leads the nearer end of the main street on to a road outside the place. Gives that road.
fn link(grower: &Grower, points: &mut Vec<Point>, roads: &[crate::world::RoadLine], rng: &mut StdRng) -> Option<Vec<Point>> {
    let ends = [points[0], *points.last()?];
    let mut found: Vec<(f32, usize, &crate::world::RoadLine, f32, Point)> = roads.iter().flat_map(|r| r.on_ground.iter().map(move |l| (r, l))).flat_map(|(r, l)| ends.iter().enumerate().map(move |(e, p)| { let (d, t, q) = nearest(l, *p); (d, e, r, t, q) })).filter(|f| f.0 < grower.g.streets.link && f.0 > 1.0).collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, end, road, _, at) in found.into_iter().take(4) {
        let mut line = points.clone();
        if end == 0 {
            line.reverse();
        }
        let n = line.len();
        let dir = bearing([line[n - 1][0] - line[n - 2][0], line[n - 1][1] - line[n - 2][1]]);
        // Straight at the road over the last stretch, so the two meet squarely.
        let d = along(&road.line, nearest(&road.line, at).1).1;
        let side = if (line[n - 1][0] - at[0]) * d[1] - (line[n - 1][1] - at[1]) * d[0] >= 0.0 { 1.0 } else { -1.0 };
        let gate = [at[0] + d[1] * side * 30.0, at[1] - d[0] * side * 30.0];
        let way = if (line[n - 1][0] - gate[0]).hypot(line[n - 1][1] - gate[1]) > 25.0 {
            grower.grow(line[n - 1], dir, grower.g.streets.link * 1.8, 0.0, &[], Some(gate), rng).points
        } else {
            vec![line[n - 1]]
        };
        let last = *way.last()?;
        if (last[0] - gate[0]).hypot(last[1] - gate[1]) > 26.0 || !grower.way_open(last, at) {
            continue;
        }
        line.extend(way.into_iter().skip(1));
        line.push(at);
        *points = line;
        return Some(road.line.clone());
    }
    None
}

/// The heights of the ground under a street, evened out and tied at its ends to the streets it
/// meets.
fn bed(ground: &crate::terrain::Heightmap, line: &[Point], max_grade: f32, ends: [Option<f32>; 2]) -> Vec<[f32; 3]> {
    const SPACING: f32 = 6.0;
    let total = length(line);
    let n = (total / SPACING).ceil().max(2.0) as usize;
    let spacing = total / n as f32;
    let points: Vec<Point> = (0..=n).map(|k| along(line, k as f32 * spacing).0).collect();
    let mut h: Vec<f32> = points.iter().map(|p| ground.sample(p[0], p[1])).collect();
    for _ in 0..12 {
        let before = h.clone();
        for k in 1..n {
            h[k] = (before[k - 1] + 2.0 * before[k] + before[k + 1]) / 4.0;
        }
    }
    let rise = max_grade.max(1.0) / 100.0 * spacing;
    for k in 1..=n {
        h[k] = h[k].clamp(h[k - 1] - rise, h[k - 1] + rise);
    }
    for k in (0..n).rev() {
        h[k] = h[k].clamp(h[k + 1] - rise, h[k + 1] + rise);
    }
    // Within a few metres of a junction the street lies level with the other one, then eases
    // back to its own heights.
    let ease = (total * 0.45).min(40.0);
    for (end, want) in ends.into_iter().enumerate() {
        let Some(want) = want else { continue };
        let off = want - h[if end == 0 { 0 } else { n }];
        for (k, v) in h.iter_mut().enumerate() {
            let d = if end == 0 { k as f32 * spacing } else { (n - k) as f32 * spacing };
            let t = (1.0 - (d - 5.0).max(0.0) / ease.max(1.0)).clamp(0.0, 1.0);
            *v += off * t * t * (3.0 - 2.0 * t);
        }
    }
    points.iter().zip(h).map(|(p, h)| [p[0], p[1], h]).collect()
}

fn height_on(profile: &[[f32; 3]], p: Point) -> Option<f32> {
    let mut best: Option<(f32, f32)> = None;
    for s in profile.windows(2) {
        let (d, t) = to_segment(p, [s[0][0], s[0][1]], [s[1][0], s[1][1]]);
        if best.is_none_or(|b| d < b.0) {
            best = Some((d, s[0][2] + (s[1][2] - s[0][2]) * t));
        }
    }
    best.map(|b| b.1)
}

/// Lays the drawn streets from road parts, in the order they branch off one another. A street
/// that no parts fit is left out with everything that starts from it.
pub(super) fn lay(w: &mut World, db: &ModelDb, catalog: &[CatalogPart], net: &mut Net, g: &TownGen, job: &Job) -> Result<Vec<TownRoad>> {
    use rayon::prelude::*;
    let settings = RoutingSettings { min_radius: 25.0, tolerance: 2.5, max_grade: g.streets.max_grade as f64, bridge_max: 0.0, ..Default::default() };
    let known: Vec<String> = { let mut f: Vec<String> = net.streets.iter().filter(|s| !s.there).map(|s| s.family.clone()).collect(); f.sort(); f.dedup(); f };
    for f in &known {
        if !catalog.iter().any(|c| c.family == *f) {
            bail!("There are no parts of the road type {f}");
        }
    }
    let ground = w.ground().into_owned();
    let mut out: Vec<TownRoad> = Vec::new();
    // Where each street ended up; `None` for one that could not be laid.
    let mut laid: Vec<Option<Vec<[f32; 3]>>> = Vec::new();
    let count = net.streets.len().max(1);
    let mut names = [0usize; 3];
    for i in 0..net.streets.len() {
        job.check()?;
        job.set_progress(i as f32 / count as f32);
        if net.streets[i].there {
            let heights = net.streets[i].points.iter().map(|p| [p[0], p[1], w.height.sample(p[0], p[1])]).collect();
            laid.push(Some(heights));
            continue;
        }
        // The streets it starts from and joins come before it in the list.
        let gone = |o: Option<usize>, laid: &Vec<Option<Vec<[f32; 3]>>>| o.is_some_and(|k| k < laid.len() && laid[k].is_none());
        if gone(net.streets[i].from, &laid) {
            laid.push(None);
            continue;
        }
        if gone(net.streets[i].to, &laid) {
            net.streets[i].to = None;
        }
        let points = trimmed(net, i);
        if points.len() < 2 || length(&points) < 25.0 {
            laid.push(None);
            continue;
        }
        let family = net.streets[i].family.clone();
        // The road is as wide as it gets where it was drawn to; its ragged tips lie on the other road.
        let tail = gen::cap_fade(db, catalog, &family, r"dz\structures\roads\parts");
        let (starts, ends) = (net.streets[i].from.is_some(), net.streets[i].to.is_some());
        // The parts come in fixed lengths, so a street between two others starts a little
        // further under the first one until its far end meets the second.
        let shifts: Vec<f32> = if starts && ends { (0..9).map(|k| k as f32 * 0.4).collect() } else { vec![0.0] };
        let best = shifts.into_par_iter().filter_map(|shift| {
            let mut line = points.clone();
            if starts {
                let d = along(&line, 0.0).1;
                line[0] = [line[0][0] - d[0] * shift, line[0][1] - d[1] * shift];
            }
            let want = *line.last().unwrap();
            let dir = along(&line, f32::MAX).1;
            gen::reach_past_caps(&mut line, true, tail);
            let path: Vec<[f64; 2]> = line.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
            // A drawn bend too tight for the parts is drawn wider.
            let parts = [2.5, 5.0, 9.0].iter().find_map(|t| dayz_road_tool::roads::fit(&path, &family, catalog, &RoutingSettings { tolerance: *t, ..settings.clone() }, |_, _| true).ok())?;
            let end = *dayz_road_tool::roads::centerline(&parts, catalog).last()?;
            // How far the road that can be seen runs past where it should end.
            let past = (end[0] as f32 - want[0]) * dir[0] + (end[1] as f32 - want[1]) * dir[1] - tail as f32;
            let aside = ((end[0] as f32 - want[0]) * dir[1] - (end[1] as f32 - want[1]) * dir[0]).abs();
            let miss = if ends { past.max(-past * 4.0) + aside * 0.5 } else { 0.0 };
            Some((miss + shift * 0.05, parts))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, parts)) = best else {
            laid.push(None);
            continue;
        };
        let req = gen::RouteRequest { family: family.clone(), points: points.clone(), terrain_route: false, settings: settings.clone(), forbidden: Vec::new(), roads: Vec::new(), start: None, laid: parts };
        let road = gen::build_route(w, db, &req, catalog, job)?;
        net.streets[i].points = road.centerline.clone();
        let height = &w.height;
        let level_of = |o: Option<usize>, at: Point| {
            let k = o?;
            if net.streets[k].there { Some(height.sample(at[0], at[1])) } else { height_on(laid.get(k)?.as_ref()?, at) }
        };
        let (first, last) = (road.centerline[0], *road.centerline.last().unwrap());
        let ends = [level_of(net.streets[i].from, first), level_of(net.streets[i].to, last)];
        let profile = bed(&ground, &road.centerline, g.streets.max_grade, ends);
        laid.push(Some(profile.clone()));
        let kind = net.streets[i].level.min(2) as usize;
        names[kind] += 1;
        let name = format!("{} {}", ["Main street", "Street", "Lane"][kind], names[kind]);
        out.push(TownRoad { name, family, points, road, settings: settings.clone(), profile: if g.streets.grade { profile } else { Vec::new() }, width: net.streets[i].half * 2.0 });
    }
    // Streets that were not laid carry no houses.
    let mut left = 0;
    let moved: Vec<Option<usize>> = laid.iter().map(|l| l.as_ref().map(|_| { left += 1; left - 1 })).collect();
    let mut keep = laid.iter().map(Option::is_some);
    net.streets.retain(|_| keep.next().unwrap_or(false));
    for s in &mut net.streets {
        (s.from, s.to) = (s.from.and_then(|k| moved[k]), s.to.and_then(|k| moved[k]));
    }
    Ok(out)
}

/// The points of street `i` from the edge of the road it starts from to the edge of the one it
/// ends at, as those were laid.
fn trimmed(net: &Net, i: usize) -> Vec<Point> {
    let s = &net.streets[i];
    let mut line = gen::simplify_line(&s.points, 1.2);
    for end in 0..2 {
        let Some(other) = (if end == 0 { s.from } else { s.to }).and_then(|k| net.streets.get(k)) else { continue };
        if end == 1 {
            line.reverse();
        }
        let n = line.len();
        let (_, t, at) = nearest(&other.points, line[0]);
        let cross = along(&other.points, t).1;
        // Points too near the junction would force a bend right at it.
        let mut k = 1;
        while k + 1 < n && (line[k][0] - at[0]).hypot(line[k][1] - at[1]) < 22.0 {
            k += 1;
        }
        line.drain(1..k);
        let (dx, dz) = (line[1][0] - at[0], line[1][1] - at[1]);
        let l = dx.hypot(dz).max(1e-3);
        let sin = ((dx * cross[1] - dz * cross[0]) / l).abs().max(0.5);
        // Where the two meet at a slant, one side of the street reaches the other road later
        // than its middle. The full width of the street runs on until that side is over the edge
        // too, and a little further, so no grass shows between them.
        let slant = s.half * ((1.0 - sin * sin).sqrt() / sin).min(1.0);
        let off = (other.half / sin - slant - 0.6).clamp(0.0, l - 5.0);
        line[0] = [at[0] + dx / l * off, at[1] + dz / l * off];
        if end == 1 {
            line.reverse();
        }
    }
    line
}
