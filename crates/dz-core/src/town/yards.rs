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
use rand::{Rng, SeedableRng};
use std::f32::consts::{FRAC_PI_2, PI};

pub(super) const SHEDS: [&str; 10] = ["shed_w1", "shed_w2", "shed_w3", "shed_w4", "shed_w5", "shed_w6", "shed_m1", "shed_m3", "shed_m2", "shed_m4"];
const METAL_SHEDS: [&str; 4] = ["shed_m1", "shed_m2", "shed_m3", "shed_m4"];
pub(super) const FRUIT: [&str; 6] = ["t_malusdomestica_2s", "t_malusdomestica_3s", "t_pyruscommunis_2s", "t_pyruscommunis_3s", "t_prunusdomestica_2s", "t_malusdomestica_1s"];
pub(super) const SHADE: [&str; 5] = ["t_fagussylvatica_2s", "t_fraxinusexcelsior_2s", "t_betulapendula_2s", "t_quercusrobur_2s", "t_juglansregia_2s"];
const BUSHES: [&str; 4] = ["b_prunusspinosa_1s", "b_corylusavellana_1f", "b_sambucusnigra_1s", "b_rosacanina_2s"];
const WEEDS: [&str; 2] = ["p_heracleum", "p_urtica"];

/// Household style rolled per residential plot so neighbouring gardens look distinct.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlotArchetype {
    Suburban,
    Homestead,
    Workshop,
    Overgrown,
    Minimal,
    Weathered,
}

impl PlotArchetype {
    fn roll(rng: &mut StdRng) -> Self {
        let r: f32 = rng.gen();
        if r < 0.28 { Self::Suburban }
        else if r < 0.54 { Self::Homestead }
        else if r < 0.68 { Self::Workshop }
        else if r < 0.82 { Self::Overgrown }
        else if r < 0.92 { Self::Minimal }
        else { Self::Weathered }
    }
}

/// Interior angle (in radians) at vertex `idx` of a polygon ring.
fn interior_angle(ring: &[Point], idx: usize) -> f32 {
    let n = ring.len();
    if n < 3 { return FRAC_PI_2; }
    let prev = ring[(idx + n - 1) % n];
    let cur = ring[idx];
    let next = ring[(idx + 1) % n];
    let a = [prev[0] - cur[0], prev[1] - cur[1]];
    let b = [next[0] - cur[0], next[1] - cur[1]];
    let la = a[0].hypot(a[1]).max(1e-4);
    let lb = b[0].hypot(b[1]).max(1e-4);
    let dot = ((a[0] * b[0] + a[1] * b[1]) / (la * lb)).clamp(-1.0, 1.0);
    dot.acos()
}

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
        // To a house in the second row one comes by its way.
        let by_right = self.rear(plot.placed).map_or(on_right >= left, |r| local(&self.at(r.street, r.side, r.gate(), r.d[0]).0).0 > 0.0);
        let drive = (wide >= 4.0).then(|| if by_right { house[0] + (on_right * 0.5).min(3.2) } else { -house[0] - (left * 0.5).min(3.2) });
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
        let inside = f.grown(0.05).corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
        let max_drop = (self.g.ground.max_slope.clamp(5.0, 45.0).to_radians().tan() * f.reach().max(1.5) * 1.8).max(0.95);
        if !inside || self.site.solids.hit(&f, room) || self.free.hit(&f, 0.0) || !self.off_roads(&f, 0.35) || !self.off_walks(&f, 0.1) || !self.site.dry(self.w, at) || self.unevenness(&f) > max_drop {
            return false;
        }
        self.put(o, f);
        true
    }

    /// A tree or bush: only its trunk takes up ground, but its crown keeps off the walls.
    pub fn plant(&mut self, name: &str, at: Point, crown: f32, outline: Option<&[Point]>, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(self.local(name)) else { return false };
        let trunk = Footprint::new(at, 0.0, [0.4, 0.4]);
        if outline.is_some_and(|o| !trunk.grown(0.3).corners().iter().all(|c| crate::shapes::point_in_polygon(o, c[0], c[1]))) || self.site.solids.hit(&trunk, crown) || self.free.hit(&trunk, 0.2) || !self.off_roads(&trunk, 0.8) || !self.site.dry(self.w, at) {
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
    /// game's maps stands. Respects acute polygon corners so outbuildings never poke through
    /// adjacent fences. Gives where it stands.
    pub fn by_fence(&mut self, name: &str, yard: &Yard, spot: Spot, off: f32, room: f32, rng: &mut StdRng) -> Option<Point> {
        let m = self.model(self.local(name))?;
        let backoff_for = |p: Point, deep: f32| -> f32 {
            let Some(idx) = yard.outline.iter().position(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 0.25) else { return 0.4 };
            let ang = interior_angle(&yard.outline, idx);
            if ang < 1.43 {
                // Acute corner (<82 deg): back off by depth / tan(angle/2) so box stays inside.
                ((deep + off) / (ang * 0.5).tan().max(0.35) + 0.3).min(3.2)
            } else {
                0.3
            }
        };
        for _ in 0..18 {
            let side = self.front_of(&m, super::TownFront::Auto, rng);
            let (wide, deep) = m.half(side);
            let fits = |b: &&([Point; 2], Point, bool)| {
                if matches!(spot, Spot::Back) && !b.2 { return false; }
                let pad_a = backoff_for(b.0[0], deep);
                let pad_b = backoff_for(b.0[1], deep);
                length(&b.0) > 2.0 * wide + pad_a + pad_b
            };
            let pool: Vec<_> = yard.borders.iter().filter(fits).collect();
            let Ok(([a, b], inward, _)) = pool.choose_weighted(rng, |b| length(&b.0)).copied() else { return None };
            let long = length(&[*a, *b]);
            let d = [(b[0] - a[0]) / long, (b[1] - a[1]) / long];
            let (least, most) = (wide + backoff_for(*a, deep), long - wide - backoff_for(*b, deep));
            if least >= most { continue; }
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

    /// Finds the largest unobstructed circular pocket behind the building inside an irregular
    /// plot polygon. Returns `(world_centre, radius)`.
    pub fn open_pocket(&self, yard: &Yard) -> Option<(Point, f32)> {
        let y0 = yard.house[1] + 2.0;
        let y1 = yard.y[1] - 1.5;
        if y1 - y0 < 3.0 || yard.x[1] - yard.x[0] < 4.0 {
            return None;
        }
        let mut best: Option<(Point, f32)> = None;
        let step = 2.4f32;
        let mut y = y0;
        while y <= y1 {
            let mut x = yard.x[0] + 1.5;
            while x <= yard.x[1] - 1.5 {
                let p = yard.at(x, y);
                if crate::shapes::point_in_polygon(&yard.outline, p[0], p[1]) {
                    let n = yard.outline.len();
                    let mut r = (0..n)
                        .map(|k| crate::footprint::to_segment(p, yard.outline[k], yard.outline[(k + 1) % n]).0)
                        .fold(f32::MAX, f32::min);
                    let probe = Footprint::new(p, 0.0, [0.2, 0.2]);
                    for s in self.site.solids.near(&probe, r.min(14.0)) {
                        let d = s.gap(&probe);
                        r = r.min(d.max(0.0));
                    }
                    for s in self.free.near(&probe, r.min(14.0)) {
                        let d = s.gap(&probe);
                        r = r.min(d.max(0.0));
                    }
                    if r >= 2.2 && best.is_none_or(|b| r > b.1) {
                        best = Some((p, r));
                    }
                }
                x += step;
            }
            y += step;
        }
        best
    }

    /// Scatters tufts of weeds (`p_heracleum`, `p_urtica`) tucked along plot borders and corners.
    pub fn place_weeds(&mut self, yard: &Yard, factor: f32, rng: &mut StdRng) {
        let share = (self.g.yards.weeds * factor).clamp(0.0, 1.5);
        if share <= 0.02 || yard.borders.is_empty() {
            return;
        }
        let count = (yard.borders.len() as f32 * 3.6 * share).round().clamp(2.0, 26.0) as usize;
        for _ in 0..count {
            let Some(([a, b], inward, _)) = yard.borders.choose(rng).copied() else { break };
            let t = rng.gen_range(0.06..0.94f32);
            let off = rng.gen_range(0.35..1.25f32);
            let p = [a[0] + (b[0] - a[0]) * t + inward[0] * off, a[1] + (b[1] - a[1]) * t + inward[1] * off];
            if !crate::shapes::point_in_polygon(&yard.outline, p[0], p[1]) {
                continue;
            }
            let Some(m) = self.model(self.local(WEEDS.choose(rng).unwrap())) else { continue };
            let box_f = Footprint::new(p, 0.0, [0.3, 0.3]);
            if self.site.solids.hit(&box_f, 0.05) || !self.off_roads(&box_f, 0.4) {
                continue;
            }
            let (mut o, _) = self.pose(&m, 0, p, 0.0, rng.gen_range(0.0..360.0));
            o.scale = rng.gen_range(0.8..1.2);
            self.out.objects.push(o);
        }
    }

    /// Footpath panels from the front gate to the front door and concrete driveways (hard surface
    /// + parallel concrete panel tracks) from the gate past the house.
    fn footpath_and_drive(&mut self, yard: &Yard, arch: PlotArchetype, rng: &mut StdRng) {
        let share = self.g.yards.driveways.clamp(0.0, 1.0);
        if share <= 0.01 || matches!(arch, PlotArchetype::Overgrown | PlotArchetype::Weathered) {
            return;
        }
        let front = -yard.house[1];
        let depth = front - yard.y[0];
        if depth > 1.8 && rng.gen::<f32>() < share {
            if let Some(m) = self.model(super::data::path("path_panels_damaged")) {
                let start = yard.at(0.0, yard.y[0] + 0.6);
                let end = yard.at(0.0, front - 0.5);
                self.panels(&m, &[start, end]);
            }
        }
        if let Some(dx) = yard.drive {
            if matches!(arch, PlotArchetype::Suburban | PlotArchetype::Workshop | PlotArchetype::Homestead) && rng.gen::<f32>() < share * 0.9 {
                let y0 = yard.y[0] + 0.3;
                let y1 = (yard.house[1] + 4.0).min(yard.y[1] - 1.5);
                if y1 - y0 > 3.2 {
                    // Paint a paved/concrete driveway strip inside the yard.
                    let poly = [
                        yard.at(dx - 1.65, y0),
                        yard.at(dx + 1.65, y0),
                        yard.at(dx + 1.65, y1),
                        yard.at(dx - 1.65, y1),
                    ];
                    if poly.iter().all(|p| crate::shapes::point_in_polygon(&yard.outline, p[0], p[1])) {
                        self.plazas.push(poly.to_vec());
                    }
                    // Lay concrete driveway panels along the track (parallel to the drive, never
                    // sideways kerbs on grass).
                    if let Some(m) = self.model(super::data::path("path_panels_damaged")) {
                        let offsets: &[f32] = if arch == PlotArchetype::Suburban || rng.gen_bool(0.55) { &[-0.85, 0.85] } else { &[0.0] };
                        for &off in offsets {
                            let a = yard.at(dx + off, y0 + 0.3);
                            let b = yard.at(dx + off, y1 - 0.2);
                            if crate::shapes::point_in_polygon(&yard.outline, a[0], a[1])
                                && crate::shapes::point_in_polygon(&yard.outline, b[0], b[1])
                            {
                                self.panels(&m, &[a, b]);
                            }
                        }
                    }
                }
            }
        }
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
            if !role.has_yard() {
                self.keep_ways_free(plot, &yard);
            }
            match role {
                TownRole::Home => self.home_yard(&yard, 1.0, rng),
                TownRole::Terrace => self.fill_back_yard(plot, &yard, rng),
                TownRole::Flats => self.flats_yard(&yard, rng),
                TownRole::Church => self.church_yard(&yard, rng),
                _ => {}
            }
            if !matches!(role, TownRole::Home | TownRole::Terrace | TownRole::Flats) && !role.has_yard() {
                self.surroundings(role, &yard, rng);
                if role == TownRole::School {
                    self.green_yard(&yard, rng);
                } else if role != TownRole::Church {
                    self.front_yard(role, &yard, rng);
                }
            }
            self.service_things(role, &yard, rng);
        }
        self.plots = plots;
        // Detached homes on tight curves or corners that could not fit a full fenced plot still
        // get a live yard (shed, bench, trees, bushes, weeds) so no house stands bare.
        let has_plot: std::collections::HashSet<usize> = self.plots.iter().map(|p| p.placed).collect();
        for k in 0..self.placed.len() {
            let role = self.placed[k].role;
            if self.sets.contains_key(&k) {
                continue;
            }
            if role == TownRole::Home && !has_plot.contains(&k) {
                let p = self.placed[k].clone();
                let mut yard_opt = self.small_plot(k).map(|pl| self.yard(&pl));
                if yard_opt.is_none() {
                    let f = p.foot;
                    let grown = Footprint {
                        centre: f.at(0.0, 2.5),
                        axes: f.axes,
                        half: [f.half[0] + 6.5, f.half[1] + 8.5],
                    };
                    yard_opt = Some(Yard::round(&grown, &f, 2.5));
                }
                if let Some(yard) = yard_opt {
                    self.home_yard(&yard, 0.85, rng);
                }
                continue;
            }
            if !matches!(role, TownRole::Kiosk | TownRole::Garage) {
                continue;
            }
            if let Some(plot) = self.small_plot(k) {
                let yard = self.yard(&plot);
                self.service_things(role, &yard, rng);
            }
        }
        self.fill_square(rng);
        self.free = Default::default();
        self.fill_gardens(rng);
        self.grow_over(rng);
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

    /// A yard as round the houses of the game's maps: rolls a household archetype from the seed so
    /// neighbouring plots vary in character (suburban driveway, homestead, workshop, overgrown,
    /// minimal, weathered), backs outbuildings out of acute polygon corners, and places focal
    /// groupings inside the largest unobstructed [`open_pocket`].
    pub fn home_yard(&mut self, yard: &Yard, full: f32, rng: &mut StdRng) {
        let want = self.g.yards.clone();
        let arch = PlotArchetype::roll(rng);
        let away = yard.away();
        let [hx, hy] = yard.house;
        let behind = yard.y[1] - hy;
        let ground = (yard.x[1] - yard.x[0]) * behind.max(0.0);
        let arch_scale = match arch {
            PlotArchetype::Minimal => 0.55,
            PlotArchetype::Overgrown => 0.8,
            PlotArchetype::Weathered => 0.85,
            _ => 1.1,
        };
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * full * arch_scale;

        // Footpath panels from the gate to the door & driveway kerbs (BalticRus signature).
        self.footpath_and_drive(yard, arch, rng);

        // Garage or workshop at the end of the drive.
        let garage_chance = match arch {
            PlotArchetype::Suburban | PlotArchetype::Workshop => want.sheds * 0.45 * full,
            PlotArchetype::Minimal => 0.0,
            _ => want.sheds * 0.16 * full,
        };
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < garage_chance) {
            let model = if arch == PlotArchetype::Workshop && rng.gen_bool(0.4) { "workshop1" } else { "garage_small" };
            let _ = self.set(model, yard, yard.at(x, hy + rng.gen_range(2.0..7.0)), away + PI, 0.0, 0.9, rng)
                || self.set("garage_small", yard, yard.at(x, hy + rng.gen_range(2.0..7.0)), away + PI, 0.0, 0.9, rng);
        }

        // The corner the household works in: what comes later keeps near the first shed.
        let mut work: Option<Point> = None;
        let sheds = if arch == PlotArchetype::Minimal {
            usize::from(want.sheds > 0.0 && rng.gen::<f32>() < (want.sheds * 0.85 * full).clamp(0.0, 0.95))
        } else if want.sheds > 0.0 && (matches!(arch, PlotArchetype::Homestead | PlotArchetype::Workshop | PlotArchetype::Suburban | PlotArchetype::Overgrown) && full >= 0.8 || has(want.sheds, rng)) {
            1 + usize::from(ground > 320.0 && rng.gen_bool(0.45))
        } else {
            0
        };
        for _ in 0..sheds {
            let name = if arch == PlotArchetype::Workshop { *METAL_SHEDS.choose(rng).unwrap() } else { *SHEDS.choose(rng).unwrap() };
            let spot = work.map_or(Spot::Corner, |p| Spot::Near(p, 6.0));
            let at = self.by_fence(name, yard, spot, 0.2, 0.55, rng)
                .or_else(|| self.by_fence(name, yard, Spot::Any, 0.2, 0.4, rng))
                .or_else(|| {
                    self.open_pocket(yard).filter(|(_, pr)| *pr >= 2.6).and_then(|(pc, _)| {
                        self.set(name, yard, pc, away + PI, rng.gen_range(-10.0..10.0), 0.4, rng).then_some(pc)
                    })
                });
            work = work.or(at);
        }
        let near = |work: Option<Point>, by: f32, rng: &mut StdRng| match work { Some(p) if rng.gen_bool(0.7) => Spot::Near(p, by), _ => Spot::Any };
        let want_toilet = want.toilets > 0.0 && (matches!(arch, PlotArchetype::Homestead | PlotArchetype::Overgrown) && full >= 0.8 || has(want.toilets, rng));
        if want_toilet {
            let _ = self.by_fence("misc_toilet_dry", yard, Spot::Back, 0.1, 0.4, rng).is_some()
                || self.by_fence("misc_toilet_dry", yard, Spot::Any, 0.1, 0.35, rng).is_some();
        }
        let want_animals = want.animals > 0.0 && (arch == PlotArchetype::Homestead && full >= 0.8 || has(want.animals, rng));
        if want_animals {
            for (name, off) in [("misc_chickencoop", 0.4), ("misc_hutch", 0.1)] {
                if arch == PlotArchetype::Homestead || rng.gen_bool(0.65) {
                    let spot = near(work, 7.0, rng);
                    let at = self.by_fence(name, yard, spot, off, 0.4, rng);
                    work = work.or(at);
                }
            }
        }
        if want.animals > 0.0 && (matches!(arch, PlotArchetype::Suburban | PlotArchetype::Homestead) && rng.gen_bool(0.65) || has(want.animals * 0.5, rng)) {
            self.by_wall("misc_doghouse", yard, &[0, 1, 3], 0.1, 0.1, rng);
        }
        if arch == PlotArchetype::Workshop {
            for name in ["misc_tirepile", "misc_pallets3", "misc_boxwooden"] {
                if rng.gen_bool(0.85) {
                    let _ = self.by_fence(name, yard, near(work, 6.0, rng), 0.2, 0.2, rng)
                        .or_else(|| self.by_wall(name, yard, &[1, 2, 3], 0.25, 0.15, rng));
                }
            }
        }
        if arch == PlotArchetype::Weathered {
            for name in ["rubble_bricks1", "misc_timbers1", "garbage_pile3"] {
                if rng.gen_bool(0.8) {
                    self.by_fence(name, yard, Spot::Any, 0.3, 0.2, rng);
                }
            }
        }
        let want_garden = want.gardens > 0.0 && behind > 7.5 && (arch == PlotArchetype::Homestead && full >= 0.8 || arch == PlotArchetype::Suburban && rng.gen_bool(0.55) || has(want.gardens, rng));
        if want_garden {
            let name = if rng.gen_bool(0.72) { "misc_greenhouse" } else { "misc_polytunnel" };
            let placed_gh = self.by_fence(name, yard, if rng.gen_bool(0.5) { Spot::Corner } else { Spot::Back }, 0.35, 0.6, rng)
                .or_else(|| self.by_fence(name, yard, Spot::Any, 0.35, 0.5, rng));
            if let Some(p) = placed_gh {
                if rng.gen_bool(0.25) {
                    let side = if yard.local(p)[0] > 0.0 { -1.0 } else { 1.0 };
                    self.set("misc_boogieman", yard, [p[0] + yard.right[0] * side * 5.0, p[1] + yard.right[1] * side * 5.0], away + PI, rng.gen_range(-20.0..20.0), 0.8, rng);
                }
            }
        }
        if self.g.region == super::TownRegion::Livonia && rng.gen::<f32>() < 0.4 * full.max(0.6) {
            self.by_wall("misc_gasmetercabinet", yard, &[0, 1, 3], 0.0, 0.0, rng);
        }
        if has(want.tanks, rng) {
            let _ = rng.gen_bool(0.4) && self.by_fence("tank_small_gas", yard, Spot::Any, 0.7, 0.4, rng).is_some()
                || self.by_wall("tank_small_gas", yard, &[1, 2, 3], 0.6, 0.35, rng).is_some();
        }
        if want.wood > 0.0 && (matches!(arch, PlotArchetype::Homestead | PlotArchetype::Suburban) && rng.gen_bool(0.75) || has(want.wood, rng)) {
            let spot = near(work, 5.0, rng);
            let at = if rng.gen_bool(0.55) { self.by_wall("misc_woodreserve", yard, &[1, 2, 3], 0.05, 0.0, rng) } else { self.by_fence("misc_woodreserve", yard, spot, 0.1, 0.1, rng) };
            if let Some(p) = at {
                if rng.gen_bool(0.45) {
                    self.by_wall("misc_woodpile1", yard, &[1, 2, 3], 0.1, 0.05, rng);
                }
                if rng.gen_bool(0.55) {
                    let _ = (0..8).any(|_| {
                        let a = rng.gen_range(0.0..2.0 * PI);
                        let d = rng.gen_range(1.6..2.6);
                        self.set("misc_woodblock", yard, [p[0] + a.sin() * d, p[1] + a.cos() * d], away, rng.gen_range(0.0..360.0), 0.3, rng)
                    });
                }
            }
        }
        if want.seats > 0.0 && (matches!(arch, PlotArchetype::Suburban | PlotArchetype::Homestead | PlotArchetype::Minimal) || has(want.seats, rng)) {
            if rng.gen_bool(0.7) {
                self.by_wall("misc_bench3", yard, &[0, 0, 1, 2, 3], 0.05, 0.05, rng);
            }
            // Place outdoor sitting area (table + 4 plastic chairs + sunshade) in the OpenPocket,
            // matching the simulator's Suburban/Homestead patio focal grouping.
            let mut placed_table = false;
            if matches!(arch, PlotArchetype::Suburban | PlotArchetype::Homestead) && rng.gen_bool(0.8) {
                let pocket = self.open_pocket(yard).filter(|(_, pr)| *pr >= 2.2).map(|(pc, _)| pc)
                    .or_else(|| (behind > 5.5).then(|| yard.at(0.0, hy + (behind * 0.45).clamp(2.8, 7.0))));
                if let Some(pc) = pocket {
                    if self.set("misc_woodtable_outdoor", yard, pc, away, rng.gen_range(-12.0..12.0), 0.35, rng) {
                        placed_table = true;
                        let (tx, tz) = self.model(super::data::path("misc_woodtable_outdoor")).map(|m| m.info.footprint()).unwrap_or((1.1, 0.9));
                        let (cx_off, cy_off) = (tx.max(1.0) + 0.65, tz.max(0.8) + 0.65);
                        if let Some(m) = self.model(super::data::path("misc_sunshade")).filter(|_| rng.gen_bool(0.7)) {
                            let (o, _) = self.pose(&m, 0, pc, away, rng.gen_range(0.0..90.0));
                            self.out.objects.push(o);
                        }
                        for (dx, dy, yaw_off) in [(-cx_off, 0.0f32, -FRAC_PI_2), (cx_off, 0.0, FRAC_PI_2), (0.0, -cy_off, 0.0), (0.0, cy_off, PI)] {
                            let cp = [pc[0] + yard.right[0] * dx + yard.back[0] * dy, pc[1] + yard.right[1] * dx + yard.back[1] * dy];
                            self.set("misc_chair_plastic", yard, cp, away + yaw_off, rng.gen_range(-15.0..15.0), 0.05, rng);
                        }
                    }
                }
            }
            if !placed_table && rng.gen_bool(0.6) {
                let off = rng.gen_range(0.9..2.2);
                if let Some(p) = self.by_wall("misc_woodtable_outdoor", yard, &[2, 2, 1, 3], off, 0.4, rng) {
                    if rng.gen_bool(0.45) {
                        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                        self.set("misc_sunshade", yard, [p[0] + yard.right[0] * side * 2.5, p[1] + yard.right[1] * side * 2.5], away, 0.0, 0.05, rng);
                    }
                }
            }
        }
        if want.animals > 0.0 && (arch == PlotArchetype::Homestead && rng.gen_bool(0.45) || has(want.animals * 0.16, rng)) {
            let side = if yard.drive.is_some_and(|d| d > 0.0) { -1.0 } else { 1.0 };
            let _ = self.set("misc_well", yard, yard.at(side * (hx - 0.5), hy + 3.2), away, 0.0, 0.6, rng)
                || self.open_pocket(yard).filter(|(_, pr)| *pr >= 2.2).is_some_and(|(pc, _)| self.set("misc_well", yard, pc, away, 0.0, 0.6, rng));
        }
        if want.bins > 0.0 && (rng.gen_bool(0.75) || has(want.bins, rng)) {
            let x = yard.drive.map_or(hx * 0.6, |d| d - 2.9 * d.signum());
            self.set("garbage_bin", yard, yard.at(x, yard.y[0] + 0.7), away + PI, rng.gen_range(-8.0..8.0), 0.1, rng);
        }
        let rubbish_mult = match arch { PlotArchetype::Overgrown | PlotArchetype::Weathered => 2.5, PlotArchetype::Workshop => 1.8, _ => 1.0 };
        if rng.gen::<f32>() < want.rubbish * full * rubbish_mult {
            let name = *["garbage_pile1", "garbage_pile3", "misc_timbers1", "misc_pallets1"].choose(rng).unwrap();
            let spot = near(work, 5.0, rng);
            self.by_fence(name, yard, spot, 0.2, 0.2, rng);
            if matches!(arch, PlotArchetype::Overgrown | PlotArchetype::Weathered) {
                let span = hx.max(1.5);
                self.litter("garbage_groundsq_3m", yard.at(rng.gen_range(-span..span), yard.y[0] + rng.gen_range(1.2..2.8)), rng.gen_range(0.0..2.0 * PI));
            }
        }
        let wreck_chance = match arch {
            PlotArchetype::Suburban | PlotArchetype::Workshop => want.wrecks * 3.0 * full,
            PlotArchetype::Minimal => want.wrecks * 0.5 * full,
            _ => want.wrecks * full,
        };
        if let Some(x) = yard.drive.filter(|_| rng.gen::<f32>() < wreck_chance) {
            let nose = if rng.gen_bool(0.5) { 0.0 } else { PI };
            let at = yard.at(x, -hy + rng.gen_range(1.0..5.0));
            if self.car(CARS.choose(rng).unwrap(), at, away + nose, rng.gen_range(-3.0..3.0), Some(&yard.outline)) {
                self.litter("wreck_decal_small1", at, away + nose);
            }
        }
        if want.trees > 0.0 && (matches!(arch, PlotArchetype::Suburban | PlotArchetype::Homestead | PlotArchetype::Minimal | PlotArchetype::Overgrown) || has(want.trees, rng)) {
            self.orchard(yard, ground, rng);
        }
        let bush_mult = if arch == PlotArchetype::Overgrown { 2.0 } else { 1.3 };
        if want.bushes > 0.0 && (rng.gen::<f32>() < (want.bushes * full * bush_mult).clamp(0.0, 0.95)) {
            self.bushes(yard, rng);
            if matches!(arch, PlotArchetype::Overgrown | PlotArchetype::Homestead | PlotArchetype::Suburban) {
                self.bushes(yard, rng);
            }
        }
        let weed_mult = match arch { PlotArchetype::Overgrown => 2.0, PlotArchetype::Weathered => 1.7, PlotArchetype::Minimal => 0.5, _ => 1.1 };
        self.place_weeds(yard, full * weed_mult, rng);
    }

    /// A row of bushes along fences plus lush corner clusters in acute/back polygon vertices.
    pub fn bushes(&mut self, yard: &Yard, rng: &mut StdRng) {
        let kind = *BUSHES.choose(rng).unwrap();
        if let Some(([a, b], inward, _)) = yard.borders.choose(rng).copied() {
            let long = length(&[a, b]);
            let step = rng.gen_range(2.2..3.4);
            let mut s = rng.gen_range(1.0..step);
            let count = rng.gen_range(3..=7);
            for _ in 0..count {
                if s > long - 1.0 {
                    break;
                }
                let off = rng.gen_range(1.0..1.6);
                let p = [a[0] + (b[0] - a[0]) * s / long + inward[0] * off, a[1] + (b[1] - a[1]) * s / long + inward[1] * off];
                self.plant(kind, p, 0.8, Some(&yard.outline), rng);
                s += step * rng.gen_range(0.85..1.15);
            }
        }
        // Tuck bush clusters into acute and rear polygon corners (matches simulator step 10).
        let n = yard.outline.len();
        if n >= 3 {
            for i in 0..n {
                let ang = interior_angle(&yard.outline, i);
                if ang < 1.43 || rng.gen_bool(0.35) {
                    let prev = yard.outline[(i + n - 1) % n];
                    let cur = yard.outline[i];
                    let next = yard.outline[(i + 1) % n];
                    let bx = (prev[0] + next[0]) * 0.5 - cur[0];
                    let by = (prev[1] + next[1]) * 0.5 - cur[1];
                    let bl = bx.hypot(by).max(1e-3);
                    let p = [cur[0] + bx / bl * 1.9, cur[1] + by / bl * 1.9];
                    if crate::shapes::point_in_polygon(&yard.outline, p[0], p[1]) {
                        self.plant(*BUSHES.choose(rng).unwrap(), p, 0.85, Some(&yard.outline), rng);
                    }
                }
            }
        }
    }

    /// Fruit trees in rows behind the house, plus irregular-polygon interior fallback so curved
    /// and wedge-shaped plots never end up empty.
    pub fn orchard(&mut self, yard: &Yard, ground: f32, rng: &mut StdRng) {
        let hy = yard.house[1];
        let count = ((ground / 100.0) * rng.gen_range(0.5..1.3)).round().clamp(2.0, 9.0) as usize;
        let kinds = [*FRUIT.choose(rng).unwrap(), *FRUIT.choose(rng).unwrap()];
        let step = rng.gen_range(4.6..5.8f32);
        // From one back corner on, row by row towards the house.
        let from_right = rng.gen_bool(0.5);
        let across = ((yard.x[1] - yard.x[0] - 4.0) / step).floor().max(0.0) as usize + 1;
        let per_row = across.min((count as f32).sqrt().ceil() as usize + 1);
        let mut planted = 0;
        for row in 0..4 {
            let y = yard.y[1] - 2.4 - row as f32 * step;
            if y < hy + 2.8 {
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
                planted += usize::from(self.plant(kinds[usize::from(row > 1)], p, 1.6, Some(&yard.outline), rng));
            }
        }
        // Fallback for curved/trapezoid/wedge plots where bounding-box corners lie outside the polygon.
        if planted < 2 && yard.x[0] + 2.0 < yard.x[1] - 2.0 && hy + 2.4 < yard.y[1] - 1.8 {
            let want_more = count.min(4);
            for _ in 0..24 {
                if planted >= want_more {
                    break;
                }
                let p = yard.at(rng.gen_range(yard.x[0] + 2.0..yard.x[1] - 2.0), rng.gen_range(hy + 2.4..yard.y[1] - 1.8));
                if crate::shapes::point_in_polygon(&yard.outline, p[0], p[1]) {
                    planted += usize::from(self.plant(*FRUIT.choose(rng).unwrap(), p, 1.5, Some(&yard.outline), rng));
                }
            }
        }
        if ground > 220.0 && rng.gen_bool(0.35) {
            // An old shade tree by the fence.
            if let Some(([a, b], inward, _)) = yard.borders.choose(rng).copied() {
                let k = rng.gen_range(0.2..0.8);
                let p = [a[0] + (b[0] - a[0]) * k + inward[0] * 2.5, a[1] + (b[1] - a[1]) * k + inward[1] * 2.5];
                self.plant(SHADE.choose(rng).unwrap(), p, 2.3, Some(&yard.outline), rng);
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

    /// Churches stand among old trees, fallen leaves, a calvary cross, and (in ~65% of cases, as
    /// on Chernarus and Livonia) a churchyard cemetery behind/beside the nave.
    fn church_yard(&mut self, yard: &Yard, rng: &mut StdRng) {
        self.green_yard(yard, rng);
        let away = yard.away();
        let [hx, hy] = yard.house;
        // Calvary cross beside the entrance path.
        let cross_side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        self.set("misc_calvary1", yard, yard.at(cross_side * (hx * 0.45 + 2.0), -hy - 2.8), away + PI, 0.0, 0.4, rng);
        // Fallen leaves under old trees.
        if yard.x[0] + 1.5 < yard.x[1] - 1.5 && yard.y[0] + 1.5 < yard.y[1] - 1.5 {
            for _ in 0..6 {
                let p = yard.at(rng.gen_range(yard.x[0] + 1.5..yard.x[1] - 1.5), rng.gen_range(yard.y[0] + 1.5..yard.y[1] - 1.5));
                if crate::shapes::point_in_polygon(&yard.outline, p[0], p[1]) {
                    self.litter(if rng.gen_bool(0.5) { "l_plane" } else { "l_long_pile_a" }, p, rng.gen_range(0.0..2.0 * PI));
                }
            }
        }
        // Optional churchyard cemetery behind and beside the church (GridAreaGen::cemetery pattern).
        let share = self.g.services.church_cemetery.clamp(0.0, 1.0);
        if share > 0.0 && rng.gen::<f32>() < share && yard.y[1] - hy > 8.0 {
            let y0 = (-hy * 0.3).max(yard.y[0] + 2.0);
            let y1 = yard.y[1] - 1.2;
            let frame = Footprint {
                centre: yard.at((yard.x[0] + yard.x[1]) * 0.5, (y0 + y1) * 0.5),
                axes: [yard.right, yard.back],
                half: [(yard.x[1] - yard.x[0]) * 0.5, (y1 - y0) * 0.5],
            };
            self.fill_cemetery_grid(&yard.outline, &frame, away, rng);
        }
        self.place_weeds(yard, 0.7, rng);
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
        self.fence_back_yards(&plots, &mut laid, &mut pieces, rng);
        let usable = |list: &'_ [super::TownFence]| list.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).cloned().collect::<Vec<_>>();
        let (fences, services) = (usable(&want.fences), usable(&want.service_fences));
        let (fences, services): (Vec<&super::TownFence>, Vec<&super::TownFence>) = (fences.iter().collect(), services.iter().collect());
        for plot in plots.iter().filter(|p| !(fences.is_empty() && services.is_empty()) && want.fenced > 0.0 && !self.sets.contains_key(&p.placed) && !self.backs.contains_key(&p.placed)).collect::<Vec<_>>() {
            let role = self.placed[plot.placed].role;
            let area = { let h = self.placed[plot.placed].foot.half; 4.0 * h[0] * h[1] };
            let share = match role {
                TownRole::Home => 1.0,
                TownRole::Church | TownRole::School | TownRole::Farm => 1.2,
                // Nobody leaves a factory open.
                TownRole::Works => 4.0,
                TownRole::Shop if area > super::surroundings::MARKET || self.lots.iter().any(|l| l.before.is_some_and(|b| b.0 == plot.placed)) => 1.1,
                TownRole::Clinic if ground_behind(role, area) > 20.0 => 1.2,
                TownRole::Clinic | TownRole::Police => 0.7,
                TownRole::Flats | TownRole::Office => 0.0,
                _ => 0.3,
            };
            if rng.gen::<f32>() > want.fenced * share {
                continue;
            }
            let behind_cars = self.lots.iter().any(|l| l.before.is_some_and(|b| b.0 == plot.placed));
            let front = !behind_cars && rng.gen::<f32>() < want.front_fence || matches!(role, TownRole::Church | TownRole::School | TownRole::Works);
            let service = matches!(role, TownRole::Shop | TownRole::Clinic | TownRole::Police | TownRole::FireStation | TownRole::Garage | TownRole::PetrolStation | TownRole::Works);
            let fences = if service && !services.is_empty() { &services } else { &fences };
            let pool: Vec<&&super::TownFence> = fences.iter().filter(|f| f.street || !front).collect();
            let role_wall = match role {
                TownRole::Church => Some(("wall_cgry_5", "wall_gate_cgry")),
                TownRole::Clinic => Some(("wall_cbrk_5", "wall_gate_feng")),
                TownRole::FireStation => Some(("wall_indcnc_4", "")),
                TownRole::Police => Some((super::data::like_on(self.g.region, "wall_indvar3_5"), "")),
                TownRole::School => Some(("wall_cncsmall_8", "")),
                _ => None,
            };
            let custom_role_fence = role_wall.and_then(|(w, g)| {
                let wp = super::data::path(w);
                (!wp.is_empty() && self.model(wp).is_some()).then(|| {
                    let gp = if !g.is_empty() && self.model(super::data::path(g)).is_some() { super::data::path(g).to_string() } else { String::new() };
                    super::TownFence { model: wp.to_string(), weight: 1.0, street: true, gate: gp, wide_gate: String::new() }
                })
            });
            let Some(fence) = custom_role_fence.as_ref().or_else(|| pool.choose_weighted(rng, |f| f.weight).ok().copied().or_else(|| fences.first()).copied()) else { continue };
            let yard = self.yard(plot);
            // Never wrap an impossibly cramped sliver hugging the house on every side. Plots with
            // normal side yards still get fenced even when a curving back street runs closer behind.
            if !matches!(role, TownRole::Church | TownRole::School | TownRole::Works | TownRole::Farm) {
                let back_gap = yard.y[1] - yard.house[1];
                let left_gap = -yard.house[0] - yard.x[0];
                let right_gap = yard.x[1] - yard.house[0];
                if back_gap < 1.4 && left_gap < 2.2 && right_gap < 2.2 {
                    continue;
                }
            }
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
            let open_share = want.open_gates.clamp(0.0, 1.0);
            let inward_pt = Some(plot.house.foot.centre);
            // Add damaged fence stretches (`_d`, `_hole`) away from gates and shared borders.
            let damage_share = want.fence_damage.clamp(0.0, 0.8);
            if damage_share > 0.0 {
                let total_len = length(&line);
                let step = 4.2f32;
                let mut t = step * 0.5;
                while t < total_len - step * 0.5 {
                    let near_gate = openings.iter().any(|o| (o.at - t).abs() < 3.5);
                    let in_taken = taken.iter().any(|&(a, b)| t >= a - 0.5 && t <= b + 0.5);
                    if !near_gate && !in_taken && rng.gen::<f32>() < damage_share {
                        let mut dmg = FenceOpening { at: t, width: 0.0, ..Default::default() };
                        dmg.set_kind(OpeningKind::Damaged, false);
                        openings.push(dmg);
                    }
                    t += step;
                }
            }
            openings.extend(gaps(&inside));
            // Dual-material fencing on residential plots: decorative street front, simpler sides/back.
            let back_fence = (want.dual_fence && role == TownRole::Home && !runs.is_empty() && fences.len() > 1 && rng.gen_bool(0.68))
                .then(|| {
                    let others: Vec<&&super::TownFence> = fences.iter().filter(|f| !f.model.eq_ignore_ascii_case(&fence.model)).collect();
                    others.choose_weighted(rng, |f| f.weight).ok().copied().copied()
                })
                .flatten();
            let gate_share = if role == TownRole::Home { 0.35 } else { 0.0 };
            let mut gate_objs = crate::library::gate_objects();
            if self.g.region == super::TownRegion::Livonia {
                gate_objs.models.retain(|(m, _)| !m.to_ascii_lowercase().contains("postbox"));
            }
            if let (Some(back_f), [run]) = (back_fence, runs.as_slice()) {
                // Split front edge (with gates & street fence) from sides/back (simpler back_f).
                let front_pts = crate::gen::simplify_line(&plot.outline[..plot.near], 0.25);
                let mut back_pts = Vec::new();
                if let Some(&last_f) = front_pts.last() {
                    back_pts.push(last_f);
                }
                back_pts.extend(crate::gen::simplify_line(&plot.outline[plot.near..], 0.25));
                if let Some(&first_f) = front_pts.first() {
                    back_pts.push(first_f);
                }
                if front_pts.len() >= 2 && back_pts.len() >= 2 && run.to <= length(&front_pts) + 0.5 {
                    let n_all = line.len();
                    let flip_ring: bool = (0..n_all).map(|k| { let (a, b) = (line[k], line[(k + 1) % n_all]); a[0] * b[1] - b[0] * a[1] }).sum::<f32>() > 0.0;
                    let mut front_line = front_pts;
                    let front_len = length(&front_line);
                    let mut front_open: Vec<FenceOpening> = openings.iter().filter(|o| o.at <= run.to + 0.2).cloned().collect();
                    if flip_ring {
                        front_line.reverse();
                        for o in &mut front_open {
                            o.at = (front_len - o.at).clamp(0.0, front_len);
                        }
                    }
                    let gf = FenceGen {
                        model: fence.model.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true,
                        one_fence_on_shared_borders: true, laid_before: laid.clone(), openings: front_open,
                        gate_objects: gate_objs.clone(), gate_object_share: gate_share, seed: rng.gen(), ..Default::default()
                    };
                    self.lay_fence_with_open(&front_line, &gf, &[&fence.gate, &fence.wide_gate], None, inward_pt, open_share, &mut pieces, rng);
                    laid.push(front_line);

                    let mut back_line = back_pts;
                    let back_len = length(&back_line);
                    let mut back_open: Vec<FenceOpening> = openings.iter().filter(|o| o.at > run.to + 0.2 && o.kind != OpeningKind::Object).map(|o| {
                        let mut c = o.clone();
                        c.at = (o.at - run.to).clamp(0.5, (back_len - 0.5).max(0.5));
                        c
                    }).collect();
                    let back_inside = self.in_walls(&back_line);
                    back_open.extend(gaps(&back_inside));
                    if flip_ring {
                        back_line.reverse();
                        for o in &mut back_open {
                            o.at = (back_len - o.at).clamp(0.0, back_len);
                        }
                    }
                    let gb = FenceGen {
                        model: back_f.model.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true,
                        one_fence_on_shared_borders: true, laid_before: laid.clone(), openings: back_open,
                        seed: rng.gen(), ..Default::default()
                    };
                    self.lay_fence(&back_line, &gb, &[], None, &mut pieces);
                    laid.push(back_line);
                    continue;
                }
            }
            face_out(&mut line, &mut openings);
            let g = FenceGen {
                model: fence.model.clone(), join_corners: true, follow_slope: true, fill_with_shorter: true,
                one_fence_on_shared_borders: true, laid_before: laid.clone(), openings,
                gate_objects: gate_objs, gate_object_share: gate_share, seed: rng.gen(), ..Default::default()
            };
            self.lay_fence_with_open(&line, &g, &[&fence.gate, &fence.wide_gate], None, inward_pt, open_share, &mut pieces, rng);
            laid.push(line);
        }
        self.plots = plots;
    }

    /// Lays a fence along a line, without the pieces that would go through something. What
    /// stands in `own` ground was laid out together with the fence and does not count.
    pub fn lay_fence(&mut self, line: &[Point], g: &FenceGen, gates: &[&str], own: Option<&[Point]>, pieces: &mut Solids) {
        let mut dummy = StdRng::seed_from_u64(0);
        self.lay_fence_with_open(line, g, gates, own, None, 0.0, pieces, &mut dummy);
    }

    /// Like [`Self::lay_fence`], but swings a `open_gates` share of gate leaves open inward around
    /// their hinge post without narrowing the fence opening.
    #[allow(clippy::too_many_arguments)]
    pub fn lay_fence_with_open(
        &mut self,
        line: &[Point],
        g: &FenceGen,
        gates: &[&str],
        own: Option<&[Point]>,
        inward_target: Option<Point>,
        open_gates: f32,
        pieces: &mut Solids,
        rng: &mut StdRng,
    ) {
        let key = |m: &str| crate::objects::ObjectStore::normalize_path(m);
        let gates: Vec<String> = gates.iter().filter(|m| !m.trim().is_empty()).map(|m| key(m)).collect();
        let all = crate::gen::fence_objects(self.w, self.db, line, g);
        let mut deferred_gates = Vec::new();
        for o in all {
            let model = self.w.objects.models[o.model as usize].path.clone();
            let info = self.db.get(&model);
            let info = self.db.visual_box(&model).map_or(info, |(min, max)| ModelInfo { min, max, ..info });
            if gates.contains(&key(&model)) {
                deferred_gates.push((o, info));
                continue;
            }
            let f = Footprint::of(&o, &info);
            // Where a stretch is shorter than the shortest piece, the piece reaches past both
            // of its ends: into a house or a street, or through the fence of the neighbour.
            if self.runs_into_walls(&f) || !self.off_roads(&f, 0.0) || !self.off_walks(&f, -0.1) || self.runs_into_cars(&f, own) || pieces.near(&f, 0.5).any(|p| crossed(&f, p)) {
                continue;
            }
            pieces.push(f);
            self.put(o, f);
        }
        for (mut o, info) in deferred_gates {
            let mut f = Footprint::of(&o, &info);
            let model_lc = self.w.objects.models[o.model as usize].path.to_ascii_lowercase();
            // Never swing fixed masonry archways or heavy overhead gates (`wall_gate_cgry`, etc.)
            // — only hinged gate leaves should stand ajar.
            let is_fixed_arch = model_lc.contains("cgry") || model_lc.contains("kolchoz") || model_lc.contains("camp") || info.max[1] > 2.6;
            if !is_fixed_arch && open_gates > 0.0 && inward_target.is_some() && rng.gen::<f32>() < open_gates {
                let target = inward_target.unwrap();
                let long_idx = usize::from(f.half[1] > f.half[0]);
                let u = f.axes[long_idx];
                let half_len = f.half[long_idx];
                let mut normal = f.axes[1 - long_idx];
                let to_in = [target[0] - f.centre[0], target[1] - f.centre[1]];
                if normal[0] * to_in[0] + normal[1] * to_in[1] < 0.0 {
                    normal = [-normal[0], -normal[1]];
                }
                let hinge_side = if rng.gen_bool(0.5) { -1.0f32 } else { 1.0 };
                let u_hinge = [u[0] * (-hinge_side), u[1] * (-hinge_side)];
                let hinge = [f.centre[0] + u[0] * hinge_side * half_len, f.centre[1] + u[1] * hinge_side * half_len];
                let sign = if u_hinge[1] * normal[0] - u_hinge[0] * normal[1] >= 0.0 { 1.0f32 } else { -1.0 };
                let delta = sign * rng.gen_range(72.0..104.0f32);
                let (sd, cd) = delta.to_radians().sin_cos();
                let v = [o.x - hinge[0], o.z - hinge[1]];
                let mut cand = o;
                cand.x = hinge[0] + v[0] * cd + v[1] * sd;
                cand.z = hinge[1] - v[0] * sd + v[1] * cd;
                cand.yaw = (o.yaw + delta).rem_euclid(360.0);
                let fc = Footprint::of(&cand, &info);
                // Keep the swung leaf well clear of nearby walls, roads and adjacent fence pieces.
                let way = Footprint { half: [(fc.half[0] - 0.3).max(0.1), 0.5], ..fc };
                if !self.runs_into_walls(&fc)
                    && self.off_roads(&fc, 0.0)
                    && !self.runs_into_cars(&fc, own)
                    && !pieces.near(&way, 0.5).any(|p| p.gap(&way) < -0.02)
                {
                    o = cand;
                    f = fc;
                }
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
        if let (Some(rear), [front]) = (self.rear(plot.placed), runs) {
            // At the end of its way, and not past it: there is the fence of the house before.
            let (wide, at, model) = (rear.way[1] - rear.way[0], rear.gate(), fence.wide_gate.trim());
            if model.is_empty() || openings.width(model).is_none_or(|w| w > wide + 0.1) {
                openings.force(front, at, "", wide - 0.4);
            } else if !openings.open(runs, at, 0.4, model, wide) {
                openings.force(front, at, model, wide);
            }
            return openings.list;
        }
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
        if !role.has_yard() {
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
        if !front {
            // Only as far as the front of the house, so the house and its fence face the road
            // as one.
            let d = p.front + 0.4;
            let mut line = vec![at(plot.t[1], d)];
            line.extend(far.iter().copied());
            line.push(at(plot.t[0], d));
            return (line, Vec::new());
        }
        if p.front - plot.d[0] < 2.6 && !role.has_yard() {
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

/// Turns the line of a fence so that the fences look out of the ground they close: their -z side,
/// without posts and rails, lies on the left of the line. On Chernarus and Livonia 8 500 of 8 600
/// wooden fences by a road stand like that (`settlement_survey sides`).
pub(super) fn face_out(line: &mut [Point], openings: &mut [FenceOpening]) {
    let n = line.len();
    let turn: f32 = (0..n).map(|k| { let (a, b) = (line[k], line[(k + 1) % n]); a[0] * b[1] - b[0] * a[1] }).sum();
    if turn > 0.0 {
        let total = length(line);
        line.reverse();
        for o in openings {
            o.at = total - o.at;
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
