//! What stands in the yards, and the fences round them.
use super::data::path;
use super::plots::{Builder, Plot};
use super::streets::length;
use super::TownRole;
use crate::footprint::{Footprint, Point};
use crate::library::{FenceGen, FenceOpening, OpeningKind};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

const SHEDS: [&str; 10] = ["shed_w1", "shed_w2", "shed_w3", "shed_w4", "shed_w5", "shed_w6", "shed_m1", "shed_m3", "shed_m2", "shed_m4"];
const FRUIT: [&str; 6] = ["t_malusdomestica_2s", "t_malusdomestica_3s", "t_pyruscommunis_2s", "t_pyruscommunis_3s", "t_prunusdomestica_2s", "t_malusdomestica_1s"];
const SHADE: [&str; 5] = ["t_fagussylvatica_2s", "t_fraxinusexcelsior_2s", "t_betulapendula_2s", "t_quercusrobur_2s", "t_juglansregia_2s"];
const BUSHES: [&str; 4] = ["b_prunusspinosa_1s", "b_corylusavellana_1f", "b_sambucusnigra_1s", "b_rosacanina_2s"];
const CARS: [&str; 9] = ["wreck_sed01_aban1_white", "wreck_sed01_aban1_wine", "wreck_sed01_aban2_black", "wreck_sed02_aban1_red", "wreck_sed02_aban2_grey", "wreck_hb01_aban1_blue", "wreck_hb01_aban2_green", "wreck_hb02_aban1_red", "wreck_hb02_aban2_blue"];

/// A yard seen from its house: x to the right of someone looking out of the back, y towards the
/// back of the plot, both from the middle of the house.
pub(super) struct Yard {
    centre: Point,
    right: Point,
    back: Point,
    /// Half the width and half the depth of the house.
    house: [f32; 2],
    /// How far the plot reaches: left, right, front, back.
    x: [f32; 2],
    y: [f32; 2],
    outline: Vec<Point>,
    /// The side with room for a car, -1 or 1, and the middle of the way in.
    drive: Option<f32>,
}

impl Yard {
    fn at(&self, x: f32, y: f32) -> Point {
        [self.centre[0] + self.right[0] * x + self.back[0] * y, self.centre[1] + self.right[1] * x + self.back[1] * y]
    }
    /// Where the back of the plot is, as an angle from north.
    fn away(&self) -> f32 {
        self.back[0].atan2(self.back[1])
    }
}

impl Builder<'_> {
    fn yard(&self, plot: &Plot) -> Yard {
        let p = &self.placed[plot.placed];
        // Of a farm the yard is the whole plot, with no house in it.
        let (_, out) = self.at(p.street, p.side, p.t, 0.0);
        let f = &p.foot;
        let (mut back, mut best, mut deep) = (out, f32::MIN, 0);
        for (k, a) in f.axes.iter().enumerate() {
            for s in [1.0f32, -1.0] {
                let d = s * (a[0] * out[0] + a[1] * out[1]);
                if d > best {
                    (back, best, deep) = ([a[0] * s, a[1] * s], d, k);
                }
            }
        }
        let right = [back[1], -back[0]];
        let local = |q: &Point| { let (dx, dz) = (q[0] - f.centre[0], q[1] - f.centre[1]); (dx * right[0] + dz * right[1], dx * back[0] + dz * back[1]) };
        let (mut x, mut y) = ([f32::MAX, f32::MIN], [f32::MAX, f32::MIN]);
        for q in &plot.outline {
            let (a, b) = local(q);
            (x, y) = ([x[0].min(a), x[1].max(a)], [y[0].min(b), y[1].max(b)]);
        }
        let house = [f.half[1 - deep], f.half[deep]];
        let (left, on_right) = (-house[0] - x[0], x[1] - house[0]);
        let wide = left.max(on_right);
        let drive = (wide >= 3.6).then(|| if on_right >= left { house[0] + (on_right * 0.5).min(3.2) } else { -house[0] - (left * 0.5).min(3.2) });
        Yard { centre: f.centre, right, back, house, x, y, outline: plot.outline.clone(), drive }
    }

    /// Stands a thing in a yard with its front towards `towards`, unless something is there.
    #[allow(clippy::too_many_arguments)]
    fn set(&mut self, name: &str, yard: &Yard, at: Point, towards: f32, turn: f32, room: f32, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(path(name)) else { return false };
        let side = self.front_of(&m, super::TownFront::Auto, rng);
        let (o, f) = self.pose(&m, side, at, towards, turn);
        let inside = f.grown(0.35).corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
        if !inside || self.site.solids.hit(&f, room) || self.free.hit(&f, 0.0) || self.unevenness(&f) > 0.35 * f.reach().max(1.5) {
            return false;
        }
        self.put(o, f);
        true
    }

    /// A tree or bush: only its trunk takes up ground, but its crown keeps off the walls.
    fn plant(&mut self, name: &str, at: Point, crown: f32, outline: Option<&[Point]>, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(path(name)) else { return false };
        let trunk = Footprint::new(at, 0.0, [0.4, 0.4]);
        if outline.is_some_and(|o| !trunk.grown(0.3).corners().iter().all(|c| crate::shapes::point_in_polygon(o, c[0], c[1]))) || self.site.solids.hit(&trunk, crown) || self.free.hit(&trunk, 0.2) || !self.off_roads(&trunk, 0.8) {
            return false;
        }
        let (mut o, _) = self.pose(&m, 0, at, 0.0, rng.gen_range(0.0..360.0));
        (o.x, o.z) = (at[0], at[1]);
        o.scale = rng.gen_range(0.85..1.12);
        self.put(o, trunk);
        true
    }

    /// Against a wall of the house: 0 the front, 1 the right, 2 the back, 3 the left.
    fn by_wall(&mut self, name: &str, yard: &Yard, walls: &[usize], off: f32, room: f32, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(path(name)) else { return false };
        for _ in 0..8 {
            let wall = *walls.choose(rng).unwrap();
            // Its front looks away from the wall.
            let side = self.front_of(&m, super::TownFront::Auto, rng);
            let (wide, deep) = m.half(side);
            let [hx, hy] = yard.house;
            let (reach, away) = if wall % 2 == 0 { (hx, hy) } else { (hy, hx) };
            if reach < wide {
                continue;
            }
            let s = rng.gen_range(-(reach - wide)..=(reach - wide));
            let d = away + off + deep;
            let (x, y, dir) = match wall { 0 => (s, -d, PI), 1 => (d, s, FRAC_PI_2), 2 => (s, d, 0.0), _ => (-d, s, -FRAC_PI_2) };
            if self.set(name, yard, yard.at(x, y), yard.away() + dir, 0.0, room, rng) {
                return true;
            }
        }
        false
    }

    pub fn fill_yards(&mut self, rng: &mut StdRng) {
        let plots = std::mem::take(&mut self.plots);
        for plot in &plots {
            let role = self.placed[plot.placed].role;
            let yard = self.yard(plot);
            if !matches!(role, TownRole::Farm) {
                self.keep_ways_free(plot, &yard);
            }
            match role {
                TownRole::Home => self.home_yard(&yard, 1.0, rng),
                TownRole::Terrace => self.home_yard(&yard, 0.45, rng),
                TownRole::Flats => self.flats_yard(&yard, rng),
                TownRole::Church | TownRole::School => self.green_yard(&yard, rng),
                TownRole::Farm => {}
                _ => self.front_yard(&yard, rng),
            }
        }
        self.plots = plots;
        self.fill_square(rng);
    }

    /// The way from the road to the house and to the back of the yard stays open.
    fn keep_ways_free(&mut self, plot: &Plot, yard: &Yard) {
        let angle = yard.away().to_degrees();
        let front = -yard.house[1];
        let depth = front - yard.y[0];
        if depth > 0.5 {
            self.free.push(Footprint::new(yard.at(0.0, front - depth * 0.5), angle, [0.8, depth * 0.5]));
        }
        if let Some(x) = yard.drive {
            let to = 0.0f32.max(front + 4.0);
            self.free.push(Footprint::new(yard.at(x, (yard.y[0] + to) * 0.5), angle, [1.1, (to - yard.y[0]) * 0.5]));
        }
        let _ = plot;
    }

    /// A yard with sheds, animals, trees and a garden, as round the houses of the game's maps.
    /// `full` is less than 1 for the small yards of city houses.
    fn home_yard(&mut self, yard: &Yard, full: f32, rng: &mut StdRng) {
        let want = self.g.yards.clone();
        let away = yard.away();
        let [hx, hy] = yard.house;
        let behind = yard.y[1] - hy;
        let ground = (yard.x[1] - yard.x[0]) * behind.max(0.0);
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * full;
        // Sheds stand 4 to 6 m from the house, square to it, most of them behind it.
        let sheds = if has(want.sheds, rng) { 1 + usize::from(ground > 350.0 && rng.gen_bool(0.4)) } else { 0 };
        for _ in 0..sheds {
            let name = *SHEDS.choose(rng).unwrap();
            for _ in 0..16 {
                let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
                let edge = if side > 0.0 { yard.x[1] } else { yard.x[0] };
                // In a corner by the side fence, its door to the house or across the yard.
                let x = edge - side * rng.gen_range(3.0..5.5);
                let y = hy + rng.gen_range(5.0..13.0f32).min((behind - 3.0).max(5.0));
                let towards = if rng.gen_bool(0.65) { away + PI } else { away - FRAC_PI_2 * side };
                if self.set(name, yard, yard.at(x, y), towards, rng.gen_range(-2.5..2.5), 2.5, rng) {
                    break;
                }
            }
        }
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < want.sheds * 0.18 * full) {
            // A garage at the end of the drive.
            self.set("garage_small", yard, yard.at(x, hy + rng.gen_range(2.0..7.0)), away + PI, 0.0, 1.0, rng);
        }
        let anywhere = |rng: &mut StdRng, from: f32, to: f32| -> Point {
            let y = hy + behind * rng.gen_range(from..to);
            yard.at(rng.gen_range(yard.x[0] * 0.92..yard.x[1] * 0.92), y)
        };
        let quarter = |rng: &mut StdRng| [PI, FRAC_PI_2, -FRAC_PI_2].choose(rng).copied().unwrap();
        if has(want.toilets, rng) {
            for _ in 0..8 {
                let side = if rng.gen_bool(0.5) { yard.x[1] - 1.8 } else { yard.x[0] + 1.8 };
                if self.set("misc_toilet_dry", yard, yard.at(side, hy + behind * rng.gen_range(0.55..0.93)), away + PI, rng.gen_range(-4.0..4.0), 1.0, rng) {
                    break;
                }
            }
        }
        if has(want.animals, rng) {
            for name in ["misc_chickencoop", "misc_hutch"] {
                if rng.gen_bool(0.6) {
                    let _ = (0..8).any(|_| { let (p, q) = (anywhere(rng, 0.25, 0.85), quarter(rng)); self.set(name, yard, p, away + q, rng.gen_range(-3.0..3.0), 1.0, rng) });
                }
            }
        }
        if has(want.animals * 0.4, rng) {
            let x = yard.drive.map_or(hx + 1.5, |d| d + 2.6 * d.signum());
            self.set("misc_doghouse", yard, yard.at(x, -hy * 0.3), away + PI, rng.gen_range(-12.0..12.0), 0.5, rng);
        }
        if has(want.gardens, rng) && behind > 11.0 {
            let name = if rng.gen_bool(0.7) { "misc_greenhouse" } else { "misc_polytunnel" };
            let _ = (0..10).any(|_| { let (p, q) = (anywhere(rng, 0.45, 0.9), quarter(rng)); self.set(name, yard, p, away + q, rng.gen_range(-2.0..2.0), 1.4, rng) });
            if rng.gen_bool(0.12) {
                let p = anywhere(rng, 0.5, 0.9);
                self.set("misc_boogieman", yard, p, away + PI, 0.0, 1.5, rng);
            }
        }
        if has(want.tanks, rng) {
            self.by_wall("tank_small_gas", yard, &[1, 2, 3], 0.9, 0.5, rng);
        }
        if has(want.wood, rng) {
            self.by_wall("misc_woodreserve", yard, &[1, 2, 3], 0.05, 0.0, rng);
            if rng.gen_bool(0.35) {
                let p = anywhere(rng, 0.05, 0.4);
                if self.set("misc_woodblock", yard, p, away, rng.gen_range(0.0..360.0), 0.8, rng) && rng.gen_bool(0.6) {
                    let near = [p[0] + rng.gen_range(-2.5..2.5), p[1] + rng.gen_range(-2.5..2.5)];
                    self.set("misc_woodpile1", yard, near, away, rng.gen_range(0.0..360.0), 0.3, rng);
                }
            }
        }
        if has(want.seats, rng) {
            if rng.gen_bool(0.55) {
                self.by_wall("misc_bench3", yard, &[0, 0, 1, 2, 3], 0.05, 0.05, rng);
            }
            if rng.gen_bool(0.5) {
                let p = anywhere(rng, 0.05, 0.45);
                if self.set("misc_woodtable_outdoor", yard, p, away, rng.gen_range(-15.0..15.0), 0.9, rng) && rng.gen_bool(0.35) {
                    let near = [p[0] + rng.gen_range(-3.5..3.5), p[1] + rng.gen_range(-3.5..3.5)];
                    self.set("misc_sunshade", yard, near, away, rng.gen_range(0.0..360.0), 0.2, rng);
                }
            }
        }
        if has(want.animals * 0.12, rng) {
            let p = anywhere(rng, 0.1, 0.5);
            self.set("misc_well", yard, p, away, rng.gen_range(0.0..360.0), 1.5, rng);
        }
        if has(want.bins, rng) {
            let x = yard.drive.map_or(hx * 0.6, |d| d - 2.0 * d.signum());
            self.set("garbage_bin", yard, yard.at(x, yard.y[0] + 1.0), away + PI, rng.gen_range(-20.0..20.0), 0.1, rng);
        }
        if has(want.rubbish, rng) {
            let p = anywhere(rng, 0.1, 0.95);
            let name = *["garbage_pile1", "garbage_pile3", "misc_timbers1", "misc_pallets1"].choose(rng).unwrap();
            self.set(name, yard, p, away, rng.gen_range(0.0..360.0), 0.4, rng);
        }
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < want.wrecks * full) {
            // Left standing in the drive.
            let free = std::mem::take(&mut self.free);
            let nose = if rng.gen_bool(0.5) { 0.0 } else { PI };
            self.set(CARS.choose(rng).unwrap(), yard, yard.at(x, -hy + rng.gen_range(1.0..5.0)), away + nose, rng.gen_range(-6.0..6.0), 0.3, rng);
            self.free = free;
        }
        if has(want.trees, rng) {
            let count = ((ground / 110.0) * rng.gen_range(0.4..1.2)).round().clamp(1.0, 9.0) as usize;
            // Most orchards grow one or two kinds.
            let kinds = [*FRUIT.choose(rng).unwrap(), *FRUIT.choose(rng).unwrap()];
            for k in 0..count {
                let _ = (0..6).any(|_| { let p = anywhere(rng, 0.2, 0.96); self.plant(kinds[k % 2], p, 2.6, Some(&yard.outline), rng) });
            }
            if rng.gen_bool(0.2) {
                let p = anywhere(rng, 0.4, 0.95);
                self.plant(SHADE.choose(rng).unwrap(), p, 4.5, Some(&yard.outline), rng);
            }
        }
        if has(want.bushes, rng) {
            let kind = *BUSHES.choose(rng).unwrap();
            for _ in 0..rng.gen_range(1..=5) {
                // Along the fence.
                let side = rng.gen_range(0..3);
                let p = match side { 0 => yard.at(yard.x[0] + 1.3, hy + behind * rng.gen_range(0.0..1.0)), 1 => yard.at(yard.x[1] - 1.3, hy + behind * rng.gen_range(0.0..1.0)), _ => yard.at(rng.gen_range(yard.x[0]..yard.x[1]), yard.y[1] - 1.3) };
                self.plant(kind, p, 0.9, Some(&yard.outline), rng);
            }
        }
    }

    /// Round blocks of flats: benches by the entrance, bins by the road, a playground and trees
    /// behind.
    fn flats_yard(&mut self, yard: &Yard, rng: &mut StdRng) {
        let away = yard.away();
        let [hx, hy] = yard.house;
        for s in [-1.0f32, 1.0] {
            if rng.gen::<f32>() < self.g.street_side.benches {
                self.set("misc_bench2", yard, yard.at(s * rng.gen_range(3.0..hx.max(4.0)), -hy - 2.4), away + PI, 0.0, 0.3, rng);
            }
        }
        let kinds = ["garbage_container", "garbage_container_glass", "garbage_container_paper", "garbage_container_plastic"];
        let x = yard.drive.unwrap_or(hx * 0.7);
        for k in 0..rng.gen_range(1..=3) {
            self.set(kinds[k], yard, yard.at(x + (k as f32 - 1.0) * 1.7, yard.y[0] + 1.6), away + PI, rng.gen_range(-4.0..4.0), 0.1, rng);
        }
        if yard.y[1] - hy > 12.0 && rng.gen_bool(0.7) {
            let y = hy + rng.gen_range(6.0..9.0);
            for (k, name) in ["misc_sandbox", "misc_carousel_small", "misc_seesaw", "misc_bench1"].iter().enumerate() {
                self.set(name, yard, yard.at((k as f32 - 1.5) * 5.0, y + rng.gen_range(-1.5..1.5)), away + PI, rng.gen_range(-15.0..15.0), 0.8, rng);
            }
        }
        for _ in 0..rng.gen_range(2..=5) {
            let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(-hy..yard.y[1].max(-hy + 1.0)));
            self.plant(SHADE.choose(rng).unwrap(), p, 4.5, Some(&yard.outline), rng);
        }
        if rng.gen::<f32>() < self.g.yards.wrecks * 2.0 {
            let p = yard.at(-x, -hy - 1.0);
            self.set(CARS.choose(rng).unwrap(), yard, p, away + FRAC_PI_2, rng.gen_range(-5.0..5.0), 0.4, rng);
        }
    }

    /// Churches and schools stand among old trees.
    fn green_yard(&mut self, yard: &Yard, rng: &mut StdRng) {
        let kind = *SHADE.choose(rng).unwrap();
        let round = length(&yard.outline);
        let mut t = rng.gen_range(2.0..6.0);
        while t < round {
            let (p, d) = super::streets::along(&yard.outline, t);
            let inwards = [p[0] - d[1] * 2.2, p[1] + d[0] * 2.2];
            let other = [p[0] + d[1] * 2.2, p[1] - d[0] * 2.2];
            let at = if crate::shapes::point_in_polygon(&yard.outline, inwards[0], inwards[1]) { inwards } else { other };
            if rng.gen_bool(0.75) {
                self.plant(kind, at, 4.0, Some(&yard.outline), rng);
            }
            t += rng.gen_range(8.0..12.0);
        }
        for s in [-1.0f32, 1.0] {
            self.set("misc_bench1", yard, yard.at(s * 2.6, -yard.house[1] - 3.0), yard.away() - s * FRAC_PI_2, 0.0, 0.3, rng);
        }
    }

    /// In front of shops, pubs and offices.
    fn front_yard(&mut self, yard: &Yard, rng: &mut StdRng) {
        let away = yard.away();
        let share = self.g.street_side.benches;
        let hy = yard.house[1];
        if rng.gen::<f32>() < share {
            self.by_wall("misc_bench2", yard, &[0], 0.2, 0.05, rng);
        }
        if rng.gen::<f32>() < share {
            self.by_wall("garbage_bin", yard, &[0, 1, 3], 0.2, 0.05, rng);
        }
        if rng.gen::<f32>() < share * 0.7 {
            self.set("misc_noticeboard1", yard, yard.at(yard.house[0] * 0.8, yard.y[0] + 0.8), away + PI, 0.0, 0.2, rng);
        }
        if rng.gen_bool(0.6) {
            self.by_wall("garbage_container", yard, &[1, 2, 3], 0.5, 0.2, rng);
        }
        if rng.gen::<f32>() < self.g.yards.wrecks * 2.0 {
            let free = std::mem::take(&mut self.free);
            let x = yard.drive.unwrap_or(yard.x[1]);
            self.set(CARS.choose(rng).unwrap(), yard, yard.at(x, -hy * 0.4), away, rng.gen_range(-5.0..5.0), 0.3, rng);
            self.free = free;
        }
        for _ in 0..rng.gen_range(0..=2) {
            let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(hy..yard.y[1].max(hy + 0.1)));
            self.plant(SHADE.choose(rng).unwrap(), p, 4.0, Some(&yard.outline), rng);
        }
    }

    /// A monument in the middle of the square with benches and trees round it.
    fn fill_square(&mut self, rng: &mut StdRng) {
        let Some(q) = self.square else { return };
        self.free = Default::default();
        let half = q.half[0];
        let away = q.axes[1][0].atan2(q.axes[1][1]);
        let outline = q.corners().to_vec();
        let yard = Yard { centre: q.centre, right: q.axes[0], back: q.axes[1], house: [0.0; 2], x: [-half, half], y: [-half, half], outline: outline.clone(), drive: None };
        let monument = *["monument_war1", "statue_general", "misc_fountain", "monument_war2"].choose(rng).unwrap();
        self.set(monument, &yard, q.centre, away + PI, 0.0, 0.5, rng);
        let ring = (half * 0.55).max(6.0);
        for k in 0..8 {
            let a = away + k as f32 * PI / 4.0;
            let p = [q.centre[0] + a.sin() * ring, q.centre[1] + a.cos() * ring];
            // Benches look at the middle, with trees between them.
            if k % 2 == 0 {
                self.set("misc_bench2", &yard, p, a + PI, 0.0, 0.3, rng);
                let bin = [p[0] + a.cos() * 1.7, p[1] - a.sin() * 1.7];
                self.set("garbage_bin", &yard, bin, a + PI, 0.0, 0.1, rng);
            }
        }
        let mut t = 4.0;
        let round: Vec<Point> = q.grown(-3.0).corners().iter().copied().chain([q.grown(-3.0).corners()[0]]).collect();
        while t < length(&round) {
            let (p, _) = super::streets::along(&round, t);
            // The side of the road stays open.
            if q.local(p)[1] > -half + 6.0 {
                self.plant("misc_tree_pavement1", p, 2.4, None, rng);
            }
            t += 8.0;
        }
        self.set("misc_noticeboard2", &yard, yard.at(half * 0.7, -half + 1.2), away + PI, 0.0, 0.2, rng);
        self.set("misc_advertcolumn", &yard, yard.at(-half * 0.7, -half + 2.2), away + PI, 0.0, 0.2, rng);
    }

    /// Fences round the plots, each border fenced once, with a gate to the road.
    pub fn fence_plots(&mut self, rng: &mut StdRng) {
        let want = self.g.plots.clone();
        let fences: Vec<&super::TownFence> = want.fences.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).collect();
        if fences.is_empty() || want.fenced <= 0.0 {
            return;
        }
        let plots = std::mem::take(&mut self.plots);
        let mut laid: Vec<Vec<Point>> = Vec::new();
        for plot in &plots {
            let role = self.placed[plot.placed].role;
            let share = match role {
                TownRole::Home => 1.0,
                TownRole::Terrace => 0.4,
                TownRole::Church | TownRole::School | TownRole::Farm => 1.2,
                TownRole::Clinic | TownRole::Police => 0.5,
                TownRole::Flats | TownRole::Office => 0.0,
                _ => 0.3,
            };
            if rng.gen::<f32>() > want.fenced * share {
                continue;
            }
            let front = rng.gen::<f32>() < want.front_fence || matches!(role, TownRole::Church | TownRole::School);
            let pool: Vec<&&super::TownFence> = fences.iter().filter(|f| f.street || !front).collect();
            let Some(fence) = pool.choose_weighted(rng, |f| f.weight).ok().copied().or_else(|| fences.first()).copied() else { continue };
            let yard = self.yard(plot);
            let (line, gate) = self.fence_line(plot, &yard, front, role);
            if line.len() < 2 {
                continue;
            }
            let mut openings = Vec::new();
            if let Some(at) = gate {
                let mut opening = FenceOpening { gate: true, at, width: if role == TownRole::Farm { 6.5 } else { 3.2 }, ..Default::default() };
                if fence.gate.trim().is_empty() || role == TownRole::Farm {
                    opening.set_kind(OpeningKind::Gap, false);
                } else {
                    (opening.model, opening.width) = (fence.gate.clone(), 0.0);
                }
                openings.push(opening);
            }
            let g = FenceGen { model: fence.model.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true, one_fence_on_shared_borders: true, laid_before: laid.clone(), openings, seed: rng.gen(), ..Default::default() };
            let objects = crate::gen::fence_objects(self.w, self.db, &line, &g);
            self.out.objects.extend(objects);
            laid.push(line);
        }
        self.plots = plots;
    }

    /// The line of a fence round a plot and how far along it the gate is. A house right on the
    /// road takes the place of the fence in front of it.
    fn fence_line(&self, plot: &Plot, yard: &Yard, front: bool, role: TownRole) -> (Vec<Point>, Option<f32>) {
        let p = &self.placed[plot.placed];
        let (near, far) = (&plot.outline[..plot.near], &plot.outline[plot.near..]);
        let at = |t: f32, d: f32| self.at(p.street, p.side, t, d).0;
        if !front || role == TownRole::Terrace {
            // Only as far as the front of the house, so the house and its fence face the road
            // as one.
            let d = p.front + 0.4;
            let mut line = vec![at(plot.t[1], d)];
            line.extend(far.iter().copied());
            line.push(at(plot.t[0], d));
            return (line, None);
        }
        // Which end of the street front the drive is at. `right` of the yard runs with the
        // street on its left side and against it on its right.
        let along_street = { let (_, out) = self.at(p.street, p.side, p.t, 0.0); let (_, dir) = super::streets::along(&self.net.streets[p.street].points, p.t); let _ = out; yard.right[0] * dir[0] + yard.right[1] * dir[1] > 0.0 };
        let drive = yard.drive.map(|x| if along_street { p.t + x } else { p.t - x });
        if p.front - plot.d[0] < 2.6 && role != TownRole::Farm {
            let d = p.front + 0.4;
            let mut line = vec![at(p.t - p.half, d), at(plot.t[0], d)];
            line.extend(far.iter().rev().copied());
            line.extend([at(plot.t[1], d), at(p.t + p.half, d)]);
            let total = length(&line);
            let gate = drive.and_then(|t| {
                let left = t < p.t;
                let run = if left { (p.t - p.half - plot.t[0], p.t - p.half - t) } else { (plot.t[1] - p.t - p.half, t - p.t - p.half) };
                (run.0 >= 3.4).then_some(if left { run.1 } else { total - run.1 })
            });
            return (line, gate);
        }
        let mut line: Vec<Point> = near.to_vec();
        line.extend(far.iter().copied());
        line.push(near[0]);
        let gate = drive.unwrap_or(p.t);
        // The front line is cut from the outline, whose length differs a little from the
        // street's on a bend.
        let scale = length(near) / (plot.t[1] - plot.t[0]).max(0.1);
        (line, Some((gate - plot.t[0]) * scale))
    }
}
