//! What belongs in front of and behind public buildings.
//!
//! From how such places are laid out in towns of Poland, Russia and the Czech Republic, with the
//! models that stand round the same buildings on Chernarus and Livonia:
//! - a town hall has a paved forecourt with flags, benches along the way to the door, trees in
//!   grates and a notice board, and no fence;
//! - a hospital has benches at the door, an ambulance at a way in of its own and its bins at the
//!   back;
//! - a fire station has a clear apron before its doors, a training yard and tyres at the back;
//! - a police station has a flag, visitors in front and its cars in a yard behind it;
//! - a school has a pitch or a playground behind it, and old trees round it;
//! - a shop has its bins and what was delivered at the back;
//! - a pub has a garden with tables under sunshades.
use super::data::path;
use super::estates::Ground;
use super::plots::Builder;
use super::services::CARS;
use super::yards::Yard;
use super::{TownFront, TownRole};
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

const POLICE_CARS: [&str; 3] = ["wreck_sed01_aban1_police", "wreck_sed01_aban2_police", "wreck_hb01_aban1_police"];

/// How far behind a building of a kind its ground reaches where there is room.
pub(super) fn ground_behind(role: TownRole) -> f32 {
    match role {
        TownRole::School => 30.0,
        TownRole::FireStation | TownRole::Police => 16.0,
        TownRole::Clinic | TownRole::Pub => 13.0,
        TownRole::Shop | TownRole::Office => 10.0,
        _ => 6.0,
    }
}

impl Builder<'_> {
    /// The planned part of the ground of a public building; what is strewn about it comes later.
    pub fn surroundings(&mut self, role: TownRole, yard: &Yard, rng: &mut StdRng) {
        let much = self.g.car_parks.details.clamp(0.0, 1.0);
        let has = |share: f32, rng: &mut StdRng| rng.gen::<f32>() < share * much;
        let ([hx, hy], seat) = (yard.house, self.bench());
        let (road, away) = (yard.away() + PI, yard.away());
        // From the plot's border by the road to the building.
        let before = -hy - yard.y[0];
        let side = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let paved = matches!(role, TownRole::Office | TownRole::Clinic | TownRole::Police | TownRole::FireStation | TownRole::Shop);
        if paved && before > 0.5 && much > 0.0 {
            let x = [yard.x[0].max(-hx - 2.0), yard.x[1].min(hx + 2.0)];
            let at = |x: f32, y: f32| yard.at(x, y);
            self.plazas.push(vec![at(x[0], yard.y[0]), at(x[1], yard.y[0]), at(x[1], -hy + 0.5), at(x[0], -hy + 0.5)]);
        }
        match role {
            TownRole::Office => {
                if has(0.95, rng) {
                    self.flags(yard, side * (hx * 0.55).max(3.0), rng.gen_range(1..=3), rng);
                }
                // Benches on both sides of the way to the door look at each other.
                let mut y = -hy - 2.6;
                while y > yard.y[0] + 1.2 {
                    for s in [-1.0f32, 1.0] {
                        if has(0.85, rng) {
                            self.set(seat, yard, yard.at(s * 3.1, y), away - s * FRAC_PI_2, 0.0, 0.1, rng);
                        }
                    }
                    if has(0.6, rng) {
                        self.set("garbage_bin", yard, yard.at(side * 3.1, y - 1.7), away, 0.0, 0.05, rng);
                    }
                    y -= 5.5;
                }
                // Trees in grates by the street, clear of the walls.
                if before > 6.5 {
                    let mut x = 6.2;
                    while x < hx + 1.5 {
                        for s in [-1.0f32, 1.0] {
                            if has(0.85, rng) {
                                self.pavement_tree(yard.at(s * x, yard.y[0] + 1.6), 2.4, rng);
                            }
                        }
                        x += 7.5;
                    }
                }
                if has(0.8, rng) {
                    self.set("misc_noticeboard2", yard, yard.at(-side * 4.6, yard.y[0] + 0.9), road, 0.0, 0.15, rng);
                }
                self.yard_lamps(yard, &[[-hx * 0.75, -hy - 1.4], [hx * 0.75, -hy - 1.4]], rng);
            }
            TownRole::Clinic => {
                for s in [-1.0f32, 1.0] {
                    if has(0.9, rng) {
                        self.set(seat, yard, yard.at(s * 3.0, -hy - 0.6), road, 0.0, 0.05, rng);
                    }
                }
                if has(0.8, rng) {
                    self.set("garbage_bin", yard, yard.at(side * 4.6, -hy - 0.5), road, 0.0, 0.05, rng);
                }
                if has(0.85, rng) {
                    // The ambulance waits beside the building, or before it.
                    let beside = yard.x[if side > 0.0 { 1 } else { 0 }].abs() - hx;
                    let spots = [[side * (hx + (beside * 0.5).min(2.6)), -hy + 2.0], [side * hx * 0.7, -hy - 4.2], [-side * hx * 0.7, -hy - 4.2]];
                    let _ = spots.into_iter().any(|[x, y]| self.car("wreck_s1023_medic", yard.at(x, y), road, rng.gen_range(-4.0..4.0), Some(&yard.outline)));
                }
                if has(0.6, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 4.4, yard.y[0] + 0.8), road, 0.0, 0.15, rng);
                }
                self.yard_lamps(yard, &[[side * hx * 0.8, -hy - 1.6]], rng);
                self.bins_at_the_back(yard, -side, 0.9 * much, rng);
                if has(0.5, rng) {
                    self.by_wall("tank_small_gas", yard, &[2], 1.0, 0.3, rng);
                }
            }
            TownRole::Police => {
                if has(0.95, rng) {
                    self.flags(yard, side * (hx * 0.6).max(3.0), 1, rng);
                }
                if has(0.8, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 3.0, -hy - 0.5), road, 0.0, 0.1, rng);
                }
                for s in [-1.0f32, 1.0] {
                    if has(0.6, rng) {
                        self.set(seat, yard, yard.at(s * 2.6, -hy - 0.6), road, 0.0, 0.05, rng);
                    }
                }
                // Its own cars in a row behind it, against the fence.
                let deep = yard.y[1] - hy;
                if deep > 7.0 {
                    let mut x = side * (yard.x[1].min(-yard.x[0]) - 2.4);
                    for _ in 0..rng.gen_range(2..=4) {
                        if has(0.8, rng) {
                            let nose = if rng.gen_bool(0.7) { road } else { away };
                            self.car(POLICE_CARS.choose(rng).unwrap(), yard.at(x, yard.y[1] - 3.1), nose, rng.gen_range(-3.0..3.0), Some(&yard.outline));
                        }
                        x -= side * 3.3;
                    }
                }
                self.yard_lamps(yard, &[[-side * hx * 0.8, -hy - 1.4], [side * hx * 0.5, hy + 4.0]], rng);
                self.bins_at_the_back(yard, -side, 0.6 * much, rng);
            }
            TownRole::FireStation => {
                let deep = yard.y[1] - hy;
                if deep > 8.0 && has(0.9, rng) {
                    // Blocks and tyres to train on, in line.
                    let y = hy + deep * 0.6;
                    for k in 0..4 {
                        let (name, x) = (if k % 2 == 0 { "misc_concreteblock1" } else { "misc_tirepile_large" }, (k as f32 - 1.5) * 4.2);
                        self.set(name, yard, yard.at(x, y), away, 0.0, 0.4, rng);
                    }
                }
                if has(0.8, rng) {
                    // Clear of the doors.
                    let x = yard.x[usize::from(side > 0.0)];
                    self.flags(yard, side * (x.abs() - 1.2).min(hx + 1.6), 1, rng);
                }
                self.yard_lamps(yard, &[[-side * (hx + 1.2), -hy - 1.0], [side * hx * 0.5, hy + 3.0]], rng);
                self.bins_at_the_back(yard, side, 0.7 * much, rng);
            }
            TownRole::School => {
                let from = hy + 5.0;
                let (wide, deep) = (yard.x[1] - yard.x[0] - 3.0, yard.y[1] - 1.5 - from);
                if wide > 16.0 && deep > 8.0 {
                    let foot = Footprint { centre: yard.at((yard.x[0] + yard.x[1]) * 0.5, from + deep * 0.5), axes: [yard.right, yard.back], half: [wide * 0.5, deep * 0.5] };
                    let g = Ground { foot, mirror: side };
                    if wide > 26.0 && has(1.1, rng) {
                        // A pitch first, and the playground beside it where there is room.
                        let long = (wide - 2.0).min(if wide > 52.0 { 32.0 } else { 44.0 });
                        for (x, look) in [(1.0, 1.0f32), (1.0 + long, -1.0)] {
                            self.set("misc_football_gate", yard, g.at(x, deep * 0.5), g.towards(look, 0.0), 0.0, 0.3, rng);
                        }
                        self.free.push(g.part([1.0, 1.0 + long], [(deep * 0.5 - 7.0).max(0.0), (deep * 0.5 + 7.0).min(deep)]));
                        for x in [long * 0.35, long * 0.65] {
                            if has(0.7, rng) {
                                self.set(seat, yard, g.at(x, (deep * 0.5 - 8.0).max(-1.0)), g.towards(0.0, 1.0), 0.0, 0.1, rng);
                            }
                        }
                        if wide - long > 18.0 {
                            self.playground(yard, &g, [long + 3.0, wide], [0.0, deep], rng);
                        }
                    } else if has(1.0, rng) {
                        self.playground(yard, &g, [0.0, wide], [0.0, deep], rng);
                    }
                }
                // Benches in a row before the front.
                let mut x = 4.0;
                while x < hx - 1.0 {
                    for s in [-1.0f32, 1.0] {
                        if has(0.55, rng) {
                            self.set(seat, yard, yard.at(s * x, -hy - 0.7), road, 0.0, 0.05, rng);
                        }
                    }
                    x += 6.0;
                }
                if has(0.8, rng) {
                    self.flags(yard, side * 5.0, 1, rng);
                }
                if has(0.6, rng) {
                    self.set("misc_noticeboard1", yard, yard.at(-side * 3.4, yard.y[0] + 0.9), road, 0.0, 0.15, rng);
                }
                self.bins_at_the_back(yard, side, 0.9 * much, rng);
            }
            TownRole::Shop => {
                if has(0.6, rng) {
                    self.set(seat, yard, yard.at(side * (hx - 1.2).max(1.8), -hy - 0.6), road, 0.0, 0.05, rng);
                }
                self.bins_at_the_back(yard, side, 0.75 * much, rng);
            }
            TownRole::Pub => {
                // The garden is behind it, or beside it.
                let (behind, beside) = (yard.y[1] - hy, yard.x[usize::from(side > 0.0)].abs() - hx);
                let (x, y) = if behind > 8.0 { ([-hx, hx], [hy + 2.6, yard.y[1] - 1.8]) } else { let (a, b) = (side * (hx + 2.2), side * (hx + beside - 1.6)); ([a.min(b), a.max(b)], [-hy + 0.5, hy]) };
                if has(1.0, rng) && x[1] - x[0] > 1.5 && y[1] - y[0] > 1.5 {
                    let (nx, ny) = ((((x[1] - x[0]) / 4.4) as usize + 1).min(3), (((y[1] - y[0]) / 4.2) as usize + 1).min(2));
                    for k in 0..nx * ny {
                        let at = |k: usize, n: usize, r: [f32; 2]| if n > 1 { r[0] + (r[1] - r[0]).min(4.4 * (n - 1) as f32) * k as f32 / (n - 1) as f32 } else { (r[0] + r[1]) * 0.5 };
                        let p = yard.at(at(k % nx, nx, x), at(k / nx, ny, y));
                        if has(0.85, rng) && self.set("misc_woodtable_outdoor", yard, p, away, rng.gen_range(-5.0..5.0), 0.5, rng) {
                            // A sunshade stands through the middle of the table.
                            if let Some(m) = self.model(path("misc_sunshade")).filter(|_| rng.gen_bool(0.6)) {
                                let (o, _) = self.pose(&m, 0, p, away, rng.gen_range(0.0..90.0));
                                self.out.objects.push(o);
                            }
                        }
                    }
                }
                if has(0.4, rng) {
                    self.car(CARS.choose(rng).unwrap(), yard.at(side * (hx + beside * 0.5), -hy + 1.0), road, rng.gen_range(-6.0..6.0), Some(&yard.outline));
                }
            }
            _ => {}
        }
    }

    /// Flag poles in a row before a building.
    fn flags(&mut self, yard: &Yard, x: f32, count: u32, rng: &mut StdRng) {
        let y = (yard.y[0] + 1.6).max(-yard.house[1] - 4.5);
        for k in 0..count {
            self.set("misc_flagpole", yard, yard.at(x + (k as f32 - (count - 1) as f32 * 0.5) * 2.2, y), yard.away(), 0.0, 0.1, rng);
        }
    }

    pub fn bench(&mut self) -> &'static str {
        if self.g.region == super::TownRegion::Livonia && self.model(path("misc_bench7")).is_some() { "misc_bench7" } else { "misc_bench2" }
    }

    /// Lamps of the streets on the ground of a building, with their arms away from it.
    fn yard_lamps(&mut self, yard: &Yard, at: &[[f32; 2]], rng: &mut StdRng) {
        if self.g.street_side.lamp_spacing < 8.0 || rng.gen::<f32>() > self.g.car_parks.details * 1.1 {
            return;
        }
        let lamp = self.g.street_side.lamp.clone();
        let Some(m) = self.model(&lamp) else { return };
        for [x, y] in at {
            let face = self.front_of(&m, TownFront::Auto, rng);
            let towards = if *y < 0.0 { yard.away() + PI } else { yard.away() };
            let (o, f) = self.pose(&m, face, yard.at(*x, *y), towards, 0.0);
            let inside = f.corners().iter().all(|c| crate::shapes::point_in_polygon(&yard.outline, c[0], c[1]));
            if inside && !self.site.solids.hit(&f, 0.1) && !self.free.hit(&f, 0.0) {
                self.put(o, f);
            }
        }
    }

    /// Two or three bins in a pen in a corner behind the building, away from its door.
    fn bins_at_the_back(&mut self, yard: &Yard, side: f32, share: f32, rng: &mut StdRng) {
        let behind = yard.y[1] - yard.house[1];
        if behind < 5.0 || rng.gen::<f32>() >= share {
            return;
        }
        let x = side * (yard.house[0] - 2.8).max(0.0);
        let at = yard.at(x, yard.y[1] - 1.7);
        self.bin_pen(yard, at, yard.away() + PI, rng);
    }

    /// Bins side by side with a low wall behind them and at both ends. `open` is where they look.
    pub fn bin_pen(&mut self, yard: &Yard, at: Point, open: f32, rng: &mut StdRng) {
        const APART: f32 = 1.6;
        let livonia = self.g.region == super::TownRegion::Livonia;
        let kinds: &[&str] = if livonia { &["garbage_container2_closed", "garbage_container2_closed", "garbage_container2_open"] } else { &["garbage_container", "garbage_container", "garbage_container_glass", "garbage_container_paper"] };
        let count = rng.gen_range(2..=3);
        let (s, c) = open.sin_cos();
        // `a` to the side, `b` to where they look.
        let spot = |a: f32, b: f32| [at[0] + c * a + s * b, at[1] - s * a + c * b];
        let mut stands = false;
        for k in 0..count {
            stands |= self.set(kinds[rng.gen_range(0..kinds.len())], yard, spot((k as f32 - (count - 1) as f32 * 0.5) * APART, 0.0), open, rng.gen_range(-5.0..5.0), 0.0, rng);
        }
        let Some(m) = self.model(path("wall_garbcont")).filter(|_| stands) else { return };
        let piece = m.info.footprint().1 * 2.0;
        let n = ((count as f32 * APART + 0.3) / piece).ceil() as usize;
        let end = n as f32 * piece * 0.5 + 0.1;
        let behind = (0..n).map(|k| (spot((k as f32 - (n - 1) as f32 * 0.5) * piece, -1.05), open + FRAC_PI_2));
        let ends = [-1.0f32, 1.0].into_iter().flat_map(|s| (0..2).map(move |k| (s, k))).map(|(s, k)| (spot(s * end, -0.45 + k as f32 * piece), open));
        for (p, along) in behind.chain(ends).collect::<Vec<_>>() {
            let (o, f) = self.pose(&m, 0, p, along, 0.0);
            if !self.site.solids.hit(&f, 0.0) {
                self.put(o, f);
            }
        }
    }
}
