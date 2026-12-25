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

const CELL: f32 = 32.0;

/// Footprints that can be asked for by place.
#[derive(Default)]
pub(super) struct Solids {
    pub items: Vec<Footprint>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl Solids {
    fn span(f: &Footprint, by: f32) -> [i32; 4] {
        let r = f.reach() + by;
        [((f.centre[0] - r) / CELL).floor() as i32, ((f.centre[1] - r) / CELL).floor() as i32, ((f.centre[0] + r) / CELL).floor() as i32, ((f.centre[1] + r) / CELL).floor() as i32]
    }
    pub fn push(&mut self, f: Footprint) {
        let i = self.items.len() as u32;
        let [x0, z0, x1, z1] = Self::span(&f, 0.0);
        for x in x0..=x1 {
            for z in z0..=z1 {
                self.cells.entry((x, z)).or_default().push(i);
            }
        }
        self.items.push(f);
    }
    pub fn near(&self, f: &Footprint, by: f32) -> impl Iterator<Item = &Footprint> + '_ {
        let [x0, z0, x1, z1] = Self::span(f, by);
        (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z))).filter_map(|c| self.cells.get(&c)).flatten().map(|i| &self.items[*i as usize])
    }
    /// Whether one of the first `count` footprints stands there.
    pub fn hit_first(&self, f: &Footprint, count: usize) -> bool {
        self.items[..count.min(self.items.len())].iter().any(|o| o.gap(f) < 0.0)
    }
    /// Whether anything stands closer than `room` metres.
    pub fn hit(&self, f: &Footprint, room: f32) -> bool {
        self.near(f, room.max(0.0)).any(|o| o.gap(f) < room)
    }
}

/// The land the place is built on, and what is on it already.
pub(super) struct Site {
    size: f32,
    sea: f32,
    water: crate::gen::InlandWater,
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
        Self { size: w.meta.size_m(), sea: w.meta.sea_level, water: crate::gen::InlandWater::of(w, db), fixed: solids.items.len(), solids, keep: super::KeptSurfaces::of(w, g) }
    }

    /// Whether a point may be built on and has nothing on it within `room` metres.
    pub fn open(&self, w: &World, p: Point, room: f32) -> bool {
        self.dry(w, p) && !self.solids.hit(&Footprint::new(p, 0.0, [0.1, 0.1]), room)
    }

    /// Whether a point is dry land inside the map, on a surface that may be built on.
    pub fn dry(&self, w: &World, p: Point) -> bool {
        let edge = 12.0;
        p[0] > edge && p[1] > edge && p[0] < self.size - edge && p[1] < self.size - edge && w.height.sample(p[0], p[1]) > self.sea + 0.8 && !self.water.contains(p[0], p[1]) && !self.keep.has(w, p)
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
}

/// A building on a street.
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
const BACK: f32 = 4.8;

/// A house of a row before it is built.
struct Joined {
    building: usize,
    object: Obj,
    foot: Footprint,
    width: f32,
    /// The middle of its front.
    middle: Point,
}

/// The corner of a block between two streets.
struct BlockCorner {
    /// Where their middles cross, and how far along each that is.
    at: Point,
    streets: [usize; 2],
    t: [f32; 2],
    /// Along each street away from the crossing, and the side of each the block lies on.
    dirs: [Point; 2],
    sides: [f32; 2],
}

/// Where the stretch `a` to `b` crosses `c` to `d`: how much of it lies before that, and the point.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<(f32, Point)> {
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
    /// The power poles that stand so far.
    pub poles: Vec<super::street_side::Pole>,
    pub lots: Vec<super::services::Lot>,
    models: HashMap<String, Option<Model>>,
    /// Buildings by role, part of the place and kind of road.
    pub lists: HashMap<(TownRole, usize, usize), Vec<(usize, f32)>>,
    /// The last homes placed, so neighbours differ.
    recent: Vec<usize>,
    /// Prefabs that stand in the place, by their number in `placed`.
    pub sets: HashMap<usize, super::prefabs::Set>,
    /// What prefabs were read as, by their number among the buildings.
    pub layouts: HashMap<usize, Option<std::rc::Rc<super::prefabs::Layout>>>,
}

/// What a building may not be nearer to than so many metres.
pub(super) struct Room {
    pub others: f32,
    pub road: f32,
    /// Ground behind the building that belongs to it.
    pub behind: f32,
}

/// The box of a model as far as it can be seen: the one in the file of a building reaches up to
/// seven metres past its walls.
pub(super) fn shown_box(db: &ModelDb, key: &str) -> ModelInfo {
    let mut info = db.get(key);
    let size = [0, 1, 2].map(|k| info.max[k] - info.min[k]);
    if info.known && size[0].min(size[2]) > 3.0 && size[1] > 2.2 && !key.contains("sidewalk") && !crate::check::is_plant(key) {
        if let Some((min, max)) = db.visual_box(key) {
            for k in [0, 2] {
                (info.min[k], info.max[k]) = (info.min[k].max(min[k]), info.max[k].min(max[k]));
            }
        }
    }
    info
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
        for (i, b) in g.buildings.iter().enumerate().filter(|(_, b)| b.weight > 0.0 && !b.model.trim().is_empty()) {
            for zone in (0..3).filter(|z| b.zones[*z]) {
                for road in (0..3).filter(|r| b.roads[*r]) {
                    lists.entry((b.role, zone, road)).or_default().push((i, b.weight));
                }
            }
        }
        Self { w, db, area, g, site, net, lengths, out: Town::default(), placed: Vec::new(), plots: Vec::new(), free: Solids::default(), square: None, kept: Vec::new(), greens: Vec::new(), drives: Vec::new(), plazas: Vec::new(), grounds: Vec::new(), walks: Vec::new(), poles: Vec::new(), lots: Vec::new(), models: HashMap::new(), lists, recent: Vec::new(), sets: HashMap::new(), layouts: HashMap::new() }
    }

    /// A model by its path, or `None` when it is not on the work drive.
    pub fn model(&mut self, path: &str) -> Option<Model> {
        if let Some(m) = self.models.get(path) {
            return m.clone();
        }
        let key = ObjectStore::normalize_path(path);
        let info = shown_box(self.db, &key);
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
        let r = f.reach();
        self.net.streets.iter().all(|s| {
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
        let slope = self.g.ground.max_slope.clamp(1.0, 60.0).to_radians().tan() * f.reach() * 2.0;
        f.corners().iter().all(|p| self.area.contains(*p) && self.site.dry(self.w, *p))
            && !self.site.solids.hit(f, room.others)
            && !self.free.hit(f, 0.0)
            && !self.grounds.iter().any(|(_, g)| g.gap(f) < 0.0)
            && self.off_roads(f, room.road)
            && self.off_walks(f, 0.05)
            && self.unevenness(f) <= slope
    }

    /// Puts an object on the map: into the result and among what is in the way.
    pub fn put(&mut self, o: Obj, f: Footprint) -> usize {
        self.site.solids.push(f);
        self.out.objects.push(o);
        self.out.objects.len() - 1
    }

    /// Puts a building with the parts that belong to it and levels the ground under it.
    fn put_building(&mut self, o: Obj, f: Footprint, model: &str, rng: &mut StdRng) -> usize {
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

    fn pick(&mut self, role: TownRole, zone: usize, street: usize, rng: &mut StdRng) -> Option<usize> {
        self.pick_for(role, zone, self.road_kind(street), rng)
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
    fn stand(&mut self, b: usize, street: usize, side: f32, t: f32, setback: f32, room: Room, centred: bool, rng: &mut StdRng) -> Option<f32> {
        let TownBuilding { model, role, front, .. } = self.g.buildings[b].clone();
        let m = self.model(&model)?;
        let face = self.front_of(&m, front, rng);
        let (wide, deep) = m.half(face);
        let mid = if centred { t } else { t + wide };
        if mid - wide < 0.0 || mid + wide > self.lengths[street] {
            return None;
        }
        let near = self.edge(street, mid) + setback;
        let (centre, out) = self.at(street, side, mid, near + deep);
        let turn = if self.g.turn > 0.0 { let r = |rng: &mut StdRng| rng.gen_range(-1.0f32..1.0); (r(rng) + r(rng) + r(rng)) / 1.5 * self.g.turn } else { 0.0 };
        let (o, f) = self.pose(&m, face, centre, (-out[0]).atan2(-out[1]), turn);
        if !self.fits(&f, &room) {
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
        self.open_square(rng);
        self.place_petrol(rng);
        self.place_estates(rng);
        self.place_services(rng);
        self.place_stops(rng);
        self.place_farms(rng);
        for zone in 0..3 {
            self.place_corners(zone, rng);
            self.place_terraces(zone, rng);
        }
        self.place_homes(rng);
        self.out.homes = self.placed.iter().filter(|p| matches!(p.role, TownRole::Home | TownRole::Terrace | TownRole::TerraceCorner | TownRole::Flats)).count();
        self.out.others = self.placed.len() - self.out.homes;
    }

    /// Keeps a square free beside the main street in the middle of the place.
    fn open_square(&mut self, rng: &mut StdRng) {
        if let Some(b) = self.roll_prefab(TownRole::Square, None, rng) {
            if self.place_prefab(b, 0.0, rng) {
                self.square = self.sets.get(&(self.placed.len() - 1)).map(|s| s.ground);
                return;
            }
        }
        let size = self.g.streets.square;
        if size < 10.0 {
            return;
        }
        let half = size * 0.5;
        let Some((street, middle)) = self.net.streets.iter().enumerate().filter(|(_, s)| s.level == 0).map(|(i, s)| { let (d, t, _) = nearest(&s.points, self.area.centre); (d, i, t) }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(_, i, t)| (i, t)) else { return };
        let mut spots: Vec<(f32, f32)> = (-8..=8).flat_map(|k| [1.0f32, -1.0].map(|side| (middle + k as f32 * 12.0, side))).collect();
        spots.sort_by(|a, b| (a.0 - middle).abs().total_cmp(&(b.0 - middle).abs()));
        let flip = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
        for (t, side) in spots {
            let side = side * flip;
            if t < half || t > self.lengths[street] - half {
                continue;
            }
            let (centre, out) = self.at(street, side, t, self.edge(street, t) + 0.5 + half);
            let f = Footprint::new(centre, out[0].atan2(out[1]).to_degrees(), [half, half]);
            if self.fits(&f, &Room { others: 1.0, road: 0.2, behind: 0.0 }) {
                self.square = Some(f);
                self.kept.push(f);
                self.free.push(f);
                return;
            }
        }
    }

    /// Shops, a church and other buildings there are only a few of, each where it suits best.
    fn place_services(&mut self, rng: &mut StdRng) {
        // The biggest first, while there is the most room.
        const ORDER: [TownRole; 11] = [TownRole::School, TownRole::FireStation, TownRole::Church, TownRole::Office, TownRole::Police, TownRole::Clinic, TownRole::Shop, TownRole::Pub, TownRole::Kiosk, TownRole::Garage, TownRole::Other];
        for role in ORDER {
            for _ in 0..self.g.services.count(role) {
                self.place_service(role, rng);
            }
        }
    }

    fn place_service(&mut self, role: TownRole, rng: &mut StdRng) {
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
        if let Some(b) = self.roll_prefab(role, None, rng) {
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
                        spots.push(((self.area.out(p) - out).abs() + main + crowd + square + rng.gen_range(0.0..0.15), i, side, t));
                    }
                }
                t += 7.0;
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        spots.truncate(400);
        // With its ground behind it, or else without where the place is too tight for that.
        let ground = if matches!(role, TownRole::Church | TownRole::Kiosk | TownRole::Garage) { 0.0 } else { super::surroundings::ground_behind(role) };
        for behind in [ground, ground * 0.5, 0.0] {
            for &(_, street, side, t) in &spots {
                let zone = self.zone_at(self.at(street, side, t, self.net.streets[street].half + 10.0).0);
                let Some(b) = self.pick(role, zone, street, rng).or_else(|| self.pick(role, 1, street, rng)).or_else(|| self.pick(role, 0, street, rng)) else { continue };
                let room = Room { others: if role == TownRole::Kiosk { 1.5 } else { 4.0 }, road: 0.8, behind };
                if self.stand(b, street, side, t, rng.gen_range(back[0]..back[1]), room, true, rng).is_some() {
                    self.car_park(self.placed.len() - 1, rng);
                    return;
                }
            }
            if ground == 0.0 {
                return;
            }
        }
    }

    /// Farms on the edge: buildings round a yard that opens to the street.
    fn place_farms(&mut self, rng: &mut StdRng) {
        for _ in 0..self.g.services.farms {
            if let Some(b) = self.roll_prefab(TownRole::Farm, None, rng) {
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
                            spots.push(((1.0 - self.area.out(p)) + rng.gen_range(0.0..0.25), i, side, t));
                        }
                    }
                    t += 12.0;
                }
            }
            spots.sort_by(|a, b| a.0.total_cmp(&b.0));
            for (_, street, side, t) in spots.into_iter().take(150) {
                if self.farm(street, side, t, rng) {
                    break;
                }
            }
        }
    }

    fn farm(&mut self, street: usize, side: f32, t: f32, rng: &mut StdRng) -> bool {
        let half = self.edge(street, t);
        let (wide, deep) = (rng.gen_range(26.0..32.0f32), rng.gen_range(24.0..32.0f32));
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
                let Some(b) = self.pick(TownRole::Farm, 2, street, rng).or_else(|| self.pick(TownRole::Farm, 1, street, rng)) else { return false };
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
            self.placed.push(Placed { role: TownRole::Farm, street, side, t, half: wide, front: half + 4.0, back: half + 4.0 + deep * 2.0, foot: f });
        }
        self.farm_things(&yard, rng);
        // Nothing else is built into the yard.
        self.free.push(yard.grown(-1.0));
        true
    }

    fn farm_things(&mut self, yard: &Footprint, rng: &mut StdRng) {
        let [wide, deep] = yard.half;
        let things: &[(&str, u32)] = &[("farm_strawstack", 1), ("farm_hopper", 1), ("farm_manurepile", 1), ("misc_haybale", 5), ("misc_pallets1", 2), ("misc_through_static", 1), ("wreck_tractor", 1), ("wreck_trailer_flat", 1)];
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

    /// Rows of terraced houses that share their walls.
    fn place_terraces(&mut self, zone: usize, rng: &mut StdRng) {
        let share = self.g.zones[zone].terraces.clamp(0.0, 1.0);
        if share <= 0.0 {
            return;
        }
        let set = self.g.zones[zone].clone();
        for street in 0..self.net.streets.len() {
            if !self.lists.contains_key(&(TownRole::Terrace, zone, self.road_kind(street))) {
                continue;
            }
            for side in [1.0f32, -1.0] {
                let setback = rng.gen_range(set.setback[0].min(set.setback[1])..=set.setback[1].max(set.setback[0]));
                let mut t = 3.0;
                while t < self.lengths[street] {
                    let p = self.at(street, side, t, self.net.streets[street].half + 8.0).0;
                    if self.zone_at(p) != zone {
                        t += 6.0;
                        continue;
                    }
                    if rng.gen::<f32>() > share {
                        t += rng.gen_range(18.0..40.0);
                        continue;
                    }
                    match self.row(street, side, t, setback, zone, rng) {
                        // A way through between two rows.
                        Some(end) => t = end + rng.gen_range(3.0..9.0),
                        None => t += 3.0,
                    }
                }
            }
        }
    }

    /// One row of joined houses from `t`. Gives where it ends.
    fn row(&mut self, street: usize, side: f32, t: f32, setback: f32, zone: usize, rng: &mut StdRng) -> Option<f32> {
        let half = self.edge(street, t + 8.0);
        let setback = self.city_setback(street, t + 8.0, setback);
        // The row is straight, at the angle the street has where it starts.
        let (_, dir) = along(&self.net.streets[street].points, t + 8.0);
        let start = self.at(street, side, t, half + setback).0;
        let most = rng.gen_range(3..=8usize);
        let row = self.joined(street, start, dir, [dir[1] * side, -dir[0] * side], most, zone, rng);
        // One city house on its own looks cut off.
        if row.len() < 2 {
            return None;
        }
        let run: f32 = row.iter().map(|h| h.width).sum();
        self.put_joined(row, street, side, rng);
        Some(t + run)
    }

    /// City houses rise right behind the pavement.
    fn city_setback(&self, street: usize, t: f32, setback: f32) -> f32 {
        if self.walk(street, t).is_some() { (setback * 0.05).clamp(0.05, 0.3) } else { setback }
    }

    /// Up to `most` joined houses whose fronts start at `start` and run along `dir`, with `out`
    /// pointing away from their street.
    fn joined(&mut self, street: usize, start: Point, dir: Point, out: Point, most: usize, zone: usize, rng: &mut StdRng) -> Vec<Joined> {
        // With the front to the south, east lies to the right of someone looking out of the
        // back: along the row when it lies on its left.
        let yaw = (-out[0]).atan2(-out[1]).to_degrees() - 180.0;
        let east = { let (s, c) = yaw.to_radians().sin_cos(); [c, -s] };
        let forward = east[0] * dir[0] + east[1] * dir[1] > 0.0;
        let far = nearest(&self.net.streets[street].points, start).0;
        let (mut run, mut row) = (0.0f32, Vec::new());
        for _ in 0..most * 3 {
            if row.len() >= most {
                break;
            }
            let Some(b) = self.pick(TownRole::Terrace, zone, street, rng) else { break };
            let Some(m) = self.model(&self.g.buildings[b].model.clone()) else { continue };
            let (hx, _) = m.info.footprint();
            let [cx, _, cz] = m.info.center;
            // The table counts from the middles of the models, objects stand by their origins.
            let joint = match data::terrace(&self.g.buildings[b].model) {
                Some(j) => data::Terrace { east: j.east + cx, west: j.west - cx, north: j.north - cz },
                None => data::Terrace { east: (m.info.max[0] - 0.02).max(hx * 0.5), west: (-m.info.min[0] - 0.02).max(hx * 0.5), north: -m.info.min[2] - BACK },
            };
            let width = joint.east + joint.west;
            let first = if forward { joint.west } else { joint.east };
            // The origin on the line of the row; the fronts line up at `north` from it.
            let along_row = run + first;
            let line = [start[0] + dir[0] * along_row + out[0] * BACK, start[1] + dir[1] * along_row + out[1] * BACK];
            let o = Obj { x: line[0] + out[0] * joint.north, z: line[1] + out[1] * joint.north, elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
            let f = Footprint::of(&o, &m.info);
            // The street has to stay beside the row.
            let near = f.corners().iter().map(|c| nearest(&self.net.streets[street].points, *c).0).fold(f32::MAX, f32::min);
            if near > far + 5.0 || !self.fits(&f.grown(-0.05), &Room { others: 0.8, road: 0.3, behind: 0.0 }) {
                break;
            }
            let at = run + width * 0.5;
            row.push(Joined { building: b, object: o, foot: f, width, middle: [start[0] + dir[0] * at, start[1] + dir[1] * at] });
            run += width;
        }
        row
    }

    fn put_joined(&mut self, row: Vec<Joined>, street: usize, side: f32, rng: &mut StdRng) {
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

    /// The corners of the blocks: two streets that meet about square, and the block between them.
    fn block_corners(&self) -> Vec<BlockCorner> {
        let mut out: Vec<BlockCorner> = Vec::new();
        for i in 0..self.net.streets.len() {
            let mine = &self.net.streets[i].points;
            for o in self.others(i) {
                let k = o.street;
                // Two streets that cross see one another; one that ends at the other is seen by it.
                if o.joins.is_empty() && k < i {
                    continue;
                }
                let (mut ran, theirs) = (0.0, length(&o.line));
                for s in o.line.windows(2) {
                    let long = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                    let from = ran;
                    ran += long;
                    let Some((on, p)) = mine.windows(2).find_map(|m| crossing(s[0], s[1], m[0], m[1])) else { continue };
                    let (tk, ti) = (from + on * long, nearest(mine, p).1);
                    let (di, dk) = (along(mine, ti).1, along(&o.line, tk).1);
                    if (di[0] * dk[0] + di[1] * dk[1]).abs() > 0.1 {
                        continue;
                    }
                    for si in [1.0f32, -1.0] {
                        for sk in [1.0f32, -1.0] {
                            let room = |t: f32, s: f32, all: f32| if s > 0.0 { all - t } else { t };
                            if room(ti, si, self.lengths[i]) < 30.0 || room(tk, sk, theirs) < 30.0 {
                                continue;
                            }
                            // Along each street, away from the crossing.
                            let (a, b) = ([di[0] * si, di[1] * si], [dk[0] * sk, dk[1] * sk]);
                            let side = |d: Point, into: Point| if into[0] * d[1] - into[1] * d[0] > 0.0 { 1.0 } else { -1.0 };
                            out.push(BlockCorner { at: p, streets: [i, k], t: [ti, (tk - o.before).clamp(0.0, self.lengths[k])], dirs: [a, b], sides: [side(di, b), side(dk, a)] });
                        }
                    }
                }
            }
        }
        out
    }

    /// City houses with fronts to both streets on the corners of blocks, each with the starts of
    /// the two rows it joins.
    fn place_corners(&mut self, zone: usize, rng: &mut StdRng) {
        let set = self.g.zones[zone].clone();
        let share = set.terraces.clamp(0.0, 1.0);
        if share <= 0.0 || !self.lists.keys().any(|(role, z, _)| *role == TownRole::TerraceCorner && *z == zone) {
            return;
        }
        for c in self.block_corners() {
            if self.zone_at(c.at) != zone || rng.gen::<f32>() > share {
                continue;
            }
            // The kind of road that matters is the smaller one.
            let [k0, k1] = c.streets.map(|s| self.road_kind(s));
            let small = c.streets[usize::from(k1 > k0)];
            for _ in 0..3 {
                let Some(b) = self.pick(TownRole::TerraceCorner, zone, small, rng) else { break };
                if self.corner_house(&c, b, set.setback, zone, rng) {
                    break;
                }
            }
        }
    }

    fn corner_house(&mut self, c: &BlockCorner, building: usize, setback: [f32; 2], zone: usize, rng: &mut StdRng) -> bool {
        let Some(m) = self.model(&self.g.buildings[building].model.clone()) else { return false };
        let (shape, [cx, cz]) = match data::corner(&self.g.buildings[building].model) {
            Some(shape) => (shape, [m.info.center[0], m.info.center[2]]),
            None => {
                let ((hx, hz), i) = (m.info.footprint(), &m.info);
                // Not one of the game's: its fronts are taken to be its south and its east side.
                (data::Corner { west: false, row: [hx - 0.02, hz - BACK], arm: [hz - 0.02, hx - BACK] }, [(i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5])
            }
        };
        // Its first front looks at the street the other one lies on the right turn from.
        let turn = c.dirs[1][0] * c.dirs[0][1] - c.dirs[1][1] * c.dirs[0][0];
        let (u, v) = if (turn > 0.0) != shape.west { (0, 1) } else { (1, 0) };
        // Into the block, away from each street: along the other one.
        let (into_u, into_v) = (c.dirs[v], c.dirs[u]);
        let line = |k: usize| {
            let (s, t) = (c.streets[k], c.t[k]);
            // Beside the junction, where the pavement has its full width.
            let sign = if along(&self.net.streets[s].points, t).1[0] * c.dirs[k][0] + along(&self.net.streets[s].points, t).1[1] * c.dirs[k][1] > 0.0 { 1.0 } else { -1.0 };
            let t = (t + sign * 15.0).clamp(0.0, self.lengths[s]);
            self.edge(s, t) + self.city_setback(s, t, (setback[0] + setback[1]) * 0.5)
        };
        let (off_u, off_v) = (line(u), line(v));
        // Where the two lines of fronts cross.
        let p = [c.at[0] + into_u[0] * off_u + into_v[0] * off_v, c.at[1] + into_u[1] * off_u + into_v[1] * off_v];
        let (deep_u, deep_v) = (BACK + shape.row[1], BACK + shape.arm[1]);
        let middle = [p[0] + into_u[0] * deep_u + into_v[0] * deep_v, p[1] + into_u[1] * deep_u + into_v[1] * deep_v];
        let yaw = (-into_u[0]).atan2(-into_u[1]).to_degrees() - 180.0;
        let (sin, cos) = yaw.to_radians().sin_cos();
        let o = Obj { x: middle[0] - (cx * cos + cz * sin), z: middle[1] - (-cx * sin + cz * cos), elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m.index, flags: 0 };
        let f = Footprint::of(&o, &m.info);
        if !self.fits(&f.grown(-0.25), &Room { others: 0.8, road: 0.3, behind: 0.0 }) {
            return false;
        }
        // The two rows start at its shared walls.
        let start = |into: Point, reach: f32| [p[0] + into[0] * reach, p[1] + into[1] * reach];
        let (first, second) = (start(into_v, deep_v + shape.row[0]), start(into_u, deep_u + shape.arm[0]));
        let most = [rng.gen_range(2..=6usize), rng.gen_range(1..=5usize)];
        let row = self.joined(c.streets[u], first, into_v, into_u, most[0], zone, rng);
        let arm = self.joined(c.streets[v], second, into_u, into_v, most[1], zone, rng);
        if row.is_empty() && arm.is_empty() {
            return false;
        }
        let model = self.g.buildings[building].model.clone();
        self.put_building(o, f, &model, rng);
        let (street, side) = (c.streets[u], c.sides[u]);
        let (d, t, _) = nearest(&self.net.streets[street].points, f.centre);
        self.placed.push(Placed { role: TownRole::TerraceCorner, street, side, t, half: f.half[0], front: d - f.half[1], back: d + f.half[1], foot: f });
        self.put_joined(row, street, side, rng);
        self.put_joined(arm, c.streets[v], c.sides[v], rng);
        true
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
                        t += rng.gen_range(16.0..34.0);
                        continue;
                    }
                    let role = if rng.gen::<f32>() < set.flats && self.lists.contains_key(&(TownRole::Flats, zone, self.road_kind(street))) { TownRole::Flats } else { TownRole::Home };
                    if role == TownRole::Home {
                        if let Some(b) = self.roll_prefab(role, Some((zone, self.road_kind(street))), rng) {
                            if let Some(e) = self.stand_prefab(b, street, side, t, near + (far - near) * line, least.max(1.0)) {
                                // It brings its own yard, so its neighbour may be close.
                                t = e + rng.gen_range(0.0..=least.max(1.0));
                                continue;
                            }
                        }
                    }
                    let mut end = None;
                    for _ in 0..4 {
                        let Some(b) = self.pick(role, zone, street, rng) else { break };
                        // One in eight stands back from its neighbours.
                        let deep = if rng.gen::<f32>() < 0.12 { rng.gen_range(3.0..9.0) } else { 0.0 };
                        let setback = (near + (far - near) * (line * 0.75 + rng.gen_range(0.0..0.25)) + deep + if role == TownRole::Flats { 4.0 } else { 0.0 }).max(0.5);
                        end = self.stand(b, street, side, t, setback, Room { others: least.max(1.0), road: 0.5, behind: 0.0 }, false, rng);
                        if end.is_some() {
                            break;
                        }
                    }
                    match end {
                        // Small gaps are common, wide ones rare.
                        Some(e) if role == TownRole::Flats => {
                            let e = self.car_park(self.placed.len() - 1, rng).map_or(e, |lot| e.max(lot));
                            t = e + least + (most - least) * rng.gen::<f32>().powf(1.9);
                        }
                        Some(e) => t = e + least + (most - least) * rng.gen::<f32>().powf(1.9),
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
        let (deep0, deep1) = (self.g.plots.depth[0].min(self.g.plots.depth[1]), self.g.plots.depth[0].max(self.g.plots.depth[1]));
        let mut fronts: HashMap<(usize, bool), Vec<usize>> = HashMap::new();
        let mut farms = HashSet::new();
        for (k, p) in self.placed.iter().enumerate() {
            // The buildings of one farm stand on one plot.
            if p.role == TownRole::Farm && !farms.insert((p.street, p.side > 0.0, p.t.to_bits())) {
                continue;
            }
            fronts.entry((p.street, p.side > 0.0)).or_default().push(k);
        }
        let mut keys: Vec<(usize, bool)> = fronts.keys().copied().collect();
        keys.sort_unstable();
        for key in keys {
            let mut on = fronts.remove(&key).unwrap();
            on.sort_by(|a, b| self.placed[*a].t.total_cmp(&self.placed[*b].t));
            let depth = rng.gen_range(deep0..=deep1);
            for (n, &k) in on.iter().enumerate() {
                let p = &self.placed[k];
                let own = self.sets.contains_key(&k);
                let on_green = |q: &Footprint| { let l = q.local(p.foot.centre); l[0].abs() < q.half[0] && l[1].abs() < q.half[1] };
                if !own && matches!(p.role, TownRole::Kiosk | TownRole::Garage | TownRole::TerraceCorner | TownRole::PetrolStation) || !own && p.role == TownRole::Flats && self.greens.iter().any(on_green) {
                    continue;
                }
                let (street, side, half) = (p.street, p.side, self.edge(p.street, p.t));
                let left = n.checked_sub(1).map_or(0.0, |j| { let q = &self.placed[on[j]]; (q.t + q.half + p.t - p.half) * 0.5 }).max(p.t - p.half - MARGIN).max(0.0);
                let right = on.get(n + 1).map_or(self.lengths[street], |j| { let q = &self.placed[*j]; (q.t - q.half + p.t + p.half) * 0.5 }).min(p.t + p.half + MARGIN).min(self.lengths[street]);
                // A car park is a neighbour like any other.
                let lots = || self.lots.iter().filter(|l| l.street == street && l.side == side);
                let left = lots().filter(|l| l.t[0] < p.t).fold(left, |a, l| a.max(l.t[1] + 0.3));
                let right = lots().filter(|l| l.t[0] > p.t).fold(right, |a, l| a.min(l.t[0] - 0.3));
                let (t0, t1) = (left.min(p.t - p.half), right.max(p.t + p.half));
                if own {
                    if let Some(plot) = self.prefab_plot(k, [t0, t1], half + depth) {
                        self.plots.push(plot);
                    }
                    continue;
                }
                // Behind a pavement the fence stands right at its back.
                let verge = if self.walk(street, p.t).is_some() { 0.3 } else { self.g.plots.verge.max(0.3) };
                let d0 = (half + verge).min(p.front.max(half + 0.3));
                let back = if p.role == TownRole::Farm { p.back + 1.0 } else { (half + depth).max(p.back + super::surroundings::ground_behind(p.role)) };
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
                // Where the road bends a little, the front of the plot steps back from it.
                let tries = [0.0f32, 0.5, 1.2].into_iter().filter(|s| *s == 0.0 || d0 + s < p.front - 0.3).flat_map(|s| shapes.iter().map(move |q| (s, *q)));
                for (step, [on_left, on_right, long]) in tries {
                    let d0 = d0 + step;
                    let (a, b) = (p.t - p.half - (p.t - p.half - t0) * on_left, p.t + p.half + (t1 - p.t - p.half) * on_right);
                    let d1 = p.back + 1.5 + (back - p.back - 1.5).max(0.0) * long;
                    let steps = ((b - a) / if bend { 2.5 } else { 9.0 }).ceil().max(1.0) as usize;
                    let row = |d: f32| (0..=steps).map(|k| self.at(street, side, a + (b - a) * k as f32 / steps as f32, d).0).collect::<Vec<_>>();
                    let mut outline = row(d0);
                    let near = outline.len();
                    outline.extend(row(d1).into_iter().rev());
                    if self.plot_free(&outline, k) {
                        self.plots.push(Plot { placed: k, t: [a, b], d: [d0, d1], outline, near });
                        break;
                    }
                }
            }
        }
    }

    /// Whether an outline crosses no other plot, no street and no building of others.
    pub fn plot_free(&self, outline: &[Point], own: usize) -> bool {
        let n = outline.len();
        let edges = || (0..n).map(|k| (outline[k], outline[(k + 1) % n]));
        let inside = |p: Point| crate::shapes::point_in_polygon(outline, p[0], p[1]);
        if !outline.iter().all(|p| self.site.dry(self.w, *p)) {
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
            let touched = s.points.windows(2).any(|l| {
                let from = run;
                run += (l[1][0] - l[0][0]).hypot(l[1][1] - l[0][1]);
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
        let me = &self.placed[own];
        let joined = |p: &Placed| me.role == TownRole::Terrace && (p.role == TownRole::Terrace && p.street == me.street && p.side == me.side || p.role == TownRole::TerraceCorner);
        !self.placed.iter().enumerate().any(|(k, p)| k != own && !joined(p) && !(p.role == TownRole::Farm && self.placed[own].role == TownRole::Farm && p.t == self.placed[own].t && p.street == self.placed[own].street) && touches(&p.foot.grown(-0.6)))
    }

    pub fn finish(mut self) -> Town {
        self.paint_ground();
        self.clear_plants();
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
        let (farms, yards): (Vec<&Plot>, Vec<&Plot>) = self.plots.iter().partition(|p| self.placed[p.placed].role == TownRole::Farm);
        paint(yard, yards.iter().map(|p| p.outline.clone()).chain(self.greens.iter().map(|q| q.corners().to_vec())).collect());
        paint(roadside, farms.iter().map(|p| p.outline.clone()).collect());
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
