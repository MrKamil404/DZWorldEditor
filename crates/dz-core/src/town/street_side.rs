//! What stands along the streets: poles, lamps, bus stops, pumps, signs, trees.
use super::data::path;
use super::plots::Builder;
use super::streets::{along, nearest};
use super::TownRole;
use crate::footprint::{Footprint, Point};
use rand::rngs::StdRng;
use rand::Rng;
use std::f32::consts::PI;

impl Builder<'_> {
    /// Stands a thing at the side of a street with its front to the road, `d` metres from the
    /// edge of the road to its near side. Gives its footprint.
    #[allow(clippy::too_many_arguments)]
    fn roadside(&mut self, model: &str, street: usize, side: f32, t: f32, d: f32, turn: f32, room: f32, rng: &mut StdRng) -> Option<Footprint> {
        if t < 0.0 || t > self.lengths[street] {
            return None;
        }
        let m = self.model(model)?;
        let face = self.front_of(&m, super::TownFront::Auto, rng);
        let (_, deep) = m.half(face);
        let (centre, out) = self.at(street, side, t, self.net.streets[street].half + d + deep);
        let (o, f) = self.pose(&m, face, centre, (-out[0]).atan2(-out[1]), turn);
        if !self.site.dry(self.w, centre) || self.site.solids.hit(&f, room) || self.free.hit(&f, 0.0) || !self.off_roads(&f, (d - 0.1).min(0.3)) {
            return None;
        }
        self.put(o, f);
        Some(f)
    }

    /// Bus stops and pumps, before the houses take their places.
    pub fn place_stops(&mut self, rng: &mut StdRng) {
        let want = self.g.street_side.clone();
        let livonia = self.g.region == super::TownRegion::Livonia;
        let city = self.g.zones[0].terraces > 0.5;
        let (stop, sign) = if livonia { ("busstop_village2", "busstop_village2_sign") } else if city { ("busstop_city", "busstop_city_sign") } else { ("busstop_village", "busstop_village_sign") };
        let mut taken: Vec<Point> = Vec::new();
        for (count, level, out, apart) in [(want.bus_stops, 0u8, 0.4f32, 160.0f32), (want.pumps, 2, 0.45, 120.0)] {
            taken.clear();
            for _ in 0..count {
                let mut spots: Vec<(f32, usize, f32, f32)> = Vec::new();
                for (i, s) in self.net.streets.iter().enumerate().filter(|(_, s)| s.level <= level) {
                    let mut t = 14.0;
                    while t < self.lengths[i] - 14.0 {
                        let p = along(&s.points, t).0;
                        let near = taken.iter().map(|q| (q[0] - p[0]).hypot(q[1] - p[1])).fold(f32::MAX, f32::min);
                        if self.area.contains(p) && near > apart {
                            let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                            spots.push(((self.area.out(p) - out).abs() + rng.gen_range(0.0..0.3), i, side, t));
                        }
                        t += 9.0;
                    }
                }
                spots.sort_by(|a, b| a.0.total_cmp(&b.0));
                for (_, i, side, t) in spots.into_iter().take(80) {
                    let bus = level == 0;
                    let model = if bus { path(stop) } else if livonia || rng.gen_bool(0.5) { path("misc_well_pump_yellow") } else { path("misc_well_pump_blue") };
                    if let Some(f) = self.roadside(model, i, side, t, if bus { 0.4 } else { 1.4 }, 0.0, 1.5, rng) {
                        self.kept.push(f.grown(0.8));
                        taken.push(f.centre);
                        if bus {
                            let ahead = t - side * (f.half[0].max(f.half[1]) + 1.6);
                            if let Some(f) = self.roadside(path(sign), i, side, ahead, 0.5, 0.0, 0.2, rng) {
                                self.kept.push(f.grown(0.3));
                            }
                        }
                        break;
                    }
                }
            }
        }
    }

    pub fn fill_streets(&mut self, rng: &mut StdRng) {
        let want = self.g.street_side.clone();
        // The gates stay clear of poles, the square is done.
        self.free = Default::default();
        let plots: Vec<(usize, f32, f32, f32)> = self.plots.iter().filter_map(|plot| {
            let p = &self.placed[plot.placed];
            (p.role != TownRole::Terrace).then_some((p.street, p.side, p.t, p.half))
        }).collect();
        for (street, side, t, half) in plots {
            for x in [t - half - 2.6, t, t + half + 2.6] {
                let (c, out) = self.at(street, side, x, self.net.streets[street].half);
                self.free.push(Footprint::new(c, out[0].atan2(out[1]).to_degrees(), [if x == t { 0.8 } else { 1.5 }, 2.0]));
            }
        }
        for i in 0..self.net.streets.len() {
            if self.net.streets[i].there && self.has_poles(i) {
                continue;
            }
            self.poles(i, &want, rng);
            self.lamps(i, &want, rng);
        }
        self.street_trees(&want, rng);
        self.post_boxes(&want, rng);
        if want.signs {
            self.signs(rng);
        }
    }

    /// Whether a road that was on the map before has poles or lamps of its own.
    fn has_poles(&self, street: usize) -> bool {
        let line = &self.net.streets[street].points;
        let mut count = 0;
        let bounds = line.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        self.w.objects.for_each_in(bounds[0] - 10.0, bounds[1] - 10.0, bounds[2] + 10.0, bounds[3] + 10.0, |_, o| {
            let p = self.w.objects.model_path(o).to_ascii_lowercase();
            if (p.contains("power_pole") || p.contains("lamp_")) && nearest(line, [o.x, o.z]).0 < 10.0 {
                count += 1;
            }
        });
        count > 2
    }

    fn poles(&mut self, i: usize, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.pole_spacing < 8.0 || want.pole.trim().is_empty() {
            return;
        }
        let side = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        let lamps = want.lamp_spacing >= 8.0 && self.net.streets[i].level < 2;
        let (mut t, mut n) = (rng.gen_range(4.0..want.pole_spacing.min(14.0)), rng.gen_range(0..3usize));
        while t < self.lengths[i] {
            let p = along(&self.net.streets[i].points, t).0;
            let zone = self.zone_at(p);
            // The middle of a city has lamps instead.
            if self.area.contains(p) && !(zone == 0 && lamps) {
                let lamp = n % 3 == 0 && zone < 2 && !want.pole_lamp.trim().is_empty();
                let model = if lamp { want.pole_lamp.clone() } else { want.pole.clone() };
                let _ = [0.0, 2.0, -2.0, 4.0, -4.0, 6.0, -6.0, 8.0].iter().any(|k| self.roadside(&model, i, side, t + k, 0.55, rng.gen_range(-2.0..2.0), 0.25, rng).is_some());
                n += 1;
            }
            t += want.pole_spacing;
        }
    }

    fn lamps(&mut self, i: usize, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.lamp_spacing < 8.0 || want.lamp.trim().is_empty() || self.net.streets[i].level > 1 {
            return;
        }
        // One side and the other in turn.
        let (mut t, mut side) = (rng.gen_range(3.0..12.0f32), if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 });
        while t < self.lengths[i] {
            let p = along(&self.net.streets[i].points, t).0;
            if self.area.contains(p) && self.zone_at(p) == 0 {
                let _ = [0.0, 2.0, -2.0, 4.0, -4.0, 6.0].iter().any(|k| self.roadside(&want.lamp.clone(), i, side, t + k, 0.35, 0.0, 0.15, rng).is_some());
            }
            side = -side;
            t += want.lamp_spacing;
        }
    }

    /// Trees in the pavement where the houses leave room for them.
    fn street_trees(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.tree_spacing < 4.0 {
            return;
        }
        for i in 0..self.net.streets.len() {
            if self.net.streets[i].level > 1 {
                continue;
            }
            for side in [1.0f32, -1.0] {
                let mut t = rng.gen_range(5.0..12.0);
                while t < self.lengths[i] {
                    let (c, _) = self.at(i, side, t, self.net.streets[i].half + 1.7);
                    if self.area.contains(c) && self.zone_at(c) == 0 {
                        let Some(m) = self.model(path("misc_tree_pavement1")) else { return };
                        let trunk = Footprint::new(c, 0.0, [0.5, 0.5]);
                        if !self.site.solids.hit(&trunk, 2.2) && !self.free.hit(&trunk, 0.0) && self.off_roads(&trunk, 0.6) {
                            let (o, _) = self.pose(&m, 0, c, 0.0, rng.gen_range(0..4) as f32 * 90.0);
                            self.put(o, trunk);
                        }
                    }
                    t += want.tree_spacing;
                }
            }
        }
    }

    fn post_boxes(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        let at: Vec<(usize, f32, f32)> = self.plots.iter().map(|p| &self.placed[p.placed]).filter(|p| p.role == TownRole::Home).map(|p| (p.street, p.side, p.t + if p.t as i32 % 2 == 0 { 1.4 } else { -1.4 })).collect();
        for (street, side, t) in at {
            if rng.gen::<f32>() < want.benches * 0.5 {
                self.roadside(path("misc_postbox1"), street, side, t, self.g.plots.verge.max(0.5) - 0.45, 0.0, 0.05, rng);
            }
        }
    }

    /// A road sign on the right of whoever drives past `t`, facing them.
    fn sign(&mut self, name: &str, street: usize, t: f32, forward: bool, rng: &mut StdRng) {
        let Some(m) = self.model(path(name)) else { return };
        let (c, _) = self.at(street, if forward { 1.0 } else { -1.0 }, t, self.net.streets[street].half + 0.9);
        let (_, d) = along(&self.net.streets[street].points, t);
        let towards = d[0].atan2(d[1]) + if forward { PI } else { 0.0 };
        let face = self.front_of(&m, super::TownFront::Auto, rng);
        let (o, f) = self.pose(&m, face, c, towards, 0.0);
        if !self.site.solids.hit(&f, 0.2) && self.off_roads(&f, 0.3) && self.site.dry(self.w, c) {
            self.put(o, f);
        }
    }

    /// A stop sign where a side street meets the main one, a dead end sign where one starts, and
    /// the speed limit where the main street comes in.
    fn signs(&mut self, rng: &mut StdRng) {
        for i in 0..self.net.streets.len() {
            let s = &self.net.streets[i];
            if s.there || s.level > 1 {
                continue;
            }
            let main = |o: Option<usize>| o.is_some_and(|k| self.net.streets[k].level == 0);
            let (long, level, from, to) = (self.lengths[i], s.level, s.from, s.to);
            let (starts, ends) = (main(from), main(to));
            if level == 0 {
                if from.is_none() && long > 120.0 {
                    self.sign("sign_speed50", i, 6.0, true, rng);
                }
                if to.is_none() && long > 120.0 {
                    self.sign("sign_speed50", i, long - 6.0, false, rng);
                }
                continue;
            }
            if starts {
                self.sign(if rng.gen_bool(0.5) { "sign_stop" } else { "sign_priority" }, i, 5.0, false, rng);
                if to.is_none() && rng.gen_bool(0.6) {
                    self.sign("sign_blindway", i, 9.0, true, rng);
                }
            }
            if ends {
                self.sign(if rng.gen_bool(0.5) { "sign_stop" } else { "sign_priority" }, i, long - 5.0, true, rng);
            }
        }
    }
}
