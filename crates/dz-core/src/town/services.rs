//! Car parks beside shops, stations and the like, and what stands round them.
//!
//! Measured on Chernarus and Livonia: bays are drawn with the 5 m lines of a football pitch
//! (`misc_football_line`), 3 to 3.5 m apart, mostly 4 to 14 in a car park, in one row or in two
//! with a lane between them. A car is left in every fourth or fifth bay. Tables and sunshades
//! stand by the walls of pubs, pallets and crates behind shops, fire engines 3 to 4 m in front
//! of fire stations with their noses to the road, concrete blocks and sandbags before police
//! stations, tyres and crates round garages.
//!
//! On maps built by players the big shops stand 30 to 40 m from the street with the car park
//! before them: a row of bays along the street, a lane, and a shorter row before the shop with
//! slanted lines where nobody may park. Kerbs lie round it, and goods are delivered behind.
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
const KERB: &str = "sidewalk3_border";
/// From how many square metres on a shop stands behind its car park.
const BIG: f32 = 250.0;
/// Metres of pavement between a car park and the shop behind it.
const WALK: f32 = 2.4;
/// Metres left beside a building for the way to the yard behind it.
const DRIVE: f32 = 5.4;
/// Metres from one line to the next, the length of a bay and the width of the lane.
pub(super) const PITCH: f32 = 3.25;
pub(super) const BAY: f32 = 5.0;
pub(super) const LANE: f32 = 5.6;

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
    /// The building that stands behind it, and how far from the middle of the road it ends.
    pub before: Option<(usize, f32)>,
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
            ("garbage_container2_closed", Wall(&[2, 1, 3], 0.4), 1, 3), ("misc_pallets3", Wall(&[2, 2, 1, 3], 0.4), 2, 7), ("misc_boxwooden", Wall(&[2], 0.15), 3, 6), ("misc_pallet", Wall(&[1, 2, 3], 0.4), 2, 5),
            ("garbage_bin2", Wall(&[0], 0.15), 1, 8), ("misc_pallets1", Fence, 1, 4), ("misc_woodtable_outdoor", Wall(&[1, 3], 1.2), 1, 2),
        ],
        TownRole::Pub => &[
            ("misc_woodtable_outdoor", Wall(&[0, 1, 3], 0.8), 2, 7), ("garbage_bin2", Wall(&[0, 1, 3], 0.15), 1, 7), ("garbage_container2_closed", Wall(&[2], 0.4), 1, 5), ("misc_pallets3", Wall(&[2], 0.4), 1, 4),
            ("misc_boxwooden", Wall(&[1, 2, 3], 0.15), 2, 4), ("misc_table", Wall(&[2, 3], 1.0), 1, 2),
        ],
        TownRole::Kiosk => &[("garbage_bin2", Wall(&[0, 1, 3], 0.1), 1, 8), ("misc_boxwooden", Wall(&[2], 0.1), 1, 4), ("misc_woodtable_outdoor", Wall(&[1, 3], 0.7), 1, 4)],
        TownRole::Clinic => &[("misc_bench1", Wall(&[1, 2, 3], 0.2), 2, 5), ("misc_pallets1", Wall(&[2], 0.5), 1, 2)],
        TownRole::Police => &[
            ("roadblock_cncblock", Before, 3, 6), ("roadblock_bags_long", Before, 1, 4), ("garbage_bin2", Wall(&[0], 0.15), 1, 7), ("misc_pallets3", Wall(&[1, 2, 3], 0.4), 1, 4),
            ("misc_concreteblock1", Fence, 2, 3),
        ],
        TownRole::FireStation => &[
            ("misc_pallets3", Wall(&[1, 2, 3], 0.4), 2, 7), ("tank_small_rusty", Wall(&[1, 3], 0.8), 1, 5), ("misc_tire", Wall(&[1, 2, 3], 0.3), 3, 6),
            ("misc_boxwooden", Wall(&[1, 2, 3], 0.15), 2, 5), ("misc_pallet", Fence, 2, 6),
        ],
        TownRole::School => &[("misc_bench2", Wall(&[0, 0, 1, 2, 3], 0.2), 5, 10), ("garbage_bin2", Wall(&[0, 0, 2], 0.15), 2, 8), ("misc_woodtable_outdoor", Wall(&[2], 2.0), 2, 5)],
        TownRole::Office => &[
            ("garbage_bin2", Wall(&[0], 0.15), 1, 7), ("garbage_container2_closed", Wall(&[2], 0.4), 2, 6), ("misc_woodtable_outdoor", Wall(&[1, 2, 3], 1.5), 2, 5), ("misc_pallets3", Wall(&[2], 0.4), 1, 4),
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

    /// The same on a street.
    pub fn car_on_road(&mut self, name: &str, at: Point, towards: f32, turn: f32) {
        let Some(m) = self.model(path(name)) else { return };
        let (x, z) = m.info.footprint();
        let (o, f) = self.pose(&m, usize::from(x > z), at, towards, turn);
        if !self.site.solids.hit(&f, 0.3) {
            self.put(o, f);
        }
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
                if !self.fits(&foot, &Room { others: 0.6, road: 0.1, behind: 0.0 }) || self.unevenness(&foot) > 2.2 {
                    continue;
                }
                // Which way along the street the x of the car park runs.
                let along_street = { let d = super::streets::along(&self.net.streets[street].points, c).1; (foot.axes[0][0] * d[0] + foot.axes[0][1] * d[1]).signum() };
                self.mark_bays(role, street, &foot, &foot, n, per, rows, dir * along_street, &want, rng);
                let lane = if rows == 2 { c } else { c - dir * (BAY * 0.5) };
                self.kept.push(foot);
                self.free.push(foot);
                self.lots.push(Lot { street, side, t: [c - wide * 0.5, c + wide * 0.5], entry: [lane - LANE * 0.5, lane + LANE * 0.5], foot, before: None });
                self.lot_kerbs(&foot, street, side, &[[lane - LANE * 0.5, lane + LANE * 0.5]], 0.0);
                return Some(c + wide * 0.5);
            }
        }
        None
    }

    /// Stands a big shop back from the street with its car park before it. Gives whether there
    /// was room.
    pub fn shop_behind_cars(&mut self, b: usize, street: usize, side: f32, t: f32, rng: &mut StdRng) -> bool {
        let super::TownBuilding { model, role, front, .. } = self.g.buildings[b].clone();
        if self.road_kind(street) == 2 {
            return false;
        }
        let Some(m) = self.model(&model) else { return false };
        let face = self.front_of(&m, front, rng);
        let (half, deep) = m.half(face);
        let area = 4.0 * half * deep;
        if area < BIG {
            return false;
        }
        let want = self.g.car_parks.clone();
        let most = want.bays[0].max(want.bays[1]).max(6);
        let count = ((area / bays(role).1 * rng.gen_range(0.8..1.25)).round() as u32).clamp(want.bays[0].clamp(6, most), most);
        let lot_deep = LANE + BAY * 2.0 + 0.2;
        let behind = super::surroundings::ground_behind(role, area);
        let edge = self.edge(street, t);
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        for (per, behind) in [(count.div_ceil(2), behind), (count.div_ceil(2), behind * 0.6), (3, behind * 0.6)] {
            let row = per as f32 * PITCH + 0.9;
            let long = LANE + row;
            // The way in leads on past the shop to its yard.
            let wide = long.max(half * 2.0 + DRIVE);
            if t - wide * 0.5 < 1.0 || t + wide * 0.5 > self.lengths[street] - 1.0 {
                continue;
            }
            let front = 0.2 + lot_deep + WALK;
            let all = front + deep * 2.0 + behind;
            let (centre, out) = self.at(street, side, t, edge + 0.1 + all * 0.5);
            let away = out[0].atan2(out[1]);
            let room = Room { others: 1.5, road: 0.1, behind: 0.0 };
            if !self.fits(&Footprint::new(centre, away.to_degrees(), [wide * 0.5, all * 0.5]), &room) {
                continue;
            }
            let lot = Footprint::new(self.at(street, side, t, edge + 0.2 + lot_deep * 0.5).0, away.to_degrees(), [long * 0.5, lot_deep * 0.5]);
            if self.unevenness(&lot) > 2.2 {
                continue;
            }
            // From the end with the way in to the other one, seen along the street.
            let d = super::streets::along(&self.net.streets[street].points, t).1;
            let (dir, on) = (first, [-first * d[0], -first * d[1]]);
            let turned = Footprint { centre: lot.centre, axes: [out, on], half: [lot_deep * 0.5, long * 0.5] };
            let rows = Footprint { centre: turned.at(0.0, LANE * 0.5), half: [lot_deep * 0.5, row * 0.5], ..turned };
            let n = (per * 2).saturating_sub(rng.gen_range(0..=2u32.min(per - 2)));
            self.mark_bays(role, street, &rows, &turned, n, per, 2, -1.0, &want, rng);
            let mid = t + dir * (long - LANE) * 0.5;
            let entry = [mid - LANE * 0.5, mid + LANE * 0.5];
            self.lot_kerbs(&lot, street, side, &[entry], 0.0);
            let own = self.placed.len();
            self.kept.push(lot);
            self.free.push(lot);
            self.lots.push(Lot { street, side, t: [t - long * 0.5, t + long * 0.5], entry, foot: lot, before: Some((own, edge + 0.2 + lot_deep)) });
            let at = t - dir * (wide * 0.5 - half).min(DRIVE * 0.5);
            let (o, f) = self.pose(&m, face, self.at(street, side, at, edge + front + deep).0, (-out[0]).atan2(-out[1]), 0.0);
            self.put_building(o, f, &model, rng);
            let yard = edge + 0.4 + lot_deep;
            let far = edge + front + deep * 2.0 + behind;
            self.grounds.push((own, Footprint::new(self.at(street, side, t, (yard + far) * 0.5).0, away.to_degrees(), [wide * 0.5, (far - yard) * 0.5])));
            self.lands.insert(own, [t - wide * 0.5, t + wide * 0.5]);
            self.placed.push(super::plots::Placed { role, street, side, t: at, half, front: edge + front, back: edge + front + deep * 2.0, foot: f });
            return true;
        }
        false
    }

    /// On which side of a building there is room for a way to the yard behind it, which reaches
    /// `far` metres from the edge of the road. Gives its ground too.
    pub fn way_beside(&self, street: usize, side: f32, t: f32, half: f32, far: f32, rng: &mut StdRng) -> Option<(f32, Footprint)> {
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        [first, -first].into_iter().find_map(|s| {
            let c = t + s * (half + DRIVE * 0.5 + 0.1);
            if c < DRIVE || c > self.lengths[street] - DRIVE {
                return None;
            }
            let (centre, out) = self.at(street, side, c, self.edge(street, c) + 0.3 + far * 0.5);
            let f = Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [DRIVE * 0.5, far * 0.5]);
            self.fits(&f, &Room { others: 0.6, road: 0.2, behind: 0.0 }).then_some((s, f))
        })
    }

    /// Keeps the way beside building `k` free, and a strip of garden on its other side.
    pub fn keep_way(&mut self, k: usize, (s, way): (f32, Footprint)) {
        let p = self.placed[k].clone();
        let mut land = [p.t - p.half, p.t + p.half];
        land[usize::from(s > 0.0)] += s * DRIVE;
        self.grounds.push((k, way));
        for wide in [7.0f32, 4.0, 2.0] {
            let c = p.t - s * (p.half + wide * 0.5);
            let (centre, out) = self.at(p.street, p.side, c, (p.front + p.back) * 0.5);
            let f = Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [wide * 0.5 - 0.1, (p.back - p.front) * 0.5]);
            if c > wide && c < self.lengths[p.street] - wide && self.fits(&f, &Room { others: 0.5, road: 0.3, behind: 0.0 }) {
                self.grounds.push((k, f));
                land[usize::from(s < 0.0)] -= s * wide;
                break;
            }
        }
        self.lands.insert(k, land);
    }

    /// Kerbs round a piece of asphalt by a street, `inside` its border, open where one drives in.
    pub fn lot_kerbs(&mut self, foot: &Footprint, street: usize, side: f32, entries: &[[f32; 2]], inside: f32) {
        if !self.g.car_parks.kerbs || self.road_kind(street) == 2 {
            return;
        }
        let Some(m) = self.model(path(KERB)) else { return };
        let level = self.g.ground.flatten && self.unevenness(foot) > 0.01;
        let c = foot.grown(-inside).corners();
        let line = &self.net.streets[street].points;
        let sides: Vec<(Point, Point)> = (0..4).map(|k| (c[k], c[(k + 1) % 4])).collect();
        let far = |(a, b): &(Point, Point)| nearest(line, [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]).0;
        let front = (0..4).min_by(|a, b| far(&sides[*a]).total_cmp(&far(&sides[*b]))).unwrap();
        for (k, (a, b)) in sides.iter().enumerate() {
            let long = (b[0] - a[0]).hypot(b[1] - a[1]);
            let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            // The stretches between the ways in.
            let mut open: Vec<[f32; 2]> = entries.iter().filter(|_| k == front).map(|e| {
                let u = e.map(|t| { let p = self.at(street, side, t, 0.0).0; (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] });
                [u[0].min(u[1]), u[0].max(u[1])]
            }).collect();
            open.sort_by(|x, y| x[0].total_cmp(&y[0]));
            open.push([long, long]);
            let mut from = 0.0;
            for [stop, on] in open {
                let run = stop.min(long) - from;
                if run > 2.0 {
                    let n = (run / 4.0 - 0.1).ceil().max(1.0) as usize;
                    for i in 0..n {
                        // The last ones overlap a little where the stretch is no multiple of 4 m.
                        let s = if n == 1 { run * 0.5 } else { 2.0 + (run - 4.0) * i as f32 / (n - 1) as f32 } + from;
                        let p = [a[0] + d[0] * s, a[1] + d[1] * s];
                        // Its face looks at the asphalt.
                        let look = (foot.centre[0] - p[0]) * d[1] - (foot.centre[1] - p[1]) * d[0];
                        let to = if look > 0.0 { d[1].atan2(-d[0]) } else { (-d[1]).atan2(d[0]) };
                        let (mut o, f) = self.pose(&m, 0, p, to, 0.0);
                        if !level {
                            let h = |s: f32| { let q = f.at(s * 1.9, 0.0); self.w.height.sample(q[0], q[1]) };
                            o.roll = ((h(1.0) - h(-1.0)) / 3.8).atan().to_degrees();
                        }
                        self.out.objects.push(o);
                    }
                }
                from = on.max(from);
            }
        }
    }

    /// The lines, the cars, the sign and the lamp of a car park. With one row its bays lie on
    /// the side `outer`, away from the building. `whole` is all of its ground, with the same axes.
    #[allow(clippy::too_many_arguments)]
    pub fn mark_bays(&mut self, role: TownRole, street: usize, foot: &Footprint, whole: &Footprint, n: u32, per: u32, rows: u32, outer: f32, want: &super::TownCarParks, rng: &mut StdRng) {
        let [wide, deep] = foot.half;
        let out = foot.axes[1][0].atan2(foot.axes[1][1]);
        let right = foot.axes[0][0].atan2(foot.axes[0][1]);
        // An oil stain in the middle, which also carries the levelled ground. The lines are flat
        // and would sink into the smallest bump.
        let level = self.g.ground.flatten && self.unevenness(whole) > 0.01;
        if let Some(m) = self.model(path("wreck_decal_small1")) {
            let (o, _) = self.pose(&m, 0, whole.centre, out, 0.0);
            self.out.objects.push(o);
            if level {
                // First, so that it gives way to the ground under buildings.
                self.out.pads.insert(0, (self.out.objects.len() - 1, whole.half));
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
                // Slanted lines where the shorter row leaves room, and one where it ends.
                for k in here..per.min(here + 3) {
                    for (at, turn) in [(k as f32 + 0.5, 32.0f32), (k as f32 + 1.0, 0.0)] {
                        let (mut o, _) = self.pose(m, 0, foot.at(x, y(at)), right, turn);
                        o.elevation = 0.025;
                        self.out.objects.push(o);
                    }
                }
            }
            for k in 0..here {
                if rng.gen::<f32>() >= want.cars {
                    continue;
                }
                let nose = if rng.gen_bool(0.75) { right } else { right + PI } + if s < 0.0 { PI } else { 0.0 };
                let at = foot.at(x + rng.gen_range(-0.35..0.2) * s, y(k as f32 + 0.5) + rng.gen_range(-0.2..0.2));
                if self.car(Self::car_for(role, rng), at, nose, rng.gen_range(-4.0..4.0), None) && rng.gen_bool(0.4) {
                    self.litter("wreck_decal_small1", at, nose);
                }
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
            // The car parks of big shops have tall lamps with arms to both sides.
            let lamp = if role == TownRole::Shop && rows == 2 && n >= 12 { path("lamp_city3").to_string() } else { self.g.street_side.lamp.clone() };
            if let Some(m) = self.model(&lamp).or_else(|| self.model(&self.g.street_side.lamp.clone())) {
                let face = self.front_of(&m, super::TownFront::Auto, rng);
                let x = if rows == 2 { 0.0 } else { -outer * BAY * 0.5 };
                let (o, f) = self.pose(&m, face, foot.at(x, deep - 0.25), out + PI, 0.0);
                self.put(o, f);
            }
        }
        if role == TownRole::Shop {
            for _ in 0..n / 4 {
                if rng.gen::<f32>() < want.details * 0.8 {
                    self.litter("garbage_groundsq_3m", foot.at(rng.gen_range(-wide + 1.8..wide - 1.8), rng.gen_range(-deep + 1.8..(deep - 1.8).max(-deep + 1.9))), rng.gen_range(0.0..PI));
                }
            }
        }
        if self.road_kind(street) < 2 && want.details > 0.0 && rng.gen::<f32>() < want.details * 0.7 {
            let dec = super::data::like_on(self.g.region, "decal_damage_long6");
            self.litter(dec, foot.at(rng.gen_range(-wide * 0.5..wide * 0.5), rng.gen_range(-deep * 0.5..deep * 0.5)), out + rng.gen_range(-0.2..0.2));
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
        (!outline.iter().any(taken)).then_some(Plot { placed, house: self.placed[placed].clone(), t, d, outline, near: 2 })
    }
}
