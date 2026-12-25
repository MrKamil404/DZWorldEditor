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
const OVER: f32 = 0.15;

/// The pavement on both sides of a street.
#[derive(Clone)]
pub(super) struct Walk {
    /// Where along the street it starts and ends.
    pub from: f32,
    pub to: f32,
    /// From the edge of the road to its back.
    pub width: f32,
    /// Wide enough for trees and lamps.
    pub wide: bool,
    piece: Model,
    corner: Option<Model>,
    /// From the origin of a piece to its kerb, and how long it is.
    kerb: f32,
    pitch: f32,
}

/// The name of the corner piece that goes with a straight one.
fn corner_name(model: &str) -> String {
    let base = model.strip_suffix(".p3d").unwrap_or(model);
    let base = base.rsplit_once('_').filter(|(_, l)| l.strip_suffix('m').is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))).map_or(base, |(b, _)| b);
    format!("{base}_corner.p3d")
}

/// The kerb of a street's pavement where it stops at another street.
struct End {
    t: f32,
    /// Where the kerbs cross, and the direction of the other pavement away from there.
    corner: Option<(Point, Point)>,
}

impl Builder<'_> {
    /// Decides which streets get pavements, before anything is built beside them.
    pub fn plan_pavements(&mut self) {
        let want = self.g.street_side.clone();
        self.walks = vec![None; self.net.streets.len()];
        if !want.pavements.contains(&true) {
            return;
        }
        // Only places with city houses have broad pavements.
        let city = self.g.zones[0].terraces > 0.0 || self.g.zones[0].flats > 0.0;
        for i in 0..self.net.streets.len() {
            if self.road_kind(i) == 2 {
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
            let wide = city && on.iter().filter(|o| o.1 == 0).count() * 5 >= on.len() * 2;
            let names = if wide { [&want.pavement, &want.pavement_narrow] } else { [&want.pavement_narrow, &want.pavement] };
            let Some((name, piece)) = names.into_iter().filter(|n| !n.trim().is_empty()).find_map(|n| Some((n.clone(), self.model(n)?))) else { continue };
            let ([x0, _, z0], [x1, _, z1]) = (piece.info.min, piece.info.max);
            // The game's own pieces slope into the ground past their ends and their back.
            let own = data::stem(&name).starts_with("sidewalk");
            let (kerb, back, pitch) = if own { (-z0 - 0.06, z1 - 1.05, x1 - x0 - 2.0) } else { (-z0, z1, x1 - x0) };
            let corner = self.model(&corner_name(&name.to_ascii_lowercase()));
            self.walks[i] = Some(Walk { from: first.0, to: last.0, width: kerb + back - OVER, wide: kerb + back > 2.4, piece, corner, kerb, pitch: pitch.round().max(1.0) });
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
        let r = f.reach();
        self.walks.iter().enumerate().all(|(i, w)| {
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
            d < self.net.streets[i].half + w.width && d > self.net.streets[i].half - OVER && t > w.from && t < w.to
        }))
    }

    pub fn lay_pavements(&mut self) {
        let mut out: Vec<(Obj, Footprint)> = Vec::new();
        let mut corners: Vec<Point> = Vec::new();
        for i in 0..self.walks.len() {
            let Some(walk) = self.walks[i].clone() else { continue };
            for side in [1.0f32, -1.0] {
                for [a, b] in self.open_entries(i, side, self.kerbs(i, side, &walk)) {
                    self.row_of_pieces(i, side, &walk, a.t + if a.corner.is_some() { CORNER } else { 0.0 }, b.t - if b.corner.is_some() { CORNER } else { 0.0 }, &mut out);
                    for (end, sign) in [(&a, 1.0f32), (&b, -1.0)] {
                        let (Some((at, other)), Some(m)) = (end.corner, &walk.corner) else { continue };
                        if corners.iter().any(|c| (c[0] - at[0]).hypot(c[1] - at[1]) < 1.0) {
                            continue;
                        }
                        corners.push(at);
                        let d = along(&self.net.streets[i].points, end.t).1;
                        let own = [d[0] * sign, d[1] * sign];
                        out.push(corner_piece(m, at, own, other));
                    }
                }
            }
        }
        // Houses keep off pavements, but what was on the map before may stand there.
        let fixed = self.site.fixed;
        out.retain(|(_, f)| f.corners().iter().all(|c| self.site.dry(self.w, *c)) && !self.site.solids.hit_first(&f.grown(-1.2), fixed));
        self.out.objects.extend(out.into_iter().map(|(o, _)| o));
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

    /// The stretches of a street's kerb that no other street cuts through.
    fn kerbs(&self, i: usize, side: f32, walk: &Walk) -> Vec<[End; 2]> {
        const STEP: f32 = 0.5;
        let half = self.net.streets[i].half - OVER;
        let kerb = |t: f32| self.at(i, side, t, half).0;
        // The other street whose road a point of the kerb lies in.
        let on = |t: f32| {
            let p = kerb(t);
            self.net.streets.iter().enumerate().filter(|(k, _)| *k != i).find(|(_, s)| nearest(&s.points, p).0 < s.half - OVER + 0.2).map(|(k, _)| k)
        };
        // `open` is on the free side of the end, `shut` on the road that cuts the kerb.
        let end = |open: f32, shut: f32, other: usize| -> End {
            let (mut open, mut shut) = (open, shut);
            for _ in 0..7 {
                let m = (open + shut) * 0.5;
                if on(m).is_some() { shut = m } else { open = m }
            }
            let sign = (open - shut).signum();
            let at = kerb(open);
            let o = &self.net.streets[other];
            // Without a corner the sloping end of the last piece still has to fit.
            let plain = End { t: open + sign * if self.walks[other].is_some() { 1.0 } else { 1.3 }, corner: None };
            let (_, t, q) = nearest(&o.points, at);
            let Some(theirs) = self.walk(other, t) else { return plain };
            if theirs.corner.is_none() || walk.corner.is_none() || theirs.wide != walk.wide {
                return plain;
            }
            // Along the other street, away from this one.
            let (_, away) = self.at(i, side, open, 0.0);
            let along_other = along(&o.points, t).1;
            let v = if along_other[0] * away[0] + along_other[1] * away[1] >= 0.0 { along_other } else { [-along_other[0], -along_other[1]] };
            // The other street has to run on on this side.
            let room = self.lengths[other];
            let ahead = if v == along_other { room - t } else { t };
            let own = along(&self.net.streets[i].points, open).1;
            let cos = (own[0] * v[0] + own[1] * v[1]) * sign;
            let beside = (at[0] - q[0]) * own[0] * sign + (at[1] - q[1]) * own[1] * sign > 0.0;
            if ahead < 7.0 || cos.abs() > 0.45 || !beside {
                return plain;
            }
            End { t: open, corner: Some((at, v)) }
        };
        let (from, to) = (walk.from.max(0.0), walk.to.min(self.lengths[i]));
        let n = ((to - from) / STEP).ceil().max(1.0) as usize;
        let at = |k: usize| from + (to - from) * k as f32 / n as f32;
        let mut out = Vec::new();
        let mut open: Option<End> = None;
        let mut before: Option<usize> = None;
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

    /// Pieces from `a` to `b` along the kerb. What is left at the end is covered by a last piece
    /// that lies a little lower under the one before it.
    fn row_of_pieces(&self, i: usize, side: f32, walk: &Walk, a: f32, b: f32, out: &mut Vec<(Obj, Footprint)>) {
        if b - a < walk.pitch * 0.4 {
            return;
        }
        let half = self.net.streets[i].half - OVER;
        // Measured along the kerb, which is longer than the street outside a bend.
        let n = ((b - a) / 0.5).ceil().max(1.0) as usize;
        let line: Vec<Point> = (0..=n).map(|k| self.at(i, side, a + (b - a) * k as f32 / n as f32, half).0).collect();
        let long = super::streets::length(&line);
        let count = (long / walk.pitch + 0.02).floor() as usize;
        let mut starts: Vec<(f32, f32)> = (0..count).map(|k| (k as f32 * walk.pitch, 0.0)).collect();
        let left = long - count as f32 * walk.pitch;
        if left > 0.25 {
            starts.push(((long - walk.pitch).max((long - walk.pitch) * 0.5), -0.012));
        }
        for (s, low) in starts {
            let (p, q) = (along(&line, s.max(0.0)).0, along(&line, (s + walk.pitch).min(long)).0);
            let mid = [(p[0] + q[0]) * 0.5, (p[1] + q[1]) * 0.5];
            let l = (q[0] - p[0]).hypot(q[1] - p[1]).max(0.01);
            let d = [(q[0] - p[0]) / l, (q[1] - p[1]) / l];
            let away = [d[1] * side, -d[0] * side];
            let yaw = away[0].atan2(away[1]).to_degrees().rem_euclid(360.0);
            let o = Obj { x: mid[0] + away[0] * walk.kerb, z: mid[1] + away[1] * walk.kerb, elevation: low, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: walk.piece.index, flags: 0 };
            out.push((o, Footprint::of(&o, &walk.piece.info)));
        }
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
