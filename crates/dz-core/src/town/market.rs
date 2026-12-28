//! The market square in the middle of a town and the town hall on it.
//!
//! On large maps built by players and on Chernarus the town hall does not stand in a row like
//! any other building. It stands free on a paved square of about 60 by 75 m, near the end away
//! from the main street, with nothing but pavement round it. In front of it lies a fountain or a
//! monument with four benches round it. Trees in grates stand every 9 to 10 m along the edges,
//! here and there with two benches and a bin between them that look at the middle, and four lamps stand round
//! the open part. Streets run along the square, and the rows of houses beyond them face it.
use super::data;
use super::plots::{Builder, Model, Placed, Room};
use super::streets::{along, nearest};
use super::yards::Yard;
use super::{TownFront, TownRole};
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

/// Metres of pavement left behind the town hall and beside it.
const BEHIND: f32 = 3.0;
const BESIDE: f32 = 5.0;

/// The town hall before it stands.
struct Hall {
    path: String,
    model: Model,
    face: usize,
    half: f32,
    deep: f32,
}

impl Builder<'_> {
    /// Keeps a square free beside the main street in the middle of the place.
    pub fn open_square(&mut self, rng: &mut StdRng) {
        if let Some(b) = self.roll_prefab(TownRole::Square, None, None, rng) {
            if self.place_prefab(b, 0.0, rng) {
                self.square = self.sets.get(&(self.placed.len() - 1)).map(|s| s.ground);
                return;
            }
        }
        let size = self.g.streets.square;
        if size < 10.0 {
            return;
        }
        let Some((street, middle)) = self.net.streets.iter().enumerate().filter(|(_, s)| s.level == 0).map(|(i, s)| { let (d, t, _) = nearest(&s.points, self.area.centre); (d, i, t) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i, t)| (i, t)) else { return };
        let hall = self.town_hall(size, rng);
        let with_hall = hall.as_ref().map(|h| [size.max((h.half + BESIDE) * 2.0), size + h.deep * 2.0 + BEHIND]);
        for [wide, long] in with_hall.into_iter().chain([[size, size]]) {
            for (t, side) in self.square_spots(street, middle, wide * 0.5, rng) {
                if t < wide * 0.5 || t > self.lengths[street] - wide * 0.5 {
                    continue;
                }
                let (centre, out) = self.at(street, side, t, self.edge(street, t) + 0.5 + long * 0.5);
                let f = Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [wide * 0.5, long * 0.5]);
                if !self.fits(&f, &Room { others: 1.0, road: 0.2, behind: 0.0 }) {
                    continue;
                }
                let hall_pose = hall.as_ref().filter(|_| long > size).map(|h| {
                    let back = long * 0.5 - BEHIND;
                    self.pose(&h.model, h.face, f.at(0.0, back - h.deep), (-out[0]).atan2(-out[1]), 0.0)
                });
                if let Some((_, ref foot)) = hall_pose {
                    if !self.off_walks(foot, 1.0) || !self.off_roads(foot, 1.5) {
                        continue;
                    }
                }
                self.square = Some(f);
                self.kept.push(f);
                self.free.push(f);
                if let (Some(h), Some((o, foot))) = (hall.as_ref().filter(|_| long > size), hall_pose) {
                    self.put_building(o, foot, &h.path, rng);
                    let behind = self.edge(street, t) + 0.5 + long;
                    self.hall = Some(self.placed.len());
                    self.placed.push(Placed { role: TownRole::Office, street, side, t, half: wide * 0.5, front: behind - BEHIND - h.deep * 2.0, back: behind, foot });
                }
                return;
            }
        }
    }

    /// Places for a square along the main street, best first: near the middle, and on a corner,
    /// where streets run along two of its sides.
    fn square_spots(&self, street: usize, middle: f32, half: f32, rng: &mut StdRng) -> Vec<(f32, f32)> {
        let mut spots: Vec<(f32, f32, f32)> = (-8..=8).flat_map(|k| [1.0f32, -1.0].map(|side| (30.0, middle + k as f32 * 12.0, side))).collect();
        for c in &self.corners {
            let arms = c.arms();
            for (own, other) in [(arms[0], arms[1]), (arms[1], arms[0])] {
                if own.0 == street {
                    let edge = self.edge(other.0, other.2);
                    // Streets seldom meet at a right angle. A dirt road is no side of a square.
                    let bad = if self.road_kind(other.0) == 2 { 20.0 } else { 0.0 };
                    spots.extend([0.6, 2.0, 4.0].map(|more| (bad + more, own.2 + own.3 * (edge + half + more), own.1)));
                }
            }
        }
        let mut spots: Vec<(f32, f32, f32)> = spots.into_iter().map(|(bad, t, side)| (bad + (t - middle).abs() + rng.gen_range(0.0..12.0), t, side)).collect();
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        spots.into_iter().map(|(_, t, side)| (t, side)).collect()
    }

    /// The building for the end of the square: a town hall by its name, or else one of the other
    /// offices when it is not too long for it.
    fn town_hall(&mut self, size: f32, rng: &mut StdRng) -> Option<Hall> {
        if self.g.services.offices == 0 || rng.gen::<f32>() >= self.g.streets.town_hall || self.roll_prefab(TownRole::Office, None, None, rng).is_some() {
            return None;
        }
        let all: Vec<(usize, f32)> = (0..3).filter_map(|zone| self.lists.get(&(TownRole::Office, zone, 0))).find(|l| !l.is_empty())?.clone();
        let halls: Vec<(usize, f32)> = all.iter().filter(|(b, _)| data::is_town_hall(&self.g.buildings[*b].model)).copied().collect();
        let b = if halls.is_empty() { &all } else { &halls }.choose_weighted(rng, |b| b.1).ok()?.0;
        let (path, front) = (self.g.buildings[b].model.clone(), self.g.buildings[b].front);
        let model = self.model(&path)?;
        let face = self.front_of(&model, front, rng);
        let (half, deep) = model.half(face);
        (half * 2.0 < size + 4.0).then_some(Hall { path, model, face, half, deep })
    }

    /// What stands on the square.
    pub fn fill_square(&mut self, rng: &mut StdRng) {
        let Some(q) = self.square.filter(|_| !self.own_square()) else { return };
        self.free = Default::default();
        let [wide, long] = q.half;
        let away = q.axes[1][0].atan2(q.axes[1][1]);
        let yard = Yard::open(&q);
        // The open part reaches from the street to the front of the town hall.
        let hall = self.hall.map(|k| self.placed[k].foot);
        let far = hall.map_or(long, |f| f.corners().iter().map(|c| q.local(*c)[1]).fold(long, f32::min));
        let (mid, open) = ((far - long) * 0.5, (far + long) * 0.5);
        if let Some(f) = &hall {
            let ground = Yard::round(&q, f, 6.4);
            self.surroundings(TownRole::Office, &ground, rng);
        }
        let own: Vec<String> = self.g.buildings.iter().filter(|b| b.role == TownRole::Square && b.group.is_none() && b.weight > 0.0 && !b.model.trim().is_empty()).map(|b| b.model.clone()).collect();
        let centre = yard.at(0.0, mid);
        if let Some(m) = own.choose(rng).and_then(|m| self.model(m)) {
            let side = self.front_of(&m, TownFront::Auto, rng);
            let (o, f) = self.pose(&m, side, centre, away + PI, 0.0);
            self.put(o, f);
        } else {
            let all = data::monuments(self.g.region);
            // Before a town hall lies a fountain more often than not.
            let fountain = all.iter().find(|m| m.contains("fountain")).filter(|_| hall.is_some() && rng.gen_bool(0.5));
            self.set(fountain.or_else(|| all.choose(rng)).unwrap(), &yard, centre, away + PI, 0.0, 0.5, rng);
        }
        // Four benches look at it.
        let ring = (wide.min(open) * 0.5).clamp(5.0, 7.5);
        for k in 0..4 {
            let a = away + k as f32 * FRAC_PI_2;
            let p = [centre[0] + a.sin() * ring, centre[1] + a.cos() * ring];
            self.set("misc_bench2", &yard, p, a + PI, 0.0, 0.3, rng);
            if k % 2 == 0 {
                self.set("garbage_bin", &yard, [p[0] + a.cos() * 1.7, p[1] - a.sin() * 1.7], a + PI, 0.0, 0.1, rng);
            }
        }
        if wide > ring + 6.0 {
            // On both sides a tree with four benches round it.
            for s in [-1.0f32, 1.0] {
                let p = yard.at(s * (ring + wide) * 0.5, mid);
                if rng.gen_bool(0.75) && self.pavement_tree(p, 1.0, rng) {
                    for k in 0..4 {
                        let a = away + k as f32 * FRAC_PI_2;
                        self.set("misc_bench2", &yard, [p[0] + a.sin() * 1.9, p[1] + a.cos() * 1.9], a, 0.0, 0.1, rng);
                    }
                }
            }
        }
        self.square_lamps(&yard, [wide * 0.55, open * 0.62], mid, rng);
        // Trees along the edges but that of the street, with benches between them.
        let cages = rng.gen_bool(0.6);
        let line: Vec<Point> = [[-wide, -long], [-wide, long], [wide, long], [wide, -long]].map(|[x, y]: [f32; 2]| yard.at(x - 3.0 * x.signum(), y - 3.0 * y.signum())).to_vec();
        let total = super::streets::length(&line);
        let count = (total / 9.5).round().max(1.0);
        let step = total / count;
        for k in 0..=count as usize {
            let (p, _) = along(&line, k as f32 * step);
            if self.pavement_tree(p, 0.7, rng) && cages {
                if let Some(m) = self.model(data::path("misc_tree_protector")) {
                    let (o, _) = self.pose(&m, 0, p, away, 0.0);
                    self.out.objects.push(o);
                }
            }
            let (p, d) = along(&line, (k as f32 + 0.5) * step);
            // Not beside the town hall or behind it.
            if k % 2 == 1 || q.local(p)[1] > far || rng.gen::<f32>() > 0.4 + self.g.street_side.benches * 0.6 {
                continue;
            }
            // They look at the middle.
            let inwards = [centre[0] - p[0], centre[1] - p[1]];
            let look = if d[1] * inwards[0] - d[0] * inwards[1] > 0.0 { d[1].atan2(-d[0]) } else { (-d[1]).atan2(d[0]) };
            for (name, off) in [("misc_bench2", -1.6f32), ("garbage_bin", 0.0), ("misc_bench2", 1.6)] {
                self.set(name, &yard, [p[0] + d[0] * off, p[1] + d[1] * off], look, 0.0, 0.1, rng);
            }
        }
        self.set("misc_noticeboard2", &yard, yard.at(wide * 0.6, -long + 1.2), away + PI, 0.0, 0.2, rng);
        self.set("misc_advertcolumn", &yard, yard.at(-wide * 0.6, -long + 2.2), away + PI, 0.0, 0.2, rng);
    }

    /// Four lamps round the middle of the square.
    fn square_lamps(&mut self, yard: &Yard, [x, y]: [f32; 2], mid: f32, rng: &mut StdRng) {
        if self.g.street_side.lamp_spacing < 8.0 {
            return;
        }
        let name = data::square_lamp(self.g.region).map_or_else(|| self.g.street_side.lamp.clone(), str::to_string);
        let Some(m) = self.model(&name) else { return };
        for (a, b) in [(-x, -y), (x, -y), (x, y), (-x, y)] {
            let face = self.front_of(&m, TownFront::Auto, rng);
            let at = yard.at(a, mid + b);
            let centre = yard.at(0.0, mid);
            let (o, f) = self.pose(&m, face, at, (centre[0] - at[0]).atan2(centre[1] - at[1]), 0.0);
            if !self.site.solids.hit(&f, 0.3) {
                self.put(o, f);
            }
        }
    }
}
