//! Housing estates whose blocks of flats stand freely, each at an angle of its own.
//!
//! Measured on a large map built by a player: towers stand 30 to 45 m from one middle to the next,
//! turned 15 to 40 degrees from each other and from the street. Paths of old concrete panels wind
//! from the entrances to the street and to each other, round the trees and houses in their way.
//! Between them lie sandboxes and carousels, a row of garages stands in a corner, and big old trees
//! grow all over the lawn.
use super::data::path;
use super::estates::{Ground, Plan};
use super::plots::{Builder, Model};
use super::yards::{Yard, SHADE};
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// The size of the squares the paths are searched on.
const CELL: f32 = 1.5;

/// Some blocks wall to wall: their ground with its -y side at the entrances.
struct Group {
    foot: Footprint,
    count: usize,
}

/// The ground of an estate in squares, on which the paths find their way.
struct Squares {
    ground: Ground,
    count: [usize; 2],
    shut: Vec<bool>,
    /// Those a path runs over, or where the street and the car park begin.
    reached: Vec<bool>,
}

impl Squares {
    fn middle(&self, k: usize) -> Point {
        self.ground.at(((k % self.count[0]) as f32 + 0.5) * CELL, ((k / self.count[0]) as f32 + 0.5) * CELL)
    }
    fn of(&self, p: Point) -> Option<usize> {
        let l = self.ground.foot.local(p);
        let [hx, hy] = self.ground.foot.half;
        let (x, y) = ((l[0] * self.ground.mirror + hx) / CELL, (l[1] + hy) / CELL);
        (x >= 0.0 && y >= 0.0 && (x as usize) < self.count[0] && (y as usize) < self.count[1]).then(|| y as usize * self.count[0] + x as usize)
    }
    /// The shortest way from a square to one that is reached already.
    fn way(&self, from: usize) -> Option<Vec<usize>> {
        let [nx, ny] = self.count;
        let mut cost = vec![u32::MAX; nx * ny];
        let mut before = vec![usize::MAX; nx * ny];
        let mut heap = BinaryHeap::from([(Reverse(0u32), from)]);
        cost[from] = 0;
        while let Some((Reverse(c), k)) = heap.pop() {
            if self.reached[k] {
                let mut out = vec![k];
                while before[out[out.len() - 1]] != usize::MAX {
                    out.push(before[out[out.len() - 1]]);
                }
                out.reverse();
                return Some(out);
            }
            if c > cost[k] {
                continue;
            }
            let (x, y) = ((k % nx) as i32, (k / nx) as i32);
            for (dx, dy, step) in [(1, 0, 10), (-1, 0, 10), (0, 1, 10), (0, -1, 10), (1, 1, 14), (1, -1, 14), (-1, 1, 14), (-1, -1, 14)] {
                let (a, b) = (x + dx, y + dy);
                if a < 0 || b < 0 || a >= nx as i32 || b >= ny as i32 {
                    continue;
                }
                let n = b as usize * nx + a as usize;
                if (!self.shut[n] || self.reached[n]) && c + step < cost[n] {
                    cost[n] = c + step;
                    before[n] = k;
                    heap.push((Reverse(c + step), n));
                }
            }
        }
        None
    }
}

impl Builder<'_> {
    /// One estate of about `count` blocks that stand freely, or false where there is no room.
    /// `court` is about how far they keep from each other.
    pub fn scattered_estate(&mut self, count: usize, (name, m, face, step): (&str, &Model, usize, f32), court: f32, rng: &mut StdRng) -> bool {
        let want = self.g.estates.clone();
        let (half, deep) = m.half(face);
        // Mostly on their own; blocks made to be joined now and then in twos.
        let joined = step < half * 2.0 + 4.0;
        // Between streets there is often not enough room for all of them, so they stand closer
        // then, or are fewer.
        for (part, tight) in [(1.0f32, 1.0f32), (1.0, 0.8), (0.75, 0.85), (1.0, 0.65), (0.75, 0.65), (0.5, 0.8), (0.5, 0.6), (0.35, 0.6)] {
            let count = ((count as f32 * part).round() as usize).max(2);
            let court = court * tight;
            let mut sizes = Vec::new();
            let mut left = count;
            while left > 0 {
                let n = if joined && count > 3 { [1, 1, 1, 1, 2][rng.gen_range(0..5)] } else { 1usize }.min(left);
                sizes.push(n);
                left -= n;
            }
            sizes.sort_by_key(|n| Reverse(*n));
            let area: f32 = sizes.iter().map(|n| (step * (n - 1) as f32 + half * 2.0 + court) * (deep * 2.0 + court)).sum();
            for (rows, shape) in [(2u32, 1.0f32), (1, 1.0), (1, 0.72), (1, 1.4)] {
                let strip = Plan::strip(rows);
                let wide = (area * shape).sqrt().clamp(half * 2.0 + 14.0, 118.0);
                let long = (area / wide).clamp(deep * 2.0 + 20.0, 128.0);
                let plan = Plan { slabs: 1, blocks: count, rows, wide: wide + strip, deep: long };
                let spots = self.grounds(plan.wide, plan.deep, 0.55, super::estates::RISE, |i| (self.road_kind(i) < 2).then_some(0.0), rng);
                let Some(&(_, street, side, t, foot)) = spots.first() else { continue };
                let ground = Ground { foot, mirror: if rng.gen_bool(0.5) { 1.0 } else { -1.0 } };
                let groups = (0..6).map(|_| scatter(&ground, [strip + 1.0, plan.wide - 1.5], &sizes, [half, deep, step], court, rng)).max_by_key(|g| g.iter().map(|g| g.count).sum::<usize>()).unwrap();
                let stood = groups.iter().map(|g| g.count).sum::<usize>();
                if groups.len() < 2 || stood * 4 < count * 3 {
                    continue;
                }
                self.build_scattered(Plan { blocks: stood, ..plan }, &ground, (street, side, t), &groups, (name, m, face, step), &want, rng);
                self.kept.push(foot);
                self.free.push(foot);
                self.greens.push(foot);
                return true;
            }
        }
        false
    }

    #[allow(clippy::too_many_arguments)]
    fn build_scattered(&mut self, plan: Plan, g: &Ground, (street, side, t): (usize, f32, f32), groups: &[Group], (name, m, face, step): (&str, &Model, usize, f32), want: &super::TownEstates, rng: &mut StdRng) {
        let (_, deep) = m.half(face);
        let roll = rng.gen::<f32>();
        let mut doors: Vec<(Point, Point)> = Vec::new();
        for group in groups {
            let steps = self.stand_slab(group.foot, group.count, (name, m, face, step), (street, side, t, g), roll).max(0.6);
            for k in 0..group.count {
                let x = step * (k as f32 - (group.count - 1) as f32 * 0.5);
                let f = &group.foot;
                doors.push((f.at(x, -deep - steps - 1.0), f.at(x, -deep - steps - 5.0)));
            }
        }
        self.estate_strip(plan, g, street, side, t, want, rng);
        let yard = Yard::open(&g.foot);
        let strip = Plan::strip(plan.rows);
        // Another row of garages in a corner, turned a little too.
        if plan.rows == 1 && rng.gen::<f32>() < want.garages {
            let x = plan.wide - 10.5;
            let _ = [[x, plan.deep - 4.5], [strip + 11.0, plan.deep - 4.5], [x, 5.0]].into_iter().any(|[x, y]| {
                let look = if y < 10.0 { 1.0 } else { -1.0 };
                self.set("garage_row_small", &yard, g.at(x, y), g.towards(0.0, look), 0.0, 1.5, rng)
            });
        }
        if want.paths {
            self.panel_ways(g, plan, strip, &mut doors, rng);
        }
        let seat = "misc_bench2";
        for group in groups {
            let f = group.foot;
            let front = (-f.axes[1][0]).atan2(-f.axes[1][1]);
            for k in 0..group.count {
                let x = step * (k as f32 - (group.count - 1) as f32 * 0.5);
                for s in [-5.0f32, 5.0] {
                    if rng.gen::<f32>() < self.g.street_side.benches.max(0.35) {
                        self.set(seat, &yard, f.at(x + s, -deep - 0.7), front, 0.0, 0.05, rng);
                    }
                }
                if rng.gen_bool(0.4) {
                    self.set("garbage_bin", &yard, f.at(x + 3.4, -deep - 0.6), front, 0.0, 0.05, rng);
                }
            }
        }
        // Playgrounds where the lawn is widest.
        for _ in 0..1 + groups.len() / 4 {
            if rng.gen::<f32>() >= want.playgrounds {
                continue;
            }
            let room = |x: f32, y: f32| {
                let f = g.part([x - 7.5, x + 7.5], [y - 6.0, y + 6.0]);
                let near = self.site.solids.near(&f, 12.0).map(|s| s.gap(&f)).fold(12.0f32, f32::min);
                if self.free.hit(&f, -0.5) { near - 6.0 } else { near }
            };
            let spots: Vec<[f32; 2]> = (0..90).map(|_| [rng.gen_range(strip + 9.0..(plan.wide - 9.0).max(strip + 9.5)), rng.gen_range(8.0..(plan.deep - 8.0).max(8.5))]).collect();
            let best = spots.into_iter().map(|[x, y]| (room(x, y), x, y)).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((_, x, y)) = best.filter(|b| b.0 > 0.6) {
                self.playground(&yard, g, [x - 9.0, x + 9.0], [y - 7.0, y + 7.0], rng);
                self.free.push(g.part([x - 5.0, x + 5.0], [y - 5.0, y + 5.0]));
            }
        }
        // Old trees of one or two kinds, close by the houses too, and bushes under some of them.
        let kinds = [*SHADE.choose(rng).unwrap(), *SHADE.choose(rng).unwrap()];
        let outline = g.foot.corners().to_vec();
        let n = ((plan.wide - strip) * plan.deep / 190.0 * want.trees) as usize;
        for _ in 0..n {
            let p = g.at(rng.gen_range(strip + 2.0..plan.wide - 2.0), rng.gen_range(2.0..plan.deep - 2.0));
            self.plant(kinds[usize::from(rng.gen_bool(0.3))], p, 3.6, Some(&outline), rng);
        }
        for _ in 0..2 {
            if rng.gen::<f32>() < want.trees {
                self.bushes(&yard, rng);
            }
        }
    }

    /// Old concrete panels from every entrance to the street, the car park or the next path.
    fn panel_ways(&mut self, g: &Ground, plan: Plan, strip: f32, doors: &mut [(Point, Point)], rng: &mut StdRng) {
        let Some(m) = self.model(path("path_panels_damaged")) else { return };
        let count = [(plan.wide / CELL) as usize, (plan.deep / CELL) as usize];
        let mut net = Squares { ground: *g, count, shut: vec![false; count[0] * count[1]], reached: vec![false; count[0] * count[1]] };
        for k in 0..net.shut.len() {
            let (x, y) = (((k % count[0]) as f32 + 0.5) * CELL, ((k / count[0]) as f32 + 0.5) * CELL);
            let f = Footprint { centre: net.middle(k), axes: g.foot.axes, half: [0.5; 2] };
            // Winding ways: here and there something stood in the way that is gone now.
            net.shut[k] = self.site.solids.hit(&f, 1.3) || self.free.hit(&f, 0.0) || x > strip + 4.0 && rng.gen_bool(0.06);
            net.reached[k] = !self.site.solids.hit(&f, 0.9) && (y < CELL && x > strip + 3.0 || (strip..strip + CELL).contains(&x) && !self.free.hit(&f, 0.0) && y > 3.0 && y < plan.deep - 6.0);
        }
        // The nearest to the street first; the others join its path.
        let far = |p: Point| g.foot.local(p)[1];
        doors.sort_by(|a, b| far(a.0).total_cmp(&far(b.0)));
        for (door, ahead) in doors.iter() {
            let Some(k) = net.of(*ahead).or_else(|| net.of(*door)) else { continue };
            // Right at the steps the walls are near.
            let Some(way) = net.way(k) else { continue };
            // Every sixth square, rounded off, makes an easy bend.
            let mut line = vec![*door];
            line.extend(way.iter().enumerate().filter(|(n, _)| *n == 0 || n % 6 == 3 || *n + 1 == way.len()).map(|(_, k)| net.middle(*k)));
            for _ in 0..3 {
                let mut round = vec![line[0]];
                for w in line.windows(2) {
                    let at = |s: f32| [w[0][0] + (w[1][0] - w[0][0]) * s, w[0][1] + (w[1][1] - w[0][1]) * s];
                    round.extend([at(0.25), at(0.75)]);
                }
                round.push(line[line.len() - 1]);
                line = round;
            }
            for k in way {
                net.reached[k] = true;
            }
            self.panels(&m, &line);
        }
    }

    /// Lays panels end to end along a line, off what stands there and off other paths.
    pub fn panels(&mut self, m: &Model, line: &[Point]) {
        let long = m.info.footprint().1 * 2.0 - 0.05;
        let total = super::streets::length(line);
        let mut t = long * 0.5;
        let mut laid = Vec::new();
        while t < total {
            let (a, b) = (super::streets::along(line, (t - long * 0.5).max(0.0)).0, super::streets::along(line, (t + long * 0.5).min(total)).0);
            let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            let (mut o, f) = self.pose(m, 0, mid, (b[0] - a[0]).atan2(b[1] - a[1]), 0.0);
            t += long;
            // Where two paths meet, the end of one lies on the other.
            let core = Footprint { half: [(f.half[0] - 0.3).max(0.1), f.half[1] * 0.4], ..f };
            if self.site.solids.hit(&f, 0.0) || self.free.hit(&core, 0.0) || !self.off_roads(&f, 0.0) || self.paved.hit(&f, -0.3) {
                continue;
            }
            let h = |x: f32, z: f32| { let q = f.at(x, z); self.w.height.sample(q[0], q[1]) };
            o.pitch = -((h(0.0, long * 0.5) - h(0.0, -long * 0.5)) / long).atan().to_degrees();
            o.roll = (h(0.6, 0.0) - h(-0.6, 0.0)).atan().to_degrees();
            self.out.objects.push(o);
            laid.push(f);
        }
        laid.into_iter().for_each(|f| self.free.push(f));
    }
}

/// Throws groups of blocks onto a ground, between two distances along the street, so that they
/// keep apart and nothing stands before an entrance.
fn scatter(g: &Ground, x: [f32; 2], sizes: &[usize], [half, deep, step]: [f32; 3], court: f32, rng: &mut StdRng) -> Vec<Group> {
    let long = g.foot.half[1] * 2.0;
    let mut out: Vec<Group> = Vec::new();
    let lean = rng.gen_range(-22.0..22.0f32);
    let before = |f: &Footprint| Footprint { centre: f.at(0.0, -f.half[1] - 4.0), axes: f.axes, half: [f.half[0], 4.0] };
    for &count in sizes {
        let size = [step * (count - 1) as f32 * 0.5 + half, deep];
        for n in 0..500 {
            // The entrances look any way, mostly not to the back.
            let turn = lean + rng.gen_range(-32.0..32.0f32) + [0.0, 0.0, 90.0, -90.0, 180.0][rng.gen_range(0..5)];
            let away = g.towards(0.0, 1.0).to_degrees() + turn;
            let p = g.at(rng.gen_range(x[0]..x[1]), rng.gen_range(2.0..long - 2.0));
            let foot = Footprint::new(p, away, size);
            let clear = before(&foot);
            let inside = |f: &Footprint, off: f32| f.corners().iter().all(|c| { let l = g.foot.local(*c); let q = [l[0] * g.mirror + g.foot.half[0], l[1] + g.foot.half[1]]; q[0] > x[0] + off && q[0] < x[1] - off && q[1] > 3.5 + off && q[1] < long - 1.0 - off });
            // They stand closer where there is no room for more.
            let apart = court * if n < 200 { 0.72 } else if n < 350 { 0.55 } else { 0.42 };
            if inside(&foot, 0.5) && inside(&clear, -2.0) && out.iter().all(|o| o.foot.gap(&foot) > apart && o.foot.gap(&clear) > 2.0 && before(&o.foot).gap(&foot) > 2.0) {
                out.push(Group { foot, count });
                break;
            }
        }
    }
    out
}
