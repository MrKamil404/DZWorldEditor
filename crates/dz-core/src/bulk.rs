//! Changes to many objects at once: each by a random amount, or all to the same value.
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::terrain::Heightmap;
use rand::Rng;

/// How far each object may differ from how it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Randomize {
    /// Turned by up to this many degrees either way.
    pub turn: f32,
    /// Its size times a number between these two.
    pub size: [f32; 2],
    /// Moved along the ground by up to this many metres.
    pub shift: f32,
    /// Raised or lowered by up to this many metres.
    pub raise: f32,
}

impl Default for Randomize {
    fn default() -> Self {
        Self { turn: 180.0, size: [1.0, 1.0], shift: 0.0, raise: 0.0 }
    }
}

impl Randomize {
    /// `side` is the size of the map: an object on it is not moved off it.
    pub fn apply(&self, o: &Obj, height: &Heightmap, side: f32, rng: &mut impl Rng) -> Obj {
        let mut n = *o;
        if self.turn > 0.0 {
            n.yaw = (o.yaw + rng.gen_range(-self.turn..=self.turn)).rem_euclid(360.0);
        }
        let [a, b] = self.size;
        n.scale = (o.scale * rng.gen_range(a.min(b)..=a.max(b))).max(0.01);
        if self.shift > 0.0 {
            // Even over the circle, not denser in its middle.
            let (angle, r) = (rng.gen_range(0.0..std::f32::consts::TAU), self.shift * rng.gen::<f32>().sqrt());
            let keep = |v: f32, d: f32| if (0.0..=side).contains(&v) { (v + d).clamp(0.0, side) } else { v + d };
            (n.x, n.z) = (keep(o.x, angle.sin() * r), keep(o.z, angle.cos() * r));
            // At a fixed height it still stands as high over the ground.
            if o.flags & FLAG_ABSOLUTE != 0 {
                n.elevation += height.sample(n.x, n.z) - height.sample(o.x, o.z);
            }
        }
        if self.raise > 0.0 {
            n.elevation += rng.gen_range(-self.raise..=self.raise);
        }
        n
    }
}

/// Values all objects get; what is `None` stays as each has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetAll {
    pub yaw: Option<f32>,
    pub scale: Option<f32>,
    /// Metres of the origin over the ground.
    pub over_ground: Option<f32>,
}

impl SetAll {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub fn apply(&self, o: &Obj, height: &Heightmap) -> Obj {
        let mut n = *o;
        n.yaw = self.yaw.unwrap_or(o.yaw);
        n.scale = self.scale.unwrap_or(o.scale);
        if let Some(h) = self.over_ground {
            n.elevation = if o.flags & FLAG_ABSOLUTE != 0 { height.sample(o.x, o.z) + h } else { h };
        }
        n
    }
}

/// A random part of `ids`, `share` (0 to 1) of them.
pub fn random_part(ids: &[u32], share: f32, rng: &mut impl Rng) -> Vec<u32> {
    let n = (ids.len() as f64 * share.clamp(0.0, 1.0) as f64).round() as usize;
    rand::seq::index::sample(rng, ids.len(), n).into_iter().map(|i| ids[i]).collect()
}

/// The objects in the order they stand along a line: from the one farthest from the middle
/// (an end of a fence or a row of lamps), each time on to the nearest one not yet taken. So a
/// curved row keeps its order, which the numbers of the objects do not. Very large selections
/// are ordered along their longest side instead, which costs far less.
pub fn along_line(points: &[(u32, f32, f32)]) -> Vec<u32> {
    let n = points.len();
    if n < 3 {
        return points.iter().map(|p| p.0).collect();
    }
    let (cx, cz) = points.iter().fold((0.0f64, 0.0f64), |(x, z), p| (x + p.1 as f64, z + p.2 as f64));
    let (cx, cz) = ((cx / n as f64) as f32, (cz / n as f64) as f32);
    let d2 = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2);
    if n > 20_000 {
        let (min_x, max_x) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
        let (min_z, max_z) = points.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.2), b.max(p.2)));
        let by_x = max_x - min_x >= max_z - min_z;
        let mut v = points.to_vec();
        v.sort_by(|a, b| if by_x { a.1.total_cmp(&b.1) } else { a.2.total_cmp(&b.2) });
        return v.into_iter().map(|p| p.0).collect();
    }
    let mut left: Vec<(u32, f32, f32)> = points.to_vec();
    let start = (0..n).max_by(|&a, &b| d2((left[a].1, left[a].2), (cx, cz)).total_cmp(&d2((left[b].1, left[b].2), (cx, cz)))).unwrap_or(0);
    let mut at = left.swap_remove(start);
    let mut out = Vec::with_capacity(n);
    out.push(at.0);
    while !left.is_empty() {
        let next = (0..left.len()).min_by(|&a, &b| d2((left[a].1, left[a].2), (at.1, at.2)).total_cmp(&d2((left[b].1, left[b].2), (at.1, at.2)))).unwrap_or(0);
        at = left.swap_remove(next);
        out.push(at.0);
    }
    out
}

/// Every `n`-th of the objects along their line, starting with the one at `start` (counted
/// from 0, below `n`). With `n` 3 and `start` 1 that is the 2nd, 5th, 8th and so on.
pub fn every_nth(points: &[(u32, f32, f32)], n: usize, start: usize) -> Vec<u32> {
    let n = n.max(1);
    along_line(points).into_iter().skip(start % n).step_by(n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    #[test]
    fn every_nth_follows_a_curved_row() {
        // A half circle of 30 objects whose numbers are shuffled.
        let mut points: Vec<(u32, f32, f32)> = (0..30u32).map(|i| {
            let a = i as f32 / 29.0 * std::f32::consts::PI;
            (i, 100.0 * a.cos(), 100.0 * a.sin())
        }).collect();
        points.reverse();
        points.swap(3, 17);
        points.swap(8, 25);
        let order = along_line(&points);
        assert!(order == (0..30).collect::<Vec<_>>() || order == (0..30).rev().collect::<Vec<_>>(), "{order:?}");
        let mut third = every_nth(&points, 3, 1);
        third.sort();
        assert!(third == vec![1, 4, 7, 10, 13, 16, 19, 22, 25, 28] || third == vec![2, 5, 8, 11, 14, 17, 20, 23, 26, 29], "{third:?}");
        assert_eq!(every_nth(&points, 1, 0).len(), 30);
        assert!(every_nth(&[], 3, 0).is_empty());
    }

    fn object() -> Obj {
        Obj { x: 100.0, z: 2.0, elevation: 0.0, yaw: 350.0, pitch: 0.0, roll: 0.0, scale: 2.0, model: 0, flags: 0 }
    }

    #[test]
    fn random_changes_stay_in_their_ranges() {
        let (h, mut rng) = (Heightmap::new(64, 64, 4.0, 10.0), rand::rngs::StdRng::seed_from_u64(1));
        let r = Randomize { turn: 20.0, size: [0.5, 1.0], shift: 5.0, raise: 1.0 };
        let o = object();
        for _ in 0..500 {
            let n = r.apply(&o, &h, 256.0, &mut rng);
            let turned = (n.yaw - o.yaw + 180.0).rem_euclid(360.0) - 180.0;
            assert!(turned.abs() <= 20.01 && (0.0..360.0).contains(&n.yaw));
            assert!((1.0..=2.0).contains(&n.scale) && n.elevation.abs() <= 1.0);
            assert!((n.x - o.x).hypot(n.z - o.z) <= 5.01 && n.z >= 0.0);
        }
        let none = Randomize { turn: 0.0, ..Default::default() };
        assert_eq!(none.apply(&o, &h, 256.0, &mut rng), o);
    }

    #[test]
    fn objects_at_a_fixed_height_are_set_over_the_ground() {
        let h = Heightmap::new(64, 64, 4.0, 10.0);
        let set = SetAll { over_ground: Some(1.5), scale: Some(1.0), yaw: None };
        let n = set.apply(&object(), &h);
        assert_eq!((n.elevation, n.scale, n.yaw), (1.5, 1.0, 350.0));
        assert_eq!(set.apply(&Obj { flags: FLAG_ABSOLUTE, ..object() }, &h).elevation, 11.5);
    }

    #[test]
    fn a_part_has_each_object_once() {
        let ids: Vec<u32> = (10..110).collect();
        let mut part = random_part(&ids, 0.3, &mut rand::rngs::StdRng::seed_from_u64(2));
        part.sort();
        part.dedup();
        assert_eq!(part.len(), 30);
        assert!(part.iter().all(|id| ids.contains(id)));
        assert!(random_part(&[], 0.5, &mut rand::thread_rng()).is_empty());
    }
}
