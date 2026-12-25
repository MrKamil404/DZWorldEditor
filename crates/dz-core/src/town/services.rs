//! Car parks beside shops, stations and the like, and what stands round them.
//!
//! Measured on Chernarus and Livonia: bays are drawn with the 5 m lines of a football pitch
//! (`misc_football_line`), 3 to 3.5 m apart, mostly 4 to 14 in a car park, in one row or in two
//! with a lane between them. A car is left in every fourth or fifth bay. Tables and sunshades
//! stand by the walls of pubs, pallets and crates behind shops, fire engines 3 to 4 m in front
//! of fire stations with their noses to the road, concrete blocks and sandbags before police
//! stations, tyres and crates round garages.
use super::data::path;
use super::plots::{Builder, Plot, Room};
use super::streets::nearest;
use super::yards::Yard;
use super::TownRole;
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::PI;

const LINE: &str = "misc_football_line";
/// Metres from one line to the next, the length of a bay and the width of the lane.
const PITCH: f32 = 3.25;
const BAY: f32 = 5.0;
const LANE: f32 = 5.6;

pub(super) const CARS: [&str; 15] = [
    "wreck_sed01_aban1_white", "wreck_sed01_aban1_wine", "wreck_sed01_aban2_black", "wreck_sed02_aban1_red", "wreck_sed02_aban2_grey", "wreck_sed02_aban1_yellow", "wreck_hb01_aban1_blue", "wreck_hb01_aban2_green", "wreck_hb01_aban2_white",
    "wreck_hb02_aban1_red", "wreck_hb02_aban2_blue", "wreck_hb02_aban1_black", "wreck_volha_blue", "wreck_lada_red", "wreck_s1023_beige",
];
const POLICE: [&str; 4] = ["wreck_sed01_aban1_police", "wreck_sed01_aban2_police", "wreck_hb01_aban1_police", "wreck_volha_police"];
const ENGINES: [&str; 2] = ["wreck_truck01_aban1_firetruck", "wreck_truck01_aban2_firetruck"];

/// A car park. Its footprint has x along the street and y away from it.
pub(super) struct Lot {
    pub street: usize,
    pub side: f32,
    /// From where to where along the street it lies, and its way in.
    pub t: [f32; 2],
    pub entry: [f32; 2],
    pub foot: Footprint,
}

/// Where round a building a thing stands.
enum Place {
    /// By one of these walls (0 the front, 1 the right, 2 the back, 3 the left), so many metres
    /// off it.
    Wall(&'static [usize], f32),
    /// With its back to the fence.
    Fence,
    /// Between the building and the road.
    Before,
}

/// What stands round the buildings of a kind: the model, where, how many at most and in how many
/// places of ten there are any.
fn things(role: TownRole) -> &'static [(&'static str, Place, u32, u32)] {
    use Place::*;
    match role {
        TownRole::Shop => &[
            ("garbage_container2_closed", Wall(&[2, 2, 1, 3], 0.4), 2, 8), ("misc_pallets3", Wall(&[2, 2, 1, 3], 0.4), 2, 7), ("misc_boxwooden", Wall(&[2], 0.15), 3, 6), ("misc_pallet", Wall(&[1, 2, 3], 0.4), 2, 5),
            ("garbage_bin2", Wall(&[0], 0.15), 1, 8), ("misc_pallets1", Fence, 1, 4), ("misc_woodtable_outdoor", Wall(&[1, 3], 1.2), 1, 2),
        ],
        TownRole::Pub => &[
            ("misc_woodtable_outdoor", Wall(&[0, 1, 1, 2, 2, 3, 3], 0.8), 4, 10), ("garbage_bin2", Wall(&[0, 1, 3], 0.15), 1, 7), ("garbage_container2_closed", Wall(&[2], 0.4), 1, 5), ("misc_pallets3", Wall(&[2], 0.4), 1, 4),
            ("misc_boxwooden", Wall(&[1, 2, 3], 0.15), 2, 4), ("misc_table", Wall(&[2, 3], 1.0), 1, 2),
        ],
        TownRole::Kiosk => &[("garbage_bin2", Wall(&[0, 1, 3], 0.1), 1, 8), ("misc_boxwooden", Wall(&[2], 0.1), 1, 4), ("misc_woodtable_outdoor", Wall(&[1, 3], 0.7), 1, 4)],
        TownRole::Clinic => &[("misc_bench1", Wall(&[0], 0.2), 2, 8), ("garbage_bin2", Wall(&[0], 0.15), 1, 8), ("garbage_container2_closed", Wall(&[1, 2, 3], 0.4), 2, 7), ("misc_pallets1", Wall(&[2], 0.5), 1, 2)],
        TownRole::Police => &[
            ("roadblock_cncblock", Before, 3, 6), ("roadblock_bags_long", Before, 1, 4), ("garbage_container2_closed", Wall(&[1, 2, 3], 0.4), 1, 6), ("garbage_bin2", Wall(&[0], 0.15), 1, 7), ("misc_pallets3", Wall(&[1, 2, 3], 0.4), 1, 4),
            ("misc_concreteblock1", Fence, 2, 3),
        ],
        TownRole::FireStation => &[
            ("misc_pallets3", Wall(&[1, 2, 3], 0.4), 2, 7), ("tank_small_rusty", Wall(&[1, 3], 0.8), 1, 5), ("garbage_container2_closed", Wall(&[1, 2, 3], 0.4), 1, 7), ("misc_tire", Wall(&[1, 2, 3], 0.3), 3, 6),
            ("misc_boxwooden", Wall(&[1, 2, 3], 0.15), 2, 5), ("misc_pallet", Fence, 2, 6),
        ],
        TownRole::School => &[("misc_bench2", Wall(&[0, 0, 1, 2, 3], 0.2), 5, 10), ("garbage_bin2", Wall(&[0, 0, 2], 0.15), 2, 8), ("garbage_container", Wall(&[2], 0.5), 2, 9), ("misc_woodtable_outdoor", Wall(&[2], 2.0), 2, 5)],
        TownRole::Office => &[
            ("misc_bench1", Wall(&[0], 0.2), 2, 7), ("garbage_bin2", Wall(&[0], 0.15), 1, 7), ("garbage_container2_closed", Wall(&[1, 2, 3], 0.4), 2, 7), ("misc_woodtable_outdoor", Wall(&[1, 2, 3], 1.5), 2, 5),
            ("misc_pallets3", Wall(&[2], 0.4), 1, 4),
        ],
        TownRole::Garage => &[
            ("misc_tire", Wall(&[1, 2, 3], 0.2), 3, 7), ("misc_boxwooden", Wall(&[1, 2, 3], 0.15), 2, 5), ("misc_pallets3", Wall(&[1, 2, 3], 0.3), 1, 5), ("misc_tirepile_large", Wall(&[1, 3], 0.4), 1, 3),
            ("misc_pallet", Wall(&[1, 2, 3], 0.3), 1, 4), ("garbage_container", Wall(&[1, 3], 0.4), 1, 4), ("misc_concreteblock1", Wall(&[1, 3], 0.6), 1, 3),
        ],
        TownRole::Church => &[("garbage_bin2", Before, 1, 4)],
        _ => &[],
    }
}

/// How often the buildings of a kind have a car park, and for how many square metres of the
/// building there is one bay.
fn bays(role: TownRole) -> (f32, f32) {
    match role {
        TownRole::Shop => (1.0, 26.0),
        TownRole::Pub => (0.9, 34.0),
        TownRole::Clinic | TownRole::Police => (1.0, 45.0),
        TownRole::FireStation | TownRole::Office => (1.0, 60.0),
        TownRole::School => (1.0, 80.0),
        TownRole::Church => (0.7, 45.0),
        TownRole::Garage => (0.25, 60.0),
        TownRole::Flats => (0.6, 40.0),
        _ => (0.0, 1.0),
    }
}

impl Builder<'_> {
    /// The car left at a building of a kind.
    pub fn car_for(role: TownRole, rng: &mut StdRng) -> &'static str {
        let own = match role {
            TownRole::Police if rng.gen_bool(0.55) => POLICE.choose(rng),
            TownRole::Clinic if rng.gen_bool(0.35) => Some(&"wreck_s1023_medic"),
            _ => None,
        };
        own.or_else(|| CARS.choose(rng)).unwrap()
    }

    /// Stands a car with its nose towards `towards`.
    pub fn car(&mut self, name: &str, at: Point, towards: f32, turn: f32, inside: Option<&[Point]>) -> bool {
        let Some(m) = self.model(path(name)) else { return false };
        let (x, z) = m.info.footprint();
        let (o, f) = self.pose(&m, usize::from(x > z), at, towards, turn);
        if inside.is_some_and(|i| !f.corners().iter().all(|c| crate::shapes::point_in_polygon(i, c[0], c[1]))) || self.site.solids.hit(&f, 0.25) || !self.off_roads(&f, 0.2) {
            return false;
        }
        self.put(o, f);
        true
    }

    /// Makes a car park beside building `of`, on the side of it that has room. Gives how far
    /// along the street it reaches.
    pub fn car_park(&mut self, of: usize, rng: &mut StdRng) -> Option<f32> {
        let want = self.g.car_parks.clone();
        let p = &self.placed[of];
        let (role, street, side, t, half) = (p.role, p.street, p.side, p.t, p.half);
        let (often, area) = bays(role);
        if rng.gen::<f32>() >= want.share * often {
            return None;
        }
        let (least, most) = (want.bays[0].min(want.bays[1]).max(1), want.bays[0].max(want.bays[1]).max(1));
        let size = 4.0 * p.foot.half[0] * p.foot.half[1] / area * rng.gen_range(0.8..1.25);
        let n = (size.round() as u32).clamp(least, most);
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        for n in [n, n * 2 / 3, n / 2, least] {
            if n < least {
                continue;
            }
            for dir in [first, -first] {
                let rows = if n > 5 { 2 } else { 1 };
                let per = n.div_ceil(rows);
                let (wide, deep) = (LANE + rows as f32 * BAY + 0.2, per as f32 * PITCH + 0.9);
                let c = t + dir * (half + 1.2 + wide * 0.5);
                if c - wide * 0.5 < 1.0 || c + wide * 0.5 > self.lengths[street] - 1.0 {
                    continue;
                }
                let (centre, out) = self.at(street, side, c, self.edge(street, c) + 0.2 + deep * 0.5);
                let foot = Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [wide * 0.5, deep * 0.5]);
                if !self.fits(&foot, &Room { others: 0.6, road: 0.1 }) || self.unevenness(&foot) > 2.2 {
                    continue;
                }
                // Which way along the street the x of the car park runs.
                let along_street = { let d = super::streets::along(&self.net.streets[street].points, c).1; (foot.axes[0][0] * d[0] + foot.axes[0][1] * d[1]).signum() };
                self.mark_bays(role, street, &foot, n, per, rows, dir * along_street, &want, rng);
                let lane = if rows == 2 { c } else { c - dir * (BAY * 0.5) };
                self.kept.push(foot);
                self.free.push(foot);
                self.lots.push(Lot { street, side, t: [c - wide * 0.5, c + wide * 0.5], entry: [lane - LANE * 0.5, lane + LANE * 0.5], foot });
                return Some(c + wide * 0.5);
            }
        }
        None
    }

    /// The lines, the cars, the sign and the lamp of a car park. With one row its bays lie on
    /// the side `outer`, away from the building.
    #[allow(clippy::too_many_arguments)]
    fn mark_bays(&mut self, role: TownRole, street: usize, foot: &Footprint, n: u32, per: u32, rows: u32, outer: f32, want: &super::TownCarParks, rng: &mut StdRng) {
        let [wide, deep] = foot.half;
        let out = foot.axes[1][0].atan2(foot.axes[1][1]);
        let right = foot.axes[0][0].atan2(foot.axes[0][1]);
        // An oil stain in the middle, which also carries the levelled ground. The lines are flat
        // and would sink into the smallest bump.
        let level = self.g.ground.flatten && self.unevenness(foot) > 0.01;
        if let Some(m) = self.model(path("wreck_decal_small1")) {
            let (o, _) = self.pose(&m, 0, foot.centre, out, 0.0);
            self.out.objects.push(o);
            if level {
                // First, so that it gives way to the ground under buildings.
                self.out.pads.insert(0, (self.out.objects.len() - 1, foot.half));
            }
        }
        // Nobody paints lines on dirt.
        let line = if self.road_kind(street) == 2 { None } else { self.model(path(LINE)) };
        let mut left = n;
        for row in 0..rows {
            let s = if row == 0 { outer } else { -outer };
            let x = s * (wide - 0.1 - BAY * 0.5);
            let here = per.min(left);
            left -= here;
            let y = |k: f32| -deep + 0.5 + k * PITCH;
            if let Some(m) = &line {
                for k in 0..=here {
                    let (mut o, f) = self.pose(m, 0, foot.at(x, y(k as f32)), right, 0.0);
                    // Where the game's maps lay them a little over the ground, it is 2 to 3 cm.
                    o.elevation = 0.025;
                    if !level {
                        let end = |s: f32| { let q = f.at(0.0, s * f.half[1]); self.w.height.sample(q[0], q[1]) };
                        o.pitch = -((end(1.0) - end(-1.0)) / (2.0 * f.half[1]).max(0.1)).atan().to_degrees();
                    }
                    self.out.objects.push(o);
                }
            }
            for k in 0..here {
                if rng.gen::<f32>() >= want.cars {
                    continue;
                }
                let nose = if rng.gen_bool(0.75) { right } else { right + PI } + if s < 0.0 { PI } else { 0.0 };
                let at = foot.at(x + rng.gen_range(-0.35..0.2) * s, y(k as f32 + 0.5) + rng.gen_range(-0.2..0.2));
                self.car(Self::car_for(role, rng), at, nose, rng.gen_range(-4.0..4.0), None);
            }
        }
        if rng.gen_bool(0.65) {
            if let Some(m) = self.model(path("sign_parking")) {
                let face = self.front_of(&m, super::TownFront::Auto, rng);
                let (o, f) = self.pose(&m, face, foot.at(outer * (wide - 0.25), -deep + 0.2), out + PI, 0.0);
                self.put(o, f);
            }
        }
        if self.g.street_side.lamp_spacing >= 8.0 && self.road_kind(street) < 2 {
            let lamp = self.g.street_side.lamp.clone();
            if let Some(m) = self.model(&lamp) {
                let face = self.front_of(&m, super::TownFront::Auto, rng);
                let x = if rows == 2 { 0.0 } else { -outer * BAY * 0.5 };
                let (o, f) = self.pose(&m, face, foot.at(x, deep - 0.25), out + PI, 0.0);
                self.put(o, f);
            }
        }
    }

    /// The ways into the car parks of one side of a street, from where to where along it.
    pub fn entries(&self, street: usize, side: f32) -> Vec<[f32; 2]> {
        let mut out: Vec<[f32; 2]> = self.lots.iter().filter(|l| l.street == street && l.side == side).map(|l| l.entry).collect();
        out.sort_by(|a, b| a[0].total_cmp(&b[0]));
        out
    }

    /// Keeps poles, lamps, trees and post boxes out of the car parks and the ways into them.
    pub fn keep_entries_free(&mut self) {
        for l in &self.lots {
            let mid = (l.entry[0] + l.entry[1]) * 0.5;
            let (road, back) = (self.net.streets[l.street].half, self.edge(l.street, mid) + 0.4);
            let (c, out) = self.at(l.street, l.side, mid, (road + back) * 0.5);
            self.free.push(l.foot);
            self.free.push(Footprint::new(c, out[0].atan2(out[1]).to_degrees(), [LANE * 0.5, (back - road) * 0.5 + 0.3]));
        }
    }

    /// What stands round a shop, a pub, a station and the like.
    pub fn service_things(&mut self, role: TownRole, yard: &Yard, rng: &mut StdRng) {
        let much = self.g.car_parks.details.clamp(0.0, 1.0);
        if role == TownRole::FireStation && rng.gen::<f32>() < much * 1.2 {
            self.fire_engines(yard, rng);
        }
        for (name, place, most, tenths) in things(role) {
            if rng.gen::<f32>() >= *tenths as f32 / 10.0 * much {
                continue;
            }
            let count = (rng.gen_range(1..=*most) as f32 * (0.5 + much * 0.5)).round().max(1.0) as u32;
            for _ in 0..count {
                let at = match place {
                    Place::Wall(walls, off) => self.by_wall(name, yard, walls, *off, 0.12, rng),
                    Place::Fence => self.by_fence(name, yard, super::yards::Spot::Any, 0.3, 0.3, rng),
                    Place::Before => self.before(name, yard, rng),
                };
                if let (Some(p), "misc_woodtable_outdoor") = (at, *name) {
                    // A sunshade stands through the middle of the table, as on the game's maps.
                    if let Some(m) = self.model(path("misc_sunshade")).filter(|_| rng.gen_bool(0.5)) {
                        let (o, _) = self.pose(&m, 0, p, yard.away(), rng.gen_range(0.0..90.0));
                        self.out.objects.push(o);
                    }
                }
            }
        }
    }

    /// Somewhere between the building and the road, facing the road.
    fn before(&mut self, name: &str, yard: &Yard, rng: &mut StdRng) -> Option<Point> {
        let front = -yard.house[1];
        for _ in 0..10 {
            if yard.y[0] + 0.6 >= front - 0.8 {
                return None;
            }
            // Mostly near the road, where they bar the way.
            let y = yard.y[0] + 0.6 + (front - 1.4 - yard.y[0]).max(0.0) * rng.gen::<f32>().powi(2);
            let at = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), y);
            if self.set(name, yard, at, yard.away() + PI, rng.gen_range(-12.0..12.0), 0.3, rng) {
                return Some(at);
            }
        }
        None
    }

    /// One or two fire engines before the doors of the station, their noses to the road.
    fn fire_engines(&mut self, yard: &Yard, rng: &mut StdRng) {
        let Some(m) = self.model(path(ENGINES[0])) else { return };
        let (x, z) = m.info.footprint();
        let long = x.max(z);
        let [hx, hy] = yard.house;
        let first = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        for (k, s) in [first, -first].into_iter().enumerate() {
            if k == 1 && rng.gen_bool(0.4) {
                break;
            }
            let _ = (0..6).any(|_| {
                let at = yard.at(s * rng.gen_range(0.25..0.75) * hx, -hy - long - rng.gen_range(0.8..3.2));
                // The cab of the model is on its -z side.
                self.car(ENGINES.choose(rng).unwrap(), at, yard.away(), rng.gen_range(-5.0..5.0), Some(&yard.outline))
            });
        }
    }

    /// The ground round a kiosk or garages, which have no plot.
    pub fn small_plot(&self, placed: usize) -> Option<Plot> {
        let p = &self.placed[placed];
        let edge = self.edge(p.street, p.t);
        let (t, d) = ([p.t - p.half - 3.0, p.t + p.half + 3.0], [edge + 0.2, p.back + 3.0]);
        if t[0] < 0.0 || t[1] > self.lengths[p.street] {
            return None;
        }
        let at = |t: f32, d: f32| self.at(p.street, p.side, t, d).0;
        let outline = vec![at(t[0], d[0]), at(t[1], d[0]), at(t[1], d[1]), at(t[0], d[1])];
        let taken = |q: &Point| {
            self.plots.iter().any(|o| crate::shapes::point_in_polygon(&o.outline, q[0], q[1])) || self.net.streets.iter().any(|s| nearest(&s.points, *q).0 < s.half + 0.1)
        };
        (!outline.iter().any(taken)).then_some(Plot { placed, t, d, outline, near: 2 })
    }
}
