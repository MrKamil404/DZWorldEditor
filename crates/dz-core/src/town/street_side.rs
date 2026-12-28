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
                    if let Some(f) = self.roadside(model, i, side, t, if bus { 0.4 + self.walk(i, t).map_or(0.0, |w| w.gap.max(0.0)) } else { 1.4 }, 0.0, 1.5, rng) {
                        self.kept.push(f.grown(0.8));
                        taken.push(f.centre);
                        if bus {
                            let span = f.half[0].max(f.half[1]);
                            self.stops.push((i, side, t, span));
                            let gap_off = self.walk(i, t).map_or(0.0, |w| w.gap.max(0.0));
                            let ahead = t - side * (span + 1.6);
                            if let Some(sf) = self.roadside(path(sign), i, side, ahead, 0.5 + gap_off, 0.0, 0.2, rng) {
                                self.kept.push(sf.grown(0.3));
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
        self.dress_stops(&want, rng);
        self.street_trees(&want, rng);
        self.roadside_parking(&want, rng);
        self.kerb_cars(want.parked, rng);
        self.pedestrian_crossings(&want, rng);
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
            // Streets with a dedicated parking strip already hold cars cleanly off the lane.
            if self.walks[i].as_ref().is_some_and(|w| w.parking.is_some()) {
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

    /// Enriches placed bus stops with a bin, bench and street lamp after buildings are in place
    /// so street furniture never splits a terraced row.
    fn dress_stops(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        let stops = self.stops.clone();
        for (i, side, t, span) in stops {
            let gap_off = self.walk(i, t).map_or(0.0, |w| w.gap.max(0.0));
            let ahead = t - side * (span + 1.6);
            let after = t + side * (span + 1.3);
            if rng.gen_bool(0.7) {
                let _ = self.roadside(self.local("garbage_bin2"), i, side, after, 0.5 + gap_off, 0.0, 0.1, rng);
            }
            if rng.gen_bool(0.45) {
                let _ = self.roadside(self.local("misc_bench4"), i, side, after + side * 1.8, 0.6 + gap_off, 0.0, 0.15, rng);
            }
            if want.lamp_spacing >= 8.0 && rng.gen_bool(0.65) {
                let _ = self.roadside(&want.lamp.clone(), i, side, ahead - side * 1.4, 0.5 + gap_off, 0.0, 0.15, rng);
            }
        }
    }

    /// Fills continuous roadside parking strips (0° parallel, 45° angled, 90° perpendicular)
    /// between the carriageway edge and the stepped sidewalk with:
    /// - curb-extension sidewalk islands (`sidewalk3_wideb_4m` + `sidewalk3_border` + lamp/tree)
    ///   every ~36 m and at strip ends, feeding [`Builder::parking_crossings`] for zebra crossings,
    /// - scaled white bay lines (`misc_football_line`) when `street_parking_lines` is enabled,
    /// - optional pedestrian railings (`wall_railing_2_slope`) along the sidewalk edge when rolled
    ///   by `street_parking_railings`, or kerb borders (`sidewalk3_border`) otherwise,
    /// - parking signs, angled/parallel parked wrecks, oil decals, and paved asphalt strips.
    fn roadside_parking(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.street_parking <= 0.01 {
            return;
        }
        let fill = if want.parked > 0.0 { (want.parked * 0.45).clamp(0.45, 0.78) } else { 0.0 };
        let line_m = want.street_parking_lines.then(|| self.model(path("misc_football_line"))).flatten();
        let slab_m = self.model(path("sidewalk3_wideb_4m")).or_else(|| self.model(path("sidewalk3_wide_12m")));
        let kerb_m = self.model(path("sidewalk3_border"));
        let has_rail = self.model(path("wall_railing_2")).is_some();
        let has_rail_ends = self.model(path("wall_railing_endl")).is_some() && self.model(path("wall_railing_endr")).is_some();
        let lamp_m = (want.lamp_spacing >= 8.0).then(|| self.model(&want.lamp.clone())).flatten();

        for i in 0..self.net.streets.len() {
            let Some(walk) = self.walks[i].clone() else { continue };
            let Some(sp) = walk.parking else { continue };
            let half = self.net.streets[i].half;
            let bay_mid = half + sp.depth * 0.5;
            let junctions: Vec<f32> = self.corners.iter().flat_map(|c| c.arms()).filter(|a| a.0 == i).map(|a| a.2).collect();
            let pitch = if sp.angle_deg < 10.0 { 6.2 } else if sp.angle_deg < 60.0 { 3.6 } else { 3.1 };
            let with_railings = has_rail && want.street_parking_railings > 0.01 && rng.gen::<f32>() < want.street_parking_railings.clamp(0.0, 1.0);
            let mut street_islands: Vec<f32> = Vec::new();

            for side in [1.0f32, -1.0] {
                let entries = self.entries(i, side);
                let mut t = (walk.from + 8.0).max(8.0);
                let end = (walk.to - 8.0).min(self.lengths[i] - 8.0);
                let mut signed = false;
                let mut strip_from: Option<f32> = None;
                let mut strip_to = t;
                let mut run_since_island = 0.0f32;
                let mut bay_idx = 0usize;
                // Continuous sub-runs between islands/entries/junctions for seamless railing/kerb chains.
                let mut runs: Vec<(f32, f32)> = Vec::new();
                let mut cur_run: Option<(f32, f32)> = None;

                while t < end {
                    let near_j = junctions.iter().any(|j| (j - t).abs() < 10.0);
                    let in_entry = entries.iter().any(|e| t >= e[0] - 1.8 && t <= e[1] + 1.8);
                    let near_stop = self.stops.iter().any(|&(si, _, st, _)| si == i && (st - t).abs() < 9.0);
                    if near_j || in_entry || near_stop {
                        if let Some(r) = cur_run.take() { runs.push(r); }
                        t += 2.0;
                        continue;
                    }
                    // Every ~34 m of continuous parking, build a curb-extension sidewalk island
                    // reaching out to the carriageway so pedestrians cross safely at a clear bulb.
                    let make_island = (run_since_island >= 32.0 && t + 12.0 < end)
                        || (side < 0.0 && street_islands.iter().any(|&it| (it - t).abs() < 3.5));
                    if make_island {
                        if let Some(r) = cur_run.take() { runs.push(r); }
                        let island_t = if side < 0.0 {
                            street_islands.iter().copied().find(|&it| (it - t).abs() < 3.5).unwrap_or(t)
                        } else {
                            t
                        };
                        let (ic, iout) = self.at(i, side, island_t, bay_mid);
                        let iahead = (-iout[1] * side).atan2(iout[0] * side);
                        let ibox = Footprint::new(ic, iahead.to_degrees(), [sp.depth * 0.48, 3.0]);
                        if self.area.contains(ic) && !self.site.solids.hit(&ibox, 0.15) && self.off_roads_of(&ibox, 0.3, |k| k != i) {
                            // Paving slabs spanning from road edge to the stepped sidewalk.
                            if let Some(m) = &slab_m {
                                let (sx, sz) = m.info.footprint();
                                let step_d = sx.min(sz).max(2.2);
                                let mut d = half + step_d * 0.45;
                                while d < half + sp.depth + 0.4 {
                                    let (p, _) = self.at(i, side, island_t, d);
                                    let (mut o, _) = self.pose(m, usize::from(sx > sz), p, iahead, 0.0);
                                    o.elevation = 0.02;
                                    self.out.objects.push(o);
                                    d += step_d * 0.85;
                                }
                            }
                            // Kerb borders framing both ends of the island.
                            if let Some(km) = &kerb_m {
                                for end_s in [-2.8f32, 2.8] {
                                    let (kp, kout) = self.at(i, side, island_t + end_s, bay_mid);
                                    let kdir = kout[0].atan2(kout[1]);
                                    let (kx, kz) = km.info.footprint();
                                    let (mut o, _) = self.pose(km, usize::from(kx > kz), kp, kdir, 0.0);
                                    o.scale = (sp.depth / (kx.max(kz) * 2.0).max(1.0)).clamp(0.55, 1.15);
                                    self.out.objects.push(o);
                                }
                            }
                            // Lamp + pavement tree on the island (matches simulator curb extension).
                            if let Some(lm) = &lamp_m {
                                let (lp, lout) = self.at(i, side, island_t - side * 1.4, half + sp.depth * 0.72);
                                let lface = self.front_of(lm, super::TownFront::Auto, rng);
                                let (o, lf) = self.pose(lm, lface, lp, (-lout[0]).atan2(-lout[1]), 0.0);
                                if !self.site.solids.hit(&lf, 0.2) {
                                    self.put(o, lf);
                                }
                            }
                            if sp.depth >= 3.6 && rng.gen_bool(0.55) {
                                let (tp, _) = self.at(i, side, island_t + side * 1.4, half + sp.depth * 0.65);
                                self.pavement_tree(tp, 0.6, rng);
                            }
                            self.free.push(ibox);
                            if side > 0.0 {
                                street_islands.push(island_t);
                                self.parking_crossings.push((i, island_t));
                            }
                            run_since_island = 0.0;
                            t += 7.0;
                            continue;
                        }
                    }

                    let (centre, out) = self.at(i, side, t, bay_mid);
                    let ahead = (-out[1] * side).atan2(out[0] * side);
                    let stall_rad = sp.angle_deg.to_radians();
                    let car_dir = if sp.angle_deg < 10.0 {
                        ahead + if (side > 0.0) == rng.gen_bool(0.85) { 0.0 } else { PI }
                    } else if sp.angle_deg < 60.0 {
                        ahead + side * stall_rad + if rng.gen_bool(0.7) { 0.0 } else { PI }
                    } else {
                        out[0].atan2(out[1]) + if rng.gen_bool(0.65) { PI } else { 0.0 }
                    };
                    let check = Footprint::new(centre, ahead.to_degrees(), [sp.depth * 0.42, pitch * 0.45]);
                    if !self.area.contains(centre) || self.site.solids.hit(&check, 0.2) || self.free.hit(&check, 0.1) || self.kept.iter().any(|k| k.gap(&check) < 0.8) || !self.off_roads_of(&check, 0.4, |k| k != i) {
                        if let Some(r) = cur_run.take() { runs.push(r); }
                        t += pitch;
                        continue;
                    }
                    let (bay_a, bay_b) = (t - pitch * 0.5, t + pitch * 0.5);
                    cur_run = Some(match cur_run {
                        Some((a, _)) => (a, bay_b),
                        None => (bay_a, bay_b),
                    });
                    if strip_from.is_none() {
                        strip_from = Some(bay_a);
                        // Pair a crossing right before the start of the parking strip too.
                        if side > 0.0 && t > walk.from + 10.0 {
                            self.parking_crossings.push((i, (t - 4.5).max(walk.from + 4.5)));
                        }
                    }
                    strip_to = bay_b;
                    if !signed {
                        let _ = self.roadside(path("sign_parking"), i, side, t - pitch * 0.6, walk.gap + 0.4, 0.0, 0.15, rng);
                        signed = true;
                    }
                    // Scaled white bay lines (never protruding onto the carriageway).
                    if let Some(lm) = &line_m {
                        let (lx, lz) = lm.info.footprint();
                        let line_len = (lx.max(lz) * 2.0).max(1.0);
                        if sp.angle_deg >= 10.0 || bay_idx > 0 {
                            let (lp, lout) = self.at(i, side, t - pitch * 0.5, bay_mid);
                            let lahead = (-lout[1] * side).atan2(lout[0] * side);
                            let line_dir = if sp.angle_deg < 10.0 {
                                lout[0].atan2(lout[1])
                            } else if sp.angle_deg < 60.0 {
                                lahead + side * stall_rad
                            } else {
                                lout[0].atan2(lout[1])
                            };
                            let want_len = if sp.angle_deg < 10.0 {
                                (sp.depth - 0.35).max(1.6)
                            } else if sp.angle_deg < 60.0 {
                                (sp.depth * 1.25 - 0.3).max(3.2)
                            } else {
                                (sp.depth - 0.35).max(3.4)
                            };
                            let (mut o, _) = self.pose(lm, usize::from(lx > lz), lp, line_dir, 0.0);
                            o.scale = (want_len / line_len).clamp(0.22, 0.92);
                            o.elevation = 0.028;
                            self.out.objects.push(o);
                        }
                    }
                    if rng.gen::<f32>() < fill {
                        let car = super::services::CARS.choose(rng).unwrap();
                        if self.car(car, centre, car_dir, rng.gen_range(-3.5..3.5), None) && rng.gen_bool(0.35) {
                            self.litter("wreck_decal_small1", centre, car_dir);
                        }
                    }
                    bay_idx += 1;
                    run_since_island += pitch;
                    t += pitch;
                }
                if let Some(r) = cur_run.take() { runs.push(r); }
                // Lay continuous, joined pedestrian railings (`wall_railing_2` + end caps via
                // `fence_objects` with `follow_slope`) or kerb borders along each parking run,
                // leaving clean walk-through gaps at islands, crossings and driveways.
                let border_d = half + sp.depth + if with_railings { 0.16 } else { 0.06 };
                for (ra, rb) in runs {
                    let span = rb - ra;
                    if span < 3.8 {
                        continue;
                    }
                    // Trim ends slightly so pedestrians step cleanly onto the pavement at islands/entries.
                    let (fa, fb) = (ra + 0.6, rb - 0.6);
                    if fb - fa < 2.6 {
                        continue;
                    }
                    let steps = ((fb - fa) / 3.0).ceil().max(1.0) as usize;
                    let line: Vec<Point> = (0..=steps).map(|k| self.at(i, side, fa + (fb - fa) * k as f32 / steps as f32, border_d).0).collect();
                    if with_railings {
                        let fg = crate::library::FenceGen {
                            model: path("wall_railing_2").into(),
                            start_model: if has_rail_ends && fb - fa >= 6.0 { path("wall_railing_endl").into() } else { String::new() },
                            end_model: if has_rail_ends && fb - fa >= 6.0 { path("wall_railing_endr").into() } else { String::new() },
                            ends_inside: true,
                            join_corners: false,
                            follow_slope: true,
                            seed: rng.gen(),
                            ..Default::default()
                        };
                        let mut placed_rails = Vec::new();
                        for o in crate::gen::fence_objects(self.w, self.db, &line, &fg) {
                            let mpath = self.w.objects.models[o.model as usize].path.clone();
                            let info = self.db.get(&mpath);
                            let rf = Footprint::of(&o, &info);
                            if !self.site.solids.hit(&rf, 0.05) && !self.free.hit(&rf, 0.0) {
                                placed_rails.push((o, rf));
                            }
                        }
                        for (o, rf) in placed_rails {
                            self.put(o, rf);
                        }
                    } else if kerb_m.is_some() {
                        let fg = crate::library::FenceGen {
                            model: path("sidewalk3_border").into(),
                            join_corners: false,
                            follow_slope: true,
                            seed: rng.gen(),
                            ..Default::default()
                        };
                        for o in crate::gen::fence_objects(self.w, self.db, &line, &fg) {
                            self.out.objects.push(o);
                        }
                    }
                }
                // Paint hard surface under the parking strip so bays read cleanly as paved asphalt.
                if let Some(a) = strip_from.filter(|a| strip_to - *a > 4.0) {
                    let steps = ((strip_to - a) / 6.0).ceil().max(1.0) as usize;
                    let mut poly = Vec::with_capacity((steps + 1) * 2);
                    for k in 0..=steps {
                        let s = a + (strip_to - a) * k as f32 / steps as f32;
                        poly.push(self.at(i, side, s, half - 0.1).0);
                    }
                    for k in (0..=steps).rev() {
                        let s = a + (strip_to - a) * k as f32 / steps as f32;
                        poly.push(self.at(i, side, s, half + sp.depth + 0.2).0);
                    }
                    self.plazas.push(poly);
                }
            }
        }
    }

    /// Places vanilla pedestrian crossings (`decal_crosswalk` + pair of `sign_pedcrossing`) on
    /// streets with pavements, matching ChernarusPlus (99% on sidewalk streets near junctions,
    /// bus stops, schools, shops, hospitals and offices).
    fn pedestrian_crossings(&mut self, want: &super::TownStreetSide, rng: &mut StdRng) {
        if want.crossings <= 0.01 {
            return;
        }
        let Some(cross_m) = self.model(path("decal_crosswalk")) else { return };
        let mut placed_pts: Vec<Point> = Vec::new();
        let mut candidates: Vec<(usize, f32, bool)> = Vec::new();

        // 0. Roadside parking curb-extension islands (priority: every island pairs with a crossing!).
        for &(street, t) in &self.parking_crossings {
            candidates.push((street, t, true));
        }
        // 1. Bus stops.
        for &(street, _, t, _) in &self.stops {
            candidates.push((street, t + 6.5, false));
        }
        // 2. Public buildings (schools, hospitals/clinics, shops, offices).
        for p in &self.placed {
            if matches!(p.role, TownRole::School | TownRole::Clinic | TownRole::Shop | TownRole::Office) {
                candidates.push((p.street, p.t, false));
            }
        }
        // 3. Major junctions on sidewalk streets.
        for c in &self.corners {
            for (street, _, t, way) in c.arms() {
                if self.lengths[street] > 28.0 {
                    candidates.push((street, t + way * 9.0, false));
                }
            }
        }

        for (street, t, from_parking) in candidates {
            let Some(walk) = self.walks.get(street).and_then(|w| w.as_ref()) else { continue };
            if t < walk.from + 4.0 || t > walk.to - 4.0 || t < 6.0 || t > self.lengths[street] - 6.0 {
                continue;
            }
            let (mid, dir) = along(&self.net.streets[street].points, t);
            if !self.area.contains(mid) || !self.site.dry(self.w, mid) {
                continue;
            }
            let min_apart = if from_parking { 26.0 } else { 36.0 };
            if placed_pts.iter().any(|q| (q[0] - mid[0]).hypot(q[1] - mid[1]) < min_apart) {
                continue;
            }
            if !from_parking && rng.gen::<f32>() >= want.crossings.clamp(0.0, 1.0) {
                continue;
            }
            let yaw_rad = dir[0].atan2(dir[1]);
            // Align the crosswalk's long axis across the carriageway so the zebra stripes run
            // along the traffic direction.
            let (cx, cz) = cross_m.info.footprint();
            let face = usize::from(cz > cx);
            let (mut o, _) = self.pose(&cross_m, face, mid, yaw_rad, 0.0);
            o.elevation = 0.025;
            let ground = |x: f32, z: f32| self.w.height.sample(mid[0] + x, mid[1] + z);
            let (rise_x, rise_z) = ((ground(1.5, 0.0) - ground(-1.5, 0.0)) / 3.0, (ground(0.0, 1.5) - ground(0.0, -1.5)) / 3.0);
            let (s, c) = o.yaw.to_radians().sin_cos();
            o.pitch = -(rise_x * s + rise_z * c).atan().to_degrees();
            o.roll = (rise_x * c - rise_z * s).atan().to_degrees();
            self.out.objects.push(o);
            placed_pts.push(mid);
            if want.signs {
                self.sign("sign_pedcrossing", street, (t - 2.2).max(2.0), true, rng);
                self.sign("sign_pedcrossing", street, (t + 2.2).min(self.lengths[street] - 2.0), false, rng);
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
