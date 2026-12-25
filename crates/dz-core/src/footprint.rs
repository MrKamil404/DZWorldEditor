//! The turned rectangle an object covers on the ground, seen from above.
use crate::model_info::ModelInfo;
use crate::objects::Obj;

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

#[cfg(test)]
mod tests {
    use super::*;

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
