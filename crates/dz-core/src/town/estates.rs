//! Housing estates: blocks of flats in rows on a lawn of their own, and petrol stations.
//!
//! Measured on Chernarus, mostly round Chernogorsk: blocks are joined into slabs of 2 to 7, 22.6 m
//! from one middle to the next. The slabs lie parallel, 38 to 50 m from one to the next, with all
//! their entrances to the same side. Paths of narrow pavement run past the entrances, with two
//! benches to a block, 5 m to the left and right of its door. Between the slabs lie sandboxes with
//! seesaws, carousels and benches within 5 to 9 m; bins stand in threes in a pen of low walls, and
//! rows of garages are never far. Estates whose blocks stand freely are laid out in `scattered`.
//!
//! Petrol stations look the same all over the game's maps: the building faces the road, the roof
//! stands lengthways between the two, its middle 15 to 20 m before the building, with three pairs
//! of pumps 6.9 m apart under it, and the sign stands by the road. On maps built by players there
//! are kerbs round the yard and often a garage for repairs in a corner at its back.
use super::data::path;
use super::pavements::{lay_row, Row};
use super::plots::{Builder, Model, Placed, Room};
use super::services::{Lot, BAY, LANE, PITCH};
use super::streets::along;
use super::yards::Yard;
use super::{TownFront, TownRole};
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

/// From the edge of the estate to the first front, and what is left behind the last slab.
const LAWN: f32 = 10.0;
const BEHIND: f32 = 6.0;
/// Beside the slabs: next to the car park, and at the far end.
const ASIDE: f32 = 5.2;
const END: f32 = 2.0;
/// How far the ground of an estate may rise.
pub(super) const RISE: f32 = 7.0;

/// A rectangle beside a street with its own measure: `x` along the street from one of its ends,
/// `y` away from the street.
#[derive(Clone, Copy)]
pub(super) struct Ground {
    pub foot: Footprint,
    pub mirror: f32,
}

impl Ground {
    pub fn at(&self, x: f32, y: f32) -> Point {
        let [hx, hy] = self.foot.half;
        self.foot.at(self.mirror * (x - hx), y - hy)
    }
    /// A direction of its own as an angle from north.
    pub fn towards(&self, x: f32, y: f32) -> f32 {
        let a = self.foot.axes;
        let v = [a[0][0] * self.mirror * x + a[1][0] * y, a[0][1] * self.mirror * x + a[1][1] * y];
        v[0].atan2(v[1])
    }
    /// The part of it from `x0`, `y0` to `x1`, `y1`.
    pub fn part(&self, x: [f32; 2], y: [f32; 2]) -> Footprint {
        Footprint { centre: self.at((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5), axes: self.foot.axes, half: [(x[1] - x[0]) * 0.5, (y[1] - y[0]) * 0.5] }
    }
}

/// How an estate is laid out.
#[derive(Clone, Copy)]
pub(super) struct Plan {
    pub slabs: usize,
    pub blocks: usize,
    /// Rows of bays in its car park.
    pub rows: u32,
    pub wide: f32,
    pub deep: f32,
}

impl Plan {
    /// The width of the strip with the car park and the garages.
    pub fn strip(rows: u32) -> f32 {
        LANE + rows as f32 * BAY + 0.6
    }
}

impl Builder<'_> {
    pub fn place_estates(&mut self, rng: &mut StdRng) {
        let want = self.g.estates.clone();
        let (least, most) = (want.blocks[0].min(want.blocks[1]).max(1), want.blocks[0].max(want.blocks[1]).max(1));
        for _ in 0..want.count {
            if let Some(b) = self.roll_prefab(TownRole::Flats, None, None, rng) {
                if self.place_prefab(b, 0.55, rng) {
                    continue;
                }
            }
            let count = rng.gen_range(least..=most) as usize;
            self.estate(count, rng);
        }
    }

    /// Places along the streets for a rectangle that is `wide` along the street and `deep` away
    /// from it, best first. `out` is how far out it likes to be.
    pub fn grounds(&self, wide: f32, deep: f32, out: f32, rise: f32, roads: impl Fn(usize) -> Option<f32>, rng: &mut StdRng) -> Vec<(f32, usize, f32, f32, Footprint)> {
        let mut spots = Vec::new();
        for i in 0..self.net.streets.len() {
            let Some(bad) = roads(i) else { continue };
            let mut t = wide * 0.5 + 1.0;
            while t < self.lengths[i] - wide * 0.5 - 1.0 {
                for side in [1.0f32, -1.0] {
                    let (centre, away) = self.at(i, side, t, self.edge(i, t) + 0.3 + deep * 0.5);
                    if !self.area.contains(centre) {
                        continue;
                    }
                    let foot = Footprint::new(centre, away[0].atan2(away[1]).to_degrees(), [wide * 0.5, deep * 0.5]);
                    let up = self.unevenness(&foot);
                    if up < rise {
                        spots.push(((self.area.out(centre) - out).abs() + bad + up * 0.03 + rng.gen_range(0.0..0.2), i, side, t, foot));
                    }
                }
                t += 6.0;
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        // On a bend the street reaches into the rectangle: that is left to `fits`.
        spots.retain(|s| self.fits(&s.4, &Room { others: 1.0, road: 0.2, behind: 0.0 }));
        spots
    }

    /// One estate of about `count` blocks of flats.
    fn estate(&mut self, count: usize, rng: &mut StdRng) -> bool {
        let want = self.g.estates.clone();
        let zones = if rng.gen_bool(0.5) { [1, 0, 2] } else { [1, 2, 0] };
        let Some(b) = zones.into_iter().find_map(|z| (0..2).find_map(|road| self.pick_for(TownRole::Flats, z, road, rng))) else { return false };
        let building = self.g.buildings[b].clone();
        let Some(m) = self.model(&building.model) else { return false };
        let face = self.front_of(&m, building.front, rng);
        let (half, deep) = m.half(face);
        // From the middle of one block to that of the next.
        let step = super::data::joined(&building.model).unwrap_or(half * 2.0 + 8.0);
        // From the back of one slab to the front of the next.
        let (near, far) = (want.apart[0].min(want.apart[1]).max(12.0), want.apart[0].max(want.apart[1]).max(12.0));
        let court = rng.gen_range(near..=far);
        if rng.gen::<f32>() < want.scattered && self.scattered_estate(count, (&building.model, &m, face, step), court, rng) {
            return true;
        }
        let mut plans: Vec<Plan> = Vec::new();
        for slabs in 1..=3usize {
            for blocks in 1..=5usize {
                for rows in [2u32, 1] {
                    let wide = Plan::strip(rows) + ASIDE + step * (blocks - 1) as f32 + half * 2.0 + END;
                    let long = LAWN + deep * 2.0 * slabs as f32 + court * (slabs - 1) as f32 + if slabs == 1 { court } else { BEHIND };
                    if wide < 125.0 && long < 130.0 {
                        plans.push(Plan { slabs, blocks, rows, wide, deep: long });
                    }
                }
            }
        }
        // The nearest to the number asked for, of those the squarest.
        let badness = |p: &Plan| (p.slabs * p.blocks).abs_diff(count) as f32 * 2.0 + (p.wide / p.deep).ln().abs() * 1.5 + if p.rows == 1 { 0.8 } else { 0.0 } + if p.slabs * p.blocks > count { 1.0 } else { 0.0 };
        plans.sort_by(|a, b| badness(a).total_cmp(&badness(b)));
        for plan in plans.into_iter().take(14) {
            let spots = self.grounds(plan.wide, plan.deep, 0.55, RISE, |i| (self.road_kind(i) < 2).then_some(0.0), rng);
            let Some(&(_, street, side, t, foot)) = spots.first() else { continue };
            let ground = Ground { foot, mirror: if rng.gen_bool(0.5) { 1.0 } else { -1.0 } };
            self.build_estate(plan, &ground, street, side, t, (&building.model, &m, face, step), court, &want, rng);
            self.kept.push(foot);
            self.free.push(foot);
            self.greens.push(foot);
            return true;
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn build_estate(&mut self, plan: Plan, g: &Ground, street: usize, side: f32, t: f32, block: (&str, &Model, usize, f32), court: f32, want: &super::TownEstates, rng: &mut StdRng) {
        let (_, m, face, step) = block;
        let (half, deep) = m.half(face);
        let strip = Plan::strip(plan.rows);
        let first = strip + ASIDE + half;
        let front = |slab: usize| LAWN + (deep * 2.0 + court) * slab as f32;
        // All blocks have the same entrance, and the path runs right past its steps.
        let (roll, mut steps) = (rng.gen::<f32>(), 0.0f32);
        for slab in 0..plan.slabs {
            let y = front(slab) + deep;
            let long = step * (plan.blocks - 1) as f32;
            let all = g.part([first - half, first + long + half], [y - deep, y + deep]);
            steps = steps.max(self.stand_slab(all, plan.blocks, block, (street, side, t, g), roll));
        }
        self.estate_strip(plan, g, street, side, t, want, rng);
        if want.paths {
            self.estate_paths(plan, g, front, steps.clamp(1.9, LAWN - 3.0), [strip + 3.5, first + step * (plan.blocks - 1) as f32 + half * 0.4]);
        }
        let yard = Yard::open(&g.foot);
        let seat = "misc_bench2";
        // By every entrance.
        for slab in 0..plan.slabs {
            for k in 0..plan.blocks {
                for s in [-5.0f32, 5.0] {
                    if rng.gen::<f32>() < self.g.street_side.benches.max(0.35) {
                        self.set(seat, &yard, g.at(first + step * k as f32 + s, front(slab) - 0.7), g.towards(0.0, -1.0), 0.0, 0.05, rng);
                    }
                }
                if rng.gen_bool(0.4) {
                    self.set("garbage_bin", &yard, g.at(first + step * k as f32 + 3.4, front(slab) - 0.6), g.towards(0.0, -1.0), 0.0, 0.05, rng);
                }
            }
        }
        let far = first + step * (plan.blocks - 1) as f32 + half;
        // The courts: behind each slab but the last, and behind that one when it is the only one.
        for slab in 0..plan.slabs.max(2) - 1 {
            let from = front(slab) + deep * 2.0;
            let to = from + court - if plan.slabs == 1 { 2.0 } else { 6.0 };
            if rng.gen::<f32>() < want.playgrounds {
                self.playground(&yard, g, [strip + 5.0, far], [from + 1.5, to], rng);
            }
        }
        self.estate_lamps(plan, g, front, steps.max(1.9) + 2.4, strip, rng);
        self.estate_trees(plan, g, front, strip, want.trees, rng);
    }

    /// Stands blocks of flats wall to wall on `all`, with the entrances at its -y side. `at` is the
    /// street with its side, the middle of the estate along it, and its ground. Gives how far
    /// the steps of the entrances reach.
    pub fn stand_slab(&mut self, all: Footprint, count: usize, (name, m, face, step): (&str, &Model, usize, f32), at: (usize, f32, f32, &Ground), roll: f32) -> f32 {
        let (street, side, t, g) = at;
        let (half, deep) = m.half(face);
        let away = all.axes[1][0].atan2(all.axes[1][1]);
        // One level for the whole slab: under its middle lies a stain no one sees, which carries
        // the levelled ground.
        if self.g.ground.flatten && self.unevenness(&all) > 0.25 {
            if let Some(s) = self.model(path("wreck_decal_small1")) {
                let (o, _) = self.pose(&s, 0, all.centre, away, 0.0);
                self.out.objects.push(o);
                self.out.pads.push((self.out.objects.len() - 1, all.half));
            }
        }
        let mut steps = 0.0f32;
        for k in 0..count {
            let p = all.at(step * (k as f32 - (count - 1) as f32 * 0.5), 0.0);
            let (o, f) = self.pose(m, face, p, away + PI, 0.0);
            if let (_, Some(e)) = self.put_on_level(o, f, name, roll) {
                let near = e.corners().iter().map(|p| all.local(*p)[1]).fold(f32::MAX, f32::min);
                steps = steps.max(-all.half[1] - near);
            }
            let l = g.foot.local(p);
            let near = self.edge(street, t) + l[1] + g.foot.half[1];
            self.placed.push(Placed { role: TownRole::Flats, street, side, t: t + self.runs(street, t, g) * l[0], half, front: near - deep, back: near + deep, foot: f });
        }
        steps
    }

    /// Whether the `x` of a ground runs along the street or against it.
    pub(super) fn runs(&self, street: usize, t: f32, g: &Ground) -> f32 {
        let d = along(&self.net.streets[street].points, t).1;
        (g.foot.axes[0][0] * d[0] + g.foot.axes[0][1] * d[1]).signum()
    }

    /// The car park by the street, the bins beside it and the garages at its end.
    #[allow(clippy::too_many_arguments)]
    pub fn estate_strip(&mut self, plan: Plan, g: &Ground, street: usize, side: f32, t: f32, want: &super::TownEstates, rng: &mut StdRng) {
        let strip = Plan::strip(plan.rows);
        let garage = self.garage().filter(|_| plan.rows == 2 && rng.gen::<f32>() < want.garages);
        let room = plan.deep - 3.0;
        // A garage row is entered from the lane beside it.
        let row = garage.as_ref().map(|(m, face, _)| m.half(*face));
        let rows = row.map_or(0, |(w, _)| (((room - 14.0 - 5.0) / (w * 2.0 + 0.6)).floor().max(0.0) as usize).min(3));
        let left = room - row.map_or(0.0, |(w, _)| rows as f32 * (w * 2.0 + 0.6)) - if rows > 0 { 2.0 } else { 4.0 };
        let blocks = (plan.slabs * plan.blocks) as f32;
        let per = ((left - 0.9) / PITCH).floor().min((blocks * 5.0 / plan.rows as f32).max(4.0)).max(3.0) as u32;
        let deep = per as f32 * PITCH + 0.9;
        let foot = g.part([0.2, strip - 0.2], [0.0, deep]);
        let runs = self.runs(street, t, g);
        let parks = self.g.car_parks.clone();
        self.mark_bays(TownRole::Flats, street, &foot, &foot, per * plan.rows, per, plan.rows, -g.mirror, &parks, rng);
        // The lane, along the street.
        let x = if plan.rows == 2 { strip * 0.5 } else { BAY + 0.2 + LANE * 0.5 };
        let on_street = |x: f32| t + g.mirror * runs * (x - plan.wide * 0.5);
        let (a, b, mid) = (on_street(0.2), on_street(strip - 0.2), on_street(x));
        self.lots.push(Lot { street, side, t: [a.min(b), a.max(b)], entry: [mid - LANE * 0.5, mid + LANE * 0.5], foot, before: None });
        self.free.push(foot);
        let mut y = deep + 1.0;
        if let (Some((m, face, name)), Some((w, d))) = (garage, row) {
            for _ in 0..rows {
                let (o, f) = self.pose(&m, face, g.at(d + 0.4, y + w), g.towards(1.0, 0.0), 0.0);
                self.put_on_level(o, f, &name, 0.0);
                if self.g.ground.flatten && self.unevenness(&f) > 0.25 {
                    self.out.pads.push((self.out.objects.len() - 1, f.half));
                }
                y += w * 2.0 + 0.6;
            }
            if rows > 0 {
                let drive = g.part([d * 2.0 + 0.4, strip], [deep, y]);
                self.drives.push((street, drive));
                self.free.push(drive);
            }
        }
        // The bins stand beside it.
        let yard = Yard::open(&g.foot);
        self.bin_pen(&yard, g.at(strip + 1.3, (deep * 0.5).min(8.0)), g.towards(-1.0, 0.0), rng);
    }

    fn garage(&mut self) -> Option<(Model, usize, String)> {
        let b = self.g.buildings.iter().find(|b| b.role == TownRole::Garage && super::data::stem(&b.model).contains("garage_row_small")).or_else(|| self.g.buildings.iter().find(|b| b.role == TownRole::Garage && b.weight > 0.0))?.clone();
        let m = self.model(&b.model)?;
        let face = b.front.side().unwrap_or_else(|| (0..4).max_by(|a, c| m.fronts[*a].total_cmp(&m.fronts[*c])).unwrap());
        // Wide rows would reach over the lane.
        (m.half(face).1 < 5.6).then_some((m, face, b.model))
    }

    /// A path from the street along the car park, and one past the entrances of every slab.
    fn estate_paths(&mut self, plan: Plan, g: &Ground, front: impl Fn(usize) -> f32, steps: f32, x: [f32; 2]) {
        let names = [self.g.street_side.pavement_narrow.clone(), self.g.street_side.pavement.clone(), super::data::pavements(self.g.region)[1].clone()];
        let Some(row) = names.iter().filter(|n| !n.trim().is_empty()).find_map(|n| self.pavement_row(n)) else { return };
        let line = |slab: usize| front(slab) - steps - row.back();
        let last = line(plan.slabs - 1);
        self.path(&row, g, [x[0], 0.0], [x[0], last + row.back()], [1.0, 0.0]);
        for slab in 0..plan.slabs {
            self.path(&row, g, [x[0] + row.back(), line(slab)], [x[1], line(slab)], [0.0, 1.0]);
        }
    }

    /// A straight path with its kerb from `a` to `b` and its back towards `back`.
    fn path(&mut self, row: &Row, g: &Ground, a: [f32; 2], b: [f32; 2], back: [f32; 2]) {
        let (p, q) = (g.at(a[0], a[1]), g.at(b[0], b[1]));
        let long = (q[0] - p[0]).hypot(q[1] - p[1]);
        if long < 1.0 {
            return;
        }
        let n = (long / 0.5).ceil() as usize;
        let line: Vec<Point> = (0..=n).map(|k| { let s = k as f32 / n as f32; [p[0] + (q[0] - p[0]) * s, p[1] + (q[1] - p[1]) * s] }).collect();
        let to = { let a = g.towards(back[0], back[1]); [a.sin(), a.cos()] };
        // On its right, or on its left.
        let side = if (q[1] - p[1]) * to[0] - (q[0] - p[0]) * to[1] > 0.0 { 1.0 } else { -1.0 };
        let mut laid = Vec::new();
        lay_row(row, &line, side, &mut laid);
        self.out.objects.extend(laid.into_iter().map(|(o, _)| o));
        let w = row.back();
        let mid = [(p[0] + q[0]) * 0.5 + to[0] * w * 0.5, (p[1] + q[1]) * 0.5 + to[1] * w * 0.5];
        self.free.push(Footprint::new(mid, (q[0] - p[0]).atan2(q[1] - p[1]).to_degrees(), [w * 0.5, long * 0.5]));
    }

    /// Sandboxes, a seesaw and a carousel with benches round them, and a small football pitch
    /// where the court is long enough.
    pub fn playground(&mut self, yard: &Yard, g: &Ground, x: [f32; 2], y: [f32; 2], rng: &mut StdRng) {
        let mid = (y[0] + y[1]) * 0.5;
        let long = x[1] - x[0];
        let pitch = long > 46.0;
        // The pitch takes the end away from the car park.
        let play = if pitch { [x[0], x[1] - 30.0] } else { x };
        let c = if play[1] - play[0] > 24.0 { rng.gen_range(play[0] + 11.0..play[1] - 11.0) } else { (play[0] + play[1]) * 0.5 };
        self.set("misc_sandbox", yard, g.at(c, mid), g.towards(0.0, 1.0), 0.0, 0.3, rng);
        if rng.gen_bool(0.45) {
            self.set("misc_sandbox", yard, g.at(c + 6.4, mid), g.towards(0.0, 1.0), 0.0, 0.3, rng);
        }
        for (name, spots) in [("misc_seesaw", [[-6.0f32, -2.0f32], [-0.5, 5.6]]), ("misc_carousel_small", [[-6.4, 3.4], [2.0, -5.6]]), ("misc_seesaw", [[-8.0, -2.0], [1.0, 5.8]])] {
            let [a, b] = if rng.gen_bool(0.5) { spots[0] } else { spots[1] };
            if rng.gen_bool(0.75) {
                self.set(name, yard, g.at(c + a, mid + b), g.towards(1.0, 0.0), rng.gen_range(-12.0..12.0), 0.5, rng);
            }
        }
        let seat = "misc_bench2";
        for [dx, dy] in [[-2.2f32, 7.4f32], [3.0, 7.4], [-2.2, -7.4], [3.0, -7.4], [11.0, 0.0], [-10.4, 0.6]] {
            if rng.gen_bool(0.6) {
                // They look at the sandbox.
                let look = if dx.abs() > 9.0 { [-dx, 0.0] } else { [0.0, -dy] };
                self.set(seat, yard, g.at(c + dx, mid + dy), g.towards(look[0], look[1]), 0.0, 0.3, rng);
            }
        }
        self.set("garbage_bin", yard, g.at(c + 0.6, mid + 7.5), g.towards(0.0, -1.0), 0.0, 0.1, rng);
        if pitch {
            let (a, b) = (x[1] - 26.0, x[1] - 1.0);
            for (at, look) in [(a, 1.0f32), (b, -1.0)] {
                self.set("misc_football_gate", yard, g.at(at, mid), g.towards(look, 0.0), 0.0, 0.3, rng);
            }
            self.free.push(g.part([a, b], [mid - 6.0, mid + 6.0]));
        }
    }

    fn estate_lamps(&mut self, plan: Plan, g: &Ground, front: impl Fn(usize) -> f32, off: f32, strip: f32, rng: &mut StdRng) {
        if self.g.street_side.lamp_spacing < 8.0 {
            return;
        }
        let lamp = self.g.street_side.lamp.clone();
        let Some(m) = self.model(&lamp).or_else(|| self.model(path("lamp_city1"))) else { return };
        for slab in 0..plan.slabs {
            // On the lawn before the path.
            let y = front(slab) - off;
            let mut x = strip + 8.0;
            while x < plan.wide - 3.0 {
                let face = self.front_of(&m, TownFront::Auto, rng);
                let (o, f) = self.pose(&m, face, g.at(x, y), g.towards(0.0, 1.0), 0.0);
                if !self.site.solids.hit(&f, 0.1) && !self.free.hit(&f, 0.0) {
                    self.put(o, f);
                }
                x += 27.0;
            }
        }
    }

    /// Trees on the lawns: along the street, round the courts and at the edges.
    fn estate_trees(&mut self, plan: Plan, g: &Ground, front: impl Fn(usize) -> f32, strip: f32, share: f32, rng: &mut StdRng) {
        let kinds = [*super::yards::SHADE.choose(rng).unwrap(), *super::yards::SHADE.choose(rng).unwrap()];
        let outline = g.foot.corners().to_vec();
        let mut rows: Vec<(f32, [f32; 2])> = vec![(2.2, [strip + 5.0, plan.wide - 3.0])];
        for slab in 0..plan.slabs {
            let back = if slab + 1 < plan.slabs { front(slab + 1) - 7.5 } else { plan.deep - 2.0 };
            rows.push((back, [strip + 5.0, plan.wide - 3.0]));
            if slab + 1 < plan.slabs || plan.slabs == 1 {
                rows.push((back - 15.5, [strip + 5.0, plan.wide - 3.0]));
            }
        }
        rows.push((plan.deep - 2.4, [3.0, strip]));
        for (y, [a, b]) in rows {
            let mut t = a + rng.gen_range(0.0..5.0);
            while t < b {
                if rng.gen::<f32>() < share {
                    let p = g.at(t + rng.gen_range(-1.0..1.0), y + rng.gen_range(-0.9..0.9));
                    self.plant(kinds[usize::from(rng.gen_bool(0.25))], p, 3.2, Some(&outline), rng);
                }
                t += rng.gen_range(7.5..11.0);
            }
        }
    }

    // ---------------------------------------------------------------- petrol stations

    pub fn place_petrol(&mut self, rng: &mut StdRng) {
        for _ in 0..self.g.services.petrol_stations {
            if let Some(b) = self.roll_prefab(TownRole::PetrolStation, None, None, rng) {
                if self.place_prefab(b, 0.7, rng) {
                    continue;
                }
            }
            self.petrol_station(rng);
        }
    }

    fn petrol_station(&mut self, rng: &mut StdRng) -> bool {
        let Some(b) = [1, 2, 0].into_iter().find_map(|z| (0..3).find_map(|road| self.pick_for(TownRole::PetrolStation, z, road, rng))) else { return false };
        let building = self.g.buildings[b].clone();
        let Some(m) = self.model(&building.model) else { return false };
        let face = self.front_of(&m, building.front, rng);
        let (half, deep) = m.half(face);
        // The other parts of the same station, or else those of Chernarus.
        let part = |b: &mut Self, name: &str| {
            let own = building.model.to_ascii_lowercase();
            let own = own.contains("fuelstation_build").then(|| own.replace("fuelstation_build", &format!("fuelstation_{name}")));
            own.and_then(|p| b.model(&p)).or_else(|| b.model(path(&format!("fuelstation_{name}"))))
        };
        let (shed, feed, sign) = (part(self, "shed"), part(self, "feed"), part(self, "sign"));
        // Layout measured on ChernarusPlus (19 stations) and BalticRusMap (5 stations):
        // The canopy (`fuelstation_shed`) runs PARALLEL to the main road so drivers pull in from
        // either end along the road, with 3 pairs of pumps spaced 6.9 m along the road under it.
        // The station shop stands behind the canopy facing the pumps (or to the side on Livonia),
        // with 2x medium fuel tanks + gas tank, repair garage/workshop, industrial rear/side
        // fencing, side parking bays, waste pen, lamps, oil stains and resting tables.
        let side_layout = self.g.region == super::TownRegion::Livonia && rng.gen_bool(0.5);
        let (roof_long, roof_deep) = shed.as_ref().map_or((9.0, 3.0), |s| { let (x, z) = s.info.footprint(); (x.max(z), x.min(z)) });
        let mid = (roof_deep + 7.2).max(11.0);
        let front = (mid + roof_deep + 9.2).max(mid + 12.6);
        let repair = self.model(path("repair_center")).filter(|_| self.g.car_parks.details > 0.0 && rng.gen_bool(0.7));
        let (wide, long) = (
            (roof_long * 2.0 + if side_layout { 28.0 } else { 26.0 }).max(46.0),
            (front + deep * 2.0 + 9.5).max(if repair.is_some() { front + 16.5 } else { front + 14.0 }),
        );
        let there = self.placed.iter().filter(|p| p.role == TownRole::PetrolStation).map(|p| p.foot.centre).collect::<Vec<_>>();
        let spread = self.area.radius;
        let roads = |k: usize| (0..3).any(|z| self.lists.contains_key(&(TownRole::PetrolStation, z, self.road_kind(k)))).then(|| if self.net.streets[k].level == 0 { 0.0 } else { 0.8 + self.road_kind(k) as f32 * 0.4 });
        let mut spots = self.grounds(wide, long, 0.7, 5.0, roads, rng);
        let (wide, long) = if spots.is_empty() {
            let (w2, l2) = ((wide * 0.84).max(38.0), (long * 0.88).max(34.0));
            spots = self.grounds(w2, l2, 0.7, 5.0, roads, rng);
            (w2, l2)
        } else {
            (wide, long)
        };
        // Not two next to each other.
        let near = |f: &Footprint| there.iter().map(|q| (q[0] - f.centre[0]).hypot(q[1] - f.centre[1])).fold(f32::MAX, f32::min);
        spots.sort_by(|a, b| (a.0 + (1.0 - near(&a.4) / spread).max(0.0)).total_cmp(&(b.0 + (1.0 - near(&b.4) / spread).max(0.0))));
        let Some(&(_, street, side, t, foot)) = spots.first() else { return false };
        let g = Ground { foot, mirror: if rng.gen_bool(0.5) { 1.0 } else { -1.0 } };
        // Level all over: cars turn here.
        if let Some(s) = self.model(path("wreck_decal_small1")) {
            let (o, _) = self.pose(&s, 0, foot.centre, g.towards(0.0, 1.0), 0.0);
            self.out.objects.push(o);
            if self.g.ground.flatten && self.unevenness(&foot) > 0.1 {
                self.out.pads.push((self.out.objects.len() - 1, foot.half));
            }
        }
        let off = if side_layout {
            (roof_long + deep + 4.5).min(wide * 0.5 - deep - 2.2) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 }
        } else if repair.is_some() {
            rng.gen_range(2.5..4.5f32) * if rng.gen_bool(0.5) { 1.0 } else { -1.0 }
        } else {
            rng.gen_range(-2.5..2.5f32)
        };
        let (b_at, b_dir) = if side_layout {
            (g.at(wide * 0.5 + off, mid + 2.0), g.towards(-off.signum(), 0.0))
        } else {
            (g.at(wide * 0.5 + off, front + deep), g.towards(0.0, -1.0))
        };
        let (o, f) = self.pose(&m, face, b_at, b_dir, 0.0);
        self.put_on_level(o, f, &building.model, 0.0);
        let near = self.edge(street, t);
        self.placed.push(Placed { role: TownRole::PetrolStation, street, side, t, half: wide * 0.5, front: near + front, back: near + front + deep * 2.0, foot: f });
        if let Some(s) = &shed {
            // Canopy aligned PARALLEL to the road (ChernarusPlus & BalticRus standard).
            let (x, z) = s.info.footprint();
            let (o, _) = self.pose(s, usize::from(x > z), g.at(wide * 0.5, mid), g.towards(1.0, 0.0), 0.0);
            self.out.objects.push(o);
        }
        if let Some(p) = &feed {
            let (x, z) = p.info.footprint();
            let double = rng.gen_bool(0.8);
            for k in [-1.0f32, 0.0, 1.0] {
                for s in if double { &[-1.3f32, 1.3][..] } else { &[0.0][..] } {
                    let flip = if *s > 0.0 { PI } else { 0.0 };
                    let (o, f) = self.pose(p, usize::from(x > z), g.at(wide * 0.5 + k * 6.9, mid + s), g.towards(1.0, 0.0) + flip, 0.0);
                    self.put(o, f);
                }
                // Oil stain beside each pump bay along the drive-through lanes.
                self.litter("wreck_decal_small1", g.at(wide * 0.5 + k * 6.9, mid + 2.8), g.towards(1.0, 0.0));
            }
        }
        if let Some(s) = &sign {
            // Its face looks along the road, for those who drive by. Livonia often puts two signs,
            // one at each end of the forecourt.
            let (x, z) = s.info.footprint();
            let two_signs = self.g.region == super::TownRegion::Livonia && rng.gen_bool(0.6);
            if two_signs {
                for sx in [2.5f32, wide - 2.5] {
                    let (o, f) = self.pose(s, usize::from(z > x), g.at(sx, 1.2), g.towards(1.0, 0.0), 0.0);
                    self.put(o, f);
                }
            } else {
                let (o, f) = self.pose(s, usize::from(z > x), g.at(wide * 0.5, 1.1), g.towards(1.0, 0.0), 0.0);
                self.put(o, f);
            }
        }
        // Two wide ways in, one on each side of the sign/canopy, so cars drive straight through
        // parallel to the road.
        let runs = self.runs(street, t, &g);
        for s in [-1.0f32, 1.0] {
            let at = t + s * (wide * 0.30);
            let half = g.part(if s * g.mirror * runs > 0.0 { [wide * 0.5, wide] } else { [0.0, wide * 0.5] }, [0.0, long]);
            self.lots.push(Lot { street, side, t: [t + s * wide * 0.25 - wide * 0.25, t + s * wide * 0.25 + wide * 0.25], entry: [at - 4.0, at + 4.0], foot: half, before: None });
        }
        let ways = [-1.0f32, 1.0].map(|s| { let at = t + s * (wide * 0.30); [at - 4.0, at + 4.0] });
        self.lot_kerbs(&foot, street, side, &ways, 0.4);
        // Rear & side industrial perimeter wall/fence (ChernarusPlus & BalticRus signature),
        // keeping the entire street front open for the two drive-through entries.
        if self.g.plots.fenced > 0.0 {
            let wall_choice = *["wall_cncsmall_8", "wall_fen1_5", "wall_feng_3"].choose(rng).unwrap();
            if self.model(path(wall_choice)).is_some() {
                let perim = [
                    g.at(0.6, 5.5),
                    g.at(0.6, long - 0.6),
                    g.at(wide - 0.6, long - 0.6),
                    g.at(wide - 0.6, 5.5),
                ];
                let fg = crate::library::FenceGen {
                    model: path(wall_choice).into(),
                    join_corners: true,
                    follow_slope: true,
                    fill_with_shorter: true,
                    seed: rng.gen(),
                    ..Default::default()
                };
                let mut wall_objs = Vec::new();
                for o in crate::gen::fence_objects(self.w, self.db, &perim, &fg) {
                    let mpath = self.w.objects.models[o.model as usize].path.clone();
                    let wf = Footprint::of(&o, &self.db.get(&mpath));
                    if !self.site.solids.hit(&wf, 0.2) && self.off_roads(&wf, 0.4) {
                        wall_objs.push((o, wf));
                    }
                }
                for (o, wf) in wall_objs {
                    self.put(o, wf);
                }
            }
        }
        if let Some(m) = repair {
            let face = self.front_of(&m, TownFront::Auto, rng);
            let (w, d) = m.half(face);
            let x = if off > 0.0 { w + 1.8 } else { wide - w - 1.8 };
            let (o, f) = self.pose(&m, face, g.at(x, (long - d - 1.8).max(front + d)), g.towards(0.0, -1.0), 0.0);
            if !self.site.solids.hit(&f, 0.6) {
                self.put_on_level(o, f, path("repair_center"), 0.0);
            }
        } else if self.g.car_parks.details > 0.0 {
            // Smaller station variant: workshop1 + shed_m3 on the side (Chernarus & BalticRus).
            if let Some(m) = self.model(path("workshop1")) {
                let face = self.front_of(&m, TownFront::Auto, rng);
                let (w, d) = m.half(face);
                let x = if off > 0.0 { w + 2.0 } else { wide - w - 2.0 };
                let (o, f) = self.pose(&m, face, g.at(x, (long - d - 2.0).max(front + d)), g.towards(0.0, -1.0), 0.0);
                if !self.site.solids.hit(&f, 0.5) {
                    self.put_on_level(o, f, path("workshop1"), 0.0);
                }
            }
        }
        // Dedicated side parking bay strip (4 stalls with lines & sign, clear of the drive-through lane).
        if self.g.car_parks.share > 0.0 && wide >= 42.0 {
            let side_x = if off > 0.0 { [1.8, 12.2] } else { [wide - 12.2, wide - 1.8] };
            let p_foot = g.part(side_x, [4.0, (front - 2.0).max(16.0)]);
            let parks = self.g.car_parks.clone();
            if !self.site.solids.hit(&p_foot, 0.4) {
                self.mark_bays(TownRole::PetrolStation, street, &p_foot, &p_foot, 4, 4, 1, if off > 0.0 { -1.0 } else { 1.0 }, &parks, rng);
            }
        }
        self.petrol_things(&g, [wide, front, mid, long], [off, half, deep], rng);
        self.kept.push(foot);
        self.free.push(foot);
        true
    }

    /// What is left standing at a petrol station.
    fn petrol_things(&mut self, g: &Ground, [wide, front, mid, long]: [f32; 4], [off, half, deep]: [f32; 3], rng: &mut StdRng) {
        let yard = Yard::open(&g.foot);
        let c = wide * 0.5;
        let much = self.g.car_parks.details.clamp(0.0, 1.0);
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let door = g.towards(0.0, -1.0);
        for (name, x, share) in [("garbage_bin", half - 0.4, 0.85f32), ("misc_bench2", -half + 1.0, 0.55)] {
            if has(share, rng) {
                self.set(name, &yard, g.at(c + off + x, front - 0.6), door, 0.0, 0.0, rng);
            }
        }
        if has(0.75, rng) {
            // A table or two under a sunshade with plastic chairs, where drivers rest.
            let s = if off > 0.0 { 1.0f32 } else { -1.0 };
            let (tx, _) = self.model(path("misc_woodtable_outdoor")).map(|m| m.info.footprint()).unwrap_or((1.1, 0.9));
            let c_off = tx.max(1.0) + 0.65;
            for k in 0..rng.gen_range(1..=2) {
                let p = g.at(c + off + s * (half + 2.8), front - 0.4 + k as f32 * 3.8);
                if self.set("misc_woodtable_outdoor", &yard, p, door, rng.gen_range(-6.0..6.0), 0.3, rng) {
                    if let Some(m) = self.model(path("misc_sunshade")).filter(|_| rng.gen_bool(0.7)) {
                        let (o, _) = self.pose(&m, 0, p, door, rng.gen_range(0.0..90.0));
                        self.out.objects.push(o);
                    }
                    for cs in [-1.0f32, 1.0] {
                        self.set("misc_chair_plastic", &yard, g.at(c + off + s * (half + 2.8) + cs * c_off, front - 0.4 + k as f32 * 3.8), door + cs * FRAC_PI_2, rng.gen_range(-15.0..15.0), 0.05, rng);
                    }
                }
            }
        }
        // Fuel storage compound (opposite side from repair_center, well inside the perimeter wall):
        // 2x medium fuel tanks (`tank_medium_stairs` / `tank_medium`) + small gas tank + shed_m3.
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        if has(0.95, rng) {
            let tank = if rng.gen_bool(0.7) { "tank_medium_stairs" } else { "tank_medium" };
            let tx = if off > 0.0 { wide - 6.8 } else { 6.8 };
            for row in 0..2 {
                let ty = (long - 5.0 - row as f32 * 5.2).max(front - 1.0);
                let _ = self.set(tank, &yard, g.at(tx, ty), g.towards(0.0, -1.0), 0.0, 0.25, rng)
                    || self.set("tank_medium", &yard, g.at(tx, ty), g.towards(0.0, -1.0), 0.0, 0.25, rng)
                    || self.set(tank, &yard, g.at(c - off, long - 4.2 - row as f32 * 4.5), g.towards(1.0, 0.0), 0.0, 0.25, rng);
            }
            self.set("tank_small_gas", &yard, g.at(if off > 0.0 { wide - 4.0 } else { 4.0 }, (front - 5.0).max(8.0)), g.towards(0.0, -1.0), 0.0, 0.2, rng);
        }
        if has(0.8, rng) && wide > 24.0 {
            let bx = if off > 0.0 { wide - 5.5 } else { 5.5 };
            self.bin_pen(&yard, g.at(bx, (mid + 3.5).min(front - 3.5)), g.towards(if off > 0.0 { -1.0 } else { 1.0 }, 0.0), rng);
        }
        if has(0.5, rng) {
            let sx = if off > 0.0 { 5.0 } else { wide - 5.0 };
            self.set("shed_m3", &yard, g.at(sx, (front - 2.0).max(mid + 4.0)), g.towards(if off > 0.0 { 1.0 } else { -1.0 }, 0.0), 0.0, 0.3, rng);
        }
        for (k, (name, share)) in [("tank_small_gas", 0.65f32), ("misc_pallets3", 0.65), ("garbage_container", 0.65), ("misc_tirepile_large", 0.45), ("misc_pallet", 0.55), ("garbage_pile3", 0.45)].into_iter().enumerate() {
            if has(share, rng) {
                let s = if k % 2 == 0 { first } else { -first };
                let x = c + off + s * (half + 2.2 + (k / 2) as f32 * 2.8);
                self.set(name, &yard, g.at(x, (front + deep + rng.gen_range(1.0..2.8)).min(long - 2.4)), door, rng.gen_range(-6.0..6.0), 0.2, rng);
            }
        }
        // Livonia evacuation roadblock checkpoint variant (65% on Livonia, 20% elsewhere).
        let roadblock_share = if self.g.region == super::TownRegion::Livonia { 0.65 } else { 0.2 };
        if rng.gen::<f32>() < roadblock_share * much {
            for (k, name) in [(-2, "roadblock_pillbox"), (-1, "roadblock_cncblocks_long"), (0, "roadblock_table"), (1, "roadblock_bags_curve"), (2, "roadblock_cncblock")] {
                self.set(name, &yard, g.at(c + k as f32 * 3.6, 3.2 + (k as f32).abs() * 0.4), door, rng.gen_range(-12.0..12.0), 0.2, rng);
            }
            self.set("sign_roadblock_stop", &yard, g.at(c - 8.5, 2.2), door, 0.0, 0.1, rng);
        }
        // Forecourt oil stains & cracked concrete decals (58-83% on real maps).
        if wide > 6.5 && front > 3.5 {
            for _ in 0..rng.gen_range(2..=5) {
                if has(0.8, rng) {
                    let p = g.at(rng.gen_range(3.5..wide - 3.5), rng.gen_range(3.5..front.max(4.5)));
                    let dec = if rng.gen_bool(0.5) { "wreck_decal_small2" } else { super::data::like_on(self.g.region, "decal_damage_long6") };
                    self.litter(dec, p, rng.gen_range(0.0..2.0 * PI));
                }
            }
        }
        // Cars pulled up alongside the pumps, parallel to the canopy & road.
        for s in [-1.0f32, 1.0] {
            if rng.gen::<f32>() < self.g.car_parks.cars * 1.8 {
                let nose = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                self.car(super::services::CARS.choose(rng).unwrap(), g.at(c + rng.gen_range(-7.5..7.5), mid + s * 3.6), g.towards(nose, 0.0), rng.gen_range(-5.0..5.0), None);
            }
        }
        // Forecourt lamps in 4 corners of the hardstand (ChernarusPlus & BalticRus).
        if self.g.street_side.lamp_spacing >= 8.0 {
            let lamp = self.g.street_side.lamp.clone();
            if let Some(m) = self.model(&lamp) {
                for (lx, ly, dir) in [
                    (1.8f32, 4.5f32, g.towards(1.0, 0.0)),
                    (wide - 1.8, 4.5, g.towards(-1.0, 0.0)),
                    (1.8, front - 1.5, g.towards(1.0, 0.0)),
                    (wide - 1.8, front - 1.5, g.towards(-1.0, 0.0)),
                ] {
                    let face = self.front_of(&m, TownFront::Auto, rng);
                    let (o, f) = self.pose(&m, face, g.at(lx, ly), dir, 0.0);
                    if !self.site.solids.hit(&f, 0.1) {
                        self.put(o, f);
                    }
                }
            }
        }
    }
}
