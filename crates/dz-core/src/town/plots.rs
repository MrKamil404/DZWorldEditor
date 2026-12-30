//! The buildings along the streets and the plots round them.
//!
//! Every street has two fronts. Buildings stand on a front by how far along the street they are
//! and how far back from the road. What stands already, on the map or in the new place, is kept
//! as footprints, and nothing is put where it would touch one.
use super::data;
use super::streets::{along, length, nearest, Net};
use super::{Area, Town, TownBuilding, TownGen, TownRole};
use crate::footprint::{Footprint, Point};
use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use rand::rngs::StdRng;
use rand::seq::SliceRandom;
use rand::Rng;
use std::collections::{HashMap, HashSet};

pub(super) use crate::footprint::Solids;

/// The land the place is built on, and what is on it already.
pub(super) struct Site {
    size: f32,
    sea: f32,
    water: super::water::Water,
    /// Buildings, walls and other things on the map that stay, and then what the place adds.
    pub solids: Solids,
    /// How many of them were on the map before.
    pub fixed: usize,
    /// Surfaces nothing is built on.
    keep: super::KeptSurfaces,
}

impl Site {
    pub fn read(w: &World, db: &ModelDb, area: &Area, g: &TownGen) -> Self {
        let mut solids = Solids::default();
        let (c, r) = (area.centre, area.radius + g.streets.link + 40.0);
        let mut known: HashMap<u32, Option<ModelInfo>> = HashMap::new();
        w.objects.for_each_in(c[0] - r, c[1] - r, c[0] + r, c[1] + r, |_, o| {
            let info = known.entry(o.model).or_insert_with(|| {
                let path = w.objects.model_path(o).to_ascii_lowercase();
                if crate::check::is_plant(&path) || path.contains("\\roads\\") || path.contains("decal") || path.contains("\\rocks") && path.contains("small") {
                    return None;
                }
                Some(db.get(&path)).filter(|i| i.known && i.max[1] > 0.4)
            });
            if let Some(info) = info {
                solids.push(Footprint::of(o, info));
            }
        });
        // Keep buildings, sheds and fences clear of existing railway tracks.
        for r in w.road_lines().into_iter().filter(|r| dayz_road_tool::rails::is_track_family(&r.family)) {
            let half = crate::road_net::rail::RailSpec::of(&r.family).ballast_bot_half as f32 + 2.5;
            for seg in r.line.windows(2) {
                let (a, b) = (seg[0], seg[1]);
                let dx = b[0] - a[0];
                let dz = b[1] - a[1];
                let len = dx.hypot(dz);
                if len < 0.2 {
                    continue;
                }
                let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
                let yaw = dx.atan2(dz);
                solids.push(Footprint::new(mid, yaw, [half, len * 0.5 + 1.0]));
            }
        }
        Self { size: w.meta.size_m(), sea: w.meta.sea_level, water: super::water::Water::read(w, db, c, r + 40.0), fixed: solids.items.len(), solids, keep: super::KeptSurfaces::of(w, g) }
    }

    /// Whether a point may be built on and has nothing on it within `room` metres.
    pub fn open(&self, w: &World, p: Point, room: f32) -> bool {
        self.dry(w, p) && !self.solids.hit(&Footprint::new(p, 0.0, [0.1, 0.1]), room)
    }

    /// The height of the water at a point, or `None` where there is land.
    pub fn water_level(&self, w: &World, p: Point) -> Option<f32> {
        self.water.level(w, p)
    }

    /// Whether no water lies under a footprint, between its corners as well.
    pub fn dry_under(&self, w: &World, f: &Footprint) -> bool {
        let [x, z] = f.half.map(|h| (h / 2.0).ceil().max(1.0) as i32);
        (-x..=x).all(|i| (-z..=z).all(|j| !self.wet(w, f.at(f.half[0] * i as f32 / x as f32, f.half[1] * j as f32 / z as f32))))
    }

    /// The same for the ground inside an outline.
    pub fn dry_inside(&self, w: &World, outline: &[Point]) -> bool {
        let b = outline.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let steps = [b[2] - b[0], b[3] - b[1]].map(|l| (l / 4.0).ceil().max(1.0) as usize);
        (0..=steps[0]).all(|i| (0..=steps[1]).all(|j| {
            let p = [b[0] + (b[2] - b[0]) * i as f32 / steps[0] as f32, b[1] + (b[3] - b[1]) * j as f32 / steps[1] as f32];
            !self.wet(w, p) || !crate::shapes::point_in_polygon(outline, p[0], p[1])
        }))
    }

    /// Whether there is water at a point, or right beside it.
    fn wet(&self, w: &World, p: Point) -> bool {
        self.water.near(p) || w.height.sample(p[0], p[1]) <= self.sea + 0.8
    }

    /// Whether a point is dry land inside the map, on a surface that may be built on.
    pub fn dry(&self, w: &World, p: Point) -> bool {
        let edge = 12.0;
        p[0] > edge && p[1] > edge && p[0] < self.size - edge && p[1] < self.size - edge && !self.wet(w, p) && !self.keep.has(w, p)
    }
}

/// A model with what is needed to place it.
#[derive(Clone)]
pub(super) struct Model {
    pub index: u32,
    pub info: ModelInfo,
    /// Shares of its sides that face the road: north, east, south, west.
    pub fronts: [f32; 4],
}

impl Model {
    /// Half its width seen from its front, and half its depth.
    pub fn half(&self, side: usize) -> (f32, f32) {
        let (x, z) = self.info.footprint();
        if side % 2 == 0 { (x, z) } else { (z, x) }
    }
    /// The square metres it stands on.
    pub fn area(&self) -> f32 {
        let (x, z) = self.info.footprint();
        4.0 * x * z
    }
}

/// A building on a street.
#[derive(Clone)]
pub(super) struct Placed {
    pub role: TownRole,
    pub street: usize,
    /// 1 on the right of the street, -1 on its left.
    pub side: f32,
    /// How far along the street its middle is, and half its width.
    pub t: f32,
    pub half: f32,
    /// Metres from the middle of the road to its front and to its back.
    pub front: f32,
    pub back: f32,
    pub foot: Footprint,
}

/// Metres from the fronts of the game's city houses to the line their joints are given from.
pub(super) const BACK: f32 = 4.8;

/// A house of a row before it is built.
pub(super) struct Joined {
    pub building: usize,
    pub object: Obj,
    pub foot: Footprint,
    pub width: f32,
    /// The middle of its front.
    pub middle: Point,
}

/// Where the stretch `a` to `b` crosses `c` to `d`: how much of it lies before that, and the point.
pub(super) fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<(f32, Point)> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [d[0] - c[0], d[1] - c[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-6 {
        return None;
    }
    let e = [c[0] - a[0], c[1] - a[1]];
    let (t, u) = ((e[0] * s[1] - e[1] * s[0]) / den, (e[0] * r[1] - e[1] * r[0]) / den);
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then(|| (t, [a[0] + r[0] * t, a[1] + r[1] * t]))
}

/// A plot with its building.
pub(super) struct Plot {
    pub placed: usize,
    /// The building, or the whole stretch of a row of houses that share the yard.
    pub house: Placed,
    /// Along the street from `t0` to `t1`, and from `d0` to `d1` metres from the middle of the
    /// road.
    pub t: [f32; 2],
    pub d: [f32; 2],
    /// From the near corner of the start along the street, then back along its far side.
    pub outline: Vec<Point>,
    /// How many points of the outline lie along the street.
    pub near: usize,
}

pub(super) struct Builder<'a> {
    pub w: &'a mut World,
    pub db: &'a ModelDb,
    pub area: &'a Area,
    pub g: &'a TownGen,
    pub site: Site,
    pub net: Net,
    pub lengths: Vec<f32>,
    pub out: Town,
    pub placed: Vec<Placed>,
    pub plots: Vec<Plot>,
    /// Ground kept free of anything: the way to doors, gates, the square.
    pub free: Solids,
    pub square: Option<Footprint>,
    /// The town hall on the square, by its number in `placed`.
    pub hall: Option<usize>,
    /// Whether a town hall stands anywhere: a place has only one.
    pub has_hall: bool,
    /// Ground no plot may take: the square, bus stops and pumps.
    pub kept: Vec<Footprint>,
    /// The lawns of housing estates, and the drives to their garages with their street.
    pub greens: Vec<Footprint>,
    pub drives: Vec<(usize, Footprint)>,
    /// The paved ground before public buildings.
    pub plazas: Vec<Vec<Point>>,
    /// The ground behind public buildings, with the building in `placed`: no house stands there.
    pub grounds: Vec<(usize, Footprint)>,
    /// The pavements of each street.
    pub walks: Vec<Option<super::pavements::Walk>>,
    /// Placed bus stops as `(street, side, t, half_span)` so street furniture and zebra crossings
    /// can pair with them after buildings are placed.
    pub stops: Vec<(usize, f32, f32, f32)>,
    /// Curb-extension pedestrian island locations `(street, t)` created along roadside parking
    /// strips so zebra crossings pair directly with them.
    pub parking_crossings: Vec<(usize, f32)>,
    /// The power poles that stand so far.
    pub poles: Vec<super::street_side::Pole>,
    pub lots: Vec<super::services::Lot>,
    /// Terraced houses whose yard is a courtyard for all, by their number in `placed`.
    pub courts: HashSet<usize>,
    /// Where the bins of these courtyards stand.
    pub pens: Vec<Point>,
    /// The yards behind rows of houses, by the number of their first house in `placed`, the small
    /// gardens in them, and the ground of the lanes to both with their street.
    pub backs: HashMap<usize, super::backyards::Back>,
    pub gardens: Vec<super::backyards::Garden>,
    pub tracks: Vec<(usize, Vec<Point>)>,
    /// The plots behind those by the street.
    pub rears: Vec<super::second_row::Rear>,
    /// The yards of farms and factories, with the last of their buildings.
    yards_at: Vec<(usize, Footprint)>,
    /// Plots no one built on that grow over: street, side, from where to where along it, depth.
    pub empties: Vec<(usize, f32, [f32; 2], f32)>,
    /// The pieces of the pavements as they were laid.
    pub paved: Solids,
    /// Metres each side of a street wants between its row and one back to back with it.
    pub room_behind: Vec<[f32; 2]>,
    models: HashMap<String, Option<Model>>,
    /// Buildings by role, part of the place and kind of road.
    pub lists: HashMap<(TownRole, usize, usize), Vec<(usize, f32)>>,
    /// The same for the kinds of the user, by their number.
    groups: HashMap<(u32, usize, usize), Vec<(usize, f32)>>,
    /// From where to where along the street the plots reach that were given a width, by the
    /// number of their building in `placed`.
    pub lands: HashMap<usize, [f32; 2]>,
    /// The corners of blocks, for corner houses.
    pub corners: Vec<super::corners::BlockCorner>,
    /// Where terraced houses go, block by block.
    pub parts: Vec<super::blocks::Part>,
    /// The walls of corner houses that rows are joined to.
    pub walls: Vec<super::rows::Wall>,
    /// The last homes placed, so neighbours differ.
    recent: Vec<usize>,
    /// Prefabs that stand in the place, by their number in `placed`.
    pub sets: HashMap<usize, super::prefabs::Set>,
    /// What prefabs were read as, by their number among the buildings.
    pub layouts: HashMap<usize, Option<std::rc::Rc<super::prefabs::Layout>>>,
}

/// Metres between a building that stands on its own and a terraced house.
const BESIDE: f32 = 3.5;

/// What a building may not be nearer to than so many metres.
pub(super) struct Room {
    pub others: f32,
    pub road: f32,
    /// Ground behind the building that belongs to it.
    pub behind: f32,
}

/// Shares of the sides of a model that face the road: north, east, south, west.
pub(super) fn fronts(db: &ModelDb, path: &str, key: &str, info: &ModelInfo) -> [f32; 4] {
    data::fronts(path).map(|f| f.map(|v| v as f32)).unwrap_or_else(|| guess_front(db, key, info))
}

/// The front of a model that is not the game's: the side its outer doors are on, or else a
/// long side.
fn guess_front(db: &ModelDb, key: &str, info: &ModelInfo) -> [f32; 4] {
    let doors = crate::snow::DoorParts::default().of(db, key);
    let mut score = [0.0f32; 4];
    if !doors.is_empty() {
        for t in crate::snow::model_surfaces(db, key, &doors).map(|s| s.moving).unwrap_or_default() {
            let [x, z] = [0, 2].map(|k| (t[0][k] + t[1][k] + t[2][k]) / 3.0);
            let near = [info.max[2] - z, info.max[0] - x, z - info.min[2], x - info.min[0]];
            let (side, d) = near.iter().enumerate().min_by(|a, b| a.1.total_cmp(b.1)).unwrap();
            if *d < 2.5 {
                score[side] += 1.0;
            }
        }
    }
    let best = score.iter().copied().fold(0.0, f32::max);
    if best > 0.0 {
        return score.map(|s| if s == best { 1.0 } else { 0.0 });
    }
    let (x, z) = info.footprint();
    if x >= z { [0.0, 0.0, 1.0, 0.0] } else { [0.0, 1.0, 0.0, 0.0] }
}

impl<'a> Builder<'a> {
    pub fn new(w: &'a mut World, db: &'a ModelDb, area: &'a Area, g: &'a TownGen, site: Site, net: Net) -> Self {
        let lengths = net.streets.iter().map(|s| length(&s.points)).collect();
        let mut lists: HashMap<(TownRole, usize, usize), Vec<(usize, f32)>> = HashMap::new();
        let mut groups: HashMap<(u32, usize, usize), Vec<(usize, f32)>> = HashMap::new();
        for (i, b) in g.buildings.iter().enumerate().filter(|(_, b)| b.weight > 0.0 && !b.model.trim().is_empty()) {
            for zone in (0..3).filter(|z| b.zones[*z]) {
                for road in (0..3).filter(|r| b.roads[*r]) {
                    match b.group {
                        Some(id) => groups.entry((id, zone, road)).or_default(),
                        None => lists.entry((b.role, zone, road)).or_default(),
                    }.push((i, b.weight));
                }
            }
        }
        Self { w, db, area, g, site, net, lengths, out: Town::default(), placed: Vec::new(), plots: Vec::new(), free: Solids::default(), square: None, hall: None, has_hall: false, courts: HashSet::new(), pens: Vec::new(), backs: HashMap::new(), gardens: Vec::new(), tracks: Vec::new(), rears: Vec::new(), yards_at: Vec::new(), empties: Vec::new(), paved: Solids::default(), room_behind: Vec::new(), kept: Vec::new(), greens: Vec::new(), drives: Vec::new(), plazas: Vec::new(), grounds: Vec::new(), walks: Vec::new(), stops: Vec::new(), parking_crossings: Vec::new(), poles: Vec::new(), lots: Vec::new(), models: HashMap::new(), lists, groups, lands: HashMap::new(), corners: Vec::new(), parts: Vec::new(), walls: Vec::new(), recent: Vec::new(), sets: HashMap::new(), layouts: HashMap::new() }
    }

    /// A model by its path, or `None` when it is not on the work drive.
    pub fn model(&mut self, path: &str) -> Option<Model> {
        if let Some(m) = self.models.get(path) {
            return m.clone();
        }
        let key = ObjectStore::normalize_path(path);
        let info = crate::model_info::shown_box(self.db, &key);
        let m = info.known.then(|| {
            let fronts = fronts(self.db, path, &key, &info);
            Model { index: self.w.objects.intern(&key), info, fronts }
        });
        self.models.insert(path.to_string(), m.clone());
        m
    }

    /// The side of a building that is turned to the road.
    pub fn front_of(&self, m: &Model, chosen: super::TownFront, rng: &mut StdRng) -> usize {
        chosen.side().unwrap_or_else(|| {
            let total: f32 = m.fronts.iter().sum();
            let mut at = rng.gen::<f32>() * total;
            m.fronts.iter().position(|f| { at -= f; *f > 0.0 && at <= 0.0 }).or_else(|| (0..4).max_by(|a, b| m.fronts[*a].total_cmp(&m.fronts[*b]))).unwrap_or(2)
        })
    }

    pub fn zone_at(&self, p: Point) -> usize {
        self.g.zone(self.area.out(p))
    }

    /// A point `t` metres along a street and `d` metres to its side, and the direction away from
    /// the road there.
    pub fn at(&self, street: usize, side: f32, t: f32, d: f32) -> (Point, Point) {
        let (p, dir) = along(&self.net.streets[street].points, t);
        let out = [dir[1] * side, -dir[0] * side];
        ([p[0] + out[0] * d, p[1] + out[1] * d], out)
    }

    /// Whether a footprint keeps away from every street by `room` metres from its edge.
    pub fn off_roads(&self, f: &Footprint, room: f32) -> bool {
        self.off_roads_of(f, room, |_| true)
    }

    /// The same for some of the streets.
    pub fn off_roads_of(&self, f: &Footprint, room: f32, which: impl Fn(usize) -> bool) -> bool {
        let r = f.reach();
        self.net.streets.iter().enumerate().filter(|(i, _)| which(*i)).all(|(_, s)| {
            let near = s.half + room;
            s.points.windows(2).all(|l| {
                let (d, _) = crate::footprint::to_segment(f.centre, l[0], l[1]);
                d > near + r || f.distance_to(l[0], l[1]) >= near
            })
        })
    }

    /// The object of a model whose `side` faces `towards` (radians from north) with the middle of
    /// its box at `centre`.
    pub fn pose(&self, m: &Model, side: usize, centre: Point, towards: f32, turn: f32) -> (Obj, Footprint) {
        let yaw = (towards.to_degrees() - side as f32 * 90.0 + turn).rem_euclid(360.0);
        let i = &m.info;
        let (cx, cz) = ((i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5);
        let (s, c) = yaw.to_radians().sin_cos();
        let o = Obj { x: centre[0] - (cx * c + cz * s), z: centre[1] - (cz * c - cx * s), elevation: 0.0, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
        let f = Footprint::of(&o, i);
        (o, f)
    }

    /// The difference between the highest and the lowest ground under a footprint.
    pub fn unevenness(&self, f: &Footprint) -> f32 {
        let h = f.corners().into_iter().chain([f.centre]).map(|p| self.w.height.sample(p[0], p[1]));
        let (lo, hi) = h.fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
        hi - lo
    }

    /// The path of a small model as the region has it.
    pub fn local(&self, name: &str) -> &'static str {
        data::path(data::like_on(self.g.region, name))
    }

    pub fn fits(&self, f: &Footprint, room: &Room) -> bool {
        self.fits_by(f, room, |_| true)
    }

    /// The same with only some of the streets in the way.
    pub fn fits_by(&self, f: &Footprint, room: &Room, which: impl Fn(usize) -> bool + Copy) -> bool {
        let slope = self.g.ground.max_slope.clamp(1.0, 60.0).to_radians().tan() * f.reach() * 2.0;
        f.corners().iter().all(|p| self.area.contains(*p) && self.site.dry(self.w, *p))
            && !self.site.solids.hit(f, room.others)
            && !self.free.hit(f, 0.0)
            && !self.grounds.iter().any(|(_, g)| g.gap(f) < 0.0)
            && self.off_roads_of(f, room.road, which)
            && self.off_walks_of(f, 0.05, which)
            && self.site.dry_under(self.w, f)
            && self.unevenness(f) <= slope
    }

    /// Puts an object on the map: into the result and among what is in the way.
    pub fn put(&mut self, o: Obj, f: Footprint) -> usize {
        self.site.solids.push(f);
        self.out.objects.push(o);
        self.out.objects.len() - 1
    }

    /// Puts a building with the parts that belong to it and levels the ground under it.
    pub fn put_building(&mut self, o: Obj, f: Footprint, model: &str, rng: &mut StdRng) -> usize {
        let index = self.put_on_level(o, f, model, rng.gen()).0;
        if self.g.ground.flatten && self.unevenness(&f) > 0.25 {
            self.out.pads.push((index, f.half));
        }
        index
    }

    /// The same on ground that is level already. `roll` (0..1) chooses the parts. Gives the
    /// place of the building and what its part stands on.
    pub fn put_on_level(&mut self, o: Obj, f: Footprint, model: &str, mut roll: f32) -> (usize, Option<Footprint>) {
        let index = self.put(o, f);
        let stem = data::stem(model);
        if data::is_town_hall(model) {
            self.hall_stands();
        }
        for (name, part, [x, z], share) in data::ATTACHED {
            if !stem.starts_with(name) {
                continue;
            }
            roll -= share;
            if roll > 0.0 {
                continue;
            }
            if let Some(m) = self.model(data::path(part)) {
                let (s, c) = o.yaw.to_radians().sin_cos();
                // Both places count from the middles of the models, as in a map file.
                let whole = self.model(model).map_or([0.0; 3], |b| b.info.center);
                let (x, z) = (x + whole[0] - m.info.center[0], z + whole[2] - m.info.center[2]);
                let p = Obj { x: o.x + x * c + z * s, z: o.z - x * s + z * c, model: m.index, ..o };
                let f = Footprint::of(&p, &m.info);
                self.put(p, f);
                return (index, Some(f));
            }
            break;
        }
        (index, None)
    }

    /// The kind of a street for the choice of buildings: 0 a main street, 1 a side street, 2 a
    /// lane or any road without a hard surface.
    pub fn road_kind(&self, street: usize) -> usize {
        let s = &self.net.streets[street];
        // The smaller streets of a grid are far from the main one but no lanes.
        if !data::paved(&s.family) || s.level > 1 && s.family.eq_ignore_ascii_case(self.g.streets.lane_road.trim()) { 2 } else { s.level.min(1) as usize }
    }

    /// Once a town hall stands, none of the offices still to come is another one.
    pub fn hall_stands(&mut self) {
        self.has_hall = true;
        for list in self.lists.values_mut() {
            list.retain(|(b, _)| !data::is_town_hall(&self.g.buildings[*b].model));
        }
    }

    fn pick(&mut self, role: TownRole, zone: usize, street: usize, rng: &mut StdRng) -> Option<usize> {
        self.pick_for(role, zone, self.road_kind(street), rng)
    }

    /// A building of a kind of the user, or else of one of the kinds there are.
    pub fn pick_of(&mut self, role: TownRole, group: Option<u32>, zone: usize, street: usize, rng: &mut StdRng) -> Option<usize> {
        let Some(id) = group else { return self.pick(role, zone, street, rng) };
        let list = self.groups.get(&(id, zone, self.road_kind(street)))?;
        list.choose_weighted(rng, |(_, w)| *w).ok().map(|b| b.0)
    }

    /// A building of a kind for a part of the place and a kind of road.
    pub fn pick_for(&mut self, role: TownRole, zone: usize, road: usize, rng: &mut StdRng) -> Option<usize> {
        let list = self.lists.get(&(role, zone, road))?;
        let fresh: Vec<&(usize, f32)> = list.iter().filter(|(i, _)| !self.recent.contains(i)).collect();
        let pool = if fresh.is_empty() { list.iter().collect() } else { fresh };
        let i = pool.choose_weighted(rng, |(_, w)| *w).ok()?.0;
        let keep = (list.len() / 2).min(3);
        self.recent.push(i);
        while self.recent.len() > keep {
            self.recent.remove(0);
        }
        Some(i)
    }

    /// Tries to stand building `b` on a front with its near end `t` metres along the street.
    /// Gives how far along its far end is.
    #[allow(clippy::too_many_arguments)]
    fn stand(&mut self, b: usize, street: usize, side: f32, t: f32, setback: f32, lean: f32, room: Room, centred: bool, rng: &mut StdRng) -> Option<f32> {
        let TownBuilding { model, role, front, .. } = self.g.buildings[b].clone();
        let m = self.model(&model)?;
        let face = self.front_of(&m, front, rng);
        let turn = lean + if self.g.turn > 0.0 { let r = |rng: &mut StdRng| rng.gen_range(-1.0f32..1.0); (r(rng) + r(rng) + r(rng)) / 1.5 * self.g.turn } else { 0.0 };
        // The room a house takes that stands askew.
        let (wide, deep) = { let ((w, d), (s, c)) = (m.half(face), turn.to_radians().abs().sin_cos()); (w * c + d * s, d * c + w * s) };
        let mid = if centred { t } else { t + wide };
        if mid - wide < 0.0 || mid + wide > self.lengths[street] {
            return None;
        }
        let near = self.edge(street, mid) + setback;
        let (centre, out) = self.at(street, side, mid, near + deep);
        let (o, f) = self.pose(&m, face, centre, (-out[0]).atan2(-out[1]), turn);
        if !self.fits(&f, &room) || (!matches!(role, TownRole::Terrace | TownRole::TerraceCorner | TownRole::Kiosk) && !self.off_walks(&f, 0.75)) {
            return None;
        }
        // Beside the bare wall of a terraced house there is a way through, no slit.
        if self.placed.iter().any(|p| matches!(p.role, TownRole::Terrace | TownRole::TerraceCorner) && p.foot.gap(&f) < BESIDE) {
            return None;
        }
        if room.behind > 0.5 {
            let (centre, away) = self.at(street, side, mid, near + deep * 2.0 + room.behind * 0.5);
            let ground = Footprint::new(centre, away[0].atan2(away[1]).to_degrees(), [wide, room.behind * 0.5 - 0.1]);
            if !self.fits(&ground, &Room { others: 0.6, road: 0.3, behind: 0.0 }) {
                return None;
            }
            self.grounds.push((self.placed.len(), ground));
        }
        if !matches!(role, TownRole::Home | TownRole::Terrace | TownRole::Flats | TownRole::Kiosk | TownRole::Garage) && setback > 1.0 {
            // No kiosk and no bus stop before its door.
            let (centre, away) = self.at(street, side, mid, near - setback * 0.5);
            self.grounds.push((self.placed.len(), Footprint::new(centre, away[0].atan2(away[1]).to_degrees(), [wide + 0.5, setback * 0.5])));
        }
        self.put_building(o, f, &model, rng);
        self.placed.push(Placed { role, street, side, t: mid, half: wide, front: near, back: near + deep * 2.0, foot: f });
        Some(mid + wide)
    }

    pub fn place_buildings(&mut self, rng: &mut StdRng) {
        self.plan_pavements();
        self.corners = self.block_corners();
        self.plan_blocks(rng);
        self.mark_corners();
        self.open_square(rng);
        self.place_petrol(rng);
        self.place_estates(rng);
        self.place_industrial(rng);
        self.place_yards(TownRole::Works, rng);
        self.place_parks(rng);
        self.place_cemeteries(rng);
        self.place_services(rng);
        self.place_stops(rng);
        self.place_yards(TownRole::Farm, rng);
        self.draw_room_behind(rng);
        for zone in 0..3 {
            self.place_corners(zone, rng);
        }
        self.place_terraces(rng);
        self.lay_back_yards(rng);
        self.out.corners = self.count_corners();
        self.place_homes(rng);
        self.place_second_row(rng);
        self.out.homes = self.placed.iter().filter(|p| matches!(p.role, TownRole::Home | TownRole::Terrace | TownRole::TerraceCorner | TownRole::Flats)).count();
        self.out.others = self.placed.len() - self.out.homes;
    }

    /// Shops, a church and other buildings there are only a few of, each where it suits best.
    fn place_services(&mut self, rng: &mut StdRng) {
        // The biggest first, while there is the most room.
        // A city has a hospital: without this its clinics could all come out as health centres.
        let hospital = self.g.size == super::TownSize::City && self.g.services.count(TownRole::Clinic) > 0 && self.place_hospital(rng);
        const ORDER: [TownRole; 11] = [TownRole::School, TownRole::FireStation, TownRole::Church, TownRole::Office, TownRole::Police, TownRole::Clinic, TownRole::Shop, TownRole::Pub, TownRole::Kiosk, TownRole::Garage, TownRole::Other];
        for role in ORDER {
            for g in self.g.groups.iter().filter(|g| g.like == role) {
                for _ in 0..g.count {
                    self.place_service(role, Some(g.id), rng);
                }
            }
            // The one on the square is there already.
            let there = u32::from(role == TownRole::Office && self.hall.is_some() || role == TownRole::Clinic && hospital);
            for _ in there..self.g.services.count(role) {
                self.place_service(role, None, rng);
            }
        }
    }

    /// Stands one of the hospitals among the clinics of the list. False where there is none or
    /// it fits nowhere.
    fn place_hospital(&mut self, rng: &mut StdRng) -> bool {
        let big: Vec<usize> = (0..self.g.buildings.len()).filter(|b| {
            let b = &self.g.buildings[*b];
            b.role == TownRole::Clinic && b.weight > 0.0 && b.group.is_none()
        }).collect();
        let big: Vec<usize> = big.into_iter().filter(|b| self.model(&self.g.buildings[*b].model.clone()).is_some_and(|m| m.area() > super::surroundings::HOSPITAL)).collect();
        if big.is_empty() {
            return false;
        }
        // Only they are there to be chosen for this one.
        let all = self.lists.clone();
        for (_, list) in self.lists.iter_mut().filter(|(k, _)| k.0 == TownRole::Clinic) {
            list.retain(|(b, _)| big.contains(b));
        }
        let before = self.placed.len();
        self.place_service(TownRole::Clinic, None, rng);
        self.lists = all;
        self.placed[before..].iter().any(|p| p.role == TownRole::Clinic)
    }

    fn place_service(&mut self, role: TownRole, group: Option<u32>, rng: &mut StdRng) {
        // How far out it likes to be, and how far back from the road it stands.
        let (out, back) = match role {
            TownRole::Church => (0.15, [6.0, 14.0]),
            TownRole::School => (0.45, [9.0, 17.0]),
            TownRole::FireStation => (0.5, [10.5, 14.0]),
            TownRole::Garage => (0.7, [5.0, 9.0]),
            TownRole::Kiosk => (0.2, [2.0, 4.0]),
            TownRole::Office => (0.15, [8.0, 13.0]),
            TownRole::Clinic | TownRole::Police => (0.2, [5.0, 9.0]),
            TownRole::Other => (0.35, [2.5, 6.0]),
            _ => (0.2, [2.5, 6.0]),
        };
        if let Some(b) = self.roll_prefab(role, group, None, rng) {
            if self.place_prefab(b, out, rng) {
                return;
            }
        }
        let same: Vec<Point> = self.placed.iter().filter(|p| p.role == role).map(|p| p.foot.centre).collect();
        let mut spots: Vec<(f32, usize, f32, f32)> = Vec::new();
        for (i, s) in self.net.streets.iter().enumerate() {
            let mut t = 6.0;
            while t < self.lengths[i] {
                for side in [1.0f32, -1.0] {
                    let (p, _) = self.at(i, side, t, s.half + 10.0);
                    if self.area.contains(p) {
                        // Shops and offices stand on dirt roads only where there is nothing else.
                        let main = match role { TownRole::Garage => if s.level == 0 { 0.4 } else { 0.0 }, _ => self.road_kind(i) as f32 * 0.22 };
                        let near = same.iter().map(|q| (q[0] - p[0]).hypot(q[1] - p[1])).fold(f32::MAX, f32::min);
                        let crowd = if role == TownRole::Garage { 0.0 } else { (1.0 - near / (self.area.radius * 0.7)).max(0.0) * 0.6 };
                        // Churches and kiosks like the square.
                        let square = self.square.filter(|_| matches!(role, TownRole::Church | TownRole::Kiosk | TownRole::Office | TownRole::Shop)).map_or(0.0, |q| ((q.centre[0] - p[0]).hypot(q.centre[1] - p[1]) / self.area.radius).min(0.5));
                        // Corners are for the city houses with two fronts.
                        let corner = self.on_corner(i, side, t) * 0.3 + if self.part_at(i, side, t).is_some() { 0.1 } else { 0.0 };
                        spots.push(((self.area.out(p) - out).abs() + main + crowd + square + corner + rng.gen_range(0.0..0.15), i, side, t));
                    }
                }
                t += 7.0;
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        spots.truncate(400);
        // Large civic compounds (hospitals and schools) need a full open campus plot so their
        // rear yard (medical camp / ambulance garages / football pitch & playground) always fits
        // instead of being squeezed into a tight street block.
        if matches!(role, TownRole::School | TownRole::Clinic) {
            if let Some(b) = (0..3).find_map(|z| self.pick_of(role, group, z, 0, rng)) {
                let model_path = self.g.buildings[b].model.clone();
                let front_pref = self.g.buildings[b].front;
                if let Some(m) = self.model(&model_path) {
                    let is_big = role == TownRole::School || m.area() > super::surroundings::HOSPITAL;
                    if is_big {
                        let face = self.front_of(&m, front_pref, rng);
                        let (bw, bd) = m.half(face);
                        let behind_want = super::surroundings::ground_behind(role, m.area());
                        let front_pad = if role == TownRole::School { 8.0 } else { 7.5 };
                        let base_wide = (bw * 2.0 + 18.0).max(54.0);
                        let base_deep = (bd * 2.0 + behind_want + front_pad + 4.0).max(60.0);
                        for shrink in [1.0f32, 0.85, 0.72] {
                            let (wide, deep) = (base_wide * shrink, base_deep * shrink);
                            let spots = self.grounds(wide, deep, out.max(0.35), 9.0, |k| (self.road_kind(k) < 2).then_some(0.0), rng);
                            if let Some(&(_, street, side, t, foot)) = spots.first() {
                                let g = super::estates::Ground { foot, mirror: 1.0 };
                                let b_pos = g.at(wide * 0.5, front_pad + bd);
                                let (o, bf) = self.pose(&m, face, b_pos, g.towards(0.0, -1.0), 0.0);
                                if self.off_walks(&bf, 0.8) && self.off_roads(&bf, 1.5) {
                                    self.put_building(o, bf, &model_path, rng);
                                    let own = self.placed.len();
                                    let near = self.edge(street, t);
                                    self.placed.push(Placed { role, street, side, t, half: bw, front: near + front_pad, back: near + front_pad + bd * 2.0, foot: bf });
                                    self.lands.insert(own, [(t - wide * 0.5).max(0.0), (t + wide * 0.5).min(self.lengths[street])]);
                                    self.grounds.push((own, foot));
                                    self.car_park(own, rng);
                                    return;
                                }
                            }
                        }
                    }
                }
            }
        }
        // Most big shops stand behind their car park.
        if role == TownRole::Shop && rng.gen::<f32>() < self.g.car_parks.in_front && rng.gen::<f32>() < self.g.car_parks.share {
            for &(_, street, side, t) in spots.iter().take(160) {
                let zone = self.zone_at(self.at(street, side, t, self.net.streets[street].half + 10.0).0);
                let Some(b) = self.pick_of(role, group, zone, street, rng) else { continue };
                if self.shop_behind_cars(b, street, side, t, rng) {
                    return;
                }
            }
        }
        // With its ground behind it, or else without where the place is too tight for that.
        let none = matches!(role, TownRole::Kiosk | TownRole::Garage);
        let shares: &[f32] = if matches!(role, TownRole::School) { &[1.0, 0.65] } else { &[1.0, 0.5, 0.0] };
        for &share in shares {
            for &(_, street, side, t) in &spots {
                let zone = self.zone_at(self.at(street, side, t, self.net.streets[street].half + 10.0).0);
                let Some(b) = self.pick_of(role, group, zone, street, rng).or_else(|| self.pick_of(role, group, 1, street, rng)).or_else(|| self.pick_of(role, group, 0, street, rng)) else { continue };
                let Some(m) = self.model(&self.g.buildings[b].model.clone()) else { continue };
                let behind = if none { 0.0 } else { super::surroundings::ground_behind(role, m.area()) * share };
                // Ambulances have to get behind a hospital, and pupils behind their school.
                let way = if share > 0.0 && (role == TownRole::Clinic && m.area() > 600.0 || role == TownRole::School) {
                    let (x, z) = m.info.footprint();
                    let Some(w) = self.way_beside(street, side, t, x.max(z), back[1] + x.min(z) * 2.0 + behind, rng) else { continue };
                    Some(w)
                } else { None };
                let room = Room { others: if role == TownRole::Kiosk { 1.5 } else { 6.5 }, road: 0.8, behind };
                if self.stand(b, street, side, t, rng.gen_range(back[0]..back[1]), 0.0, room, true, rng).is_some() {
                    let own = self.placed.len() - 1;
                    if let Some(w) = way {
                        self.keep_way(own, w);
                    }
                    self.car_park(own, rng);
                    self.widen(own, rng);
                    return;
                }
            }
            if none {
                return;
            }
        }
    }

    /// Keeps the ground beside a building for its plot, as wide as the settings ask for.
    fn widen(&mut self, k: usize, rng: &mut StdRng) {
        let p = &self.placed[k];
        let (street, side) = (p.street, p.side);
        let Some(wide) = self.g.plots.size(p.role).wide(rng.gen()) else { return };
        for share in [1.0f32, 0.7, 0.4] {
            let half = p.half + (wide * 0.5 - p.half).max(0.0) * share;
            let lots = || self.lots.iter().filter(|l| l.street == street && l.side == side && l.before.is_none_or(|b| b.0 != k));
            let a = lots().filter(|l| l.t[0] < p.t).fold((p.t - half).max(0.0), |a, l| a.max(l.t[1] + 0.3)).min(p.t - p.half);
            let b = lots().filter(|l| l.t[0] > p.t).fold((p.t + half).min(self.lengths[street]), |b, l| b.min(l.t[0] - 0.3)).max(p.t + p.half);
            let (centre, away) = self.at(street, side, (a + b) * 0.5, (p.front + p.back) * 0.5);
            let ground = Footprint::new(centre, away[0].atan2(away[1]).to_degrees(), [(b - a) * 0.5, (p.back - p.front) * 0.5]);
            if self.placed.iter().enumerate().any(|(n, q)| n != k && q.foot.gap(&ground) < 0.5) || self.grounds.iter().any(|(n, g)| *n != k && g.gap(&ground) < 0.0) || self.kept.iter().any(|g| g.gap(&ground) < 0.0) {
                continue;
            }
            self.grounds.push((k, ground));
            self.lands.insert(k, [a, b]);
            return;
        }
    }

    /// Farms on the edge: buildings round a yard that opens to the street.
    /// Farms and factories: buildings round a yard, near the edge of the place.
    fn place_yards(&mut self, role: TownRole, rng: &mut StdRng) {
        for _ in 0..self.g.services.count(role) {
            if let Some(b) = self.roll_prefab(role, None, None, rng) {
                if self.place_prefab(b, 1.0, rng) {
                    continue;
                }
            }
            let mut spots: Vec<(f32, usize, f32, f32)> = Vec::new();
            for (i, s) in self.net.streets.iter().enumerate() {
                let mut t = 35.0;
                while t < self.lengths[i] - 25.0 {
                    for side in [1.0f32, -1.0] {
                        let (p, _) = self.at(i, side, t, s.half + 30.0);
                        if self.area.contains(p) {
                            // Factories stand a little nearer than farms.
                            let out = if role == TownRole::Works { 0.8 } else { 1.0 };
                            spots.push(((out - self.area.out(p)).abs() + rng.gen_range(0.0..0.25), i, side, t));
                        }
                    }
                    t += 12.0;
                }
            }
            spots.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, street, side, t) in spots.into_iter().take(150) {
                if self.yard_of(role, street, side, t, rng) {
                    break;
                }
            }
        }
    }

    fn yard_of(&mut self, role: TownRole, street: usize, side: f32, t: f32, rng: &mut StdRng) -> bool {
        let half = self.edge(street, t);
        let works = role == TownRole::Works;
        let (wide, deep) = if works { (rng.gen_range(29.0..38.0f32), rng.gen_range(33.0..44.0f32)) } else { (rng.gen_range(26.0..32.0f32), rng.gen_range(24.0..32.0f32)) };
        let (centre, out) = self.at(street, side, t, half + 4.0 + deep);
        let away = out[0].atan2(out[1]);
        let yard = Footprint::new(centre, away.to_degrees(), [wide, deep]);
        if !self.fits(&yard, &Room { others: 3.0, road: 2.0, behind: 0.0 }) {
            return false;
        }
        let mut stood: Vec<(String, Obj, Footprint)> = Vec::new();
        // The great barn across the back, sheds along the sides, all opening to the yard.
        let spots = [([0.0, 1.0], 0.0f32), ([-1.0, 0.1], 90.0), ([1.0, 0.0], -90.0)];
        for (k, ([x, z], facing)) in spots.into_iter().enumerate() {
            for _ in 0..6 {
                let Some(b) = self.pick(role, 2, street, rng).or_else(|| self.pick(role, 1, street, rng)) else { return false };
                let TownBuilding { model, front, .. } = self.g.buildings[b].clone();
                let Some(m) = self.model(&model) else { continue };
                let face = self.front_of(&m, front, rng);
                let (w2, d2) = m.half(face);
                // Along a side of the yard the building's width runs front to back.
                let (hx, hz) = if k == 0 { (w2, d2) } else { (d2, w2) };
                if hx > wide || hz > deep * if k == 0 { 0.5 } else { 0.8 } || k > 0 && d2 > wide * 0.5 {
                    continue;
                }
                let at = yard.at(x * (wide - hx), (z * (deep - hz)).clamp(-(deep - hz), deep - hz));
                let towards = away + std::f32::consts::PI + facing.to_radians() * -1.0;
                let (o, f) = self.pose(&m, face, at, towards, rng.gen_range(-2.0..2.0) * self.g.turn.min(1.0));
                if !self.fits(&f, &Room { others: 2.0, road: 1.0, behind: 0.0 }) || stood.iter().any(|(_, _, g)| f.gap(g) < 2.0) {
                    continue;
                }
                stood.push((model, o, f));
                break;
            }
        }
        if stood.len() < 2 {
            return false;
        }
        for (model, o, f) in stood {
            self.put_building(o, f, &model, rng);
            self.placed.push(Placed { role, street, side, t, half: wide, front: half + 4.0, back: half + 4.0 + deep * 2.0, foot: f });
        }
        self.yard_things(&yard, works, rng);
        self.yards_at.push((self.placed.len() - 1, yard));
        self.grounds.push((self.placed.len() - 1, yard));
        // Nothing else is built into the yard.
        self.free.push(yard.grown(-1.0));
        true
    }

    fn yard_things(&mut self, yard: &Footprint, works: bool, rng: &mut StdRng) {
        let [wide, deep] = yard.half;
        let things: &[(&str, u32)] = &[("farm_strawstack", 1), ("farm_hopper", 1), ("farm_manurepile", 1), ("misc_haybale", 5), ("misc_pallets1", 2), ("misc_through_static", 1), ("wreck_tractor", 1), ("wreck_trailer_flat", 1)];
        let made: &[(&str, u32)] = &[("container_1a", 1), ("container_1c", 1), ("container_1d", 1), ("misc_gcontainer_big", 1), ("misc_boardspack1", 2), ("misc_concretepanels", 1), ("misc_pipes", 1), ("misc_pallets1", 2), ("misc_pallets3", 2), ("misc_timbers1", 1), ("misc_tirepile", 1), ("wreck_ural", 1), ("wreck_trailer_flat", 1)];
        let things = if works { made } else { things };
        for (name, count) in things {
            for _ in 0..*count {
                let Some(m) = self.model(data::path(name)) else { continue };
                for _ in 0..12 {
                    let at = yard.at(rng.gen_range(-0.85..0.85) * wide, rng.gen_range(-0.7..0.85) * deep);
                    // Along the walls rather than in the middle, where carts turn.
                    let mid = yard.local(at);
                    if mid[0].abs() < wide * 0.35 && mid[1].abs() < deep * 0.4 {
                        continue;
                    }
                    let square = rng.gen_range(0..4) as f32 * std::f32::consts::FRAC_PI_2;
                    let (o, f) = self.pose(&m, 0, at, yard.axes[1][0].atan2(yard.axes[1][1]) + square, rng.gen_range(-8.0..8.0));
                    if !self.site.solids.hit(&f, 0.6) && self.off_roads(&f, 1.0) && self.unevenness(&f) < 1.0 {
                        self.put(o, f);
                        break;
                    }
                }
            }
        }
    }

    /// City houses rise right behind the pavement.
    pub fn city_setback(&self, street: usize, t: f32, setback: f32) -> f32 {
        if self.walk(street, t).is_some() { (setback * 0.05).clamp(0.05, 0.3) } else { setback }
    }

    pub fn put_joined(&mut self, row: Vec<Joined>, street: usize, side: f32, rng: &mut StdRng) {
        for h in row {
            let model = self.g.buildings[h.building].model.clone();
            self.put_building(h.object, h.foot, &model, rng);
            let line = &self.net.streets[street].points;
            let (d, _, _) = nearest(line, h.foot.centre);
            // From one shared wall to the other.
            let (_, t, _) = nearest(line, h.middle);
            self.placed.push(Placed { role: TownRole::Terrace, street, side, t, half: h.width * 0.5, front: d - h.foot.half[1], back: d + h.foot.half[1], foot: h.foot });
        }
    }

    /// Fills what is left of the fronts with houses and blocks of flats.
    fn place_homes(&mut self, rng: &mut StdRng) {
        // From the middle out, so the best places go first.
        let mut order: Vec<usize> = (0..self.net.streets.len()).collect();
        order.sort_by(|a, b| {
            let key = |i: usize| (self.net.streets[i].level, self.area.out(along(&self.net.streets[i].points, 0.0).0));
            let (a, b) = (key(*a), key(*b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        });
        for street in order {
            for side in [1.0f32, -1.0] {
                // Houses on one side keep to one line, more or less.
                let line = rng.gen::<f32>();
                let mut lean = super::second_row::Lean::default();
                let mut t = rng.gen_range(2.0..9.0);
                while t < self.lengths[street] - 4.0 {
                    let half = self.net.streets[street].half;
                    let p = self.at(street, side, t, half + 8.0).0;
                    if !self.area.contains(p) {
                        t += 6.0;
                        continue;
                    }
                    let zone = self.zone_at(p);
                    let set = self.g.zones[zone].clone();
                    let ordered = |r: [f32; 2]| (r[0].min(r[1]).max(0.0), r[0].max(r[1]).max(0.0));
                    let (near, far) = ordered(set.setback);
                    let (least, most) = ordered(set.gap);
                    if rng.gen::<f32>() < set.empty {
                        let wide = rng.gen_range(16.0..[34.0f32, 46.0, 64.0][zone]);
                        if rng.gen::<f32>() < self.g.yards.overgrown {
                            self.empties.push((street, side, [t, (t + wide).min(self.lengths[street])], rng.gen_range(20.0..34.0)));
                        }
                        t += wide;
                        continue;
                    }
                    let role = if rng.gen::<f32>() < set.flats && self.lists.contains_key(&(TownRole::Flats, zone, self.road_kind(street))) { TownRole::Flats } else { TownRole::Home };
                    if role == TownRole::Home {
                        if let Some(b) = self.roll_prefab(role, None, Some((zone, self.road_kind(street))), rng) {
                            if let Some(e) = self.stand_prefab(b, street, side, t, near + (far - near) * line, least.max(1.0)) {
                                // It brings its own yard, so its neighbour may be close.
                                t = e + rng.gen_range(0.0..=least.max(1.0));
                                continue;
                            }
                        }
                    }
                    let mut end = None;
                    let wide = self.g.plots.size(role).wide(rng.gen());
                    let askew = if role == TownRole::Home { lean.next(self.g.askew, self.g.askew_by, rng) } else { 0.0 };
                    for _ in 0..4 {
                        let Some(b) = self.pick(role, zone, street, rng) else { break };
                        // On a plot of a given width it stands somewhere near its middle.
                        let (lead, least) = match wide {
                            Some(w) => {
                                let long = self.model(&self.g.buildings[b].model.clone()).map_or(10.0, |m| { let (x, z) = m.info.footprint(); x.max(z) * 2.0 });
                                ((w - long).max(1.0) * rng.gen_range(0.3..0.7), 0.0)
                            }
                            None => (0.0, least),
                        };
                        // One in eight stands back from its neighbours.
                        let deep = if rng.gen::<f32>() < 0.12 { rng.gen_range(3.0..9.0) } else { 0.0 };
                        let setback = (near + (far - near) * (line * 0.75 + rng.gen_range(0.0..0.25)) + deep + if role == TownRole::Flats { 4.0 } else { 0.0 }).max(0.5);
                        let min_sep = if role == TownRole::Home && self.g.plots.fenced > 0.0 { least.max(6.2) } else { least.max(1.0) };
                        end = self.stand(b, street, side, t + lead, setback, askew, Room { others: min_sep, road: 0.5, behind: 0.0 }, false, rng);
                        if end.is_some() {
                            break;
                        }
                    }
                    match end {
                        Some(e) if wide.is_some() => {
                            let own = self.placed.len() - 1;
                            let end = (t + wide.unwrap_or(0.0)).max(e + 0.5).min(self.lengths[street]);
                            self.lands.insert(own, [t, end]);
                            t = if role == TownRole::Flats { self.car_park(own, rng).map_or(end, |lot| end.max(lot)) } else { end };
                        }
                        // Small gaps are common, wide ones rare.
                        Some(e) if role == TownRole::Flats => {
                            let e = self.car_park(self.placed.len() - 1, rng).map_or(e, |lot| e.max(lot));
                            t = e + least + (most - least) * rng.gen::<f32>().powf(1.9);
                        }
                        Some(e) => {
                            let base = if role == TownRole::Home && self.g.plots.fenced > 0.0 { least.max(6.2) } else { least };
                            t = e + base + (most - base).max(0.0) * rng.gen::<f32>().powf(1.9);
                        }
                        None => t += 4.0,
                    }
                }
            }
        }
    }

    /// Shares the land behind the houses out among them.
    pub fn divide_plots(&mut self, rng: &mut StdRng) {
        const MARGIN: f32 = 16.0;
        // The cosine of 3 degrees: a street that turns more along a plot bends there.
        const BEND: f32 = 0.99863;
        self.divide_second_row();
        self.divide_yards();
        // The least ground of each house: from the road to a step behind it.
        let least: Vec<(usize, Footprint)> = self.placed.iter().enumerate().filter(|(k, p)| p.role == TownRole::Home && !self.sets.contains_key(k) && self.rear(*k).is_none()).map(|(_, p)| {
            let (from, to) = (self.edge(p.street, p.t) + 0.5, p.back + 1.5);
            let (centre, out) = self.at(p.street, p.side, p.t, (from + to) * 0.5);
            (p.street, Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [p.half, (to - from).max(0.2) * 0.5]))
        }).collect();
        let mut fronts: HashMap<(usize, bool), Vec<usize>> = HashMap::new();
        let mut farms = HashSet::new();
        for (k, p) in self.placed.iter().enumerate() {
            // The buildings of one farm stand on one plot.
            if p.role.has_yard() && (!farms.insert((p.street, p.side > 0.0, p.t.to_bits())) || self.plots.iter().any(|q| q.house.t == p.t && q.house.street == p.street && q.house.role == p.role)) || self.rear(k).is_some() {
                continue;
            }
            fronts.entry((p.street, p.side > 0.0)).or_default().push(k);
        }
        let mut keys: Vec<(usize, bool)> = fronts.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let mut on = fronts.remove(&key).unwrap();
            on.sort_by(|a, b| self.placed[*a].t.total_cmp(&self.placed[*b].t));
            // The plots of one kind end on one line.
            let deep = rng.gen::<f32>();
            for (n, &k) in on.iter().enumerate() {
                let depth = self.g.plots.size(self.placed[k].role).deep(deep);
                let p = self.placed[k].clone();
                let own = self.sets.contains_key(&k);
                let on_green = |q: &Footprint| { let l = q.local(p.foot.centre); l[0].abs() < q.half[0] && l[1].abs() < q.half[1] };
                // Terraced houses have the yards behind their rows.
                if self.hall == Some(k) || !own && matches!(p.role, TownRole::Kiosk | TownRole::Garage | TownRole::Terrace | TownRole::TerraceCorner | TownRole::PetrolStation) || !own && p.role == TownRole::Flats && self.greens.iter().any(on_green) {
                    continue;
                }
                let (street, side, half) = (p.street, p.side, self.edge(p.street, p.t));
                let (before, after) = (n.checked_sub(1).map(|j| on[j]), on.get(n + 1).copied());
                // Half way to the neighbour, or up to a plot that was given its width.
                let own_land = self.lands.get(&k).copied();
                let land = |j: usize, end: usize, half_way: f32, wall: f32| self.lands.get(&j).map_or(if own_land.is_some() { wall } else { half_way }, |l| l[end]);
                let left = before.map_or(0.0, |j| { let q = &self.placed[j]; land(j, 1, (q.t + q.half + p.t - p.half) * 0.5, q.t + q.half) }).max(own_land.map_or(p.t - p.half - MARGIN, |l| l[0])).max(0.0);
                let right = after.map_or(self.lengths[street], |j| { let q = &self.placed[j]; land(j, 0, (q.t - q.half + p.t + p.half) * 0.5, q.t - q.half) }).min(own_land.map_or(p.t + p.half + MARGIN, |l| l[1])).min(self.lengths[street]);
                // A car park is a neighbour like any other.
                let lots = || self.lots.iter().filter(|l| l.street == street && l.side == side && l.before.is_none_or(|b| b.0 != k));
                let left = lots().filter(|l| l.t[0] < p.t).fold(left, |a, l| a.max(l.t[1] + 0.3));
                let right = lots().filter(|l| l.t[0] > p.t).fold(right, |a, l| a.min(l.t[0] - 0.3));
                // The ways to the second row lie between two plots.
                let ways = || self.rears.iter().filter(|r| r.street == street && r.side == side).map(|r| r.way);
                let left = ways().filter(|w| w[1] < p.t).fold(left, |a, w| a.max(w[1] + 0.2));
                let right = ways().filter(|w| w[0] > p.t).fold(right, |a, w| a.min(w[0] - 0.2));
                let (t0, t1) = (left.min(p.t - p.half), right.max(p.t + p.half));
                if own {
                    if let Some(plot) = self.prefab_plot(k, [t0, t1], half + depth) {
                        self.plots.push(plot);
                    }
                    continue;
                }
                // Behind a pavement the fence stands right at its back.
                let verge = if self.walk(street, p.t).is_some() { 0.3 } else { self.g.plots.verge.max(0.3) };
                // Behind its own car park where that lies before it.
                let parked = self.lots.iter().find_map(|l| l.before.filter(|b| b.0 == k)).map(|b| b.1 + 0.2);
                let d0 = parked.unwrap_or(half + verge).min(p.front.max(half + 0.3));
                let back = if p.role.has_yard() { p.back + 1.0 } else { (half + depth).max(p.back + super::surroundings::ground_behind(p.role, 4.0 * p.foot.half[0] * p.foot.half[1])) };
                // How much of the land on its left, on its right and behind it a plot takes.
                let mut shapes: Vec<[f32; 3]> = [(1.0, 1.0f32), (1.0, 0.75), (0.6, 1.0), (1.0, 0.5), (0.6, 0.6), (0.3, 0.8), (0.3, 0.4), (0.0, 0.5), (0.0, 0.15)].map(|(wide, long)| [wide, wide, long]).to_vec();
                let ways = [t0, t1].map(|t| along(&self.net.streets[street].points, t).1);
                let bend = ways[0][0] * ways[1][0] + ways[0][1] * ways[1][1] < BEND;
                if bend {
                    // A plot on a bend that has no room on one side keeps its border with the
                    // neighbour on the other, and follows the road in shorter steps.
                    let one_side = [[1.0, 1.0, 0.5], [1.0, 0.6, 1.0], [0.6, 1.0, 1.0], [1.0, 0.3, 1.0], [0.3, 1.0, 1.0], [1.0, 1.0, 0.25], [1.0, 0.6, 0.5], [0.6, 1.0, 0.5], [1.0, 0.3, 0.5], [0.3, 1.0, 0.5], [1.0, 0.0, 0.6], [0.0, 1.0, 0.6], [1.0, 0.0, 0.2], [0.0, 1.0, 0.2]];
                    shapes.splice(2..2, one_side);
                }
                // Behind a car park the plot need not follow a bend. It is the ground kept for it,
                // with the way past the building.
                if let Some(q) = self.grounds.iter().find(|(j, q)| bend && parked.is_some() && *j == k && on_green(q)).map(|g| g.1) {
                    // Yards laid out before may reach a hand's breadth into it.
                    if let Some(outline) = [0.0, -0.35].map(|by| self.round(&q.grown(by), &p)).into_iter().find(|o| self.plot_free(o, k)) {
                        self.plots.push(Plot { placed: k, house: p.clone(), t: [t0, t1], d: [d0, d0 + q.half[1] * 2.0], outline, near: 2 });
                        continue;
                    }
                }
                // Where the road bends a little, the front of the plot steps back from it.
                let steps = [0.0f32, 0.5, 1.2].into_iter().filter(|s| *s == 0.0 || d0 + s < p.front - 0.3);
                // First a plot that leaves the houses of other streets the ground they stand on,
                // then any. A shop needs all of its own, for the way past it.
                let min_clear = if p.role.has_yard() { 1.5f32 } else { 3.5 };
                let tries: Vec<(bool, f32, [f32; 3], f32)> = [p.role == TownRole::Home, false].into_iter()
                    .flat_map(|kind| steps.clone().flat_map(move |s| [(kind, s)]))
                    .flat_map(|(kind, s)| shapes.iter().map(move |q| (kind, s, *q, min_clear)))
                    .chain(if p.role == TownRole::Home { vec![(false, 0.0, [1.0, 1.0, 0.25], 1.5), (false, 0.0, [0.5, 0.5, 0.15], 1.2)] } else { Vec::new() })
                    .collect();
                for (kind, step, [on_left, on_right, long], clear) in tries {
                    let d0 = d0 + step;
                    let left_avail = (p.t - p.half - t0).max(0.0);
                    let right_avail = (t1 - p.t - p.half).max(0.0);
                    let left_pad = if on_left > 0.0 { (left_avail * on_left).max(left_avail.min(clear)) } else { 0.0 };
                    let right_pad = if on_right > 0.0 { (right_avail * on_right).max(right_avail.min(clear)) } else { 0.0 };
                    let (a, b) = (p.t - p.half - left_pad, p.t + p.half + right_pad);
                    let back = back.min(self.before_second_row(street, side, [a, b]));
                    let back_floor = if long >= 0.4 { clear } else { 1.4 };
                    let d1_want = p.back + back_floor + (back - p.back - back_floor).max(0.0) * long;
                    let segs = ((b - a) / if bend { 2.5 } else { 6.0 }).ceil().max(2.0) as usize;
                    let mut outline: Vec<Point> = (0..=segs).map(|idx| self.at(street, side, a + (b - a) * idx as f32 / segs as f32, d0).0).collect();
                    let near = outline.len();
                    let mut d1_max = p.back + 1.0;
                    let back_row: Vec<Point> = (0..=segs).rev().map(|idx| {
                        let ts = a + (b - a) * idx as f32 / segs as f32;
                        let mut d = d1_want;
                        // Taper the rear border cleanly before any curved/converging street behind
                        // the plot so homes between close roads still get a full fenced plot.
                        let hit_other = |pt: Point| self.net.streets.iter().enumerate().any(|(oi, s)| oi != street && nearest(&s.points, pt).0 < s.half + 1.0);
                        if hit_other(self.at(street, side, ts, d).0) {
                            let (mut lo, mut hi) = ((p.back + 0.6).min(d), d);
                            for _ in 0..7 {
                                let mid = (lo + hi) * 0.5;
                                if hit_other(self.at(street, side, ts, mid).0) { hi = mid; } else { lo = mid; }
                            }
                            d = lo;
                        }
                        d1_max = d1_max.max(d);
                        self.at(street, side, ts, d).0
                    }).collect();
                    outline.extend(back_row);
                    if (!kind || !self.takes_ground(&outline, street, &least)) && self.plot_free(&outline, k) {
                        self.plots.push(Plot { placed: k, house: p.clone(), t: [a, b], d: [d0, d1_max], outline, near });
                        break;
                    }
                }
            }
        }
    }

    /// The plots of farms and factories: the yard they stand round.
    fn divide_yards(&mut self) {
        for (placed, yard) in std::mem::take(&mut self.yards_at) {
            let p = self.placed[placed].clone();
            // Where the road bends or a neighbour is near there is a little less room round it.
            let found = [0.6f32, 0.2, -0.3, -0.8].into_iter().map(|by| (by, yard.grown(by))).map(|(by, q)| (by, q.half, self.round(&q, &p))).find(|(_, _, o)| self.plot_free(o, placed));
            if let Some((by, [hx, hy], outline)) = found {
                let front = p.front - by;
                self.plots.push(Plot { placed, t: [p.t - hx, p.t + hx], d: [front, front + hy * 2.0], house: p, outline, near: 2 });
            }
        }
    }

    /// The outline of a piece of ground by the street of `p`, from its front on, the way plots are.
    fn round(&self, q: &Footprint, p: &Placed) -> Vec<Point> {
        let [hx, hy] = q.half;
        let dir = along(&self.net.streets[p.street].points, p.t).1;
        let s = (q.axes[0][0] * dir[0] + q.axes[0][1] * dir[1]).signum();
        vec![q.at(-hx * s, -hy), q.at(hx * s, -hy), q.at(hx * s, hy), q.at(-hx * s, hy)]
    }

    /// Whether an outline takes the ground a house of another street needs.
    fn takes_ground(&self, outline: &[Point], street: usize, least: &[(usize, Footprint)]) -> bool {
        let n = outline.len();
        let c = middle(outline);
        let far = outline.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1])).fold(0.0, f32::max);
        least.iter().filter(|(s, f)| *s != street && (f.centre[0] - c[0]).hypot(f.centre[1] - c[1]) < far + f.reach()).any(|(_, f)| {
            f.corners().iter().any(|p| crate::shapes::point_in_polygon(outline, p[0], p[1])) || (0..n).any(|k| f.distance_to(outline[k], outline[(k + 1) % n]) <= 0.0)
        })
    }

    /// Whether an outline crosses no other plot, no street and no building of others.
    pub fn plot_free(&self, outline: &[Point], own: usize) -> bool {
        let n = outline.len();
        let edges = || (0..n).map(|k| (outline[k], outline[(k + 1) % n]));
        let inside = |p: Point| crate::shapes::point_in_polygon(outline, p[0], p[1]);
        if !outline.iter().all(|p| self.site.dry(self.w, *p)) || !self.site.dry_inside(self.w, outline) {
            return false;
        }
        let bounds = |o: &[Point]| o.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        let me = bounds(outline);
        let apart = |o: [f32; 4]| o[0] > me[2] || o[2] < me[0] || o[1] > me[3] || o[3] < me[1];
        for p in &self.plots {
            if apart(bounds(&p.outline)) {
                continue;
            }
            // Neighbours share a side, so a little is taken off before the two are compared.
            let c = middle(&p.outline);
            let shrunk: Vec<Point> = p.outline.iter().map(|q| { let l = (q[0] - c[0]).hypot(q[1] - c[1]).max(0.1); let k = 1.0 - 0.4 / l; [c[0] + (q[0] - c[0]) * k, c[1] + (q[1] - c[1]) * k] }).collect();
            let m = shrunk.len();
            if shrunk.iter().any(|q| inside(*q)) || outline.iter().any(|q| crate::shapes::point_in_polygon(&shrunk, q[0], q[1])) || edges().any(|(a, b)| (0..m).any(|k| cross(a, b, shrunk[k], shrunk[(k + 1) % m]))) {
                return false;
            }
        }
        for (k, s) in self.net.streets.iter().enumerate() {
            let mut run = 0.0;
            // No pavement is that wide.
            let far = s.half + 20.0;
            let touched = s.points.windows(2).any(|l| {
                let from = run;
                run += (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1]);
                if apart([l[0][0].min(l[1][0]) - far, l[0][1].min(l[1][1]) - far, l[0][0].max(l[1][0]) + far, l[0][1].max(l[1][1]) + far]) {
                    return false;
                }
                let near = self.edge(k, (from + run) * 0.5) + 0.25;
                edges().any(|(a, b)| segments_apart(a, b, l[0], l[1]) < near)
            });
            if touched || inside(s.points[s.points.len() / 2]) {
                return false;
            }
        }
        let touches = |f: &Footprint| !apart(bounds(&f.corners())) && (f.corners().iter().any(|c| inside(*c)) || edges().any(|(a, b)| f.distance_to(a, b) <= 0.0));
        if self.kept.iter().any(touches) || self.grounds.iter().any(|(k, g)| *k != own && touches(&g.grown(-0.3))) {
            return false;
        }
        // The buildings of the place stand in their own plots only.
        !self.placed.iter().enumerate().any(|(k, p)| k != own && !(p.role.has_yard() && self.placed[own].role == p.role && p.t == self.placed[own].t && p.street == self.placed[own].street) && touches(&p.foot.grown(-0.6)))
    }

    pub fn finish(mut self) -> Town {
        self.paint_ground();
        self.clear_plants();
        self.out.pad_margin = self.g.ground.pad_margin;
        self.out.pad_falloff = self.g.ground.pad_falloff;
        self.out
    }

    /// Whether the square is a prefab, which is complete as it is.
    pub fn own_square(&self) -> bool {
        self.sets.keys().any(|k| self.placed[*k].role == TownRole::Square)
    }

    /// Yards, the roadside and the middle of the place get their surfaces.
    fn paint_ground(&mut self) {
        if !self.g.ground.paint {
            return;
        }
        let ground = &self.g.ground;
        let find = |name: &str, guesses: &[&str]| {
            if !name.trim().is_empty() {
                return self.w.layer_index(name).map(|i| i as u8);
            }
            // The first guess that matches, not the first layer.
            guesses.iter().find_map(|g| self.w.layers.iter().position(|l| l.name.to_ascii_lowercase().contains(g) || crate::surfaces::layer_stem(&l.texture).to_ascii_lowercase().contains(g))).map(|i| i as u8)
        };
        let yard = find(&ground.yard, &["cp_grass", "en_grass1", "sa_grass", "grass"]);
        let roadside = find(&ground.roadside, &["cp_dirt", "en_soil", "sa_soil", "cp_gravel", "dirt", "soil", "gravel"]);
        let middle = find(&ground.middle, &["cp_concrete1", "en_tarmac_old", "sa_concrete", "concrete", "tarmac", "asphalt"]);
        let parks = (!self.g.car_parks.surface.trim().is_empty()).then(|| find(&self.g.car_parks.surface, &[])).flatten();
        let mut painted = Vec::new();
        let mut paint = |layer: Option<u8>, polygons: Vec<Vec<Point>>| {
            if let (Some(layer), false) = (layer, polygons.is_empty()) {
                painted.push(super::TownPaint { layer, polygons });
            }
        };
        let (farms, yards): (Vec<&Plot>, Vec<&Plot>) = self.plots.iter().partition(|p| self.placed[p.placed].role.has_yard());
        let (works, farms): (Vec<&Plot>, Vec<&Plot>) = farms.into_iter().partition(|p| self.placed[p.placed].role == TownRole::Works);
        paint(yard, yards.iter().map(|p| p.outline.clone()).chain(self.greens.iter().map(|q| q.corners().to_vec())).collect());
        paint(roadside, farms.iter().map(|p| p.outline.clone()).collect());
        paint(middle, works.iter().map(|p| p.outline.clone()).collect());
        let city = |p: Point| self.g.zone(self.area.out(p)) == 0 && self.g.zones[0].terraces > 0.0;
        let (mut plain, mut paved) = (Vec::new(), Vec::new());
        for (k, s) in self.net.streets.iter().enumerate() {
            for l in s.points.windows(2) {
                let len = (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1]);
                if len < 0.05 {
                    continue;
                }
                let mid = [(l[0][0] + l[1][0]) * 0.5, (l[0][1] + l[1][1]) * 0.5];
                if !self.area.contains(mid) && s.there {
                    continue;
                }
                let paved_here = city(mid) && self.road_kind(k) < 2;
                // Reaching a little past its ends, so bends leave no gaps.
                let (_, t, _) = nearest(&s.points, mid);
                let edge = self.edge(k, t);
                let half = edge + ground.past_road;
                if half < 0.1 {
                    continue;
                }
                let f = Footprint::new(mid, (l[1][0] - l[0][0]).atan2(l[1][1] - l[0][1]).to_degrees(), [half, len * 0.5 + 0.3]);
                if paved_here || edge > s.half { &mut paved } else { &mut plain }.push(f.corners().to_vec());
            }
        }
        paved.extend(self.square.iter().filter(|_| !self.own_square()).map(|q| q.corners().to_vec()));
        paved.append(&mut self.plazas);
        // Shops and the like stand on hard ground.
        plain.extend(self.tracks.iter().map(|t| t.1.clone()));
        plain.extend(self.placed.iter().enumerate().filter(|(k, p)| matches!(p.role, TownRole::Garage | TownRole::FireStation) && !self.sets.contains_key(k)).map(|(_, p)| p.foot.grown(3.0).corners().to_vec()));
        paint(roadside, plain);
        paint(middle, paved);
        // The car parks with their ways in from the edge of the road.
        for dirt in [true, false] {
            let lots = self.lots.iter().filter(|l| (self.road_kind(l.street) == 2) == dirt).flat_map(|l| {
                let (near, far) = (self.net.streets[l.street].half - 0.1, self.edge(l.street, (l.entry[0] + l.entry[1]) * 0.5) + 0.8);
                let at = |t: f32, d: f32| self.at(l.street, l.side, t, d).0;
                let drives = self.drives.iter().filter(|d| l.foot.gap(&d.1) < 0.6 && d.0 == l.street).map(|d| d.1.corners().to_vec());
                let mut out: Vec<Vec<Point>> = drives.collect();
                out.extend([l.foot.corners().to_vec(), vec![at(l.entry[0], near), at(l.entry[1], near), at(l.entry[1], far), at(l.entry[0], far)]]);
                out
            }).collect();
            paint(parks.or(if dirt { roadside } else { middle }), lots);
        }
        self.out.paint.extend(painted);
    }

    /// Where plants would be in the way of streets, buildings and yards.
    fn clear_plants(&mut self) {
        if !self.g.ground.clear {
            return;
        }
        let mut areas: Vec<Vec<Point>> = self.plots.iter().map(|p| p.outline.clone()).collect();
        areas.extend(self.placed.iter().map(|p| p.foot.grown(4.0).corners().to_vec()));
        areas.extend(self.tracks.iter().map(|t| t.1.clone()));
        areas.extend(self.kept.iter().chain(self.sets.values().map(|s| &s.ground)).map(|q| q.grown(1.0).corners().to_vec()));
        let lines = self.net.streets.iter().zip(&self.walks).filter(|(s, w)| !s.there || w.is_some()).map(|(s, w)| (s.points.clone(), s.half + w.as_ref().map_or(2.5, |w| w.width + 1.0))).collect();
        self.out.cleared = super::Clearing::new(areas, lines, super::KeptSurfaces::of(self.w, self.g));
    }
}

pub(super) fn middle(o: &[Point]) -> Point {
    let n = o.len().max(1) as f32;
    let s = o.iter().fold([0.0f32; 2], |a, p| [a[0] + p[0], a[1] + p[1]]);
    [s[0] / n, s[1] / n]
}

/// Whether two stretches of line cross.
fn cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let side = |p: Point, q: Point, r: Point| (q[0] - p[0]) * (r[1] - p[1]) - (q[1] - p[1]) * (r[0] - p[0]);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

fn segments_apart(a: Point, b: Point, c: Point, d: Point) -> f32 {
    use crate::footprint::to_segment;
    if cross(a, b, c, d) {
        return 0.0;
    }
    to_segment(a, c, d).0.min(to_segment(b, c, d).0).min(to_segment(c, a, b).0).min(to_segment(d, a, b).0)
}
