//! What stands in the yards, and the fences round them.
use super::plots::{Builder, Plot, Solids};
use super::services::CARS;
use super::streets::{along, length};
use super::surroundings::ground_behind;
use super::TownRole;
use crate::footprint::{Footprint, Point};
use crate::library::{FenceGen, FenceOpening, OpeningKind};
use crate::model_info::ModelInfo;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

pub(super) const SHEDS: [&str; 10] = ["shed_w1", "shed_w2", "shed_w3", "shed_w4", "shed_w5", "shed_w6", "shed_m1", "shed_m3", "shed_m2", "shed_m4"];
pub(super) const FRUIT: [&str; 6] = ["t_malusdomestica_2s", "t_malusdomestica_3s", "t_pyruscommunis_2s", "t_pyruscommunis_3s", "t_prunusdomestica_2s", "t_malusdomestica_1s"];
pub(super) const SHADE: [&str; 5] = ["t_fagussylvatica_2s", "t_fraxinusexcelsior_2s", "t_betulapendula_2s", "t_quercusrobur_2s", "t_juglansregia_2s"];
const BUSHES: [&str; 4] = ["b_prunusspinosa_1s", "b_corylusavellana_1f", "b_sambucusnigra_1s", "b_rosacanina_2s"];

/// A yard seen from its house: x to the right of someone looking out of the back, y towards the
/// back of the plot, both from the middle of the house.
pub(super) struct Yard {
    centre: Point,
    pub right: Point,
    pub back: Point,
    /// Half the width and half the depth of the house.
    pub house: [f32; 2],
    /// How far the plot reaches: left, right, front, back.
    pub x: [f32; 2],
    pub y: [f32; 2],
    pub outline: Vec<Point>,
    /// Its borders beside and behind the house, each with the direction into the yard; the one
    /// at the back is marked.
    borders: Vec<([Point; 2], Point, bool)>,
    /// The side with room for a car, -1 or 1, and the middle of the way in.
    drive: Option<f32>,
}

/// Where along the borders of a yard a thing goes.
#[derive(Clone, Copy)]
pub(super) enum Spot {
    /// In a corner.
    Corner,
    Back,
    Any,
    /// Within so many metres of a point.
    Near(Point, f32),
}

impl Yard {
    /// Open ground without a house on it.
    pub fn open(q: &Footprint) -> Self {
        let [hx, hy] = q.half;
        Yard { centre: q.centre, right: q.axes[0], back: q.axes[1], house: [0.0; 2], x: [-hx, hx], y: [-hy, hy], outline: q.corners().to_vec(), borders: Vec::new(), drive: None }
    }
    /// A garden without a house, fenced on all sides but the one its y begins at.
    pub fn fenced(q: &Footprint) -> Self {
        let [hx, hy] = q.half;
        let [a, b] = q.axes;
        let borders = vec![
            ([q.at(-hx, -hy), q.at(-hx, hy)], a, false),
            ([q.at(-hx, hy), q.at(hx, hy)], [-b[0], -b[1]], true),
            ([q.at(hx, hy), q.at(hx, -hy)], [-a[0], -a[1]], false),
        ];
        Yard { centre: q.at(0.0, -hy), y: [0.0, hy * 2.0], borders, ..Yard::open(q) }
    }
    /// The ground round a building that stands free on `q`, as far as `before` metres before its
    /// front.
    pub fn round(q: &Footprint, house: &Footprint, before: f32) -> Self {
        let c = q.local(house.centre);
        let corners = house.corners().map(|p| q.local(p));
        let half = [0, 1].map(|k| corners.iter().map(|p| (p[k] - c[k]).abs()).fold(0.0, f32::max));
        let [hx, hy] = q.half;
        Yard { centre: house.centre, house: half, x: [-hx - c[0], hx - c[0]], y: [-half[1] - before, hy - c[1]], ..Yard::open(q) }
    }
    pub fn at(&self, x: f32, y: f32) -> Point {
        [self.centre[0] + self.right[0] * x + self.back[0] * y, self.centre[1] + self.right[1] * x + self.back[1] * y]
    }
    /// How far to the right of its middle a car gets in beside the house, where one does.
    pub fn gate(&self) -> Option<f32> {
        self.drive
    }
    /// Where the back of the plot is, as an angle from north.
    pub fn away(&self) -> f32 {
        self.back[0].atan2(self.back[1])
    }
    /// A point of the map as x and y of the yard.
    pub fn local(&self, p: Point) -> Point {
        let (dx, dz) = (p[0] - self.centre[0], p[1] - self.centre[1]);
        [dx * self.right[0] + dz * self.right[1], dx * self.back[0] + dz * self.back[1]]
    }
}

impl Builder<'_> {
    fn yard(&self, plot: &Plot) -> Yard {
        let p = &plot.house;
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
        let drive = (wide >= 4.0).then(|| if on_right >= left { house[0] + (on_right * 0.5).min(3.2) } else { -house[0] - (left * 0.5).min(3.2) });
        let ring = &plot.outline;
        let n = ring.len();
        // The first edges run along the street.
        let borders = (plot.near.max(1) - 1..n).filter_map(|k| {
            let (a, b) = (ring[k], ring[(k + 1) % n]);
            let l = (b[0] - a[0]).hypot(b[1] - a[1]);
            if l < 0.8 { return None; }
            let side = [(b[1] - a[1]) / l, (a[0] - b[0]) / l];
            let mid = [(a[0] + b[0]) * 0.5 + side[0] * 0.3, (a[1] + b[1]) * 0.5 + side[1] * 0.3];
            let inward = if crate::shapes::point_in_polygon(ring, mid[0], mid[1]) { side } else { [-side[0], -side[1]] };
            Some(([a, b], inward, k >= plot.near && k + 1 < n))
        }).collect();
        Yard { centre: f.centre, right, back, house, x, y, outline: plot.outline.clone(), borders, drive }
    }

    /// Stands a thing in a yard with its front towards `towards`, unless something is there.
    #[allow(clippy::too_many_arguments)]
    pub fn set(&mut self, name: &str, yard: &Yard, at: Point, towards: f32, turn: f32, room: f32, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(self.local(name)) else { return false };
        let side = self.front_of(&m, super::TownFront::Auto, rng);
        let (o, f) = self.pose(&m, side, at, towards, turn);
        let inside = f.grown(0.1).corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
        if !inside || self.site.solids.hit(&f, room) || self.free.hit(&f, 0.0) || self.unevenness(&f) > 0.35 * f.reach().max(1.5) {
            return false;
        }
        self.put(o, f);
        true
    }

    /// A tree or bush: only its trunk takes up ground, but its crown keeps off the walls.
    pub fn plant(&mut self, name: &str, at: Point, crown: f32, outline: Option<&[Point]>, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(self.local(name)) else { return false };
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

    /// Against a wall of the house: 0 the front, 1 the right, 2 the back, 3 the left. Gives
    /// where it stands.
    pub fn by_wall(&mut self, name: &str, yard: &Yard, walls: &[usize], off: f32, room: f32, rng: &mut StdRng) -> Option<Point> {
        let m = self.model(self.local(name))?;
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
                return Some(yard.at(x, y));
            }
        }
        None
    }

    /// With its back to the fence and square to it, as nearly everything in the yards of the
    /// game's maps stands. Gives where it stands.
    pub fn by_fence(&mut self, name: &str, yard: &Yard, spot: Spot, off: f32, room: f32, rng: &mut StdRng) -> Option<Point> {
        let m = self.model(self.local(name))?;
        for _ in 0..18 {
            let side = self.front_of(&m, super::TownFront::Auto, rng);
            let (wide, deep) = m.half(side);
            let fits = |b: &&([Point; 2], Point, bool)| (!matches!(spot, Spot::Back) || b.2) && length(&b.0) > 2.0 * wide + 0.8;
            let pool: Vec<_> = yard.borders.iter().filter(fits).collect();
            let Ok(([a, b], inward, _)) = pool.choose_weighted(rng, |b| length(&b.0)).copied() else { return None };
            let long = length(&[*a, *b]);
            let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let (least, most) = (wide + 0.4, long - wide - 0.4);
            let s = match spot {
                Spot::Corner => { let k = rng.gen_range(0.0..1.6f32); if rng.gen_bool(0.5) { least + k } else { most - k } }
                Spot::Near(p, by) => (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1] + rng.gen_range(-by..by),
                _ => rng.gen_range(least..most),
            }.clamp(least, most);
            let at = [a[0] + d[0] * s + inward[0] * (off + deep), a[1] + d[1] * s + inward[1] * (off + deep)];
            // Not in front of the house.
            let y = yard.local(at)[1];
            if y < -yard.house[1] * 0.4 || matches!(spot, Spot::Near(p, by) if (p[0] - at[0]).hypot(p[1] - at[1]) > by + deep + wide + 2.0) {
                continue;
            }
            if self.set(name, yard, at, inward[0].atan2(inward[1]), rng.gen_range(-1.5..1.5), room, rng) {
                return Some(at);
            }
        }
        None
    }

    pub fn fill_yards(&mut self, rng: &mut StdRng) {
        let plots = std::mem::take(&mut self.plots);
        for plot in &plots {
            if self.sets.contains_key(&plot.placed) {
                self.fill_prefab(plot);
                continue;
            }
            let role = self.placed[plot.placed].role;
            let yard = self.yard(plot);
            if !matches!(role, TownRole::Farm) {
                self.keep_ways_free(plot, &yard);
            }
            match role {
                TownRole::Home => self.home_yard(&yard, 1.0, rng),
                TownRole::Terrace if self.court(plot.placed, &yard, rng) => {}
                TownRole::Terrace => self.home_yard(&yard, 0.45, rng),
                TownRole::Flats => self.flats_yard(&yard, rng),
                TownRole::Church | TownRole::School => self.green_yard(&yard, rng),
                TownRole::Farm => {}
                _ => {}
            }
            if !matches!(role, TownRole::Home | TownRole::Terrace | TownRole::Flats | TownRole::Farm) {
                self.surroundings(role, &yard, rng);
                if !matches!(role, TownRole::Church | TownRole::School) {
                    self.front_yard(role, &yard, rng);
                }
            }
            self.service_things(role, &yard, rng);
        }
        self.plots = plots;
        // Kiosks and garages have no plot of their own.
        for k in 0..self.placed.len() {
            let role = self.placed[k].role;
            if !matches!(role, TownRole::Kiosk | TownRole::Garage) || self.sets.contains_key(&k) {
                continue;
            }
            if let Some(plot) = self.small_plot(k) {
                let yard = self.yard(&plot);
                self.service_things(role, &yard, rng);
            }
        }
        self.fill_square(rng);
        self.free = Default::default();
        self.fill_allotments(rng);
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

    /// A yard as round the houses of the game's maps: sheds, coops, the toilet and the greenhouse
    /// stand against the fence with their backs to it, mostly close to one another; firewood,
    /// the kennel, benches and tables stand by the walls of the house; the middle stays open but
    /// for an orchard. `full` is less than 1 for the small yards of city houses.
    fn home_yard(&mut self, yard: &Yard, full: f32, rng: &mut StdRng) {
        let want = self.g.yards.clone();
        let away = yard.away();
        let [hx, hy] = yard.house;
        let behind = yard.y[1] - hy;
        let ground = (yard.x[1] - yard.x[0]) * behind.max(0.0);
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * full;
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < want.sheds * 0.18 * full) {
            // A garage at the end of the drive.
            self.set("garage_small", yard, yard.at(x, hy + rng.gen_range(2.0..7.0)), away + PI, 0.0, 1.0, rng);
        }
        // The corner the household works in: what comes later keeps near the first shed.
        let mut work: Option<Point> = None;
        let sheds = if has(want.sheds, rng) { 1 + usize::from(ground > 350.0 && rng.gen_bool(0.4)) } else { 0 };
        for _ in 0..sheds {
            let name = *SHEDS.choose(rng).unwrap();
            let spot = work.map_or(Spot::Corner, |p| Spot::Near(p, 6.0));
            let at = self.by_fence(name, yard, spot, 0.2, 0.7, rng);
            work = work.or(at);
        }
        let near = |work: Option<Point>, by: f32, rng: &mut StdRng| match work { Some(p) if rng.gen_bool(0.7) => Spot::Near(p, by), _ => Spot::Any };
        if has(want.toilets, rng) {
            // Away from the house.
            let _ = self.by_fence("misc_toilet_dry", yard, Spot::Back, 0.1, 0.5, rng).is_some() || self.by_fence("misc_toilet_dry", yard, Spot::Any, 0.1, 0.5, rng).is_some();
        }
        if has(want.animals, rng) {
            for (name, off) in [("misc_hutch", 0.1), ("misc_chickencoop", 0.5)] {
                if rng.gen_bool(0.6) {
                    let spot = near(work, 7.0, rng);
                    let at = self.by_fence(name, yard, spot, off, 0.5, rng);
                    work = work.or(at);
                }
            }
        }
        if has(want.animals * 0.4, rng) {
            self.by_wall("misc_doghouse", yard, &[0, 1, 3], 0.1, 0.1, rng);
        }
        if has(want.gardens, rng) && behind > 9.0 {
            let name = if rng.gen_bool(0.7) { "misc_greenhouse" } else { "misc_polytunnel" };
            if let Some(p) = self.by_fence(name, yard, if rng.gen_bool(0.5) { Spot::Corner } else { Spot::Any }, 0.4, 0.8, rng) {
                if rng.gen_bool(0.2) {
                    // A scarecrow in the beds beside it.
                    let side = if yard.local(p)[0] > 0.0 { -1.0 } else { 1.0 };
                    self.set("misc_boogieman", yard, [p[0] + yard.right[0] * side * 5.0, p[1] + yard.right[1] * side * 5.0], away + PI, rng.gen_range(-20.0..20.0), 1.0, rng);
                }
            }
        }
        if self.g.region == super::TownRegion::Livonia && rng.gen::<f32>() < 0.4 * full.max(0.6) {
            // The cabinet of the gas meter, on the wall of every other house of Livonia.
            self.by_wall("misc_gasmetercabinet", yard, &[0, 1, 3], 0.0, 0.0, rng);
        }
        if has(want.tanks, rng) {
            // Off the wall of the house on its blind sides, or by the fence.
            let _ = rng.gen_bool(0.4) && self.by_fence("tank_small_gas", yard, Spot::Any, 0.8, 0.5, rng).is_some() || self.by_wall("tank_small_gas", yard, &[1, 2, 3], 0.7, 0.4, rng).is_some();
        }
        if has(want.wood, rng) {
            // Under the eaves, or by the fence near the sheds.
            let spot = near(work, 5.0, rng);
            let at = if rng.gen_bool(0.55) { self.by_wall("misc_woodreserve", yard, &[1, 2, 3], 0.05, 0.0, rng) } else { self.by_fence("misc_woodreserve", yard, spot, 0.1, 0.1, rng) };
            if let Some(p) = at {
                if rng.gen_bool(0.35) {
                    self.by_wall("misc_woodpile1", yard, &[1, 2, 3], 0.1, 0.05, rng);
                }
                if rng.gen_bool(0.45) {
                    // The chopping block a step or two from the stack.
                    let _ = (0..8).any(|_| {
                        let a = rng.gen_range(0.0..2.0 * PI);
                        let d = rng.gen_range(1.8..2.8);
                        self.set("misc_woodblock", yard, [p[0] + a.sin() * d, p[1] + a.cos() * d], away, rng.gen_range(0.0..360.0), 0.35, rng)
                    });
                }
            }
        }
        if has(want.seats, rng) {
            if rng.gen_bool(0.55) {
                self.by_wall("misc_bench3", yard, &[0, 0, 1, 2, 3], 0.05, 0.05, rng);
            }
            if rng.gen_bool(0.5) {
                // A table by the back door, square to the house.
                let off = rng.gen_range(0.9..2.2);
                if let Some(p) = self.by_wall("misc_woodtable_outdoor", yard, &[2, 2, 1, 3], off, 0.5, rng) {
                    if rng.gen_bool(0.35) {
                        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                        self.set("misc_sunshade", yard, [p[0] + yard.right[0] * side * 2.9, p[1] + yard.right[1] * side * 2.9], away, 0.0, 0.05, rng);
                    }
                }
            }
        }
        if has(want.animals * 0.12, rng) {
            // The well a few steps from a corner of the house.
            let side = if yard.drive.is_some_and(|d| d > 0.0) { -1.0 } else { 1.0 };
            self.set("misc_well", yard, yard.at(side * (hx - 0.5), hy + 3.2), away, 0.0, 0.8, rng);
        }
        if has(want.bins, rng) {
            // Just inside the gate.
            let x = yard.drive.map_or(hx * 0.6, |d| d - 2.9 * d.signum());
            self.set("garbage_bin", yard, yard.at(x, yard.y[0] + 0.7), away + PI, rng.gen_range(-8.0..8.0), 0.1, rng);
        }
        if has(want.rubbish, rng) {
            let name = *["garbage_pile1", "garbage_pile3", "misc_timbers1", "misc_pallets1"].choose(rng).unwrap();
            let spot = near(work, 5.0, rng);
            self.by_fence(name, yard, spot, 0.2, 0.2, rng);
        }
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < want.wrecks * full) {
            // Left standing in the drive.
            let nose = if rng.gen_bool(0.5) { 0.0 } else { PI };
            self.car(CARS.choose(rng).unwrap(), yard.at(x, -hy + rng.gen_range(1.0..5.0)), away + nose, rng.gen_range(-3.0..3.0), Some(&yard.outline));
        }
        if has(want.trees, rng) {
            self.orchard(yard, ground, rng);
        }
        if has(want.bushes, rng) {
            // A row along one of the fences.
            let kind = *BUSHES.choose(rng).unwrap();
            if let Some(([a, b], inward, _)) = yard.borders.choose(rng).copied() {
                let long = length(&[a, b]);
                let step = rng.gen_range(2.2..3.4);
                let mut s = rng.gen_range(1.0..step);
                let count = rng.gen_range(2..=6);
                for _ in 0..count {
                    if s > long - 1.0 {
                        break;
                    }
                    let off = rng.gen_range(1.0..1.4);
                    let p = [a[0] + (b[0] - a[0]) * s / long + inward[0] * off, a[1] + (b[1] - a[1]) * s / long + inward[1] * off];
                    self.plant(kind, p, 0.8, Some(&yard.outline), rng);
                    s += step * rng.gen_range(0.85..1.15);
                }
            }
        }
    }

    /// The courtyard behind terraced houses that all of them share: a path along the back doors,
    /// bins in a pen, a few cars, garages, and a sandbox or a table in the middle. Gives whether
    /// there is room for one and it was drawn.
    fn court(&mut self, placed: usize, yard: &Yard, rng: &mut StdRng) -> bool {
        let hy = yard.house[1];
        let (wide, deep) = (yard.x[1] - yard.x[0], yard.y[1] - hy);
        if wide < 12.0 || deep < 13.0 || rng.gen::<f32>() >= self.g.yards.courts {
            return false;
        }
        self.courts.insert(placed);
        let away = yard.away();
        if let Some(m) = self.model(super::data::path("path_panels_damaged")).filter(|_| rng.gen_bool(0.7)) {
            // Panels end to end, a step from the back doors.
            let long = m.info.footprint().1 * 2.0 - 0.05;
            let n = ((wide - 1.0) / long).floor() as usize;
            for k in 0..n {
                let p = yard.at((yard.x[0] + yard.x[1]) * 0.5 + (k as f32 - (n as f32 - 1.0) * 0.5) * long, hy + 1.7);
                let (mut o, f) = self.pose(&m, 0, p, away + FRAC_PI_2, 0.0);
                let inside = f.corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
                if !inside || self.site.solids.hit(&f, 0.0) {
                    continue;
                }
                let h = |x: f32, z: f32| { let q = f.at(x, z); self.w.height.sample(q[0], q[1]) };
                o.pitch = -((h(0.0, 1.5) - h(0.0, -1.5)) / 3.0).atan().to_degrees();
                o.roll = (h(0.6, 0.0) - h(-0.6, 0.0)).atan().to_degrees();
                self.out.objects.push(o);
                self.free.push(f);
            }
        }
        let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let edge = |s: f32| yard.x[usize::from(s > 0.0)];
        // One pen for all the houses round it.
        let pen = yard.at(edge(side) - side * 3.0, yard.y[1] - 1.8);
        if self.pens.iter().all(|p| (p[0] - pen[0]).hypot(p[1] - pen[1]) > 45.0) {
            self.pens.push(pen);
            self.bin_pen(yard, pen, away + PI, rng);
        }
        let garages = wide > 24.0 && deep > 19.0 && rng.gen_bool(0.5) && self.set("garage_row_small", yard, yard.at(edge(-side) + side * 9.0, yard.y[1] - 3.6), away + PI, 0.0, 0.5, rng);
        // Cars with their noses to the fence, or before the garages.
        let (mut x, y) = (edge(-side) + side * 2.2, if garages { yard.y[1] - 10.0 } else { yard.y[1] - 3.0 });
        for _ in 0..rng.gen_range(1..=3) {
            if rng.gen::<f32>() < 0.4 + self.g.yards.wrecks {
                let nose = if rng.gen_bool(0.75) { 0.0 } else { PI };
                self.car(CARS.choose(rng).unwrap(), yard.at(x, y), away + nose, rng.gen_range(-6.0..6.0), Some(&yard.outline));
            }
            x += side * 3.1;
        }
        let mid = hy + 2.6 + (y - 3.0 - hy - 2.6) * 0.5;
        let c = (yard.x[0] + yard.x[1]) * 0.5;
        if deep > 16.0 && rng.gen_bool(0.55) {
            self.set("misc_sandbox", yard, yard.at(c, mid), away, 0.0, 0.3, rng);
            let toy = *["misc_seesaw", "misc_carousel_small"].choose(rng).unwrap();
            self.set(toy, yard, yard.at(c + side * 5.2, mid + rng.gen_range(-1.0..1.0)), away + FRAC_PI_2, rng.gen_range(-10.0..10.0), 0.4, rng);
            for s in [-1.4f32, 1.4] {
                self.set("misc_bench2", yard, yard.at(c + s, mid - 3.4), away, 0.0, 0.2, rng);
            }
        } else if rng.gen::<f32>() < 0.4 + self.g.yards.seats {
            self.set("misc_woodtable_outdoor", yard, yard.at(c - side * 1.5, mid), away, rng.gen_range(-5.0..5.0), 0.4, rng);
            self.set("misc_bench2", yard, yard.at(c + side * 2.4, mid), away + FRAC_PI_2, 0.0, 0.2, rng);
        }
        for _ in 0..2 {
            // A shed or two of the households, side by side by the fence.
            if rng.gen::<f32>() < self.g.yards.sheds * 0.4 {
                self.by_fence(SHEDS.choose(rng).unwrap(), yard, Spot::Corner, 0.2, 0.5, rng);
            }
        }
        for _ in 0..rng.gen_range(1..=2) {
            let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(hy + 5.0..yard.y[1]));
            self.plant(SHADE.choose(rng).unwrap(), p, 3.0, Some(&yard.outline), rng);
        }
        true
    }

    /// Fruit trees in rows behind the house, of one or two kinds, with a gap here and there.
    fn orchard(&mut self, yard: &Yard, ground: f32, rng: &mut StdRng) {
        let hy = yard.house[1];
        let count = ((ground / 110.0) * rng.gen_range(0.4..1.2)).round().clamp(1.0, 9.0) as usize;
        let kinds = [*FRUIT.choose(rng).unwrap(), *FRUIT.choose(rng).unwrap()];
        let step = rng.gen_range(4.6..5.8f32);
        // From one back corner on, row by row towards the house.
        let from_right = rng.gen_bool(0.5);
        let across = ((yard.x[1] - yard.x[0] - 4.0) / step).floor().max(0.0) as usize + 1;
        let per_row = across.min((count as f32).sqrt().ceil() as usize + 1);
        let mut planted = 0;
        for row in 0..4 {
            let y = yard.y[1] - 2.4 - row as f32 * step;
            if y < hy + 3.0 {
                break;
            }
            for k in 0..per_row {
                if planted >= count {
                    return;
                }
                if rng.gen_bool(0.12) {
                    continue;
                }
                let x = 2.2 + k as f32 * step;
                let x = if from_right { yard.x[1] - x } else { yard.x[0] + x };
                let p = yard.at(x + rng.gen_range(-0.35..0.35), y + rng.gen_range(-0.35..0.35));
                planted += usize::from(self.plant(kinds[usize::from(row > 1)], p, 1.7, Some(&yard.outline), rng));
            }
        }
        if ground > 260.0 && rng.gen_bool(0.2) {
            // An old tree by the fence.
            if let Some(([a, b], inward, _)) = yard.borders.choose(rng).copied() {
                let k = rng.gen_range(0.2..0.8);
                let p = [a[0] + (b[0] - a[0]) * k + inward[0] * 2.6, a[1] + (b[1] - a[1]) * k + inward[1] * 2.6];
                self.plant(SHADE.choose(rng).unwrap(), p, 2.5, Some(&yard.outline), rng);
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
            self.car(CARS.choose(rng).unwrap(), p, away, rng.gen_range(-5.0..5.0), Some(&yard.outline));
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
    fn front_yard(&mut self, role: TownRole, yard: &Yard, rng: &mut StdRng) {
        let away = yard.away();
        let share = self.g.street_side.benches;
        let hy = yard.house[1];
        if rng.gen::<f32>() < share {
            self.by_wall("garbage_bin", yard, &[0, 1, 3], 0.2, 0.05, rng);
        }
        if rng.gen::<f32>() < self.g.yards.wrecks * 2.0 {
            let x = yard.drive.unwrap_or(yard.x[1]);
            self.car(Self::car_for(role, rng), yard.at(x, -hy * 0.4), away, rng.gen_range(-5.0..5.0), Some(&yard.outline));
        }
        for _ in 0..rng.gen_range(0..=2) {
            let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(hy..yard.y[1].max(hy + 0.1)));
            self.plant(SHADE.choose(rng).unwrap(), p, 4.0, Some(&yard.outline), rng);
        }
    }

    /// Fences round the plots, each border fenced once, with a gate to the road.
    pub fn fence_plots(&mut self, rng: &mut StdRng) {
        let want = self.g.plots.clone();
        let plots = std::mem::take(&mut self.plots);
        let mut laid: Vec<Vec<Point>> = Vec::new();
        let mut pieces = Solids::default();
        // Prefabs first: they have fences of their own, which their neighbours share.
        for plot in &plots {
            self.fence_prefab(plot, &mut laid, &mut pieces, rng);
        }
        self.fence_allotments(&mut laid, &mut pieces, rng);
        let fences: Vec<&super::TownFence> = want.fences.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).collect();
        for plot in plots.iter().filter(|p| !fences.is_empty() && want.fenced > 0.0 && !self.sets.contains_key(&p.placed)).collect::<Vec<_>>() {
            let role = self.placed[plot.placed].role;
            let area = { let h = self.placed[plot.placed].foot.half; 4.0 * h[0] * h[1] };
            let share = match role {
                TownRole::Home => 1.0,
                // Cars have to get into the yard all share.
                TownRole::Terrace if self.courts.contains(&plot.placed) => 0.0,
                TownRole::Terrace => 0.4,
                TownRole::Church | TownRole::School | TownRole::Farm => 1.2,
                TownRole::Shop if self.lots.iter().any(|l| l.before.is_some_and(|b| b.0 == plot.placed)) => 1.0,
                TownRole::Clinic if ground_behind(role, area) > 20.0 => 1.2,
                TownRole::Clinic | TownRole::Police => 0.7,
                TownRole::Flats | TownRole::Office => 0.0,
                _ => 0.3,
            };
            if rng.gen::<f32>() > want.fenced * share {
                continue;
            }
            let behind_cars = self.lots.iter().any(|l| l.before.is_some_and(|b| b.0 == plot.placed));
            let front = !behind_cars && rng.gen::<f32>() < want.front_fence || matches!(role, TownRole::Church | TownRole::School);
            let pool: Vec<&&super::TownFence> = fences.iter().filter(|f| f.street || !front).collect();
            let Some(fence) = pool.choose_weighted(rng, |f| f.weight).ok().copied().or_else(|| fences.first()).copied() else { continue };
            let yard = self.yard(plot);
            let (line, runs) = self.fence_line(plot, &yard, front, role);
            if line.len() < 2 {
                continue;
            }
            // Where a fence laid before serves both sides, a gate would stand in front of it.
            let mut line = line;
            let mut inside = self.in_walls(&line);
            let taken: Vec<(f32, f32)> = crate::gen::shared_ranges(&line, &laid, 1.5).into_iter().chain(inside.iter().copied()).collect();
            let mut openings = self.gates(plot, &yard, fence, &line, &runs, role, &taken);
            if openings.is_empty() && !runs.is_empty() {
                // No way in fits between the pieces: open to the road instead.
                line = self.fence_line(plot, &yard, false, role).0;
                inside = self.in_walls(&line);
            }
            openings.extend(gaps(&inside));
            let g = FenceGen { model: fence.model.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true, one_fence_on_shared_borders: true, laid_before: laid.clone(), openings, seed: rng.gen(), ..Default::default() };
            self.lay_fence(&line, &g, &[&fence.gate, &fence.wide_gate], None, &mut pieces);
            laid.push(line);
        }
        self.plots = plots;
    }

    /// Lays a fence along a line, without the pieces that would go through something. What
    /// stands in `own` ground was laid out together with the fence and does not count.
    pub fn lay_fence(&mut self, line: &[Point], g: &FenceGen, gates: &[&str], own: Option<&[Point]>, pieces: &mut Solids) {
        let key = |m: &str| crate::objects::ObjectStore::normalize_path(m);
        let gates: Vec<String> = gates.iter().filter(|m| !m.trim().is_empty()).map(|m| key(m)).collect();
        for o in crate::gen::fence_objects(self.w, self.db, line, g) {
            let model = self.w.objects.models[o.model as usize].path.clone();
            let info = self.db.get(&model);
            let info = self.db.visual_box(&model).map_or(info, |(min, max)| ModelInfo { min, max, ..info });
            let f = Footprint::of(&o, &info);
            // Where a stretch is shorter than the shortest piece, the piece reaches past both
            // of its ends: into a house or a street, or through the fence of the neighbour.
            if !gates.contains(&key(&model)) && (self.runs_into_walls(&f) || !self.off_roads(&f, 0.0) || !self.off_walks(&f, -0.1) || self.runs_into_cars(&f, own) || pieces.near(&f, 0.5).any(|p| crossed(&f, p))) {
                continue;
            }
            pieces.push(f);
            self.put(o, f);
        }
    }

    /// The stretches of a line that lie inside buildings of the place.
    pub fn in_walls(&self, line: &[Point]) -> Vec<(f32, f32)> {
        const STEP: f32 = 0.2;
        let total = length(line);
        let near: Vec<Footprint> = self.placed.iter().map(|p| p.foot.grown(-0.05)).filter(|f| line.windows(2).any(|s| f.distance_to(s[0], s[1]) <= 0.0)).collect();
        let mut out: Vec<(f32, f32)> = Vec::new();
        if near.is_empty() {
            return out;
        }
        let n = (total / STEP).ceil().max(1.0) as usize;
        for k in 0..=n {
            let t = total * k as f32 / n as f32;
            let p = along(line, t).0;
            if near.iter().any(|f| { let l = f.local(p); l[0].abs() < f.half[0] && l[1].abs() < f.half[1] }) {
                match out.last_mut() {
                    // Too little is left between two houses for a fence.
                    Some(o) if t - o.1 < 1.2 => o.1 = t,
                    _ => out.push((t, t)),
                }
            }
        }
        out.retain(|o| o.1 - o.0 > 0.3);
        out
    }

    /// Whether a fence piece goes through a wreck, a shed or another thing one has to walk round.
    fn runs_into_cars(&self, f: &Footprint, own: Option<&[Point]>) -> bool {
        let ends = spine(f);
        self.site.solids.near(f, 0.0).any(|s| s.half[0].min(s.half[1]) > 0.7 && s.grown(-0.3).distance_to(ends[0], ends[1]) <= 0.0 && !own.is_some_and(|o| crate::shapes::point_in_polygon(o, s.centre[0], s.centre[1])))
    }

    /// Whether more than a metre of a fence piece is inside a building.
    fn runs_into_walls(&self, f: &Footprint) -> bool {
        let [a, b] = spine(f);
        let long = (b[0] - a[0]).hypot(b[1] - a[1]);
        self.placed.iter().filter(|p| p.foot.distance_to(a, b) <= 0.0).any(|p| {
            let hits = (0..=20).filter(|k| { let t = *k as f32 / 20.0; let l = p.foot.local([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]); l[0].abs() < p.foot.half[0] - 0.1 && l[1].abs() < p.foot.half[1] - 0.1 }).count();
            hits as f32 / 21.0 * long > 1.0
        })
    }

    /// The openings in the front of a fence: a gate for cars where the drive is, and a wicket on
    /// the path to the house.
    ///
    /// Fence pieces have a fixed length, so an opening only goes where whole pieces fit on both
    /// sides of it, or where it touches a corner or another gate. Anywhere else the last piece
    /// would reach across it.
    fn gates(&self, plot: &Plot, yard: &Yard, fence: &super::TownFence, line: &[Point], runs: &[Front], role: TownRole, taken: &[(f32, f32)]) -> Vec<FenceOpening> {
        let p = &plot.house;
        let mut openings = Openings::new(self.db, &fence.model, line, taken, runs.len() > 1);
        let along_street = self.runs_with_street(plot, yard);
        let on_street = |x: f32| if along_street { p.t + x } else { p.t - x };
        if let Some(x) = yard.drive {
            let model = fence.wide_gate.trim();
            // Without a gate that fits, a gap a car gets through.
            if model.is_empty() || !openings.open(runs, on_street(x), 4.0, model, 4.75) {
                // Beside a house right on the road the whole stretch stays open.
                let whole_run = runs.iter().find(|r| r.long() > 2.8 && r.long() < 6.5 && on_street(x) > r.t[0].min(r.t[1]) - 1.0 && on_street(x) < r.t[0].max(r.t[1]) + 1.0);
                let widths = whole_run.map(|r| r.long()).into_iter().chain([3.4, 3.9, 4.4, 4.9, 5.4]);
                let _ = widths.into_iter().any(|w| openings.open(runs, on_street(x), 5.0, "", w));
            }
        }
        if role != TownRole::Farm {
            // Near the path to the door, else as close to it as the pieces allow.
            openings.open(runs, p.t, f32::MAX, fence.gate.trim(), 1.2);
        }
        openings.list
    }

    /// Whether the right of a yard is further along its street.
    fn runs_with_street(&self, plot: &Plot, yard: &Yard) -> bool {
        let p = &plot.house;
        let (_, dir) = super::streets::along(&self.net.streets[p.street].points, p.t);
        yard.right[0] * dir[0] + yard.right[1] * dir[1] > 0.0
    }

    /// The line of a fence round a plot, and which stretches of it face the road. A house right
    /// on the road takes the place of the fence in front of it.
    fn fence_line(&self, plot: &Plot, yard: &Yard, front: bool, role: TownRole) -> (Vec<Point>, Vec<Front>) {
        let _ = yard;
        let p = &plot.house;
        // Long straight stretches: whole fence pieces do not fit the short steps of a bend.
        let straight = |l: &[Point]| crate::gen::simplify_line(l, 0.25);
        let (near, far) = (&straight(&plot.outline[..plot.near])[..], &straight(&plot.outline[plot.near..])[..]);
        let at = |t: f32, d: f32| self.at(p.street, p.side, t, d).0;
        if role == TownRole::Terrace {
            // Joined houses close the yard to the road, so the fence starts at their backs.
            let d = p.back - 0.3;
            let mut line = vec![at(p.t + p.half, d), at(plot.t[1], d)];
            line.extend(far.iter().copied());
            line.extend([at(plot.t[0], d), at(p.t - p.half, d)]);
            line.dedup_by(|a, b| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.4);
            return (line, Vec::new());
        }
        if !front {
            // Only as far as the front of the house, so the house and its fence face the road
            // as one.
            let d = p.front + 0.4;
            let mut line = vec![at(plot.t[1], d)];
            line.extend(far.iter().copied());
            line.push(at(plot.t[0], d));
            return (line, Vec::new());
        }
        if p.front - plot.d[0] < 2.6 && role != TownRole::Farm {
            let d = p.front + 0.4;
            let (left, right) = ([at(p.t - p.half, d), at(plot.t[0], d)], [at(plot.t[1], d), at(p.t + p.half, d)]);
            let mut line = left.to_vec();
            line.extend(far.iter().rev().copied());
            line.extend(right);
            let total = length(&line);
            let runs = vec![Front { t: [p.t - p.half, plot.t[0]], from: 0.0, to: length(&left) }, Front { t: [plot.t[1], p.t + p.half], from: total - length(&right), to: total }];
            return (line, runs);
        }
        let mut line: Vec<Point> = near.to_vec();
        line.extend(far.iter().copied());
        line.push(near[0]);
        (line, vec![Front { t: plot.t, from: 0.0, to: length(near) }])
    }
}

/// The openings of a fence under way. Its pieces have a fixed length, so an opening goes where
/// whole pieces fit beside it.
pub(super) struct Openings<'a> {
    db: &'a crate::model_info::ModelDb,
    /// The length of a piece, and of the shorter ones of the same fence.
    whole: f32,
    shorter: Vec<f32>,
    /// The corners of the line, in metres along it: pieces start anew at each.
    corners: Vec<f32>,
    total: f32,
    /// What is open already: from, to, and whether a gate with posts stands there.
    out: Vec<(f32, f32, bool)>,
    /// The fence starts and ends at the walls of a house.
    walls: bool,
    pub list: Vec<FenceOpening>,
}

impl<'a> Openings<'a> {
    pub fn new(db: &'a crate::model_info::ModelDb, fence: &str, line: &[Point], taken: &[(f32, f32)], walls: bool) -> Self {
        let key = |model: &str| crate::objects::ObjectStore::normalize_path(model);
        let piece = |model: &str| { let i = db.get(&key(model)); i.known.then(|| (i.max[0] - i.min[0]).max(i.max[2] - i.min[2])) };
        let whole = piece(fence).unwrap_or(4.0);
        let shorter: Vec<f32> = db.length_variants(&key(fence)).iter().filter(|m| !crate::model_info::is_damaged_copy(&key(m), &key(fence))).filter_map(|m| piece(m)).filter(|l| *l < whole).collect();
        let mut corners = vec![0.0f32];
        for s in line.windows(2) {
            corners.push(corners[corners.len() - 1] + (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]));
        }
        let total = corners[corners.len() - 1];
        Self { db, whole, shorter, corners, total, out: taken.iter().map(|&(a, b)| (a, b, true)).collect(), walls, list: Vec::new() }
    }
    fn width(&self, model: &str) -> Option<f32> {
        self.db.visual_box(&crate::objects::ObjectStore::normalize_path(model)).map(|(a, b)| b[0] - a[0]).filter(|w| *w > 0.3)
    }
    fn fits(&self, gap: f32) -> bool {
        gap > self.whole - 0.05 || self.shorter.iter().any(|l| (l - gap).abs() < 0.1)
    }

    /// Opens the fence at `t` or up to `reach` metres from there, on one of `runs`: with a gate
    /// of `model`, or a gap of `gap` metres where that is empty.
    pub fn open(&mut self, runs: &[Front], t: f32, reach: f32, model: &str, gap: f32) -> bool {
        let empty = model.is_empty();
        let wide = if empty { gap } else { self.width(model).unwrap_or(gap) };
        let mut best: Option<(f32, f32)> = None;
        for run in runs.iter().filter(|r| r.long() >= wide - 0.1) {
            let wish = run.along(t);
            for c in self.corners.windows(2).filter(|c| c[1] > run.from + 0.05 && c[0] < run.to - 0.05) {
                // Free stretches of this straight part.
                let mut from = c[0].max(run.from);
                let end = c[1].min(run.to);
                let mut from_gate = true;
                let mut inside: Vec<(f32, f32, bool)> = self.out.iter().copied().filter(|o| o.1 > from && o.0 < end).collect();
                inside.sort_by(|a, b| a.0.total_cmp(&b.0));
                inside.push((end, end, true));
                for (a, b, gate) in inside {
                    let spare = a - from - wide;
                    if spare > -0.1 {
                        let spare = spare.max(0.0);
                        // Between a gate and the wall of the house a crack may stay open.
                        let (wall_left, wall_right) = (self.walls && from < 0.02, self.walls && a > self.total - 0.02);
                        let ok = |left: f32| {
                            let right = spare - left;
                            (left < 0.02 && (from_gate && !empty || from <= c[0] + 0.02) || left < 0.7 && wall_left || self.fits(left)) && (right < 0.02 && (gate && !empty || a >= c[1] - 0.02) || right < 0.7 && wall_right || self.fits(right))
                        };
                        let near = (wish - wide * 0.5 - from).clamp(0.0, spare);
                        let ends = [0.0, spare, self.whole, spare - self.whole].into_iter().chain(self.shorter.iter().flat_map(|l| [*l, spare - l]));
                        for left in ends.chain(std::iter::once(near)).filter(|l| *l >= 0.0 && *l <= spare && ok(*l)) {
                            let at = from + left + wide * 0.5;
                            let off = (at - wish).abs();
                            if off <= reach && best.is_none_or(|b| off < b.0) {
                                best = Some((off, at));
                            }
                        }
                    }
                    (from, from_gate) = (from.max(b), gate);
                }
            }
        }
        let Some((_, at)) = best else { return false };
        self.out.push((at - wide * 0.5, at + wide * 0.5, !empty));
        if self.walls {
            for (a, b) in [(0.0, at - wide * 0.5), (at + wide * 0.5, self.total)] {
                if (0.02..0.7).contains(&(b - a)) {
                    let mut crack = FenceOpening { gate: true, at: (a + b) * 0.5, ..Default::default() };
                    crack.set_kind(OpeningKind::Gap, false);
                    crack.width = b - a;
                    self.list.push(crack);
                }
            }
        }
        let mut o = FenceOpening { gate: true, at, width: 0.0, model: model.to_string(), ..Default::default() };
        if empty {
            o.set_kind(OpeningKind::Gap, false);
            o.width = gap;
        }
        self.list.push(o);
        true
    }

    /// Opens the fence at `t` where no whole pieces fit beside the opening: what is too short
    /// for a piece stays open too.
    pub fn force(&mut self, run: &Front, t: f32, model: &str, gap: f32) {
        let wide = if model.is_empty() { gap } else { self.width(model).unwrap_or(gap) }.min(run.long());
        let at = run.along(t).clamp(run.from + wide * 0.5, run.to - wide * 0.5);
        let (a, b) = (at - wide * 0.5, at + wide * 0.5);
        if self.out.iter().any(|o| o.0 < b - 0.05 && o.1 > a + 0.05) {
            return;
        }
        let before = self.corners.iter().copied().chain(self.out.iter().map(|o| o.1)).filter(|e| *e <= a + 0.05).fold(0.0, f32::max);
        let after = self.corners.iter().copied().chain(self.out.iter().map(|o| o.0)).filter(|e| *e >= b - 0.05).fold(self.total, f32::min);
        let cracks: Vec<(f32, f32)> = [(before, a), (b, after)].into_iter().filter(|(x, y)| y - x > 0.05 && !self.fits(y - x)).collect();
        self.list.extend(gaps(&cracks));
        self.out.push((a, b, !model.is_empty()));
        if model.is_empty() {
            self.list.extend(gaps(&[(a, b)]));
        } else {
            self.list.push(FenceOpening { gate: true, at, width: 0.0, model: model.to_string(), ..Default::default() });
        }
    }
}

/// Empty stretches of a fence.
pub(super) fn gaps(stretches: &[(f32, f32)]) -> Vec<FenceOpening> {
    stretches.iter().map(|(a, b)| {
        let mut gap = FenceOpening { gate: true, at: (a + b) * 0.5, ..Default::default() };
        gap.set_kind(OpeningKind::Gap, false);
        gap.width = b - a;
        gap
    }).collect()
}

/// The ends of a fence piece.
fn spine(f: &Footprint) -> [Point; 2] {
    let k = usize::from(f.half[1] > f.half[0]);
    let (a, l) = (f.axes[k], f.half[k]);
    [[f.centre[0] - a[0] * l, f.centre[1] - a[1] * l], [f.centre[0] + a[0] * l, f.centre[1] + a[1] * l]]
}

/// Whether two fence pieces cross and both reach well past the other.
fn crossed(a: &Footprint, b: &Footprint) -> bool {
    const PAST: f32 = 0.45;
    let ([p, q], [c, d]) = (spine(a), spine(b));
    let (r, s) = ([q[0] - p[0], q[1] - p[1]], [d[0] - c[0], d[1] - c[1]]);
    let (lr, ls) = (r[0].hypot(r[1]), s[0].hypot(s[1]));
    let den = r[0] * s[1] - r[1] * s[0];
    if (den / (lr * ls).max(0.01)).abs() < 0.15 {
        return false;
    }
    let e = [c[0] - p[0], c[1] - p[1]];
    let (t, u) = ((e[0] * s[1] - e[1] * s[0]) / den * lr, (e[0] * r[1] - e[1] * r[0]) / den * ls);
    t > PAST && lr - t > PAST && u > PAST && ls - u > PAST
}

/// A stretch of a fence by the road.
pub(super) struct Front {
    /// How far along the street it starts and ends, in the order of the fence.
    pub t: [f32; 2],
    /// The same along the fence.
    pub from: f32,
    pub to: f32,
}

impl Front {
    fn long(&self) -> f32 {
        self.to - self.from
    }
    /// How far along the fence a place on the street is. A bend makes the two differ a little.
    fn along(&self, t: f32) -> f32 {
        let across = self.t[1] - self.t[0];
        self.from + if across.abs() < 0.01 { 0.0 } else { (t - self.t[0]) / across * self.long() }
    }
}
