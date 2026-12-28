//! The turned rectangle an object covers on the ground, seen from above.
use crate::model_info::{ModelDb, ModelInfo};
use crate::objects::{Obj, ObjectStore};
use crate::world::World;
use std::collections::HashMap;

pub type Point = [f32; 2];

#[derive(Clone, Copy, Debug)]
pub struct Footprint {
    pub centre: Point,
    /// Unit vectors of the rectangle's own x and z on the map.
    pub axes: [Point; 2],
    pub half: [f32; 2],
}

impl Footprint {
    pub fn new(centre: Point, yaw: f32, half: [f32; 2]) -> Self {
        let (s, c) = yaw.to_radians().sin_cos();
        Self { centre, axes: [[c, -s], [s, c]], half }
    }

    /// The box of a model as the object stands. Its middle may be off the object's origin.
    pub fn of(o: &Obj, info: &ModelInfo) -> Self {
        let (hx, hz) = info.footprint();
        let (cx, cz) = ((info.min[0] + info.max[0]) * 0.5 * o.scale, (info.min[2] + info.max[2]) * 0.5 * o.scale);
        let mut f = Self::new([o.x, o.z], o.yaw, [hx * o.scale, hz * o.scale]);
        f.centre = f.at(cx, cz);
        f
    }

    /// The point `x`, `z` metres from the middle along the rectangle's own axes.
    pub fn at(&self, x: f32, z: f32) -> Point {
        [self.centre[0] + self.axes[0][0] * x + self.axes[1][0] * z, self.centre[1] + self.axes[0][1] * x + self.axes[1][1] * z]
    }

    /// A point of the map along the rectangle's own axes, from its middle.
    pub fn local(&self, p: Point) -> Point {
        let (dx, dz) = (p[0] - self.centre[0], p[1] - self.centre[1]);
        [dx * self.axes[0][0] + dz * self.axes[0][1], dx * self.axes[1][0] + dz * self.axes[1][1]]
    }

    pub fn grown(mut self, by: f32) -> Self {
        self.half = [(self.half[0] + by).max(0.0), (self.half[1] + by).max(0.0)];
        self
    }

    pub fn corners(&self) -> [Point; 4] {
        let [x, z] = self.half;
        [self.at(-x, -z), self.at(x, -z), self.at(x, z), self.at(-x, z)]
    }

    /// Radius of the circle round the middle that holds it.
    pub fn reach(&self) -> f32 {
        self.half[0].hypot(self.half[1])
    }

    pub fn contains(&self, p: Point) -> bool {
        let [x, z] = self.local(p);
        x.abs() <= self.half[0] && z.abs() <= self.half[1]
    }

    /// The room between two rectangles along the axis that parts them best: negative is how
    /// deep they stand in one another.
    pub fn gap(&self, other: &Footprint) -> f32 {
        let d = [other.centre[0] - self.centre[0], other.centre[1] - self.centre[1]];
        let project = |f: &Footprint, a: &Point| f.half[0] * (f.axes[0][0] * a[0] + f.axes[0][1] * a[1]).abs() + f.half[1] * (f.axes[1][0] * a[0] + f.axes[1][1] * a[1]).abs();
        self.axes.iter().chain(&other.axes).map(|a| (d[0] * a[0] + d[1] * a[1]).abs() - project(self, a) - project(other, a)).fold(f32::MIN, f32::max)
    }

    /// Metres from the rectangle to a stretch of line; 0 when they touch.
    pub fn distance_to(&self, a: Point, b: Point) -> f32 {
        let (a, b) = (self.local(a), self.local(b));
        let [hx, hz] = self.half;
        let outside = |p: Point| (p[0].abs() - hx).max(0.0).hypot((p[1].abs() - hz).max(0.0));
        // Clipped to the rectangle, something of the line is left when it runs through.
        let (mut t0, mut t1) = (0.0f32, 1.0f32);
        let mut through = true;
        for (p, q, h) in [(a[0], b[0], hx), (a[1], b[1], hz)] {
            let d = q - p;
            if d.abs() < 1e-6 {
                through &= p.abs() <= h;
                continue;
            }
            let (u, v) = ((-h - p) / d, (h - p) / d);
            t0 = t0.max(u.min(v));
            t1 = t1.min(u.max(v));
        }
        if through && t0 <= t1 {
            return 0.0;
        }
        let corner = |p: Point| crate::footprint::to_segment(p, a, b).0;
        [[-hx, -hz], [hx, -hz], [hx, hz], [-hx, hz]].into_iter().map(corner).chain([outside(a), outside(b)]).fold(f32::MAX, f32::min)
    }
}

/// Distance from a point to a stretch of line, and how far along it (0..1) the nearest point is.
pub fn to_segment(p: Point, a: Point, b: Point) -> (f32, f32) {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / (dx * dx + dz * dz).max(1e-9)).clamp(0.0, 1.0);
    ((a[0] + dx * t - p[0]).hypot(a[1] + dz * t - p[1]), t)
}

/// Metres to a side of the squares [`Solids`] are kept by.
const CELL: f32 = 32.0;

/// Footprints that can be asked for by place.
#[derive(Clone, Default)]
pub struct Solids {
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
        self.near_numbered(f, by).map(|x| x.1)
    }
    /// The same with their places among `items`.
    pub fn near_numbered(&self, f: &Footprint, by: f32) -> impl Iterator<Item = (usize, &Footprint)> + '_ {
        let [x0, z0, x1, z1] = Self::span(f, by);
        (x0..=x1).flat_map(move |x| (z0..=z1).map(move |z| (x, z))).filter_map(|c| self.cells.get(&c)).flatten().map(|i| (*i as usize, &self.items[*i as usize]))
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

/// Whether a model takes up room on the ground: not the parts of roads and pavements, what lies
/// flat, wires in the air and plants of the ground. Of a tree only the trunk counts, so trees
/// are asked for apart ([`crate::check::is_plant`]).
pub fn takes_room(path: &str, info: &ModelInfo) -> bool {
    const FLAT: [&str; 11] = ["\\roads\\", "decal", "sidewalk", "pavement", "garbage_ground", "\\water\\", "wire", "_hv_line", "\\proxy", "clutter", "underground"];
    let p = path.to_ascii_lowercase();
    info.known && info.max[1] - info.min[1] >= 0.25 && !crate::check::is_plant(&p) && (p.contains("barrier") || !FLAT.iter().any(|k| p.contains(k)))
}

/// What stands on a map, with how high it reaches, for new objects to keep off.
#[derive(Clone, Default)]
pub struct Taken {
    solids: Solids,
    heights: Vec<[f32; 2]>,
}

impl Taken {
    /// Everything on the map that takes up room, without the objects `but` names. Trunks of
    /// trees are among it with `trees`.
    pub fn of(w: &World, db: &ModelDb, trees: bool, but: impl Fn(u32) -> bool) -> Self {
        let mut out = Self::default();
        let mut known: HashMap<u32, Option<(ModelInfo, bool)>> = HashMap::new();
        for (_, o) in w.objects.iter().filter(|(id, _)| !but(*id)) {
            let what = known.entry(o.model).or_insert_with(|| {
                let path = w.objects.model_path(o);
                if crate::check::is_plant(path) {
                    let name = path.rsplit('\\').next().unwrap_or("").to_ascii_lowercase();
                    return (trees && name.starts_with("t_")).then(|| (db.get(path), true));
                }
                let info = crate::model_info::shown_box(db, path);
                takes_room(path, &info).then_some((info, false))
            });
            let Some((info, tree)) = what else { continue };
            if o.flags & crate::objects::FLAG_UNDERGROUND != 0 {
                continue;
            }
            let f = if *tree { Footprint::new([o.x, o.z], 0.0, [TRUNK; 2]) } else { Footprint::of(o, info) };
            out.push(f, reach_of(o, info, ObjectStore::origin_y(o, &w.height)));
        }
        out
    }

    pub fn push(&mut self, f: Footprint, heights: [f32; 2]) {
        self.solids.push(f);
        self.heights.push(heights);
    }

    /// Whether something stands closer than `room` metres at one of these heights.
    pub fn hit(&self, f: &Footprint, heights: [f32; 2], room: f32) -> bool {
        self.solids.near_numbered(f, room.max(0.0)).any(|(k, o)| {
            let h = self.heights[k];
            h[1] > heights[0] + 0.05 && h[0] < heights[1] - 0.05 && o.gap(f) < room
        })
    }

    /// Whether an object of `w` would stand clear of all this, without counting it from now on.
    /// What takes up no room itself always does.
    pub fn free(&self, w: &World, db: &ModelDb, o: &Obj, room: f32) -> bool {
        let path = w.objects.model_path(o);
        let info = crate::model_info::shown_box(db, path);
        !takes_room(path, &info) || !self.hit(&Footprint::of(o, &info), reach_of(o, &info, w.height.sample(o.x, o.z) + o.elevation), room)
    }

    /// Like [`Taken::free`], but an object that is free counts from now on.
    pub fn claim(&mut self, w: &World, db: &ModelDb, o: &Obj, room: f32) -> bool {
        let path = w.objects.model_path(o);
        let info = crate::model_info::shown_box(db, path);
        !takes_room(path, &info) || self.stand(o, &info, w.height.sample(o.x, o.z), room)
    }

    /// Whether an object would stand in something, or closer to it than `room`. When it would
    /// not, it counts as standing there from now on.
    pub fn stand(&mut self, o: &Obj, info: &ModelInfo, ground: f32, room: f32) -> bool {
        let (f, h) = (Footprint::of(o, info), reach_of(o, info, ground + o.elevation));
        let free = !self.hit(&f, h, room);
        if free {
            self.push(f, h);
        }
        free
    }
}

/// Half the side of the square a trunk takes.
const TRUNK: f32 = 0.3;

/// From how low to how high an object reaches when its origin is at height `y`.
fn reach_of(o: &Obj, info: &ModelInfo, y: f32) -> [f32; 2] {
    [y + info.min[1] * o.scale, y + info.max[1] * o.scale]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_stands_is_in_the_way_at_its_own_height() {
        let mut t = Taken::default();
        let info = ModelInfo { min: [-2.0, 0.0, -1.0], max: [2.0, 3.0, 1.0], known: true, ..Default::default() };
        let o = |x: f32, y: f32| Obj { x, z: 50.0, elevation: y, yaw: 90.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: 0 };
        assert!(t.stand(&o(50.0, 0.0), &info, 10.0, 0.5));
        assert!(!t.stand(&o(52.2, 0.0), &info, 10.0, 0.5));
        assert!(t.stand(&o(52.2, 3.2), &info, 10.0, 0.5), "it stands over the first one");
        assert!(t.stand(&o(52.6, 0.0), &info, 10.0, 0.5));
    }

    #[test]
    fn rectangles_know_the_room_between_them() {
        let a = Footprint::new([0.0, 0.0], 0.0, [2.0, 1.0]);
        assert!((a.gap(&Footprint::new([6.0, 0.0], 0.0, [1.0, 1.0])) - 3.0).abs() < 1e-4);
        assert!((a.gap(&Footprint::new([6.0, 0.0], 90.0, [1.0, 2.0])) - 2.0).abs() < 1e-4);
        assert!(a.gap(&Footprint::new([2.5, 0.5], 45.0, [1.0, 1.0])) < 0.0);
        assert!(a.contains([1.9, -0.9]) && !a.contains([0.0, 1.1]));
    }

    #[test]
    fn a_line_through_a_rectangle_touches_it() {
        let a = Footprint::new([10.0, 10.0], 30.0, [2.0, 1.0]);
        assert_eq!(a.distance_to([0.0, 10.0], [20.0, 10.0]), 0.0);
        let b = Footprint::new([10.0, 10.0], 0.0, [2.0, 1.0]);
        assert!((b.distance_to([0.0, 14.0], [20.0, 14.0]) - 3.0).abs() < 1e-4);
        assert!((b.distance_to([15.0, 10.0], [20.0, 10.0]) - 3.0).abs() < 1e-4);
    }
}
