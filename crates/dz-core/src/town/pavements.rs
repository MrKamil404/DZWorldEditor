//! Pavements along the streets of a place.
//!
//! The game lays them from pieces 4 m long whose kerb is on their -z side. A piece is flat on
//! top for its 4 m and slopes into the ground for one more metre at each end and at its back, so
//! a row that stops needs nothing to end it. Where two streets with pavements meet, a corner
//! piece joins the two rows; measured on the game's maps the rows start 2.45 m from the point
//! where their kerbs would cross.
use super::plots::{Builder, Model};
use super::streets::{along, nearest};
use super::data;
use crate::footprint::{Footprint, Point};
use crate::objects::Obj;

/// From the crossing of two kerbs to the first straight piece of each.
const CORNER: f32 = 2.45;
/// How far the kerb stands inside the edge of the road, whose texture fades out there.
pub(super) const OVER: f32 = 0.15;

/// Continuous parking strip running along a street between the road edge and the stepped sidewalk.
#[derive(Clone, Copy, Debug)]
pub(super) struct StreetParking {
    /// Stall angle relative to the road: 0° (parallel), 45° (angled), or 90° (perpendicular).
    pub angle_deg: f32,
    /// Depth of the parking strip from the road edge to the sidewalk kerb, in metres.
    pub depth: f32,
}

/// The pavement on both sides of a street.
#[derive(Clone)]
pub(super) struct Walk {
    /// Where along the street it starts and ends.
    pub from: f32,
    pub to: f32,
    /// From the edge of the road to its back.
    pub width: f32,
    /// How much further out than at the edge of the road the kerb is, below 0 on the road.
    pub gap: f32,
    /// From the middle of the road to its kerb.
    pub line: f32,
    /// Optional continuous roadside parking strip between the carriageway and this pavement.
    pub parking: Option<StreetParking>,
    row: Row,
}

/// The pieces a pavement is laid from.
#[derive(Clone)]
pub(super) struct Row {
    piece: Model,
    corner: Option<Model>,
    /// From the origin of a piece to its kerb, from there to its back, and how long it is.
    kerb: f32,
    back: f32,
    pitch: f32,
}

/// The name of the corner piece that goes with a straight one.
fn corner_name(model: &str) -> String {
    let base = model.strip_suffix(".p3d").unwrap_or(model);
    let base = base.rsplit_once('_').filter(|(_, l)| l.strip_suffix('m').is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))).map_or(base, |(b, _)| b);
    format!("{base}_corner.p3d")
}

impl Row {
    /// From the kerb to the back.
    pub fn back(&self) -> f32 {
        self.back
    }
}

/// Where a street's pavement stops at another street.
struct End {
    t: f32,
    corner: Option<Turn>,
}

/// The corner two rows of a pavement meet at.
struct Turn {
    /// Where the kerbs cross.
    at: Point,
    /// The way the other pavement leaves from there.
    along: Point,
    piece: Model,
}

/// Another street as seen from the kerb of one.
pub(super) struct Other {
    pub street: usize,
    pub line: Vec<Point>,
    /// How much longer the line is at its start than the street.
    pub before: f32,
    /// Where along the street it begins or ends, and on which side of it.
    pub joins: Vec<(f32, f32)>,
}

impl Builder<'_> {
    /// The pieces that go with one piece of a pavement.
    pub fn pavement_row(&mut self, name: &str) -> Option<Row> {
        let piece = self.model(name)?;
        let ([x0, _, z0], [x1, _, z1]) = (piece.info.min, piece.info.max);
        // The game's own pieces slope into the ground past their ends and their back.
        let own = data::stem(name).starts_with("sidewalk");
        let (kerb, back, pitch) = if own { (-z0 - 0.06, z1 - 1.05, x1 - x0 - 2.0) } else { (-z0, z1, x1 - x0) };
        let corner = self.model(&corner_name(&name.to_ascii_lowercase()));
        Some(Row { piece, corner, kerb, back: kerb + back, pitch: pitch.round().max(1.0) })
    }

    /// Decides which streets get pavements, before anything is built beside them.
    pub fn plan_pavements(&mut self) {
        use super::TownPavement;
        let want = self.g.street_side.clone();
        self.walks = vec![None; self.net.streets.len()];
        if !want.pavements.contains(&true) {
            return;
        }
        // Only places with city houses have broad pavements.
        let city = self.g.zones[0].terraces > 0.0 || self.g.zones[0].flats > 0.0;
        let mut guaranteed_parking = false;
        for i in 0..self.net.streets.len() {
            let road = self.road_kind(i);
            let kind = want.road_pavements[road];
            if kind == TownPavement::None {
                continue;
            }
            let long = self.lengths[i];
            let n = (long / 3.0).ceil().max(1.0) as usize;
            let on: Vec<(f32, usize)> = (0..=n).map(|k| k as f32 * long / n as f32).filter_map(|t| {
                let p = along(&self.net.streets[i].points, t).0;
                let zone = self.zone_at(p);
                (self.area.contains(p) && want.pavements[zone]).then_some((t, zone))
            }).collect();
            let (Some(first), Some(last)) = (on.first(), on.last()) else { continue };
            if last.0 - first.0 < 16.0 {
                continue;
            }
            let wide = match kind {
                TownPavement::Wide => true,
                TownPavement::Narrow => false,
                _ => city && on.iter().filter(|o| o.1 == 0).count() * 5 >= on.len() * 2,
            };
            let names = if wide { [&want.pavement, &want.pavement_narrow] } else { [&want.pavement_narrow, &want.pavement] };
            let Some(row) = names.into_iter().filter(|n| !n.trim().is_empty()).find_map(|n| self.pavement_row(n)) else { continue };
            let half = self.net.streets[i].half;
            let [least, most] = super::KERB_FROM_MIDDLE;
            // Continuous roadside parking strip in town centres (0° / 45° / 90°), stepping the
            // whole sidewalk cleanly behind the strip so corners and junctions stay seamless.
            // Keep main through-roads (`road == 0`) clear unless parking share is very high (>75%)
            // so petrol stations and big-shop car parks stay directly on the main kerb.
            let parking_street = road == 1 || (road == 0 && want.street_parking > 0.75);
            let parking = if parking_street
                && want.pavement_from_middle[road] <= 0.0
                && want.street_parking > 0.01
                && last.0 - first.0 >= 28.0
                && on.iter().filter(|o| o.1 == 0).count() * 2 >= on.len()
            {
                let h = self.g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ ((i as u64).wrapping_mul(0xbf58476d1ce4e5b9));
                let roll = ((h >> 16) as u32 % 10000) as f32 / 10000.0;
                let force_one = !guaranteed_parking && want.street_parking >= 0.3;
                if force_one || roll < want.street_parking.clamp(0.0, 1.0) {
                    guaranteed_parking = true;
                    let w0 = want.street_parking_angles[0].max(0.0);
                    let w1 = want.street_parking_angles[1].max(0.0);
                    let w2 = want.street_parking_angles[2].max(0.0);
                    let sum = w0 + w1 + w2;
                    let pick = if sum > 1e-4 { (((h >> 32) as u32 % 10000) as f32 / 10000.0) * sum } else { 0.0 };
                    let (angle_deg, depth) = if pick < w0 {
                        (0.0, 2.6)
                    } else if pick < w0 + w1 {
                        (45.0, 4.0)
                    } else {
                        (90.0, 4.8)
                    };
                    Some(StreetParking { angle_deg, depth })
                } else {
                    None
                }
            } else {
                None
            };
            let line = match want.pavement_from_middle[road] {
                d if d > 0.0 => d.clamp(least, most),
                _ => (half - OVER + parking.map_or(0.0, |p| p.depth)).clamp(least, most),
            };
            // Nothing is built on the road, even where the whole pavement lies on it.
            self.walks[i] = Some(Walk { from: first.0, to: last.0, width: (line + row.back - half).max(0.0), gap: line + OVER - half, line, parking, row });
        }
    }

    /// The pavement of a street `t` metres along it.
    pub fn walk(&self, street: usize, t: f32) -> Option<&Walk> {
        self.walks.get(street)?.as_ref().filter(|w| t > w.from - 1.5 && t < w.to + 1.5)
    }

    /// Metres from the middle of the road to its edge, or to the back of its pavement.
    pub fn edge(&self, street: usize, t: f32) -> f32 {
        self.net.streets[street].half + self.walk(street, t).map_or(0.0, |w| w.width)
    }

    /// Whether a footprint keeps `room` metres from every pavement.
    pub fn off_walks(&self, f: &Footprint, room: f32) -> bool {
        self.off_walks_of(f, room, |_| true)
    }

    /// The same for the pavements of some of the streets.
    pub fn off_walks_of(&self, f: &Footprint, room: f32, which: impl Fn(usize) -> bool) -> bool {
        let r = f.reach();
        self.walks.iter().enumerate().filter(|(i, _)| which(*i)).all(|(i, w)| {
            let Some(w) = w else { return true };
            let near = self.net.streets[i].half + w.width + room;
            let mut run = 0.0;
            self.net.streets[i].points.windows(2).all(|l| {
                let from = run;
                run += (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1]);
                run < w.from || from > w.to || crate::footprint::to_segment(f.centre, l[0], l[1]).0 > near + r || f.distance_to(l[0], l[1]) >= near
            })
        })
    }

    /// Whether a point lies on a pavement.
    pub fn on_walk(&self, p: Point) -> bool {
        self.walks.iter().enumerate().any(|(i, w)| w.as_ref().is_some_and(|w| {
            let (d, t, _) = nearest(&self.net.streets[i].points, p);
            d < self.net.streets[i].half + w.width && d > w.line && t > w.from && t < w.to
        }))
    }

    pub fn lay_pavements(&mut self) {
        let mut out: Vec<(Obj, Footprint)> = Vec::new();
        let mut corners: Vec<Point> = Vec::new();
        for i in 0..self.walks.len() {
            let Some(walk) = self.walks[i].clone() else { continue };
            let others = self.others(i);
            for side in [1.0f32, -1.0] {
                for [a, b] in self.open_entries(i, side, self.kerbs(i, side, &walk, &others)) {
                    let (from, to) = (a.t + if a.corner.is_some() { CORNER } else { 0.0 }, b.t - if b.corner.is_some() { CORNER } else { 0.0 });
                    // Between two corners even the smallest gap is closed.
                    if to - from > if a.corner.is_some() && b.corner.is_some() { 0.1 } else { walk.row.pitch * 0.4 } {
                        // Measured along the kerb, which is longer than the street outside a bend.
                        let n = ((to - from) / 0.5).ceil().max(1.0) as usize;
                        let line: Vec<Point> = (0..=n).map(|k| self.kerb_point(i, side, from + (to - from) * k as f32 / n as f32, walk.line)).collect();
                        lay_row(&walk.row, &line, side, &mut out);
                    }
                    for (end, sign) in [(&a, 1.0f32), (&b, -1.0)] {
                        let Some(turn) = &end.corner else { continue };
                        // The other street comes to the same corner.
                        if corners.iter().any(|c| (c[0] - turn.at[0]).hypot(c[1] - turn.at[1]) < 1.5) {
                            continue;
                        }
                        corners.push(turn.at);
                        let d = along(&self.net.streets[i].points, end.t).1;
                        out.push(corner_piece(&turn.piece, turn.at, [d[0] * sign, d[1] * sign], turn.along));
                    }
                }
            }
        }
        // Houses keep off pavements, but what was on the map before may stand there.
        let fixed = self.site.fixed;
        out.retain(|(_, f)| f.corners().iter().all(|c| self.site.dry(self.w, *c)) && !self.site.solids.hit_first(&f.grown(-1.2), fixed));
        for (o, f) in out {
            self.out.objects.push(o);
            self.paved.push(f);
        }
    }

    /// Leaves out the ways into car parks.
    fn open_entries(&self, i: usize, side: f32, kerbs: Vec<[End; 2]>) -> Vec<[End; 2]> {
        let entries = self.entries(i, side);
        let mut out = Vec::new();
        for [mut a, b] in kerbs {
            for e in &entries {
                if e[1] <= a.t || e[0] >= b.t {
                    continue;
                }
                // The pieces slope down past their ends.
                if e[0] - 1.0 > a.t {
                    out.push([std::mem::replace(&mut a, End { t: 0.0, corner: None }), End { t: e[0] - 1.0, corner: None }]);
                }
                a = End { t: e[1] + 1.0, corner: None };
            }
            if b.t > a.t {
                out.push([a, b]);
            }
        }
        out
    }

    /// The other streets as they cut the kerbs of street `i`. One that begins at `i` starts near
    /// the edge of it, and at a slant only one of its sides reaches that far, so its line is led
    /// on. It never cuts the kerb on the far side of `i`.
    pub fn others(&self, i: usize) -> Vec<Other> {
        const ON: f32 = 9.0;
        let me = &self.net.streets[i];
        // Streets in other parts of the place do not matter.
        const NEAR: f32 = 40.0;
        let bounds = |o: &[Point]| o.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let mine = bounds(&me.points);
        let near = |o: [f32; 4]| o[0] < mine[2] + NEAR && o[2] > mine[0] - NEAR && o[1] < mine[3] + NEAR && o[3] > mine[1] - NEAR;
        self.net.streets.iter().enumerate().filter(|(k, s)| *k != i && near(bounds(&s.points))).map(|(k, s)| {
            let mut o = Other { street: k, line: s.points.clone(), before: 0.0, joins: Vec::new() };
            for end in 0..2 {
                if end == 1 {
                    o.line.reverse();
                }
                let (p, inwards) = (o.line[0], along(&o.line, 6.0).0);
                let (d, t, _) = nearest(&me.points, p);
                let l = (inwards[0] - p[0]).hypot(inwards[1] - p[1]).max(0.01);
                let a = [(inwards[0] - p[0]) / l, (inwards[1] - p[1]) / l];
                let dir = along(&me.points, t).1;
                let across = a[0] * dir[1] - a[1] * dir[0];
                // One that runs on in the same direction cuts no kerb.
                if d < me.half + 1.5 && across.abs() > 0.5 {
                    o.line.insert(0, [p[0] - a[0] * ON, p[1] - a[1] * ON]);
                    o.joins.push((t, across.signum()));
                    if end == 0 {
                        o.before = ON;
                    }
                }
                if end == 1 {
                    o.line.reverse();
                }
            }
            o
        }).collect()
    }

    /// The street a point beside street `i` lies in, `t` metres along on `side`, and how far
    /// along that one: past its kerb, or its edge where it has no pavement.
    fn cut_by(&self, others: &[Other], side: f32, t: f32, p: Point) -> Option<(usize, f32)> {
        others.iter().find_map(|o| {
            if o.joins.iter().any(|(at, s)| (at - t).abs() < 16.0 && *s != side) {
                return None;
            }
            let (d, at, q) = nearest(&o.line, p);
            let along_it = (at - o.before).clamp(0.0, self.lengths[o.street]);
            let reach = self.walk(o.street, along_it).map_or(self.net.streets[o.street].half + 0.1, |w| w.line);
            if d >= reach {
                return None;
            }
            // A road stops square at its end.
            let long = super::streets::length(&o.line);
            let past = |end: f32, sign: f32| { let d = along(&o.line, end).1; ((p[0] - q[0]) * d[0] + (p[1] - q[1]) * d[1]) * sign > 0.05 };
            if at < 0.01 && past(0.0, -1.0) || at > long - 0.01 && past(long, 1.0) {
                return None;
            }
            Some((o.street, along_it))
        })
    }

    /// A point `d` metres beside street `i`, which runs straight on past its ends.
    fn kerb_point(&self, i: usize, side: f32, t: f32, d: f32) -> Point {
        let p = self.at(i, side, t, d).0;
        let past = t - t.clamp(0.0, self.lengths[i]);
        if past == 0.0 {
            return p;
        }
        let dir = along(&self.net.streets[i].points, t).1;
        [p[0] + dir[0] * past, p[1] + dir[1] * past]
    }

    /// The street that street `i` joins with its first or last point, where the kerb of that one
    /// stands on the road, and how far from there the two kerbs can meet.
    fn joined(&self, i: usize, end: usize) -> Option<(usize, f32)> {
        let points = &self.net.streets[i].points;
        let p = if end == 0 { points[0] } else { points[points.len() - 1] };
        self.net.streets.iter().enumerate().filter(|(k, _)| *k != i).filter_map(|(k, s)| {
            let (d, t, _) = nearest(&s.points, p);
            let theirs = self.walk(k, t).filter(|w| d < s.half && w.gap < -0.01)?;
            // At a slant it is further to there.
            Some((d, k, (d + theirs.line) * 2.0 + self.walks[i].as_ref()?.line))
        }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, k, reach)| (k, reach.min(self.lengths[i] * 0.4)))
    }

    /// The stretches of a street's kerb that no other street cuts through.
    fn kerbs(&self, i: usize, side: f32, walk: &Walk, others: &[Other]) -> Vec<[End; 2]> {
        const STEP: f32 = 0.5;
        let kerb = |t: f32| self.kerb_point(i, side, t, walk.line);
        let on = |t: f32| self.cut_by(others, side, t, kerb(t));
        // `open` is on the free side of the end, `shut` on the road that cuts the kerb.
        let end = |open: f32, shut: f32, other: (usize, f32)| -> End {
            let (mut open, mut shut, mut other) = (open, shut, other);
            for _ in 0..7 {
                let m = (open + shut) * 0.5;
                if let Some(o) = on(m) { (shut, other) = (m, o) } else { open = m }
            }
            let (other, t) = other;
            let sign = (open - shut).signum();
            let theirs = self.walk(other, t);
            // Without a corner the sloping end of the last piece still has to fit.
            let plain = End { t: open + sign * if theirs.is_some() { 1.0 } else { 1.3 }, corner: None };
            // Two pavements of different widths meet at the corner of the wide one.
            let row = theirs.filter(|w| w.row.back > walk.row.back + 0.1).map_or(&walk.row, |w| &w.row);
            let Some(piece) = row.corner.clone() else { return plain };
            // Along the other street, away from this one.
            let (_, away) = self.at(i, side, open, 0.0);
            let along_other = along(&self.net.streets[other].points, t).1;
            let v = if along_other[0] * away[0] + along_other[1] * away[1] >= 0.0 { along_other } else { [-along_other[0], -along_other[1]] };
            // The other street has to run on on this side.
            let ahead = if v == along_other { self.lengths[other] - t } else { t };
            let own = along(&self.net.streets[i].points, open).1;
            let cos = own[0] * v[0] + own[1] * v[1];
            if ahead < 5.0 || cos.abs() > 0.64 {
                return plain;
            }
            End { t: open, corner: Some(Turn { at: kerb(open), along: v, piece }) }
        };
        let (mut from, mut to) = (walk.from.max(0.0), walk.to.min(self.lengths[i]));
        // Each side of a street begins on the road it joins, between the kerbs of that one: past
        // the end of the street or, at a slant, a little way along it.
        let meets = |t: f32, end: usize| {
            let Some((k, reach)) = self.joined(i, end) else { return t };
            let on_it = |t: &f32| on(*t).is_some_and(|o| o.0 == k);
            (0..=(reach / 0.25) as usize).flat_map(|n| [t - n as f32 * 0.25, t + n as f32 * 0.25]).find(on_it).unwrap_or(t)
        };
        if from < 0.01 {
            from = meets(from, 0);
        }
        if to > self.lengths[i] - 0.01 {
            to = meets(to, 1);
        }
        let n = ((to - from) / STEP).ceil().max(1.0) as usize;
        let at = |k: usize| from + (to - from) * k as f32 / n as f32;
        let mut out = Vec::new();
        let mut open: Option<End> = None;
        let mut before = None;
        for k in 0..=n {
            let t = at(k);
            let now = on(t);
            match (now, open.is_some()) {
                (None, false) => open = Some(match before { Some(o) => end(t, at(k - 1), o), None => End { t: t + 1.0, corner: None } }),
                (Some(o), true) => out.push([open.take().unwrap(), end(at(k - 1), t, o)]),
                _ => {}
            }
            before = now;
        }
        if let Some(a) = open {
            out.push([a, End { t: to - 1.0, corner: None }]);
        }
        out
    }

    /// Lifts what stands on a pavement on to its top.
    pub fn lift_on_walks(&mut self) {
        const TOP: f32 = 0.16;
        let on: Vec<usize> = (0..self.out.objects.len()).filter(|k| { let o = &self.out.objects[*k]; self.on_walk([o.x, o.z]) }).collect();
        for k in on {
            let path = &self.w.objects.models[self.out.objects[k].model as usize].path;
            // Poles and posts reach into the ground; houses keep off pavements.
            if !path.contains("sidewalk") && !path.contains("tree_pavement") && !path.contains("wire") && !path.contains("\\plants") {
                self.out.objects[k].elevation += TOP;
            }
        }
    }
}

/// Lays pieces with their kerb on `line` and their back on its right (`side` 1) or left (-1).
/// What is left at the end is covered by a last piece that lies a little lower under the one
/// before it.
pub(super) fn lay_row(row: &Row, line: &[Point], side: f32, out: &mut Vec<(Obj, Footprint)>) {
    let long = super::streets::length(line);
    let count = (long / row.pitch + 0.02).floor() as usize;
    let mut starts: Vec<(f32, f32)> = (0..count).map(|k| (k as f32 * row.pitch, 0.0)).collect();
    if long - count as f32 * row.pitch > if count == 0 { 0.0 } else { 0.25 } {
        starts.push(((long - row.pitch).max((long - row.pitch) * 0.5), -0.012));
    }
    for (s, low) in starts {
        let (p, q) = (along(line, s.max(0.0)).0, along(line, (s + row.pitch).min(long)).0);
        let mid = [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
        let l = (q[0] - p[0]).hypot(q[1] - p[1]).max(0.01);
        let d = [(q[0] - p[0]) / l, (q[1] - p[1]) / l];
        let away = [d[1] * side, -d[0] * side];
        let yaw = away[0].atan2(away[1]).to_degrees().rem_euclid(360.0);
        let o = Obj { x: mid[0] + away[0] * row.kerb, z: mid[1] + away[1] * row.kerb, elevation: low, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: row.piece.index, flags: 0 };
        out.push((o, Footprint::of(&o, &row.piece.info)));
    }
}

/// The corner where the kerbs of two rows cross at `at`; `u` and `v` lead from there along them.
fn corner_piece(m: &Model, at: Point, u: Point, v: Point) -> (Obj, Footprint) {
    // Its kerbs are on -z and +x: one row leaves it along -x, the other along +z.
    let right = |d: Point| [d[1], -d[0]];
    let dot = |a: Point, b: Point| a[0] * b[0] + a[1] * b[1];
    let (a, b) = if dot(right(v), u) < 0.0 { (u, v) } else { (v, u) };
    // Turned evenly between the two when they do not meet at a right angle.
    let z = { let l = right([-a[0], -a[1]]); let l = [-l[0], -l[1]]; [b[0] + l[0], b[1] + l[1]] };
    let yaw = z[0].atan2(z[1]);
    let (s, c) = yaw.sin_cos();
    let (x, z) = (m.info.max[0] - 0.15, m.info.min[2] + 0.08);
    let o = Obj { x: at[0] - (x * c + z * s), z: at[1] - (z * c - x * s), elevation: 0.0, yaw: yaw.to_degrees().rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
    (o, Footprint::of(&o, &m.info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corner_pieces_go_by_the_name_of_the_straight_ones() {
        assert_eq!(corner_name(r"a\sidewalk3_wide_4m.p3d"), r"a\sidewalk3_wide_corner.p3d");
        assert_eq!(corner_name(r"a\sidewalk5_narrow.p3d"), r"a\sidewalk5_narrow_corner.p3d");
    }

    #[test]
    fn the_kerbs_of_a_corner_run_on_from_both_rows() {
        let info = crate::model_info::ModelInfo { known: true, min: [-1.51, -0.3, -2.01], max: [1.78, 0.16, 1.36], ..Default::default() };
        let m = Model { index: 0, info, fronts: [1.0; 4] };
        for turn in [0.0f32, 40.0, 130.0, 250.0] {
            let (s, c) = turn.to_radians().sin_cos();
            let (u, v) = ([-c, s], [s, c]);
            for (u, v) in [(u, v), (v, u)] {
                let (o, f) = corner_piece(&m, [10.0, 20.0], u, v);
                assert!((o.yaw - turn).rem_euclid(360.0) < 0.01 || (o.yaw - turn).rem_euclid(360.0) > 359.99, "{turn}: {}", o.yaw);
                // The pavement lies between the two rows.
                let d = [f.centre[0] - 10.0, f.centre[1] - 20.0];
                assert!(d[0] * u[0] + d[1] * u[1] > 1.0 && d[0] * v[0] + d[1] * v[1] > 1.0);
            }
        }
    }
}
