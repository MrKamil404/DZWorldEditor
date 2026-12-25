//! Houses in a second row: behind the one by the street, at the end of a way of their own.
//!
//! In 15 towns of Poland, Bohemia and the Kaliningrad region, and in the towns of the game's
//! maps, about every tenth building stands more than 30 m from the nearest road. Most of them are
//! houses on land that was divided later, reached by a way between two older plots.
use super::plots::{Builder, Placed, Plot, Room};
use super::streets::along;
use super::TownRole;
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::Rng;
use std::f32::consts::PI;

/// The way: how wide it is, with room for a gate at its end or between houses that stand close,
/// and how far it stays from the house it passes.
const WAYS: [f32; 2] = [4.8, 3.4];
const PASS: f32 = 1.4;
/// Room for a car beside the house at its end.
const ROOM: f32 = 5.0;

/// The ground of a house in the second row.
pub(super) struct Rear {
    /// Its number in `placed`, and that of the house by the street.
    pub placed: usize,
    pub street: usize,
    pub side: f32,
    /// Along the street, and from the middle of the road.
    pub t: [f32; 2],
    pub d: [f32; 2],
    pub way: [f32; 2],
}

impl Rear {
    /// Where the end of the way is on the front of the plot.
    pub fn gate(&self) -> f32 {
        (self.way[0] + self.way[1]) * 0.5
    }
}

impl Builder<'_> {
    pub fn place_second_row(&mut self, rng: &mut StdRng) {
        let share = self.g.plots.second_row.clamp(0.0, 1.0);
        if share <= 0.0 {
            return;
        }
        let homes: Vec<usize> = (0..self.placed.len()).filter(|k| self.placed[*k].role == TownRole::Home && !self.sets.contains_key(k)).collect();
        for k in homes {
            // Three tries: not every house has the land.
            if rng.gen::<f32>() < share {
                let _ = (0..3).any(|_| self.house_behind(k, rng));
            }
        }
    }

    fn house_behind(&mut self, k: usize, rng: &mut StdRng) -> bool {
        let p = self.placed[k].clone();
        let zone = self.zone_at(p.foot.centre);
        let Some(b) = self.pick_for(TownRole::Home, zone, self.road_kind(p.street), rng) else { return false };
        let building = self.g.buildings[b].clone();
        let Some(m) = self.model(&building.model) else { return false };
        let face = self.front_of(&m, building.front, rng);
        let (wide, deep) = m.half(face);
        // A few look at the way instead of the street.
        let aside = rng.gen_bool(0.35);
        let (hx, hy) = if aside { (deep, wide) } else { (wide, deep) };
        let (garden, before, behind, spare) = (rng.gen_range(6.0..14.0f32), rng.gen_range(3.0..8.0f32), rng.gen_range(5.0..15.0f32), rng.gen_range(2.0..9.0f32));
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        for (long, s) in WAYS.into_iter().flat_map(|w| [(w, first), (w, -first)]) {
            let mid = p.t + s * (p.half + PASS + long * 0.5);
            let outer = mid + s * (long * 0.5 + 0.2);
            let inner = outer - s * (ROOM + hx * 2.0 + spare);
            let t = [outer.min(inner), outer.max(inner)];
            if t[0] < 3.0 || t[1] > self.lengths[p.street] - 3.0 {
                continue;
            }
            // On a bend the ground behind is not where the street says.
            let ways = t.map(|t| along(&self.net.streets[p.street].points, t).1);
            if ways[0][0] * ways[1][0] + ways[0][1] * ways[1][1] < 0.9976 {
                continue;
            }
            let start = p.back + garden;
            let d = [start, start + before + hy * 2.0 + behind];
            let (centre, out) = self.at(p.street, p.side, (t[0] + t[1]) * 0.5, (d[0] + d[1]) * 0.5);
            let away = out[0].atan2(out[1]);
            let ground = Footprint::new(centre, away.to_degrees(), [(t[1] - t[0]) * 0.5, (d[1] - d[0]) * 0.5]);
            let edge = self.edge(p.street, mid);
            let way = Footprint::new(self.at(p.street, p.side, mid, (edge + 0.3 + start) * 0.5).0, away.to_degrees(), [long * 0.5, (start - edge - 0.3) * 0.5]);
            if !self.fits(&way, &Room { others: 0.6, road: 0.2, behind: 0.0 }) || !self.fits(&ground, &Room { others: 2.5, road: 3.0, behind: 0.0 }) {
                continue;
            }
            let c = outer - s * (ROOM + hx);
            // Its front looks at the way when it stands sideways.
            let along_street = along(&self.net.streets[p.street].points, c).1;
            let towards = if aside { let v = [along_street[0] * s, along_street[1] * s]; v[0].atan2(v[1]) } else { away + PI };
            let (o, f) = self.pose(&m, face, self.at(p.street, p.side, c, start + before + hy).0, towards, rng.gen_range(-2.0..2.0) * self.g.turn.max(0.5));
            if !self.fits(&f, &Room { others: 2.0, road: 2.0, behind: 0.0 }) {
                continue;
            }
            self.put_building(o, f, &building.model, rng);
            let placed = self.placed.len();
            self.placed.push(Placed { role: TownRole::Home, street: p.street, side: p.side, t: c, half: hx, front: start + before, back: start + before + hy * 2.0, foot: f });
            self.grounds.extend([(placed, ground), (placed, way)]);
            let at = |t: f32, d: f32| self.at(p.street, p.side, t, d).0;
            let road = self.net.streets[p.street].half;
            let track = vec![at(mid - long * 0.5, road), at(mid + long * 0.5, road), at(mid + long * 0.5, start), at(mid - long * 0.5, start)];
            self.tracks.push((p.street, track));
            self.rears.push(Rear { placed, street: p.street, side: p.side, t, d, way: [mid - long * 0.5, mid + long * 0.5] });
            return true;
        }
        false
    }

    pub fn rear(&self, placed: usize) -> Option<&Rear> {
        self.rears.iter().find(|r| r.placed == placed)
    }

    /// The plots of the second row, before those by the street are cut to what is left.
    pub fn divide_second_row(&mut self) {
        for k in 0..self.rears.len() {
            let r = &self.rears[k];
            let (placed, street, side) = (r.placed, r.street, r.side);
            let mut outline: Vec<Point> = [[r.t[0], r.d[0]], [r.t[1], r.d[0]], [r.t[1], r.d[1]], [r.t[0], r.d[1]]].map(|[t, d]| self.at(street, side, t, d).0).to_vec();
            let (t, d) = (r.t, r.d);
            if !self.plot_free(&outline, placed) {
                // Less of a garden behind it.
                let short = (self.placed[placed].back + 2.0).min(d[1]);
                (outline[2], outline[3]) = (self.at(street, side, t[1], short).0, self.at(street, side, t[0], short).0);
                if !self.plot_free(&outline, placed) {
                    continue;
                }
            }
            self.plots.push(Plot { placed, house: self.placed[placed].clone(), t, d, outline, near: 2 });
        }
    }

    /// How far back a plot by the street may reach that takes the stretch `t`.
    pub fn before_second_row(&self, street: usize, side: f32, t: [f32; 2]) -> f32 {
        self.rears.iter().filter(|r| r.street == street && r.side == side && r.t[0] < t[1] - 0.2 && r.t[1] > t[0] + 0.2).map(|r| r.d[0]).fold(f32::MAX, f32::min)
    }
}

/// The turn of a run of houses off the line of their street, in degrees: neighbours that were
/// built along the same old field border stand alike.
#[derive(Default)]
pub(super) struct Lean {
    turn: f32,
    left: u32,
}

impl Lean {
    /// The turn of the next house. `share` of them stand askew, by up to `most` degrees.
    pub fn next(&mut self, share: f32, most: f32, rng: &mut StdRng) -> f32 {
        if self.left == 0 {
            // Runs of askew houses are about as long as the straight ones between them.
            let askew = rng.gen::<f32>() < share;
            self.left = rng.gen_range(1..=4);
            self.turn = if askew { rng.gen_range(0.3..1.0f32) * most * if rng.gen_bool(0.5) { 1.0 } else { -1.0 } } else { 0.0 };
        }
        self.left -= 1;
        self.turn
    }
}
