//! What stands along the streets: poles, lamps, bus stops, pumps, signs, trees.
use super::data::path;
use super::plots::Builder;
use super::streets::{along, nearest};
use super::TownRole;
use crate::footprint::{Footprint, Point};
use crate::objects::Obj;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::f32::consts::{FRAC_PI_2, PI};

/// The place of a power pole. The whole net is planned first; which model stands there and how it
/// is turned depends on the wires that come together at it.
#[derive(Clone)]
pub(super) struct Pole {
    at: Point,
    /// The way to the road, as an angle from north.
    road: f32,
    lamp: bool,
    /// The poles it is joined to, by their numbers.
    links: Vec<usize>,
}

impl Pole {
    fn apart(&self, other: &Pole) -> f32 {
        (self.at[0] - other.at[0]).hypot(self.at[1] - other.at[1])
    }
}

/// Two ways that differ by more than so much go on through a pole: 125 degrees.
const THROUGH: f32 = 2.18;
/// Metres from the edge of the road or the back of a pavement to a pole, best first.
const POLE_OFF: [f32; 4] = [0.45, 1.0, 1.7, 2.6];
/// Half the width of the ground a pole takes up. Its arms are far above everything else.
const POLE_FOOT: f32 = 0.22;

/// The angle between two directions, 0 to a half turn.
fn between(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(2.0 * PI);
    d.min(2.0 * PI - d)
}

/// Where the wires of a line fasten on a pole, in its own axes. `way` is where they lead, as an
/// angle from the pole's own front, and `through` tells the line that goes on from a branch.
fn fastened(pole: &str, way: f32, through: bool) -> Vec<[f32; 3]> {
    let Some(j) = super::data::junction(pole) else { return super::data::joints(pole).to_vec() };
    if through {
        return j.through.to_vec();
    }
    // The arms for a branch lie on both sides of the pole.
    let k = if j.along_x { 2 } else { 0 };
    let side = if (if j.along_x { way.cos() } else { way.sin() }) < 0.0 { -1.0 } else { 1.0 };
    j.branch.iter().map(|p| { let mut p = *p; p[k] *= side; p }).collect()
}

/// A point of an upright object on the map: x, height and z.
pub(super) fn joint_at(w: &crate::world::World, o: &Obj, [x, y, z]: [f32; 3]) -> [f32; 3] {
    let (s, c) = o.yaw.to_radians().sin_cos();
    [o.x + x * c + z * s, w.height.sample(o.x, o.z) + o.elevation + y, o.z - x * s + z * c]
}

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
                    // Not before the door of a public building.
                    let probe = Footprint::new(self.at(i, side, t, self.edge(i, t) + 1.5).0, 0.0, [2.5, 2.5]);
                    if self.grounds.iter().any(|(_, g)| g.gap(&probe) < 0.0) {
                        continue;
                    }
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
        self.keep_entries_free();
        for (placed, set) in &self.sets {
            let p = &self.placed[*placed];
            for t in &set.ways {
                let (road, back) = (self.net.streets[p.street].half, self.edge(p.street, *t));
                let (c, out) = self.at(p.street, p.side, *t, (road + back) * 0.5);
                self.free.push(Footprint::new(c, out[0].atan2(out[1]).to_degrees(), [2.6, 2.0 + (back - road) * 0.5]));
            }
        }
        let plots: Vec<(usize, f32, f32, f32)> = self.plots.iter().filter(|p| !self.sets.contains_key(&p.placed)).filter_map(|plot| {
            let p = &self.placed[plot.placed];
            (!matches!(p.role, TownRole::Terrace | TownRole::TerraceCorner)).then_some(match self.rear(plot.placed) {
                Some(r) => (r.street, r.side, r.gate(), 0.0),
                None => (p.street, p.side, p.t, p.half),
            })
        }).collect();
        for (street, side, t, half) in plots {
            for x in [t - half - 2.6, t, t + half + 2.6] {
                let (road, back) = (self.net.streets[street].half, self.edge(street, x));
                let (c, out) = self.at(street, side, x, (road + back) * 0.5);
                self.free.push(Footprint::new(c, out[0].atan2(out[1]).to_degrees(), [if x == t { 0.8 } else { 1.5 }, 2.0 + (back - road) * 0.5]));
            }
        }
        for i in 0..self.net.streets.len() {
            if self.net.streets[i].there && self.has_poles(i) {
                continue;
            }
            self.poles(i, &want, rng);
            self.lamps(i, &want, rng);
        }
        self.raise_poles(&want);
        self.street_trees(&want, rng);
        self.kerb_cars(want.parked, rng);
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

    /// Where a pole can stand near `t` metres along a street: behind the pavement, or beside the
    /// road where there is none. `off` is how far back the last one stands.
    fn pole_spot(&self, i: usize, side: f32, t: f32, off: f32) -> Option<(Point, f32, f32)> {
        let mut offs = POLE_OFF;
        // The poles of a street keep to one line.
        offs.sort_by(|a, b| (a - off).abs().total_cmp(&(b - off).abs()));
        offs.into_iter().flat_map(|d| [0.0f32, 2.0, -2.0, 4.0, -4.0, 6.0, -6.0, 8.0].map(move |k| (d, t + k))).filter(|(_, t)| *t > 1.0 && *t < self.lengths[i] - 1.0).find_map(|(d, t)| {
            let (at, out) = self.at(i, side, t, self.edge(i, t) + d);
            let f = Footprint::new(at, 0.0, [POLE_FOOT; 2]);
            let clear = self.site.dry(self.w, at) && !self.site.solids.hit(&f, 0.15) && !self.free.hit(&f, 0.0) && self.off_roads(&f, 0.3) && self.off_walks(&f, 0.05) && !self.paved.hit(&f, 0.0);
            clear.then(|| (at, (-out[0]).atan2(-out[1]), d))
        })
    }

    /// Plans the poles along a street and what they are joined to.
    fn poles(&mut self, i: usize, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.pole_spacing < 8.0 || want.pole.trim().is_empty() {
            return;
        }
        let lamps = want.lamp_spacing >= 8.0 && self.road_kind(i) < 2;
        // One stands where a side street turns off, for the wires that go with it.
        let turns: Vec<f32> = self.corners.iter().flat_map(|c| c.arms()).filter(|a| a.0 == i).map(|a| a.2).collect();
        let mut places = Vec::new();
        let mut t = rng.gen_range(4.0..want.pole_spacing.min(14.0));
        while t < self.lengths[i] {
            if let Some(j) = turns.iter().copied().filter(|j| (j - t).abs() < want.pole_spacing * 0.35).min_by(|a, b| (a - t).abs().total_cmp(&(b - t).abs())) {
                t = j + if t < j { -7.0 } else { 7.0 };
            }
            let p = along(&self.net.streets[i].points, t.max(0.0)).0;
            // The middle of a city has lamps instead.
            let zone = self.zone_at(p);
            if self.area.contains(p) && !(zone == 0 && lamps) {
                places.push((t, zone));
            }
            t += want.pole_spacing;
        }
        // The side of the street with more room for them.
        let first = if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 };
        let room = |side: f32| places.iter().filter(|(t, _)| self.pole_spot(i, side, *t, POLE_OFF[0]).is_some()).count();
        let side = if room(-first) > room(first) + places.len() / 5 { -first } else { first };
        let lamp = rng.gen_range(0..3usize);
        let mut last: Option<usize> = None;
        let mut off = POLE_OFF[0];
        let from = self.poles.len();
        for (n, (t, zone)) in places.into_iter().enumerate() {
            let Some((at, road, d)) = self.pole_spot(i, side, t, off) else { continue };
            off = d;
            let k = self.poles.len();
            self.site.solids.push(Footprint::new(at, 0.0, [POLE_FOOT; 2]));
            self.poles.push(Pole { at, road, lamp: (n + lamp) % 3 == 0 && zone < 2 && !want.pole_lamp.trim().is_empty(), links: Vec::new() });
            if let Some(l) = last.or_else(|| self.pole_beside(k, from, want.pole_spacing * 1.3)) {
                self.join(l, k, want.pole_spacing * 1.7);
            }
            last = Some(k);
        }
        // Where the street ends at another one, the two lines meet.
        if let Some(k) = last.filter(|k| *k > from && self.poles[*k].links.len() == 1) {
            if let Some(l) = self.pole_beside(k, from, want.pole_spacing) {
                self.join(l, k, want.pole_spacing);
            }
        }
    }

    /// The nearest pole of another street, of the first `before`, that can take one more line.
    fn pole_beside(&self, k: usize, before: usize, most: f32) -> Option<usize> {
        let me = &self.poles[k];
        (0..before).filter(|l| self.poles[*l].links.len() < 3 && (6.0..most).contains(&self.poles[*l].apart(me))).min_by(|a, b| self.poles[*a].apart(me).total_cmp(&self.poles[*b].apart(me)))
    }

    /// Joins two poles, unless they are too far apart or a house stands between them.
    fn join(&mut self, a: usize, b: usize, most: f32) {
        let (p, q) = (self.poles[a].at, self.poles[b].at);
        if self.poles[a].apart(&self.poles[b]) < most && !self.placed.iter().any(|h| h.foot.distance_to(p, q) <= 0.0) {
            self.poles[a].links.push(b);
            self.poles[b].links.push(a);
        }
    }

    /// Stands the poles and strings the wires. At the end of a line and where lines meet stand
    /// the poles made for that, where the kind that was chosen has them.
    fn raise_poles(&mut self, want: &super::TownStreetSide) {
        use super::data;
        let poles = std::mem::take(&mut self.poles);
        let to = |a: usize, b: usize| (poles[b].at[0] - poles[a].at[0]).atan2(poles[b].at[1] - poles[a].at[1]);
        let special = data::line_poles(&want.pole).filter(|_| want.wires);
        // Each pole: its object, the turn of its model, and its two links that run through it.
        let mut stood: Vec<Option<(usize, f32, String, [usize; 2])>> = Vec::with_capacity(poles.len());
        for (k, p) in poles.iter().enumerate() {
            let ways: Vec<f32> = p.links.iter().map(|l| to(k, *l)).collect();
            // The two that go straightest on.
            let pairs = (0..ways.len()).flat_map(|a| (a + 1..ways.len()).map(move |b| (a, b)));
            let through = pairs.max_by(|a, b| between(ways[a.0], ways[a.1]).total_cmp(&between(ways[b.0], ways[b.1]))).filter(|(a, b)| between(ways[*a], ways[*b]) > THROUGH);
            if ways.is_empty() && want.wires && !p.lamp {
                // On its own it would carry nothing.
                stood.push(None);
                continue;
            }
            // The way the line runs here, half way between its two wires.
            let line = match (through, ways.first()) {
                (Some((a, b)), _) => { let v = [ways[a].sin() - ways[b].sin(), ways[a].cos() - ways[b].cos()]; v[0].atan2(v[1]) }
                (None, Some(w)) => *w,
                _ => p.road + FRAC_PI_2,
            };
            let meet = ways.len() > 2 || ways.len() == 2 && through.is_none();
            let usual = if p.lamp { &want.pole_lamp } else { &want.pole };
            let own = |yaw: f32, front: usize| if between(yaw + front as f32 * FRAC_PI_2, p.road) > FRAC_PI_2 { yaw + PI } else { yaw };
            let (model, yaw) = match special {
                Some([_, junction]) if meet => {
                    let yaw = if data::junction(junction).is_some_and(|j| j.along_x) { line - FRAC_PI_2 } else { line };
                    (junction.to_string(), yaw)
                }
                // Its braced side looks away from the wires.
                Some([end, _]) if ways.len() == 1 && !p.lamp => (end.to_string(), line + PI),
                _ => {
                    // The arms of the poles lie across the line, those of a lamp over the road.
                    let across_x = data::joints(usual).windows(2).all(|j| (j[0][0] - j[1][0]).abs() >= (j[0][2] - j[1][2]).abs());
                    let front = if across_x { 1 } else { 0 };
                    (usual.clone(), own(if across_x { line } else { line - FRAC_PI_2 }, front))
                }
            };
            let Some(m) = self.model(&model).or_else(|| self.model(usual)) else { stood.push(None); continue };
            let o = Obj { x: p.at[0], z: p.at[1], elevation: 0.0, yaw: yaw.to_degrees().rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
            self.out.objects.push(o);
            let ends = through.map_or([p.links.first().copied().unwrap_or(k); 2], |(a, b)| [p.links[a], p.links[b]]);
            stood.push(Some((self.out.objects.len() - 1, yaw, model, ends)));
        }
        if want.wires {
            for (a, p) in poles.iter().enumerate() {
                for &b in p.links.iter().filter(|b| **b > a) {
                    let (Some(from), Some(there)) = (&stood[a], &stood[b]) else { continue };
                    let ends = [(from, b, to(a, b)), (there, a, to(b, a))].map(|((object, yaw, model, through), other, way)| (*object, fastened(model, way - yaw, through.contains(&other))));
                    self.string_wires(ends);
                }
            }
        }
        self.poles = poles;
    }

    /// Wires between two poles, each from a fastening of one to the one opposite it. `ends` are
    /// the poles among the objects with where wires fasten on them, in their own axes.
    fn string_wires(&mut self, ends: [(usize, Vec<[f32; 3]>); 2]) {
        let at = |k: usize, j: usize| joint_at(self.w, &self.out.objects[ends[k].0], ends[k].1[j]);
        let (n, m) = (ends[0].1.len(), ends[1].1.len());
        let far = |p: [f32; 3], q: [f32; 3]| (p[0] - q[0]).hypot(p[2] - q[2]);
        let few = n.min(m);
        // A single wire goes to the middle of three.
        let (skip_a, skip_b) = ((n - few) / 2, (m - few) / 2);
        let straight: f32 = (0..few).map(|k| far(at(0, k + skip_a), at(1, k + skip_b))).sum();
        let turned: f32 = (0..few).map(|k| far(at(0, k + skip_a), at(1, m - 1 - k - skip_b))).sum();
        for k in 0..few {
            let (a, b) = (k + skip_a, if turned < straight { m - 1 - k - skip_b } else { k + skip_b });
            // The outer ones of three are thinner far away.
            let model = super::data::WIRES[if few < 3 { 0 } else if k == 1 { 1 } else { 2 }];
            if !self.db.get(model).known {
                continue;
            }
            let wire = super::Wire { object: self.out.objects.len(), model, ends: [(ends[0].0, ends[0].1[a]), (ends[1].0, ends[1].1[b])] };
            let o = wire.between(self.w, self.db, self.out.objects[ends[0].0], self.out.objects[ends[1].0]);
            self.out.objects.push(o);
            self.out.wires.push(wire);
        }
    }

    fn lamps(&mut self, i: usize, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.lamp_spacing < 8.0 || want.lamp.trim().is_empty() || self.road_kind(i) == 2 {
            return;
        }
        // One side and the other in turn.
        let (mut t, mut side) = (rng.gen_range(3.0..12.0f32), if rng.gen_bool(0.5) { 1.0f32 } else { -1.0 });
        while t < self.lengths[i] {
            let p = along(&self.net.streets[i].points, t).0;
            if self.area.contains(p) && self.zone_at(p) == 0 {
                let _ = [0.0, 2.0, -2.0, 4.0, -4.0, 6.0].iter().any(|k| self.roadside(&want.lamp.clone(), i, side, t + k, 0.35 + self.walk(i, t + k).map_or(0.0, |w| w.gap), 0.0, 0.15, rng).is_some());
            }
            side = -side;
            t += want.lamp_spacing;
        }
    }

    /// Trees behind the pavement where the houses leave room for them. On the game's maps nineteen
    /// of twenty grates lie beside a pavement, not in it: half of them within 1.7 m of its back.
    fn street_trees(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.tree_spacing < 4.0 {
            return;
        }
        for i in 0..self.net.streets.len() {
            if self.road_kind(i) == 2 {
                continue;
            }
            for side in [1.0f32, -1.0] {
                let mut t = rng.gen_range(5.0..12.0);
                while t < self.lengths[i] {
                    let (c, _) = self.at(i, side, t, self.edge(i, t) + 1.4);
                    // Gardens have trees of their own.
                    let garden = |c: Point| self.plots.iter().any(|p| matches!(self.placed[p.placed].role, TownRole::Home | TownRole::Farm) && crate::shapes::point_in_polygon(&p.outline, c[0], c[1]));
                    // The square has rows of its own.
                    let square = self.square.is_some_and(|q| q.grown(4.0).contains(c));
                    if self.area.contains(c) && self.zone_at(c) == 0 && !garden(c) && !square {
                        self.pavement_tree(c, 0.6, rng);
                    }
                    t += want.tree_spacing;
                }
            }
        }
    }

    /// Cars left at the kerb, one to three behind one another. On maps built by players their
    /// middle is 0.6 to 1 m inside the edge of the road, and 13 to 20 stand on a kilometre.
    fn kerb_cars(&mut self, parked: f32, rng: &mut StdRng) {
        if parked < 0.05 {
            return;
        }
        let Some(m) = self.model(path(super::services::CARS[0])) else { return };
        let long = { let (x, z) = m.info.footprint(); x.max(z) * 2.0 };
        for i in 0..self.net.streets.len() {
            // Two cars and one that drives have to fit beside one another.
            if self.road_kind(i) == 2 {
                continue;
            }
            // At the kerb where that stands on the road.
            let half = self.net.streets[i].half.min(self.walks[i].as_ref().map_or(f32::MAX, |w| w.line + super::pavements::OVER));
            if half < 3.0 {
                continue;
            }
            // Nobody parks on a junction.
            let junctions: Vec<f32> = self.corners.iter().flat_map(|c| c.arms()).filter(|a| a.0 == i).map(|a| a.2).collect();
            for side in [1.0f32, -1.0] {
                // Metres of kerb to a group of two, on average.
                let every = 2.0 * 200.0 / parked;
                let mut t = rng.gen_range(0.0..every);
                while t < self.lengths[i] - 8.0 {
                    let p = along(&self.net.streets[i].points, t).0;
                    let share = [1.0f32, 0.5, 0.0][self.zone_at(p)];
                    if self.area.contains(p) && rng.gen::<f32>() < share {
                        for _ in 0..rng.gen_range(1..=3) {
                            let (centre, out) = self.at(i, side, t, half - rng.gen_range(0.95..1.15));
                            let ahead = (-out[1] * side).atan2(out[0] * side);
                            // Mostly the way one drives on this side.
                            let nose = ahead + if (side > 0.0) == rng.gen_bool(0.85) { 0.0 } else { PI };
                            let spot = Footprint::new(centre, ahead.to_degrees(), [0.95, long * 0.5]);
                            let clear = t > 9.0 && t < self.lengths[i] - 9.0 && junctions.iter().all(|j| (j - t).abs() > 13.0) && !self.free.hit(&spot, 0.2) && !self.kept.iter().any(|k| k.gap(&spot) < 1.0);
                            if clear && self.off_roads_of(&spot, 0.5, |k| k != i) {
                                self.car_on_road(super::services::CARS.choose(rng).unwrap(), centre, nose, rng.gen_range(-2.5..2.5));
                            }
                            t += long + rng.gen_range(0.8..2.4);
                        }
                    }
                    t += every * rng.gen_range(0.4..1.6);
                }
            }
        }
    }

    /// A town tree in the grate that covers its roots, `room` metres from anything else.
    pub fn pavement_tree(&mut self, at: Point, room: f32, rng: &mut StdRng) -> bool {
        let kinds = super::data::pavement_trees(self.g.region);
        let (Some(grate), Some(tree)) = (self.model(path("misc_tree_pavement1")), self.model(path(kinds[usize::from(kinds.len() > 1 && rng.gen_bool(0.45))]))) else { return false };
        // The grate reaches a metre out from the trunk.
        let square = Footprint::new(at, 0.0, [1.1, 1.1]);
        if self.site.solids.hit(&square, room) || self.free.hit(&square, 0.0) || !self.off_roads(&square, 0.1) || !self.off_walks(&square, 0.05) || !self.site.dry(self.w, at) {
            return false;
        }
        let ground = |x: f32, z: f32| self.w.height.sample(at[0] + x, at[1] + z);
        let (rise_x, rise_z) = ((ground(1.0, 0.0) - ground(-1.0, 0.0)) * 0.5, (ground(0.0, 1.0) - ground(0.0, -1.0)) * 0.5);
        let turn = self.net.streets.iter().map(|s| nearest(&s.points, at)).zip(&self.net.streets).min_by(|a, b| a.0.0.total_cmp(&b.0.0)).map_or(0.0, |((_, t, _), s)| { let d = along(&s.points, t).1; d[0].atan2(d[1]) });
        let (mut o, _) = self.pose(&grate, 0, at, turn, 0.0);
        let (s, c) = o.yaw.to_radians().sin_cos();
        o.pitch = -(rise_x * s + rise_z * c).atan().to_degrees();
        o.roll = (rise_x * c - rise_z * s).atan().to_degrees();
        self.put(o, square);
        let (mut o, _) = self.pose(&tree, 0, at, 0.0, rng.gen_range(0.0..360.0));
        (o.x, o.z) = (at[0], at[1]);
        o.scale = rng.gen_range(0.9..1.08);
        self.out.objects.push(o);
        true
    }

    fn post_boxes(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        let at: Vec<(usize, f32, f32)> = self.plots.iter().filter(|p| !self.sets.contains_key(&p.placed) && self.rear(p.placed).is_none()).map(|p| &self.placed[p.placed]).filter(|p| p.role == TownRole::Home).map(|p| (p.street, p.side, p.t + if p.t as i32 % 2 == 0 { 1.4 } else { -1.4 })).collect();
        for (street, side, t) in at {
            if rng.gen::<f32>() < want.benches * 0.5 {
                let off = self.walk(street, t).map_or(self.g.plots.verge.max(0.5) - 0.45, |w| w.width - 0.35);
                self.roadside(path("misc_postbox1"), street, side, t, off, 0.0, 0.05, rng);
            }
        }
    }

    /// A road sign on the right of whoever drives past `t`, facing them.
    fn sign(&mut self, name: &str, street: usize, t: f32, forward: bool, rng: &mut StdRng) {
        let Some(m) = self.model(self.local(name)) else { return };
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
