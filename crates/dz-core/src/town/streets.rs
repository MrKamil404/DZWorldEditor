//! The streets of a place: where they run, and laying them from the game's road parts.
//!
//! The main street comes first: the roads already there, or a new one through the middle that
//! climbs as little as it can. Side streets start from it and grow step by step; each looks for
//! an even way, keeps its distance from the others, and joins one that it meets squarely enough.
use super::bridges::{self, Deck, Span, Way};
use super::plots::Site;
use super::{Area, TownGen, TownLayout, TownRoad, TownSpan};
use crate::footprint::{to_segment, Point};
use crate::gen;
use crate::model_info::ModelDb;
use crate::world::World;
use crate::Job;
use anyhow::{bail, Result};
use dayz_road_tool::document::{Bridge, RoutingSettings};
use dayz_road_tool::roads::{CatalogPart, PlacedPart};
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
    /// The bridges between them.
    pub decks: Vec<Deck>,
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

pub(super) fn bearing(d: Point) -> f32 {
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
pub(super) fn family<'a>(catalog: &'a [CatalogPart], name: &str) -> Option<&'a str> {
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

pub(super) struct Grower<'a> {
    pub w: &'a World,
    pub area: &'a Area,
    pub g: &'a TownGen,
    pub site: &'a Site,
    pub streets: Vec<Street>,
    pub decks: Vec<Deck>,
    /// The bridges of roads that were there before.
    pub old_bridges: Vec<Span>,
    /// How main streets, side streets and lanes get over water.
    pub ways: [Option<Way>; 3],
    /// Metres two streets keep apart unless they meet.
    pub apart: f32,
}

/// Where a street that is being grown ended.
pub(super) struct Grown {
    pub points: Vec<Point>,
    /// The bridges on its way; their ends are among its points.
    pub spans: Vec<Span>,
    pub joined: Option<usize>,
}

impl Grower<'_> {
    fn climb(&self, a: Point, b: Point) -> f32 {
        (self.w.height.sample(b[0], b[1]) - self.w.height.sample(a[0], a[1])).abs() / (b[0] - a[0]).hypot(b[1] - a[1]).max(0.1) * 100.0
    }

    /// The street nearest to a point, leaving out those of `skip`.
    pub fn near(&self, p: Point, skip: &[usize]) -> Option<(usize, f32, f32, Point)> {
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
        !ends && !self.by_bridge(i, t) && self.meetings(i).iter().all(|(_, j, _)| (j - t).abs() > 22.0)
    }

    /// The streets that meet street `i`: which, how far along it, and on which side of it (1 on
    /// the right, -1 on the left).
    pub fn meetings(&self, i: usize) -> Vec<(usize, f32, f32)> {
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
    /// With `way`, the kind of road it is, it goes over water where that kind has bridges.
    #[allow(clippy::too_many_arguments)]
    pub fn grow(&self, from: Point, aim: f32, mut reach: f32, winding: f32, skip: &[usize], goal: Option<Point>, way: Option<usize>, rng: &mut StdRng) -> Grown {
        let phase: f32 = rng.gen_range(0.0..std::f32::consts::TAU);
        let wave: f32 = rng.gen_range(110.0..220.0);
        let max = self.g.streets.max_grade.max(1.0);
        let (mut points, mut p, mut a, mut run) = (vec![from], from, aim, 0.0f32);
        let mut spans: Vec<Span> = Vec::new();
        // The first of the points that may still be left out again.
        let mut fixed = 0;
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
            let Some((_, b, q)) = next else {
                let Some((k, span)) = way.and_then(|w| self.over_water(&points, a, w, &spans, fixed)) else { break };
                points.truncate(k + 1);
                (p, a) = Self::ashore(&span);
                points.extend([span.from, span.to, p]);
                spans.push(span);
                fixed = points.len() - 1;
                run = length(&points);
                // Not a bridge for two houses.
                reach = reach.max(run + 70.0);
                continue;
            };
            // The streets it starts from count again once it is away from them.
            let skip = if run < self.apart * 1.5 { skip } else { &[] };
            if let Some((i, d, t, at)) = self.near(q, skip) {
                let to = [at[0] - p[0], at[1] - p[1]];
                let far = to[0].hypot(to[1]);
                if d < self.apart * 0.9 && far > 0.5 && turn(bearing(to), b) < 60f32.to_radians() && run + far > 30.0 && self.can_join(i, t, bearing(to)) && self.way_open(p, at) {
                    // A short last leg would bend too sharply for the road parts.
                    if far < 15.0 && points.len() > 2 && points.len() - 1 > fixed {
                        points.pop();
                    }
                    points.push(at);
                    return Grown { points, spans, joined: Some(i) };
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
        Grown { points, spans, joined: None }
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
                if t < 25.0 || t > main.length() - 25.0 || self.by_bridge(0, t) || self.meetings(0).iter().any(|(_, j, _)| (j - t).abs() < 30.0) {
                    continue;
                }
                let (at, d) = along(&main.points, t);
                let aim = bearing(d) + std::f32::consts::FRAC_PI_2 * side + rng.gen_range(-0.5..0.5) * self.free();
                let grown = self.grow(at, aim, self.area.radius * 1.2, s.curves * 0.8, &[0], None, Some(0), rng);
                if length(&grown.points) < self.area.radius * 0.45 {
                    continue;
                }
                self.add(grown, 0, &s.main_road, Some(0), 0);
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
                    // Keep the centre and inner ring free of short dead-end alleys so blocks stay connected.
                    if rng.gen::<f32>() > s.dead_ends * self.free() * [0.0, 0.25, 0.75][zone] || !self.area.contains(at) || self.by_bridge(i, here) || self.meetings(i).iter().any(|(_, j, _)| (j - here).abs() < 26.0) {
                        continue;
                    }
                    let aim = bearing(d) + std::f32::consts::FRAC_PI_2 * side + rng.gen_range(-0.25..0.25);
                    let mut points = self.grow(at, aim, rng.gen_range(50.0..120.0), s.curves, &[i], None, None, rng);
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
            if !self.area.contains(at) || self.by_bridge(i, t) || met.iter().any(|(_, j, other)| (j - t).abs() < 24.0 && !((j - t).abs() < 3.0 && *other != side)) {
                continue;
            }
            let skip: Vec<usize> = met.iter().filter(|(_, j, _)| (j - t).abs() < 3.0).map(|(k, _, _)| *k).chain([i]).collect();
            let square = std::f32::consts::FRAC_PI_2 * side;
            // Most streets still leave the other one nearly square, so corner houses fit there.
            let slant = if grid { let u = rng.gen_range(-1.0f32..1.0); rng.gen_range(-0.03..0.03) + u * u.abs() * 0.55 * free } else { rng.gen_range(-0.28..0.28) * s.curves.clamp(0.0, 1.0) };
            let aim = bearing(d) + square + slant;
            let reach = s.length * if grid { 1.0 - free * rng.gen_range(0.0..0.8) } else if level == 0 { rng.gen_range(0.45..1.0) } else { rng.gen_range(0.3..0.7) };
            // Away from the main street more of them are lanes.
            let lane = lane_roll < if level > 0 && !grid { 1.0 - (1.0 - s.lanes).powi(2) } else { s.lanes };
            let mut grown = self.grow(at, aim, reach, s.curves * if grid { 0.25 + free * 0.75 } else { 1.0 }, &skip, None, Some(if lane { 2 } else { 1 }), rng);
            if grown.joined.is_none() && grown.points.len() > 3 {
                self.lead_on(&mut grown, i);
            }
            let long = length(&grown.points);
            let least = if s.layout == TownLayout::Linear { 40.0 } else { 45.0 };
            if long < least {
                continue;
            }
            let (level, family) = if lane { (2, &s.lane_road) } else { ((level + 1).min(if grid { 5 } else { 1 }), &s.side_road) };
            made.extend(self.add(grown, level, family, Some(i), if lane { 2 } else { 1 }));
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
            // One that goes on over a bridge ends at that. Keep dead ends rare in the centre and
            // inner ring so town streets form connected blocks rather than stubby cul-de-sacs.
            let end_pt = *s.points.last().unwrap_or(&self.area.centre);
            let zone = self.g.zone(self.area.out(end_pt));
            let keep_share = share * [0.08, 0.30, 1.0][zone];
            if s.there || s.level == 0 || s.to.is_some() || self.decks.iter().any(|d| d.a == i && !gone[d.b]) || rng.gen::<f32>() < keep_share {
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
        renumber(&mut self.decks, &moved);
    }

    /// Leads a street that ended in the open on to another one near its end.
    fn lead_on(&self, grown: &mut Grown, from: usize) {
        let n = grown.points.len();
        let (p, before) = (grown.points[n - 1], grown.points[n - 2]);
        let dir = bearing([p[0] - before[0], p[1] - before[1]]);
        let found = self.streets.iter().enumerate().filter(|(i, _)| *i != from).filter_map(|(i, s)| {
            let (d, t, at) = nearest(&s.points, p);
            let to = bearing([at[0] - p[0], at[1] - p[1]]);
            (d > 12.0 && d < self.g.streets.block * 1.2 && turn(to, dir) < 65f32.to_radians() && self.can_join(i, t, to) && self.way_open(p, at)).then_some((d, i, at))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, i, at)) = found {
            grown.points.push(at);
            grown.joined = Some(i);
        }
    }
}

/// Gives bridges the new numbers of their streets; those of a street that is gone go too.
fn renumber(decks: &mut Vec<Deck>, moved: &[Option<usize>]) {
    decks.retain_mut(|d| match (moved[d.a], moved[d.b]) {
        (Some(a), Some(b)) => { (d.a, d.b) = (a, b); true }
        _ => false,
    });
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
    // Between two stretches on the ground a road runs over a bridge or through a tunnel.
    let old_bridges = roads.iter().flat_map(|r| r.on_ground.windows(2)).filter_map(|l| Some(Span { from: *l[0].last()?, to: *l[1].first()?, water: 0.0 })).collect();
    let mut grower = Grower { w, area, g, site, streets: Vec::new(), decks: Vec::new(), old_bridges, ways: Way::all(g, catalog), apart: (deep * 1.55).clamp(34.0, 90.0) };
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
        let one = grower.grow(area.centre, heading, reach, winding, &[], None, Some(0), rng);
        let bend = if s.heading.is_none() { rng.gen_range(-0.3..0.3) * grower.free() * s.curves.clamp(0.0, 1.0) } else { 0.0 };
        let mut other = grower.grow(area.centre, heading + std::f32::consts::PI + bend, reach, winding, &[], None, Some(0), rng);
        let mut spans = one.spans;
        // Neither way knew of the bridges of the other.
        if spans.len() + other.spans.len() > s.bridges.most as usize {
            if let Some(b) = other.spans.first().copied() {
                let at = other.points.iter().position(|p| *p == b.from).unwrap_or(0);
                other.points.truncate(at + 1);
                other.spans.clear();
            }
        }
        spans.extend(other.spans);
        let mut points: Vec<Point> = one.points.into_iter().rev().chain(other.points.into_iter().skip(1)).collect();
        if length(&points) < 60.0 {
            bail!("There is no even, dry ground for a street here");
        }
        let mut joined = None;
        if s.link > 0.0 {
            joined = link(&grower, &mut points, &roads, rng);
        }
        // The street found below comes right after its parts.
        let to = joined.as_ref().map(|_| usize::MAX);
        grower.add(Grown { points, spans, joined: to }, 0, &s.main_road, None, 0);
        let road = grower.streets.len();
        for s in grower.streets.iter_mut().filter(|s| s.to.is_some()) {
            s.to = Some(road);
        }
        if let Some(line) = joined {
            // Only its place matters: no houses are put along it outside the area.
            let family = roads.iter().find(|r| r.line == line).map(|r| r.family.clone()).unwrap_or_default();
            grower.streets.push(Street { points: line, level: 0, family, half: 0.0, there: true, from: None, to: None });
        }
        grower.lead_out(rng);
    }
    grower.cross_over(rng);
    let mut queue: std::collections::VecDeque<usize> = (0..grower.streets.len()).collect();
    loop {
        while let Some(i) = queue.pop_front() {
            if grower.streets.len() > 400 {
                break;
            }
            queue.extend(grower.branch(i, rng));
        }
        // From the new streets there may be a way to land the first ones could not reach.
        queue = grower.cross_over(rng).into();
        if queue.is_empty() {
            break;
        }
    }
    grower.close_ends(rng);
    grower.alleys(rng);
    let (mut streets, decks) = (grower.streets, grower.decks);
    for s in &mut streets {
        if let (false, Some(f)) = (s.there, family(catalog, &s.family)) {
            s.family = f.to_string();
        }
        s.half = half_width(catalog, &s.family);
    }
    Ok(Net { streets, decks })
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
            grower.grow(line[n - 1], dir, grower.g.streets.link * 1.8, 0.0, &[], Some(gate), None, rng).points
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
/// meets. It comes level to an end that is a bridge, or the ground between two points of the
/// terrain would rise over the deck.
fn bed(ground: &crate::terrain::Heightmap, line: &[Point], max_grade: f32, ends: [Option<f32>; 2], bridge: [bool; 2]) -> Vec<[f32; 3]> {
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
    for (end, want) in ends.into_iter().enumerate() {
        let Some(want) = want else { continue };
        let ease = (total * 0.45).min(if bridge[end] { 60.0 } else { 40.0 });
        let off = want - h[if end == 0 { 0 } else { n }];
        for (k, v) in h.iter_mut().enumerate() {
            let d = if end == 0 { k as f32 * spacing } else { (n - k) as f32 * spacing };
            let t = (1.0 - (d - 5.0).max(0.0) / ease.max(1.0)).clamp(0.0, 1.0);
            *v += off * t * t * (3.0 - 2.0 * t);
        }
    }
    let level = ((ground.cell * 1.5 / spacing).ceil() as usize).clamp(1, n / 2);
    for (end, want) in ends.into_iter().enumerate().filter(|(e, _)| bridge[*e]) {
        let Some(want) = want else { continue };
        let at = |k: usize| if end == 0 { k } else { n - k };
        (0..=level).for_each(|k| h[at(k)] = want);
        for k in level + 1..n {
            let (now, before) = (h[at(k)], h[at(k - 1)]);
            h[at(k)] = now.clamp(before - rise, before + rise);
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

/// The streets of one line, from one end to the other, with the bridges between them.
struct Chain {
    streets: Vec<usize>,
    decks: Vec<usize>,
}

impl Net {
    /// The line street `i` is a part of.
    fn chain(&self, i: usize) -> Chain {
        let mut out = Chain { streets: vec![i], decks: Vec::new() };
        while let Some(k) = self.decks.iter().position(|d| d.b == out.streets[0]) {
            out.streets.insert(0, self.decks[k].a);
            out.decks.insert(0, k);
        }
        while let Some(k) = self.decks.iter().position(|d| d.a == *out.streets.last().unwrap()) {
            out.streets.push(self.decks[k].b);
            out.decks.push(k);
        }
        out
    }
}

/// A line of streets fitted with road parts: those of each street, and its bridges. `None` is a
/// generated one.
struct Fitted {
    parts: Vec<Vec<PlacedPart>>,
    bridges: Vec<(Span, Option<Bridge>)>,
    /// How far the end of it lies from where it should be.
    miss: f32,
}

/// Lays the drawn streets from road parts, in the order they branch off one another. A street
/// that no parts fit is left out with everything that starts from it. Gives the roads and the
/// generated bridges between them.
pub(super) fn lay(w: &mut World, db: &ModelDb, catalog: &[CatalogPart], net: &mut Net, g: &TownGen, job: &Job) -> Result<(Vec<TownRoad>, Vec<TownSpan>)> {
    use rayon::prelude::*;
    let settings = RoutingSettings { min_radius: 25.0, tolerance: 2.5, max_grade: g.streets.max_grade as f64, bridge_max: 0.0, ..Default::default() };
    let known: Vec<String> = { let mut f: Vec<String> = net.streets.iter().filter(|s| !s.there).map(|s| s.family.clone()).collect(); f.sort(); f.dedup(); f };
    for f in &known {
        if !catalog.iter().any(|c| c.family == *f) {
            bail!("There are no parts of the road type {f}");
        }
    }
    let ground = w.ground().into_owned();
    let ways = Way::all(g, catalog);
    let mut out: Vec<TownRoad> = Vec::new();
    let mut over: Vec<TownSpan> = Vec::new();
    let count = net.streets.len().max(1);
    // Where each street ended up; `None` for one that could not be laid.
    let mut laid: Vec<Option<Vec<[f32; 3]>>> = net.streets.iter().map(|s| s.there.then(|| s.points.iter().map(|p| [p[0], p[1], w.height.sample(p[0], p[1])]).collect())).collect();
    let mut done: Vec<bool> = net.streets.iter().map(|s| s.there).collect();
    let mut names = [0usize; 3];
    for i in 0..net.streets.len() {
        job.check()?;
        job.set_progress(i as f32 / count as f32);
        if done[i] {
            continue;
        }
        // The streets it starts from and joins come before it in the list.
        let mut chain = net.chain(i);
        for k in &chain.streets {
            done[*k] = true;
        }
        let gone = |o: Option<usize>, laid: &Vec<Option<Vec<[f32; 3]>>>| o.is_some_and(|k| laid[k].is_none());
        if gone(net.streets[chain.streets[0]].from, &laid) {
            continue;
        }
        for k in &chain.streets {
            if gone(net.streets[*k].to, &laid) {
                net.streets[*k].to = None;
            }
        }
        let family = net.streets[i].family.clone();
        // The road is as wide as it gets where it was drawn to; its ragged tips lie on the other road.
        let tail = gen::cap_fade(db, catalog, &family, r"dz\structures\roads\parts");
        let (points, best) = loop {
            let points: Vec<Vec<Point>> = chain.streets.iter().map(|k| trimmed(net, *k)).collect();
            let decks: Vec<(Span, &Way)> = chain.decks.iter().filter_map(|k| Some((net.decks[*k].span, ways[net.decks[*k].way].as_ref()?))).collect();
            let (starts, ends) = (net.streets[chain.streets[0]].from.is_some(), net.streets[*chain.streets.last().unwrap()].to.is_some());
            // The parts come in fixed lengths, so a street between two others starts a little
            // further under the first one until its far end meets the second. After a generated
            // bridge, which can be of any length, it is the far part alone that moves.
            let shifts: Vec<f32> = if starts && ends || ends && !decks.is_empty() { (0..9).map(|k| k as f32 * 0.4).collect() } else { vec![0.0] };
            let tried: Vec<Result<Fitted, usize>> = shifts.par_iter().map(|shift| fit(&points, &decks, &family, catalog, &settings, tail, *shift, starts, ends).map(|f| Fitted { miss: f.miss + shift * 0.05, ..f })).collect();
            let bad = tried.iter().find_map(|t| t.as_ref().err().copied());
            if let Some(best) = tried.into_iter().flatten().min_by(|a, b| a.miss.total_cmp(&b.miss)) {
                break (points, Some(best));
            }
            // The street itself is laid even where no parts fit beyond a bridge.
            let (bad, me) = (bad.unwrap_or(0), chain.streets.iter().position(|k| *k == i).unwrap());
            if bad > me {
                chain.streets.truncate(bad);
                chain.decks.truncate(bad - 1);
            } else if bad < me {
                chain.streets.drain(..=bad);
                chain.decks.drain(..=bad);
            } else {
                break (points, None);
            }
        };
        let Some(best) = best else { continue };
        let lines: Vec<Vec<Point>> = best.parts.iter().map(|p| dayz_road_tool::roads::centerline(p, catalog).iter().map(|q| [q[0] as f32, q[1] as f32]).collect()).collect();
        for (k, line) in chain.streets.iter().zip(&lines) {
            net.streets[*k].points = line.clone();
        }
        // How high the road lies at both ends of each bridge: over the water with room to spare,
        // over the banks it reaches across, and level. The ground levelled for the road reaches
        // a few metres under the deck, so it would rise through one that slopes.
        let heights: Vec<[Option<f32>; 2]> = best.bridges.iter().zip(&chain.decks).map(|((s, _), k)| {
            let clear = s.water + ways[net.decks[*k].way].as_ref().map_or(0.0, Way::clearance);
            if !g.streets.grade {
                return [None; 2];
            }
            let [a, b] = [s.from, s.to].map(|p| ground.sample(p[0], p[1]));
            let deck = ((a + b) * 0.5).max(clear);
            [Some(deck + bridges::ground_over(&ground, s, net.streets[i].half, deck).max(0.0)); 2]
        }).collect();
        let height = &w.height;
        let level_of = |o: Option<usize>, at: Point| {
            let k = o?;
            if net.streets[k].there { Some(height.sample(at[0], at[1])) } else { height_on(laid.get(k)?.as_ref()?, at) }
        };
        let last = chain.streets.len() - 1;
        let beds: Vec<Vec<[f32; 3]>> = chain.streets.iter().zip(&lines).enumerate().map(|(n, (k, line))| {
            let first = if n == 0 { level_of(net.streets[*k].from, line[0]) } else { heights[n - 1][1] };
            let end = if n == last { level_of(net.streets[*k].to, *line.last().unwrap()) } else { heights[n][0] };
            bed(&ground, line, g.streets.max_grade, [first, end], [n > 0, n < last])
        }).collect();
        for (k, bed) in chain.streets.iter().zip(&beds) {
            laid[*k] = Some(bed.clone());
        }
        for (k, (span, _)) in chain.decks.iter().zip(&best.bridges) {
            net.decks[*k].span = *span;
        }
        // The parts between two generated bridges are one road, over the bridges of the game.
        let mut roads = Vec::new();
        let mut from = 0;
        for upto in 0..=last {
            if upto < last && best.bridges[upto].1.is_some() {
                continue;
            }
            let mut parts = Vec::new();
            let mut decks = Vec::new();
            for n in from..=upto {
                parts.extend(best.parts[n].iter().cloned());
                if n < upto {
                    let (span, bridge) = &best.bridges[n];
                    let mean = (height.sample(span.from[0], span.from[1]) + height.sample(span.to[0], span.to[1])) * 0.5;
                    decks.push((Bridge { after: parts.len(), ..bridge.clone().unwrap() }, heights[n][0].unwrap_or(mean)));
                }
            }
            let drawn: Vec<Point> = points[from..=upto].concat();
            let mut settings = settings.clone();
            if let Some((_, h)) = decks.first() {
                // For when the road is changed by hand later.
                let span = best.bridges[from].0;
                let way = net.decks[chain.decks[from]].way;
                (settings.bridge_max, settings.bridge_model) = (g.streets.bridges.longest as f64, g.streets.bridges.roads[way].model.clone());
                settings.deck_raise = (*h - (height.sample(span.from[0], span.from[1]) + height.sample(span.to[0], span.to[1])) * 0.5) as f64;
            }
            let req = gen::RouteRequest { motorway: None, family: family.clone(), points: drawn.clone(), terrain_route: false, settings: settings.clone(), forbidden: Vec::new(), roads: Vec::new(), start: None, laid: parts, decks, ..Default::default() };
            let (profile, k) = (if g.streets.grade { beds[from..=upto].concat() } else { Vec::new() }, chain.streets[from]);
            roads.push((req, drawn, settings, profile, k));
            let generated = best.bridges.get(upto).and_then(|(span, _)| match &ways[net.decks[chain.decks[upto]].way] { Some(Way::Generated(style)) => Some((span, style)), _ => None });
            if let Some((span, style)) = generated {
                let bridge = crate::road_net::bridge::Bridge { walk: g.streets.bridges.walk.clamp(0.0, 5.0), ..crate::road_net::bridge::Bridge::new(style) };
                over.push(TownSpan { from: span.from, to: span.to, family: family.clone(), bridge });
            }
            from = upto + 1;
        }
        for (req, points, settings, profile, k) in roads {
            let mut road = gen::build_route(w, db, &req, catalog, job)?;
            // The heights along the road are those of the bridges already.
            road.decks.iter_mut().for_each(|d| d.free = !profile.is_empty());
            let kind = net.streets[k].level.min(2) as usize;
            names[kind] += 1;
            let name = format!("{} {}", ["Main street", "Street", "Lane"][kind], names[kind]);
            out.push(TownRoad { name, family: family.clone(), points, road, settings, profile, width: net.streets[k].half * 2.0, motorway: None });
        }
    }
    // Streets that were not laid carry no houses.
    let mut left = 0;
    let moved: Vec<Option<usize>> = laid.iter().map(|l| l.as_ref().map(|_| { left += 1; left - 1 })).collect();
    let mut keep = laid.iter().map(Option::is_some);
    net.streets.retain(|_| keep.next().unwrap_or(false));
    for s in &mut net.streets {
        (s.from, s.to) = (s.from.and_then(|k| moved[k]), s.to.and_then(|k| moved[k]));
    }
    renumber(&mut net.decks, &moved);
    Ok((out, over))
}

/// Fits road parts to a line of streets with bridges between them, or tells which street none
/// fit. `shift` moves its start under the road it starts from, or the end of the last bridge.
#[allow(clippy::too_many_arguments)]
fn fit(points: &[Vec<Point>], decks: &[(Span, &Way)], family: &str, catalog: &[CatalogPart], settings: &RoutingSettings, tail: f64, shift: f32, starts: bool, ends: bool) -> Result<Fitted, usize> {
    use dayz_road_tool::geometry::Port;
    let last = points.len() - 1;
    // Only a generated bridge can be made longer by any length.
    let far = matches!(decks.last(), Some((_, Way::Generated(_))));
    let mut out = Fitted { parts: Vec::new(), bridges: Vec::new(), miss: 0.0 };
    let mut start: Option<Port> = None;
    for (k, line) in points.iter().enumerate() {
        if line.len() < 2 || length(line) < 25.0 {
            return Err(k);
        }
        let mut line = line.clone();
        if k == 0 && starts && !far {
            let d = along(&line, 0.0).1;
            line[0] = [line[0][0] - d[0] * shift, line[0][1] - d[1] * shift];
        }
        let want = *line.last().unwrap();
        let dir = along(&line, f32::MAX).1;
        if k == last {
            gen::reach_past_caps(&mut line, k == 0, tail);
        } else if k == 0 {
            line.reverse();
            gen::reach_past_caps(&mut line, false, tail);
            line.reverse();
        }
        if let Some(p) = &start {
            line[0] = [p.p[0] as f32, p.p[1] as f32];
        }
        let path: Vec<[f64; 2]> = line.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        // A drawn bend too tight for the parts is drawn wider.
        let parts = [2.5, 5.0, 9.0].iter().find_map(|t| dayz_road_tool::roads::fit_stretch(start.clone(), &path, k == last, family, catalog, &RoutingSettings { tolerance: *t, ..settings.clone() }, |_, _| true).ok()).ok_or(k)?;
        let end = dayz_road_tool::roads::endpoint(&parts, catalog).map_err(|_| k)?.p;
        if k == last && ends {
            let end = *dayz_road_tool::roads::centerline(&parts, catalog).last().ok_or(k)?;
            // How far the road that can be seen runs past where it should end.
            let past = (end[0] as f32 - want[0]) * dir[0] + (end[1] as f32 - want[1]) * dir[1] - tail as f32;
            let aside = ((end[0] as f32 - want[0]) * dir[1] - (end[1] as f32 - want[1]) * dir[0]).abs();
            out.miss = past.max(-past * 4.0) + aside * 0.5;
        }
        out.parts.push(parts);
        let Some((span, way)) = decks.get(k) else { break };
        // The bridge goes on from where the parts really end.
        let d = [span.to[0] as f64 - end[0], span.to[1] as f64 - end[1]];
        let long = d[0].hypot(d[1]);
        if long < 4.0 {
            return Err(k + 1);
        }
        let u = [d[0] / long, d[1] / long];
        let (bridge, exit) = match way {
            Way::Game(kit) => {
                let count = ((span.to[0] - span.from[0]).hypot(span.to[1] - span.from[1]) as f64 / kit.length()).round().max(1.0) as usize;
                let (pieces, exit) = kit.lay(end, u[1].atan2(u[0]), count);
                (Some(Bridge { deck: kit.deck, after: 0, pieces }), exit)
            }
            Way::Generated(_) => {
                let more = if k + 1 == last { shift as f64 } else { 0.0 };
                (None, [span.to[0] as f64 + u[0] * more, span.to[1] as f64 + u[1] * more])
            }
        };
        out.bridges.push((Span { from: [end[0] as f32, end[1] as f32], to: [exit[0] as f32, exit[1] as f32], water: span.water }, bridge));
        start = Some(Port { p: exit, outward: u });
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
