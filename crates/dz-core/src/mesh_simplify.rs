//! Fewer triangles for a mesh that keeps its shape: edges are collapsed one by one, the one that
//! moves the surface least first (Garland and Heckbert's quadric error), each into one of its two
//! points, so no new points are made. It stops when the next collapse would move the surface by
//! more than the tolerance.
//!
//! The open edges of the mesh keep their outline: a point on one only moves along it, and the
//! error counts how far that bends it. No triangle is turned over or made flat, and the mesh stays
//! as it was joined (two points with more shared neighbours than the edge between them are not
//! put together).
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};

type V3 = [f64; 3];

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The squared distance to some planes, as a symmetric 4x4 matrix (ten numbers).
#[derive(Clone, Copy, Default)]
struct Quadric([f64; 10]);

impl Quadric {
    /// Of the plane through `p` with the unit normal `n`, `weight` times.
    fn plane(n: V3, p: V3, weight: f64) -> Quadric {
        let d = -dot(n, p);
        let [a, b, c] = n;
        Quadric([a * a, a * b, a * c, a * d, b * b, b * c, b * d, c * c, c * d, d * d].map(|v| v * weight))
    }
    fn add(&mut self, o: &Quadric) {
        for k in 0..10 {
            self.0[k] += o.0[k];
        }
    }
    fn error(&self, p: V3) -> f64 {
        let q = &self.0;
        let [x, y, z] = p;
        (q[0] * x * x + 2.0 * q[1] * x * y + 2.0 * q[2] * x * z + 2.0 * q[3] * x + q[4] * y * y + 2.0 * q[5] * y * z + 2.0 * q[6] * y + q[7] * z * z + 2.0 * q[8] * z + q[9]).max(0.0)
    }
}

/// A collapse waiting its turn: `from` into `to`, as they were at `stamp`.
struct Step {
    cost: f64,
    from: u32,
    to: u32,
    stamp: (u32, u32),
}
impl PartialEq for Step {
    fn eq(&self, o: &Step) -> bool {
        self.cost == o.cost
    }
}
impl Eq for Step {}
impl PartialOrd for Step {
    fn partial_cmp(&self, o: &Step) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Step {
    fn cmp(&self, o: &Step) -> Ordering {
        // The cheapest first.
        o.cost.total_cmp(&self.cost)
    }
}

/// The points that share a triangle with `x`.
fn neighbours(around: &[Vec<usize>], alive: &[bool], tris: &[[u32; 3]], x: usize) -> HashSet<u32> {
    around[x].iter().filter(|&&t| alive[t]).flat_map(|&t| tris[t]).filter(|&w| w as usize != x).collect()
}

/// `triangles` of `points` with fewer triangles, no point of the surface moved by more than
/// about `tolerance`. Returns the points still used and the triangles, in the same winding.
pub fn simplify(points: &[[f32; 3]], triangles: &[[u32; 3]], tolerance: f32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
    let tris = collapse(points, triangles, tolerance);
    // The points left, numbered again.
    let mut index = vec![u32::MAX; points.len()];
    let mut out_points = Vec::new();
    let out_tris = tris
        .iter()
        .map(|tri| {
            tri.map(|w| {
                if index[w as usize] == u32::MAX {
                    index[w as usize] = out_points.len() as u32;
                    out_points.push(points[w as usize]);
                }
                index[w as usize]
            })
        })
        .collect();
    (out_points, out_tris)
}

/// The same, with the triangles left naming the points as given, so whatever goes with a point
/// (texture coordinates, normals) can be looked up.
pub fn collapse(points: &[[f32; 3]], triangles: &[[u32; 3]], tolerance: f32) -> Vec<[u32; 3]> {
    let n = points.len();
    let p: Vec<V3> = points.iter().map(|v| v.map(|c| c as f64)).collect();
    let mut tris: Vec<[u32; 3]> = triangles.to_vec();
    let mut alive = vec![true; tris.len()];
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut q = vec![Quadric::default(); n];
    for (t, tri) in tris.iter().enumerate() {
        let normal = cross(sub(p[tri[1] as usize], p[tri[0] as usize]), sub(p[tri[2] as usize], p[tri[0] as usize]));
        let len = dot(normal, normal).sqrt();
        for &v in tri {
            around[v as usize].push(t);
            if len > 1e-12 {
                q[v as usize].add(&Quadric::plane(normal.map(|c| c / len), p[tri[0] as usize], 1.0));
            }
        }
    }
    let faces_of = |around: &Vec<Vec<usize>>, alive: &Vec<bool>, tris: &Vec<[u32; 3]>, a: u32, b: u32| around[a as usize].iter().filter(|&&t| alive[t] && tris[t].contains(&b)).count();
    // Open edges hold their outline: a steep plane along each, through the edge and upright to
    // its triangle, makes moving off the line cost.
    let mut edges: HashSet<(u32, u32)> = HashSet::new();
    for tri in &tris {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            edges.insert((a.min(b), a.max(b)));
        }
    }
    let mut open = vec![false; n];
    for &(a, b) in &edges {
        if faces_of(&around, &alive, &tris, a, b) == 1 {
            open[a as usize] = true;
            open[b as usize] = true;
            let t = around[a as usize].iter().copied().find(|&t| tris[t].contains(&b)).unwrap();
            let tri = tris[t];
            let face = cross(sub(p[tri[1] as usize], p[tri[0] as usize]), sub(p[tri[2] as usize], p[tri[0] as usize]));
            let side = cross(sub(p[b as usize], p[a as usize]), face);
            let len = dot(side, side).sqrt();
            if len > 1e-12 {
                let edge = Quadric::plane(side.map(|c| c / len), p[a as usize], 10.0);
                q[a as usize].add(&edge);
                q[b as usize].add(&edge);
            }
        }
    }
    let mut stamp = vec![0u32; n];
    let mut heap = BinaryHeap::new();
    let push = |heap: &mut BinaryHeap<Step>, q: &Vec<Quadric>, stamp: &Vec<u32>, a: u32, b: u32| {
        for (from, to) in [(a, b), (b, a)] {
            let mut sum = q[from as usize];
            sum.add(&q[to as usize]);
            heap.push(Step { cost: sum.error(p[to as usize]), from, to, stamp: (stamp[from as usize], stamp[to as usize]) });
        }
    };
    for &(a, b) in &edges {
        push(&mut heap, &q, &stamp, a, b);
    }
    let most = (tolerance as f64).powi(2);
    let mut dead = vec![false; n];
    while let Some(s) = heap.pop() {
        if s.cost > most {
            break;
        }
        let (u, v) = (s.from as usize, s.to as usize);
        if dead[u] || dead[v] || s.stamp != (stamp[u], stamp[v]) {
            continue;
        }
        let shared = faces_of(&around, &alive, &tris, s.from, s.to);
        if shared == 0 {
            continue;
        }
        // A point on an open edge only moves along it.
        if open[u] && !(open[v] && shared == 1) {
            continue;
        }
        // The two points may have no neighbours in common but those of the edge's triangles.
        let (nu, nv) = (neighbours(&around, &alive, &tris, u), neighbours(&around, &alive, &tris, v));
        if nu.intersection(&nv).count() != shared {
            continue;
        }
        // No triangle turned over or flattened.
        let ok = around[u].iter().filter(|&&t| alive[t] && !tris[t].contains(&s.to)).all(|&t| {
            let tri = tris[t];
            let corners = |swap: bool| tri.map(|w| p[if swap && w as usize == u { v } else { w as usize }]);
            let normal = |c: [V3; 3]| cross(sub(c[1], c[0]), sub(c[2], c[0]));
            let (before, after) = (normal(corners(false)), normal(corners(true)));
            let (lb, la) = (dot(before, before).sqrt(), dot(after, after).sqrt());
            la > 1e-10 && dot(before, after) > 0.2 * lb * la
        });
        if !ok {
            continue;
        }
        for t in std::mem::take(&mut around[u]) {
            if !alive[t] {
                continue;
            }
            if tris[t].contains(&s.to) {
                alive[t] = false;
            } else {
                for w in tris[t].iter_mut() {
                    if *w as usize == u {
                        *w = s.to;
                    }
                }
                around[v].push(t);
            }
        }
        around[v].retain(|&t| alive[t]);
        dead[u] = true;
        let qu = q[u];
        q[v].add(&qu);
        stamp[v] += 1;
        for w in neighbours(&around, &alive, &tris, v) {
            push(&mut heap, &q, &stamp, s.to, w);
        }
    }
    tris.iter().zip(&alive).filter(|(_, a)| **a).map(|(t, _)| *t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of `n` by `n` squares over one metre, its heights from `f`.
    fn grid(n: usize, f: impl Fn(f32, f32) -> f32) -> (Vec<[f32; 3]>, Vec<[u32; 3]>) {
        let mut pts = Vec::new();
        for j in 0..=n {
            for i in 0..=n {
                let (x, z) = (i as f32 / n as f32, j as f32 / n as f32);
                pts.push([x, f(x, z), z]);
            }
        }
        let at = |i: usize, j: usize| (j * (n + 1) + i) as u32;
        let mut tris = Vec::new();
        for j in 0..n {
            for i in 0..n {
                tris.push([at(i, j), at(i + 1, j), at(i, j + 1)]);
                tris.push([at(i + 1, j + 1), at(i, j + 1), at(i + 1, j)]);
            }
        }
        (pts, tris)
    }

    fn normal(p: &[[f32; 3]], t: [u32; 3]) -> [f32; 3] {
        let [a, b, c] = t.map(|k| p[k as usize]);
        let (u, v) = ([b[0] - a[0], b[1] - a[1], b[2] - a[2]], [c[0] - a[0], c[1] - a[1], c[2] - a[2]]);
        [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]
    }

    #[test]
    fn a_flat_grid_becomes_two_triangles_with_its_corners() {
        let (p, t) = grid(20, |x, z| 0.5 * x + 0.2 * z);
        let (p2, t2) = simplify(&p, &t, 0.001);
        assert_eq!(t2.len(), 2, "{t2:?}");
        assert_eq!(p2.len(), 4);
        // The corners stay where they were, and the triangles face as before.
        for c in [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0]] {
            assert!(p2.iter().any(|q| (q[0] - c[0]).abs() < 1e-6 && (q[2] - c[1]).abs() < 1e-6));
        }
        assert!(t2.iter().all(|&tri| normal(&p2, tri)[1] < 0.0) == t.iter().all(|&tri| normal(&p, tri)[1] < 0.0));
    }

    #[test]
    fn a_curved_grid_keeps_its_shape_within_the_tolerance() {
        let f = |x: f32, z: f32| 0.3 * ((x * 3.0).sin() + (z * 2.0).cos());
        let (p, t) = grid(40, f);
        let (p2, t2) = simplify(&p, &t, 0.005);
        assert!(t2.len() < t.len() / 3, "{} of {}", t2.len(), t.len());
        // Every point of the surface left lies near the curve: check the middles of the triangles.
        for tri in &t2 {
            let [a, b, c] = tri.map(|k| p2[k as usize]);
            let m = [(a[0] + b[0] + c[0]) / 3.0, (a[1] + b[1] + c[1]) / 3.0, (a[2] + b[2] + c[2]) / 3.0];
            assert!((m[1] - f(m[0], m[2])).abs() < 0.03, "{m:?}");
        }
        // No triangle turned over.
        assert!(t2.iter().all(|&tri| normal(&p2, tri)[1] < 0.0));
    }
}
