//! The yards behind rows of terraced houses.
//!
//! Measured on a large map built by a player, whose towns are full of them. The yards are 25 to
//! 60 m deep and shared by two or three houses: a fence every 22 to 34 m runs from behind the
//! doors to the back. A lane with a path of old panels leads along the doors, so all of them can
//! be reached from the gaps between the rows. Next comes a court for everyone: bins, sheds side
//! by side, a sandbox, a few cars that stand as they were left, a row of garages with concrete
//! before it. At the back of the long ones lie small gardens of 7 to 9 m in one or two columns
//! with a lane between them, each with a fence, a greenhouse, firewood with its chopping block, a
//! table, crates, and now and then a hutch, a coop or a toilet.
//!
//! Two rows never stand back to back with nothing between them. The yards are laid out as soon as
//! the rows stand, before the houses with gardens take what is left.
use super::plots::{Builder, Placed, Plot, Solids};
use super::services::CARS;
use super::streets::length;
use super::yards::{face_out, Spot, Yard, FRUIT, SHADE, SHEDS};
use super::TownRole;
use crate::footprint::{Footprint, Point};
use crate::library::FenceGen;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

/// The lane behind the doors.
const LANE: f32 = 5.2;
/// The least a yard is deep, and the least that is left to a row on the other side of the block.
const LEAST: f32 = 9.0;
const OTHERS: std::ops::Range<f32> = 14.0..27.0;
/// The least and the most a yard of a few houses is wide where the settings leave it open.
const WIDE: std::ops::Range<f32> = 22.0..34.0;
/// How deep a yard has to be for gardens at its back, and the least that is left to the court.
const LONG: f32 = 27.0;
const COURT: f32 = 14.0;

/// What a yard behind a row is like, by the number of its first house in `placed`.
#[derive(Clone)]
pub(super) struct Back {
    /// The model of the fence round it, the same along a whole row.
    fence: Option<String>,
    /// Whether small gardens lie at its back.
    gardens: bool,
}

/// One small garden: its ground, with the lane on its -y side.
pub(super) struct Garden {
    pub foot: Footprint,
    fence: Option<String>,
}

impl Builder<'_> {
    /// Draws how much room each side of a street wants between its row and one that stands back
    /// to back with it.
    pub fn draw_room_behind(&mut self, rng: &mut StdRng) {
        let size = self.g.plots.size(TownRole::Terrace);
        self.room_behind = (0..self.net.streets.len()).map(|_| [0, 1].map(|_| rng.gen_range(26.0..size.deep(1.0).max(34.0)))).collect();
    }

    /// Whether a house at a place on a street would stand back to back with another row, or with
    /// a street right behind it.
    pub fn crowded(&self, street: usize, side: f32, t: f32, setback: f32) -> bool {
        const HOUSE: f32 = 11.0;
        let Some(room) = self.room_behind.get(street).map(|r| r[usize::from(side > 0.0)]) else { return false };
        let on = t.clamp(0.0, self.lengths[street]);
        let near = self.edge(street, on) + self.city_setback(street, on, setback);
        let (back, out) = self.at(street, side, on, near + HOUSE);
        let behind = Footprint::new([back[0] + out[0] * 7.0, back[1] + out[1] * 7.0], out[0].atan2(out[1]).to_degrees(), [0.5, 6.0]);
        if !self.off_roads(&behind, 0.0) {
            return true;
        }
        self.placed.iter().filter(|p| matches!(p.role, TownRole::Terrace | TownRole::TerraceCorner)).any(|p| {
            let v = [p.foot.centre[0] - back[0], p.foot.centre[1] - back[1]];
            let (deep, aside) = (v[0] * out[0] + v[1] * out[1], v[0] * out[1] - v[1] * out[0]);
            if deep < 0.0 || deep > room + 8.0 || aside.abs() > p.half + 3.0 {
                return false;
            }
            // Those round the corner look another way.
            let away = self.at(p.street, p.side, p.t, 0.0).1;
            away[0] * out[0] + away[1] * out[1] < -0.7 && deep - (p.back - p.front) * 0.5 < room
        })
    }

    /// The rows of houses that stand wall to wall, each from its start along the street on.
    fn rows(&self) -> Vec<Vec<usize>> {
        let mut all: Vec<usize> = (0..self.placed.len()).filter(|k| self.placed[*k].role == TownRole::Terrace && !self.sets.contains_key(k)).collect();
        let key = |k: usize| { let p = &self.placed[k]; (p.street, p.side > 0.0) };
        all.sort_by(|a, b| key(*a).cmp(&key(*b)).then(self.placed[*a].t.total_cmp(&self.placed[*b].t)));
        let mut out: Vec<Vec<usize>> = Vec::new();
        for k in all {
            let p = &self.placed[k];
            match out.last_mut() {
                Some(r) if { let q = &self.placed[r[r.len() - 1]]; key(r[0]) == key(k) && p.t - p.half - q.t - q.half < 1.2 && (p.back - q.back).abs() < 6.0 } => r.push(k),
                _ => out.push(vec![k]),
            }
        }
        out
    }

    /// Gives every row the land behind it, in yards of a few houses each.
    pub fn lay_back_yards(&mut self, rng: &mut StdRng) {
        let size = self.g.plots.size(TownRole::Terrace);
        let fences: Vec<(String, f32)> = self.g.plots.fences.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).map(|f| (f.model.clone(), f.weight)).collect();
        let mut rows = self.rows();
        self.lane_ways(&rows);
        // The land behind a row that still waits for its yard is left alone as far as it needs it.
        let mut waits: Vec<(usize, Footprint)> = Vec::new();
        for (n, row) in rows.iter().enumerate() {
            let deep = rng.gen_range(OTHERS);
            for k in row {
                let p = &self.placed[*k];
                let (centre, away) = self.at(p.street, p.side, p.t, p.back + deep * 0.5);
                waits.push((n, Footprint::new(centre, away[0].atan2(away[1]).to_degrees(), [p.half, deep * 0.5])));
            }
        }
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.shuffle(rng);
        for n in order {
            waits.retain(|w| w.0 != n);
            let row = std::mem::take(&mut rows[n]);
            let back = Back {
                fence: fences.choose_weighted(rng, |f| f.1).ok().map(|f| f.0.clone()).filter(|_| rng.gen::<f32>() < self.g.plots.fenced),
                gardens: rng.gen::<f32>() < self.g.yards.back_gardens,
            };
            let deep = size.deep(rng.gen());
            let mut from = 0;
            while from < row.len() {
                let want = size.wide(rng.gen()).unwrap_or_else(|| rng.gen_range(WIDE));
                let wide = |a: usize, b: usize| self.placed[row[b]].t + self.placed[row[b]].half - self.placed[row[a]].t + self.placed[row[a]].half;
                let mut to = from;
                while to + 1 < row.len() && wide(from, to + 1) < want + 4.0 {
                    to += 1;
                }
                // No narrow strip is left for the last house.
                if to + 1 < row.len() && wide(to + 1, row.len() - 1) < 12.0 {
                    to = row.len() - 1;
                }
                let gardens = if self.g.yards.back_gardens <= 0.0 {
                    false
                } else if self.g.yards.back_gardens >= 1.0 {
                    true
                } else {
                    back.gardens != rng.gen_bool(0.15)
                };
                self.back_yard_of(&row[from..=to], [f32::MIN, f32::MAX], deep, &waits, Back { gardens, ..back.clone() }, rng);
                from = to + 1;
            }
        }
    }

    /// The gaps between two rows are ways into the yards behind them.
    fn lane_ways(&mut self, rows: &[Vec<usize>]) {
        for pair in rows.windows(2) {
            let (a, b) = (&self.placed[*pair[0].last().unwrap()], &self.placed[pair[1][0]]);
            let (from, to) = (a.t + a.half, b.t - b.half);
            if a.street != b.street || a.side != b.side || !(3.0..11.0).contains(&(to - from)) {
                continue;
            }
            let at = |t: f32, d: f32| self.at(a.street, a.side, t, d).0;
            let (near, far) = (self.net.streets[a.street].half, a.back.max(b.back) + LANE);
            let mid = (from + to) * 0.5;
            let track = vec![at(mid - 1.6, near), at(mid + 1.6, near), at(mid + 1.6, far), at(mid - 1.6, far)];
            self.tracks.push((a.street, track));
        }
    }

    /// The yard of some houses of a row: as deep as wanted, or else what there is room for.
    /// `within` is the stretch along the street that is left for it.
    fn back_yard_of(&mut self, houses: &[usize], within: [f32; 2], deep: f32, waits: &[(usize, Footprint)], back: Back, rng: &mut StdRng) {
        let first = houses[0];
        let (p, last) = (self.placed[first].clone(), self.placed[houses[houses.len() - 1]].clone());
        let (street, side) = (p.street, p.side);
        let (t0, t1) = ((p.t - p.half).max(within[0]), (last.t + last.half).min(within[1]));
        let front = houses.iter().map(|k| self.placed[*k].front).fold(f32::MAX, f32::min);
        let behind = houses.iter().map(|k| self.placed[*k].back).fold(0.0, f32::max);
        let start = behind + 0.15;
        let most = self.edge(street, p.t) + deep - start;
        let mut best: Option<(f32, [f32; 2], f32)> = None;
        // Round a corner the yard of the other row begins, so one side may have to give way.
        for cuts in [[0.0f32, 0.0], [12.5, 0.0], [0.0, 12.5], [18.0, 0.0], [0.0, 18.0], [25.0, 0.0], [0.0, 25.0], [12.5, 12.5]] {
            let t = [t0 + cuts[0], t1 - cuts[1]];
            if t[1] - t[0] < 8.0 {
                continue;
            }
            for share in [1.0f32, 0.86, 0.73, 0.62, 0.52, 0.43, 0.35, 0.28, 0.22] {
                let long = most * share;
                let area = (t[1] - t[0]) * long;
                if long < LEAST || best.is_some_and(|b| b.0 >= area) {
                    break;
                }
                let (outline, _) = self.strip(street, side, t, [start, start + long]);
                if self.plot_free(&outline, first) && !self.over_walls(&outline) && !waits.iter().any(|w| over(&outline, &w.1.grown(-0.5))) {
                    best = Some((area, t, long));
                    break;
                }
            }
        }
        let Some((_, t, long)) = best else { return };
        let (outline, near) = self.strip(street, side, t, [start, start + long]);
        let mid = (t0 + t1) * 0.5;
        let (centre, away) = self.at(street, side, mid, (front + behind) * 0.5);
        let angle = away[0].atan2(away[1]).to_degrees();
        let foot = Footprint::new(centre, angle, [(t1 - t0) * 0.5, (behind - front) * 0.5]);
        let house = Placed { t: mid, half: (t1 - t0) * 0.5, front, back: behind, foot, ..p };
        // No house with a garden is built on it.
        let ground = self.at(street, side, (t[0] + t[1]) * 0.5, start + long * 0.5).0;
        self.grounds.push((first, Footprint::new(ground, angle, [(t[1] - t[0]) * 0.5, long * 0.5])));
        let lane = self.strip(street, side, t, [start, start + LANE - 1.0]).0;
        if rng.gen_bool(0.75) {
            self.tracks.push((street, lane));
        }
        self.backs.insert(first, back.clone());
        self.plots.push(Plot { placed: first, house, t, d: [start, start + long], outline, near });
        // Where a side had to give way, the houses there get a shorter yard of their own.
        for r in [[t0, t[0]], [t[1], t1]] {
            let rest: Vec<usize> = houses[1..].iter().copied().filter(|k| (r[0]..r[1]).contains(&self.placed[*k].t)).collect();
            if r[1] - r[0] > 9.0 && !rest.is_empty() {
                self.back_yard_of(&rest, r, deep, waits, Back { gardens: false, ..back.clone() }, rng);
            }
        }
    }

    /// The outline of a strip beside a street, from the near corner of its start along the
    /// street, and how many of its points lie on the near side.
    fn strip(&self, street: usize, side: f32, t: [f32; 2], d: [f32; 2]) -> (Vec<Point>, usize) {
        let steps = ((t[1] - t[0]) / 9.0).ceil().max(1.0) as usize;
        let row = |d: f32| (0..=steps).map(|k| self.at(street, side, t[0] + (t[1] - t[0]) * k as f32 / steps as f32, d).0).collect::<Vec<_>>();
        let mut outline = row(d[0]);
        let near = outline.len();
        outline.extend(row(d[1]).into_iter().rev());
        (outline, near)
    }

    /// Whether any building of the place stands on an outline.
    fn over_walls(&self, outline: &[Point]) -> bool {
        self.placed.iter().any(|p| over(outline, &p.foot.grown(-0.3)))
    }

    /// What stands in the yard behind some houses of a row.
    pub fn fill_back_yard(&mut self, plot: &Plot, yard: &Yard, rng: &mut StdRng) {
        let Some(back) = self.backs.get(&plot.placed).cloned() else { return };
        let ring: Vec<Point> = plot.outline.iter().map(|p| yard.local(*p)).collect();
        // As far as it is a rectangle: on a bend its sides are not square to the houses.
        let (a, b) = ([ring[0], ring[ring.len() - 1]], [ring[plot.near - 1], ring[plot.near]]);
        let (left, right) = if a[0][0] < b[0][0] { (a, b) } else { (b, a) };
        let x = [left[0][0].max(left[1][0]), right[0][0].min(right[1][0])];
        let y = [ring[..plot.near].iter().map(|p| p[1]).fold(f32::MIN, f32::max), ring[plot.near..].iter().map(|p| p[1]).fold(f32::MAX, f32::min)];
        let (wide, deep) = (x[1] - x[0], y[1] - y[0]);
        if wide < 6.0 || deep < 5.0 {
            return;
        }
        let part = |y: [f32; 2]| Footprint { centre: yard.at((x[0] + x[1]) * 0.5, (y[0] + y[1]) * 0.5), axes: [yard.right, yard.back], half: [wide * 0.5, (y[1] - y[0]) * 0.5] };
        if rng.gen_bool(0.7) {
            self.panel_path(yard, x, y[0] + 1.6);
        }
        let lane = part([y[0], y[0] + LANE - 1.2]);
        let mut to = y[1];
        if back.gardens && deep > LONG {
            to = self.small_gardens(plot.house.street, yard, x, [y[0] + LANE + COURT, y[1]], rng);
        }
        let from = y[0] + LANE;
        if to - from > 4.0 {
            // The lane stays open; a car may stand on its edge.
            self.free.push(lane);
            // A deep court without gardens has a second half that is mostly grass.
            let mid = if to - from > 27.0 { from + rng.gen_range(18.0..23.0) } else { to };
            let court = Yard::fenced(&part([from, mid]));
            if rng.gen::<f32>() < self.g.yards.courts {
                self.court(plot.placed, &court, rng);
            } else {
                self.home_yard(&court, 0.75, rng);
            }
            if mid < to {
                self.far_court(&Yard::fenced(&part([mid, to])), rng);
            }
        }
    }

    /// Old panels end to end along the back doors.
    fn panel_path(&mut self, yard: &Yard, x: [f32; 2], y: f32) {
        let Some(m) = self.model(super::data::path("path_panels_damaged")) else { return };
        self.panels(&m, &[yard.at(x[0] + 0.2, y), yard.at(x[1] - 0.2, y)]);
    }

    /// The court all neighbours share. `yard` has no house; its y begins at the lane.
    fn court(&mut self, placed: usize, yard: &Yard, rng: &mut StdRng) {
        self.courts.insert(placed);
        let away = yard.away();
        let want = self.g.yards.clone();
        let (wide, deep) = (yard.x[1] - yard.x[0], yard.y[1]);
        let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let edge = |s: f32| yard.x[usize::from(s > 0.0)];
        // One pen for all the houses round it, with what was thrown beside it.
        let pen = yard.at(edge(side) - side * 3.6, 1.6);
        if self.pens.iter().all(|p| (p[0] - pen[0]).hypot(p[1] - pen[1]) > 45.0) {
            self.pens.push(pen);
            self.bin_pen(yard, pen, away + PI, rng);
            if rng.gen_bool(0.55) {
                self.litter("garbage_ground_6m", yard.at(edge(side) - side * 4.0, 3.6), away + rng.gen_range(-0.6..0.6));
            }
        }
        // Garages with their backs to the far fence, and concrete before them.
        let row = 18.4;
        let garages = wide > row + 2.0 && deep > 13.0 && rng.gen_bool(0.42) && self.set("garage_row_small", yard, yard.at(edge(-side) + side * (row * 0.5 + 0.8), deep - 3.6), away + PI, 0.0, 0.4, rng);
        if garages {
            let x = [edge(-side), edge(-side) + side * (row + 1.0)];
            self.plazas.push(vec![yard.at(x[0], deep - 13.0), yard.at(x[1], deep - 13.0), yard.at(x[1], deep - 6.4), yard.at(x[0], deep - 6.4)]);
            if rng.gen_bool(0.6) {
                self.free.push(Footprint::new(yard.at((x[0] + x[1]) * 0.5, deep - 7.6), away.to_degrees(), [row * 0.5, 1.4]));
            }
        }
        // The sheds of the households, side by side by the fence.
        let mut last: Option<Point> = None;
        let most = ((wide * deep) / 130.0).clamp(1.0, 4.0) as usize;
        for _ in 0..rng.gen_range(1..=most) {
            if rng.gen::<f32>() < want.sheds {
                let spot = last.map_or(Spot::Corner, |p| Spot::Near(p, 5.0));
                last = self.by_fence(SHEDS.choose(rng).unwrap(), yard, spot, 0.2, 0.25, rng).or(last);
            }
        }
        if rng.gen::<f32>() < want.wood {
            let spot = last.map_or(Spot::Any, |p| Spot::Near(p, 5.0));
            self.by_fence("misc_woodreserve", yard, spot, 0.1, 0.1, rng);
        }
        // A sandbox with what stands round one, or a table.
        let c = rng.gen_range(-0.18..0.18) * wide;
        let mid = (deep - if garages { 8.0 } else { 0.0 }) * rng.gen_range(0.42..0.58);
        if deep > 11.0 && rng.gen_bool(0.5) && self.set("misc_sandbox", yard, yard.at(c, mid), away, rng.gen_range(-8.0..8.0), 0.3, rng) {
            let toy = *["misc_seesaw", "misc_carousel_small"].choose(rng).unwrap();
            self.set(toy, yard, yard.at(c + side * 5.2, mid + rng.gen_range(-1.5..1.5)), away + FRAC_PI_2, rng.gen_range(-20.0..20.0), 0.4, rng);
            for s in [-1.4f32, 1.4] {
                self.set("misc_bench2", yard, yard.at(c + s, mid - 3.4), away, 0.0, 0.2, rng);
            }
        } else if rng.gen::<f32>() < 0.4 + want.seats {
            self.set("misc_woodtable_outdoor", yard, yard.at(c - side * 1.5, mid), away, rng.gen_range(-12.0..12.0), 0.4, rng);
            self.set("misc_bench2", yard, yard.at(c + side * 2.4, mid), away + FRAC_PI_2, 0.0, 0.2, rng);
        }
        // Cars left where there was room, no two alike.
        let (x, y) = (edge(-side) + side * rng.gen_range(3.0..wide * 0.5), if garages { deep - 10.5 } else { rng.gen_range(0.3..0.7) * deep });
        let lean = rng.gen_range(-35.0..35.0f32);
        for k in 0..rng.gen_range(0..=if wide * deep > 300.0 { 5 } else { 3 }) {
            if rng.gen::<f32>() < 0.45 + want.wrecks {
                let (a, b) = ((k % 3) as f32 * 3.4, (k / 3) as f32 * 5.6);
                let nose = if rng.gen_bool(0.6) { 0.0 } else { PI };
                self.car(CARS.choose(rng).unwrap(), yard.at(x + side * a + rng.gen_range(-0.4..0.4), y - b + rng.gen_range(-0.8..0.8)), away + nose, lean + rng.gen_range(-14.0..14.0), Some(&yard.outline));
            }
        }
        for (name, share, off) in [("container_1d", 0.1, 0.4), ("misc_pallets1", want.rubbish * 2.0, 0.2), ("garbage_pile1", want.rubbish * 2.0, 0.3), ("misc_timbers1", want.rubbish, 0.3), ("misc_well", want.animals * 0.12, 0.8)] {
            if rng.gen::<f32>() < share {
                self.by_fence(name, yard, Spot::Any, off, 0.3, rng);
            }
        }
        // A big old tree or two, and what grows wild by the fences.
        if rng.gen::<f32>() < want.trees {
            for _ in 0..rng.gen_range(1..=2) {
                let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(2.0..deep));
                self.plant(SHADE.choose(rng).unwrap(), p, 2.4, Some(&yard.outline), rng);
            }
        }
        if rng.gen::<f32>() < want.bushes {
            self.bushes(yard, rng);
        }
    }

    /// The far end of a deep court: fruit trees, more garages, or grass with an old tree.
    fn far_court(&mut self, yard: &Yard, rng: &mut StdRng) {
        let (wide, deep) = (yard.x[1] - yard.x[0], yard.y[1]);
        match rng.gen_range(0..10) {
            0..=4 => self.orchard(yard, wide * deep, rng),
            5..=7 if wide > 20.0 && deep > 12.0 => {
                let x = rng.gen_range(-1.0..1.0f32) * (wide * 0.5 - 9.8);
                self.set("garage_row_small", yard, yard.at(x, deep - 3.6), yard.away() + PI, 0.0, 0.4, rng);
                self.plazas.push(vec![yard.at(x - 9.4, 0.0), yard.at(x + 9.4, 0.0), yard.at(x + 9.4, deep - 6.4), yard.at(x - 9.4, deep - 6.4)]);
                for k in 0..3 {
                    if self.g.yards.wrecks > 0.0 && rng.gen_bool(0.35) {
                        self.car(CARS.choose(rng).unwrap(), yard.at(x + (k as f32 - 1.0) * 6.0, deep - 10.0), yard.away(), rng.gen_range(-20.0..20.0), Some(&yard.outline));
                    }
                }
            }
            _ => {
                for _ in 0..rng.gen_range(1..=3) {
                    let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(2.0..deep));
                    self.plant(SHADE.choose(rng).unwrap(), p, 3.0, Some(&yard.outline), rng);
                }
            }
        }
        self.bushes(yard, rng);
    }

    /// Rubbish strewn on the ground.
    pub fn litter(&mut self, name: &str, at: Point, turn: f32) {
        let Some(m) = self.model(super::data::path(name)) else { return };
        let (o, f) = self.pose(&m, 0, at, turn, 0.0);
        if !self.site.solids.items.iter().any(|s| s.half[0] > 3.0 && s.half[1] > 3.0 && s.gap(&f) < 0.0) && self.off_roads(&f, 0.0) {
            self.out.objects.push(o);
        }
    }

    /// Shares the back of a yard out among small gardens, in two columns with a lane between
    /// them or in one with the lane beside it. Gives where the court before them ends.
    fn small_gardens(&mut self, street: usize, yard: &Yard, x: [f32; 2], y: [f32; 2], rng: &mut StdRng) -> f32 {
        const PATH: f32 = 2.4;
        let fences: Vec<(String, f32)> = self.g.plots.fences.iter().filter(|f| f.weight > 0.0 && !f.model.trim().is_empty()).map(|f| (f.model.clone(), f.weight)).collect();
        let fence = fences.choose_weighted(rng, |f| f.1).ok().map(|f| f.0.clone()).filter(|_| self.g.plots.fenced > 0.0);
        // As wide and as deep as whole pieces of the fence.
        let piece = fence.as_ref().and_then(|f| self.model(f)).map_or(0.5, |m| { let (x, z) = m.info.footprint(); x.max(z) * 2.0 }).clamp(0.5, 9.0);
        let whole = |least: f32, most: f32| { let n = (most / piece + 0.02).floor(); (n >= 1.0 && n * piece > least).then_some(n * piece) };
        let wide = x[1] - x[0];
        let double = whole(5.4, ((wide - PATH) * 0.5).min(12.6));
        let Some(deep) = double.or_else(|| whole(5.4, (wide - PATH).min(12.6))) else { return y[1] };
        let Some(long) = whole(5.6, rng.gen_range(7.2..10.2f32).max(piece)) else { return y[1] };
        let rows = (((y[1] - y[0]) / long + 0.02).floor() as usize).min(rng.gen_range(3..=5));
        if rows == 0 {
            return y[1];
        }
        let lone = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let sides: &[f32] = if double.is_some() { &[-1.0, 1.0] } else { std::slice::from_ref(&lone) };
        for s in sides {
            // The far side of the garden lies on the fence of the yard.
            let c = x[usize::from(*s > 0.0)] - s * deep * 0.5;
            for k in 0..rows {
                let centre = yard.at(c, y[1] - (k as f32 + 0.5) * long);
                let (r, b) = (yard.right, yard.back);
                self.gardens.push(Garden { foot: Footprint { centre, axes: [[-b[0] * s, -b[1] * s], [r[0] * s, r[1] * s]], half: [long * 0.5, deep * 0.5] }, fence: fence.clone() });
            }
        }
        let path = if double.is_some() { [x[0] + deep, x[1] - deep] } else if lone > 0.0 { [x[0], x[1] - deep] } else { [x[0] + deep, x[1]] };
        let from = y[1] - rows as f32 * long;
        let ground = [[path[0], from - 1.0], [path[1], from - 1.0], [path[1], y[1]], [path[0], y[1]]].map(|[x, y]| yard.at(x, y));
        if rng.gen_bool(0.7) {
            self.tracks.push((street, ground.to_vec()));
        }
        let mid = yard.at((path[0] + path[1]) * 0.5, (from + y[1]) * 0.5);
        self.free.push(Footprint { centre: mid, axes: [yard.right, yard.back], half: [(path[1] - path[0]) * 0.5, (y[1] - from) * 0.5] });
        from
    }

    /// What grows and stands in the small gardens.
    pub fn fill_gardens(&mut self, rng: &mut StdRng) {
        let gardens = std::mem::take(&mut self.gardens);
        for Garden { foot, .. } in &gardens {
            // Here and there one lies fallow.
            if rng.gen_bool(0.08) {
                continue;
            }
            let yard = Yard::fenced(foot);
            let away = yard.away();
            if rng.gen_bool(0.75) {
                let name = if rng.gen_bool(0.8) { "misc_greenhouse" } else { "misc_polytunnel" };
                self.by_fence(name, &yard, Spot::Any, 0.4, 0.3, rng);
            }
            let mut work: Option<Point> = None;
            if rng.gen_bool(0.3) {
                work = self.by_fence(SHEDS.choose(rng).unwrap(), &yard, Spot::Corner, 0.2, 0.3, rng);
            }
            for (name, share) in [("misc_woodreserve", 0.5), ("misc_hutch", 0.22), ("misc_chickencoop", 0.14), ("misc_toilet_dry", 0.2), ("misc_boxwooden", 0.45), ("misc_well", 0.04)] {
                if rng.gen_bool(share) {
                    let spot = work.filter(|_| name != "misc_toilet_dry").map_or(Spot::Any, |p| Spot::Near(p, 4.0));
                    let at = self.by_fence(name, &yard, spot, 0.15, 0.15, rng);
                    if name == "misc_woodreserve" && at.is_some() && rng.gen_bool(0.6) {
                        let p = at.unwrap();
                        let _ = (0..6).any(|_| {
                            let a = rng.gen_range(0.0..2.0 * PI);
                            self.set("misc_woodblock", &yard, [p[0] + a.sin() * 2.2, p[1] + a.cos() * 2.2], away, rng.gen_range(0.0..360.0), 0.25, rng)
                        });
                    }
                }
            }
            if rng.gen_bool(0.5) {
                let p = yard.at(rng.gen_range(-1.5..1.5), rng.gen_range(2.0..foot.half[1] * 1.3));
                let name = if rng.gen_bool(0.75) { "misc_woodtable_outdoor" } else { "misc_table" };
                self.set(name, &yard, p, away + PI, rng.gen_range(-15.0..15.0), 0.4, rng);
            }
            if rng.gen_bool(0.1) {
                self.set("misc_boogieman", &yard, yard.at(rng.gen_range(-2.0..2.0), foot.half[1] * 1.3), away + PI, rng.gen_range(-20.0..20.0), 0.6, rng);
            }
            let kind = *FRUIT.choose(rng).unwrap();
            for _ in 0..rng.gen_range(0..=2) {
                let p = yard.at(rng.gen_range(yard.x[0]..yard.x[1]), rng.gen_range(1.5..yard.y[1]));
                self.plant(kind, p, 1.5, Some(&yard.outline), rng);
            }
        }
        self.gardens = gardens;
    }

    /// The fences between the yards of a row, from the lane behind the doors to the back and along
    /// it, and those round the small gardens. Neighbours share the one between them.
    pub fn fence_back_yards(&mut self, plots: &[Plot], laid: &mut Vec<Vec<Point>>, pieces: &mut Solids, rng: &mut StdRng) {
        let fence_of = |line: &[Point], model: &str, laid: &[Vec<Point>], rng: &mut StdRng| FenceGen { model: model.to_string(), join_corners: line.len() > 2, follow_slope: true, fill_with_shorter: true, one_fence_on_shared_borders: true, laid_before: laid.to_vec(), seed: rng.gen(), ..Default::default() };
        for plot in plots {
            let Some(model) = self.backs.get(&plot.placed).and_then(|b| b.fence.clone()) else { continue };
            let p = &plot.house;
            let at = |t: f32| self.at(p.street, p.side, t, plot.d[0] + LANE).0;
            let far = crate::gen::simplify_line(&plot.outline[plot.near..], 0.25);
            let mut line = vec![at(plot.t[1])];
            line.extend(far);
            line.push(at(plot.t[0]));
            face_out(&mut line, &mut []);
            let mut g = fence_of(&line, &model, laid, rng);
            g.openings = super::yards::gaps(&self.in_walls(&line));
            self.lay_fence(&line, &g, &[], None, pieces);
            laid.push(line);
        }
        let gardens = std::mem::take(&mut self.gardens);
        for Garden { foot, fence } in &gardens {
            let Some(model) = fence else { continue };
            let [x, y] = foot.half;
            let piece = self.model(model).map_or(x * 2.0, |m| { let (a, b) = m.info.footprint(); a.max(b) * 2.0 });
            let mut line = vec![foot.at(-x, -y), foot.at(-x, y), foot.at(x, y), foot.at(x, -y)];
            // One piece of the front is left out for the way in.
            if x * 2.0 > piece * 1.5 {
                line.push(foot.at(-x + piece, -y));
            }
            face_out(&mut line, &mut []);
            let g = fence_of(&line, model, laid, rng);
            self.lay_fence(&line, &g, &[], None, pieces);
            laid.push(line);
        }
        self.gardens = gardens;
    }
}

/// Whether a footprint reaches into an outline.
fn over(outline: &[Point], f: &Footprint) -> bool {
    let n = outline.len();
    let inside = |p: Point| crate::shapes::point_in_polygon(outline, p[0], p[1]);
    let far = outline.iter().map(|p| (p[0] - f.centre[0]).hypot(p[1] - f.centre[1])).fold(f32::MAX, f32::min) > f.reach() + length(outline);
    !far && (inside(f.centre) || f.corners().iter().any(|c| inside(*c)) || (0..n).any(|k| f.distance_to(outline[k], outline[(k + 1) % n]) <= 0.0))
}
