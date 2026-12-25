//! City houses on the corners of blocks, with a front to each of the two streets.
//!
//! The corner houses of the game are square, streets seldom are: the house turns half way between
//! the two and stands as near to both pavements as its square corner lets it. All of them stand
//! before the rows, which then reach from one corner house to the next (see `rows`).

use super::plots::{crossing, Placed, Room, BACK};
use super::rows::Wall;
use super::streets::{along, length, nearest};
use super::{data, plots::Builder, TownRole};
use crate::footprint::{Footprint, Point};
use crate::objects::Obj;
use rand::rngs::StdRng;
use rand::Rng;

/// The largest cosine of the angle between two streets for a corner house: 12 degrees off.
const SLANT: f32 = 0.21;
/// Metres along a street from a corner that a corner house and its first neighbours take.
const REACH: f32 = 40.0;

/// The corner of a block between two streets.
pub(super) struct BlockCorner {
    /// Where their middles cross, and how far along each that is.
    at: Point,
    streets: [usize; 2],
    t: [f32; 2],
    /// Along each street away from the crossing, whether that is onwards (1) or back (-1), and
    /// the side of each the block lies on.
    dirs: [Point; 2],
    ways: [f32; 2],
    sides: [f32; 2],
    /// Whether a house was tried here, and whether one stands here.
    tried: bool,
    built: bool,
}

impl BlockCorner {
    /// How far a place on a street is from this corner, when it lies on the same block.
    fn from(&self, street: usize, side: f32, t: f32) -> Option<f32> {
        (0..2).filter(|k| self.streets[*k] == street && self.sides[*k] == side).map(|k| (t - self.t[k]) * self.ways[k]).find(|d| *d > -6.0)
    }
}

fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn plus(p: Point, d: Point, by: f32) -> Point {
    [p[0] + d[0] * by, p[1] + d[1] * by]
}

/// The direction square to `d` that points the way `to` does.
fn square_to(d: Point, to: Point) -> Point {
    let n = [d[1], -d[0]];
    if dot(n, to) < 0.0 { [-n[0], -n[1]] } else { n }
}

impl Builder<'_> {
    /// The corners of the blocks: two streets that meet about square, and the block between them.
    pub fn block_corners(&self) -> Vec<BlockCorner> {
        let mut out: Vec<BlockCorner> = Vec::new();
        for i in 0..self.net.streets.len() {
            let mine = &self.net.streets[i].points;
            for o in self.others(i) {
                let k = o.street;
                // Two streets that cross see one another; one that ends at the other is seen by it.
                if o.joins.is_empty() && k < i {
                    continue;
                }
                let (mut ran, theirs) = (0.0, length(&o.line));
                for s in o.line.windows(2) {
                    let long = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                    let from = ran;
                    ran += long;
                    let Some((on, p)) = mine.windows(2).find_map(|m| crossing(s[0], s[1], m[0], m[1])) else { continue };
                    let (tk, ti) = (from + on * long, nearest(mine, p).1);
                    for si in [1.0f32, -1.0] {
                        for sk in [1.0f32, -1.0] {
                            let room = |t: f32, s: f32, all: f32| if s > 0.0 { all - t } else { t };
                            if room(ti, si, self.lengths[i]) < 30.0 || room(tk, sk, theirs) < 30.0 {
                                continue;
                            }
                            // Along each street away from the crossing, as it runs beside a house.
                            let way = |line: &[Point], t: f32, s: f32| {
                                let (a, b) = (along(line, t + s * 5.0).0, along(line, t + s * 30.0).0);
                                let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(0.01);
                                [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
                            };
                            let (a, b) = (way(mine, ti, si), way(&o.line, tk, sk));
                            if dot(a, b).abs() > SLANT {
                                continue;
                            }
                            let side = |t: f32, line: &[Point], into: Point| { let d = along(line, t).1; if into[0] * d[1] - into[1] * d[0] > 0.0 { 1.0 } else { -1.0 } };
                            out.push(BlockCorner { at: p, streets: [i, k], t: [ti, (tk - o.before).clamp(0.0, self.lengths[k])], dirs: [a, b], ways: [si, sk], sides: [side(ti, mine, b), side(tk, &o.line, a)], tried: false, built: false });
                        }
                    }
                }
            }
        }
        out
    }

    /// The kind of road that matters for a corner: that of the smaller street.
    fn corner_kind(&self, c: &BlockCorner) -> usize {
        self.road_kind(c.streets[0]).max(self.road_kind(c.streets[1]))
    }

    /// Whether city houses may stand on a corner by the settings.
    fn city_corner(&self, c: &BlockCorner) -> bool {
        let zone = self.zone_at(c.at);
        self.g.zones[zone].terraces > 0.0 && self.lists.contains_key(&(TownRole::TerraceCorner, zone, self.corner_kind(c)))
    }

    /// How little a place on a street suits a building that stands on its own: 1 right on a
    /// corner where a corner house belongs, 0 away from it.
    pub fn on_corner(&self, street: usize, side: f32, t: f32) -> f32 {
        self.corners.iter().filter(|c| self.city_corner(c)).filter_map(|c| c.from(street, side, t)).map(|d| (1.0 - (d - 20.0).max(0.0) / 20.0).clamp(0.0, 1.0)).fold(0.0, f32::max)
    }

    /// City houses on the corners of blocks. The rows between them come later.
    pub fn place_corners(&mut self, zone: usize, rng: &mut StdRng) {
        // Two fronts meet here, and a row in either of them asks for the house.
        let share = (self.g.zones[zone].terraces * 2.0).clamp(0.0, 1.0);
        for c in 0..self.corners.len() {
            if self.zone_at(self.corners[c].at) == zone && self.city_corner(&self.corners[c]) && rng.gen::<f32>() < share {
                self.try_corner(c, rng);
            }
        }
    }

    /// The corners near a place on a street that may still get a house.
    fn waiting(&self, street: usize, side: f32, t: f32) -> Vec<usize> {
        (0..self.corners.len()).filter(|c| {
            let c = &self.corners[*c];
            !c.tried && c.from(street, side, t).is_some_and(|d| d < 25.0) && self.city_corner(c)
        }).collect()
    }

    pub fn corner_waits(&self, street: usize, side: f32, t: f32) -> bool {
        !self.waiting(street, side, t).is_empty()
    }

    /// Where a row is about to stand on a street, the corner it would run up to gets its house
    /// first. Says whether one was built.
    pub fn corner_by(&mut self, street: usize, side: f32, t: f32, rng: &mut StdRng) -> bool {
        let mut built = false;
        for c in self.waiting(street, side, t) {
            self.try_corner(c, rng);
            built |= self.corners[c].built;
        }
        built
    }

    fn try_corner(&mut self, c: usize, rng: &mut StdRng) {
        let zone = self.zone_at(self.corners[c].at);
        let kind = self.corner_kind(&self.corners[c]);
        self.corners[c].tried = true;
        let mut refused: Vec<usize> = Vec::new();
        for _ in 0..12 {
            let Some(b) = self.pick_for(TownRole::TerraceCorner, zone, kind, rng) else { return };
            if refused.contains(&b) {
                continue;
            }
            if self.corner_house(c, b, zone, rng) {
                self.corners[c].built = true;
                return;
            }
            refused.push(b);
        }
    }

    fn corner_house(&mut self, corner: usize, building: usize, zone: usize, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(&self.g.buildings[building].model.clone()) else { return false };
        let (hx, hz) = m.info.footprint();
        let (shape, [cx, cz]) = match data::corner(&self.g.buildings[building].model) {
            Some(shape) => (shape, [m.info.center[0], m.info.center[2]]),
            None => {
                let i = &m.info;
                // Not one of the game's: its fronts are taken to be its south and its east side.
                (data::Corner { west: false, row: [hx - 0.02, hz - BACK], arm: [hz - 0.02, hx - BACK] }, [(i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5])
            }
        };
        let setback = self.g.zones[zone].setback;
        let c = &self.corners[corner];
        let (at, streets, sides) = (c.at, c.streets, c.sides);
        // Its first front looks at the street the other one lies on the right turn from.
        let turn = c.dirs[1][0] * c.dirs[0][1] - c.dirs[1][1] * c.dirs[0][0];
        let (u, v) = if (turn > 0.0) != shape.west { (0, 1) } else { (1, 0) };
        // Square to one another, and half way between the directions of the two streets.
        let (along_u, along_v) = (c.dirs[u], c.dirs[v]);
        let half = [along_u[0] + along_v[0], along_u[1] + along_v[1]];
        let l = half[0].hypot(half[1]).max(0.01);
        let half = [half[0] / l, half[1] / l];
        let aside = square_to(half, along_u);
        let r = std::f32::consts::FRAC_1_SQRT_2;
        let (first, second) = ([(half[0] + aside[0]) * r, (half[1] + aside[1]) * r], [(half[0] - aside[0]) * r, (half[1] - aside[1]) * r]);
        let ways = [c.ways[u], c.ways[v]];
        let line = |k: usize| {
            let (s, t) = (c.streets[k], c.t[k]);
            // Beside the junction, where the pavement has its full width.
            let t = (t + c.ways[k] * 15.0).clamp(0.0, self.lengths[s]);
            self.edge(s, t) + self.city_setback(s, t, (setback[0] + setback[1]) * 0.5)
        };
        let (off_u, off_v) = (line(u), line(v));
        // The house has its first front along street `u`. Its second one is nearest to the other
        // street at one of its ends.
        let (deep_u, deep_v) = (BACK + shape.row[1], BACK + shape.arm[1]);
        let mut p = [off_v, off_u];
        let point = |q: Point| plus(plus(at, first, q[0]), second, q[1]);
        let yaw = (-second[0]).atan2(-second[1]).to_degrees() - 180.0;
        let (s, k) = yaw.to_radians().sin_cos();
        let stand = |p: Point| {
            let middle = point([p[0] + deep_v, p[1] + deep_u]);
            Obj { x: middle[0] - (cx * k + cz * s), z: middle[1] - (-cx * s + cz * k), elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 }
        };
        // Streets bend a little: measured, the house moves to where it keeps both distances.
        let gap = |f: &Footprint, street: usize| self.net.streets[street].points.windows(2).map(|l| f.distance_to(l[0], l[1])).fold(f32::MAX, f32::min);
        for _ in 0..8 {
            let f = Footprint::of(&stand(p), &m.info);
            p = [p[0] + (off_v - gap(&f, streets[v])).clamp(-3.0, 3.0), p[1] + (off_u - gap(&f, streets[u])).clamp(-3.0, 3.0)];
        }
        let o = stand(p);
        let f = Footprint::of(&o, &m.info);
        // A street that comes to the crossing from another side ends in the middle of it.
        let beside = |s: usize| streets.contains(&s) || !self.net.streets[s].points.iter().take(1).chain(self.net.streets[s].points.last()).any(|e| (e[0] - at[0]).hypot(e[1] - at[1]) < 9.0);
        if !self.fits_by(&f.grown(-0.25), &Room { others: 0.8, road: 0.3, behind: 0.0 }, beside) {
            return false;
        }
        // The walls it shares with the rows in the two streets. A house has to fit beside one of
        // them, and nothing may stand so close to the other that only a slit is left.
        let walls = [
            Wall { street: streets[u], side: sides[u], way: ways[0], at: point([p[0] + deep_v + shape.row[0], p[1]]), dir: first, house: f.centre },
            Wall { street: streets[v], side: sides[v], way: ways[1], at: point([p[0], p[1] + deep_u + shape.arm[0]]), dir: second, house: f.centre },
        ];
        let room = walls.each_ref().map(|w| self.free_from(w, (setback[0] + setback[1]) * 0.5, 14.0));
        if room.iter().all(|(far, _)| *far < 13.0) || room.iter().any(|(far, taken)| *taken && *far < 4.4) {
            return false;
        }
        let first = self.walls.len();
        self.walls.extend(walls);
        if !(first..first + 2).any(|w| self.takes_house(w, (setback[0] + setback[1]) * 0.5, rng)) {
            self.walls.truncate(first);
            return false;
        }
        let model = self.g.buildings[building].model.clone();
        self.put_building(o, f, &model, rng);
        let (d, t, _) = nearest(&self.net.streets[streets[u]].points, f.centre);
        self.placed.push(Placed { role: TownRole::TerraceCorner, street: streets[u], side: sides[u], t, half: f.half[0], front: d - f.half[1], back: d + f.half[1], foot: f });
        true
    }

    /// How many corners have city houses near them, and how many of those a corner house.
    pub fn count_corners(&self) -> [usize; 2] {
        let mut out = [0; 2];
        for c in &self.corners {
            let near = |p: &Placed| p.role == TownRole::Terrace && c.from(p.street, p.side, p.t).is_some_and(|d| d < REACH);
            if c.built || self.city_corner(c) && self.placed.iter().any(near) {
                out[0] += 1;
                out[1] += usize::from(c.built);
            }
        }
        out
    }
}
