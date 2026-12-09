//! The convex hull of points in space: the smallest closed convex part around them, which is
//! what the game's collision (geometry LOD) is made of.
//!
//! Points are added one by one to a first tetrahedron. A point outside takes off every face it
//! sees and closes the hole with faces to itself from the hole's rim.
//!
//! One hull round a bent or hollow piece (an arch, a tube) would fill the space inside it, so
//! [`parts`] cuts such a piece in two again and again where that makes its hulls smallest.

use std::collections::HashSet;

type V = [f64; 3];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V, b: V) -> V {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f64 {
    dot(a, a).sqrt()
}

/// The hull of `points`: the points it keeps and its triangles, each going round so that
/// `(b - a) × (c - a)` points out. `None` when the points do not hold a space (all in one plane).
pub fn hull(points: &[[f32; 3]]) -> Option<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
    let p: Vec<V> = points.iter().map(|q| q.map(f64::from)).collect();
    let (lo, hi) = p.iter().fold(([f64::MAX; 3], [f64::MIN; 3]), |(lo, hi), q| ([0, 1, 2].map(|k| lo[k].min(q[k])), [0, 1, 2].map(|k| hi[k].max(q[k]))));
    let size = len(sub(hi, lo));
    if !(size > 0.0) {
        return None;
    }
    let eps = size * 1e-7;
    // The first tetrahedron: two points far apart, the one furthest from their line, then the
    // one furthest from their plane.
    let a = (0..p.len()).min_by(|&i, &j| p[i][0].total_cmp(&p[j][0]))?;
    let b = (0..p.len()).max_by(|&i, &j| len(sub(p[i], p[a])).total_cmp(&len(sub(p[j], p[a]))))?;
    let ab = sub(p[b], p[a]);
    let c = (0..p.len()).max_by(|&i, &j| len(cross(ab, sub(p[i], p[a]))).total_cmp(&len(cross(ab, sub(p[j], p[a])))))?;
    let n = cross(ab, sub(p[c], p[a]));
    if len(n) < eps * size {
        return None;
    }
    let d = (0..p.len()).max_by(|&i, &j| dot(n, sub(p[i], p[a])).abs().total_cmp(&dot(n, sub(p[j], p[a])).abs()))?;
    if dot(n, sub(p[d], p[a])).abs() / len(n) < eps * 10.0 {
        return None;
    }
    let mut faces: Vec<[usize; 3]> = if dot(n, sub(p[d], p[a])) < 0.0 { vec![[a, b, c], [a, d, b], [b, d, c], [c, d, a]] } else { vec![[a, c, b], [a, b, d], [b, c, d], [c, a, d]] };
    let outside = |f: &[usize; 3], q: V| {
        let n = cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]]));
        dot(n, sub(q, p[f[0]])) > eps * len(n)
    };
    let mut seen: Vec<bool> = Vec::new();
    let mut known: HashSet<(usize, usize)> = HashSet::new();
    let mut edges: Vec<(usize, usize)> = Vec::new();
    let mut kept: Vec<[usize; 3]> = Vec::new();
    for (i, &q) in p.iter().enumerate() {
        if [a, b, c, d].contains(&i) {
            continue;
        }
        seen.clear();
        seen.extend(faces.iter().map(|f| outside(f, q)));
        if !seen.contains(&true) {
            continue;
        }
        // In the order of the faces, so the same points always make the same model.
        known.clear();
        edges.clear();
        kept.clear();
        for (f, &s) in faces.iter().zip(&seen) {
            if s {
                for e in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
                    if known.insert(e) {
                        edges.push(e);
                    }
                }
            } else {
                kept.push(*f);
            }
        }
        // The rim: edges of seen faces whose other side is not seen.
        kept.extend(edges.iter().filter(|(u, v)| !known.contains(&(*v, *u))).map(|&(u, v)| [u, v, i]));
        std::mem::swap(&mut faces, &mut kept);
    }
    let mut index = vec![u32::MAX; p.len()];
    let mut out = Vec::new();
    let tris = faces
        .iter()
        .map(|f| {
            f.map(|k| {
                if index[k] == u32::MAX {
                    index[k] = out.len() as u32;
                    out.push(points[k]);
                }
                index[k]
            })
        })
        .collect();
    Some((out, tris))
}

/// The hull of `points`, or of them made a little thicker downwards when they all lie in one
/// plane.
pub fn solid(points: &[[f32; 3]]) -> Option<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
    hull(points).or_else(|| {
        let mut more = points.to_vec();
        more.extend(points.iter().map(|p| [p[0], p[1] - 0.1, p[2]]));
        hull(&more)
    })
}

/// Most convex parts one piece is cut into.
const MOST_PARTS: usize = 32;
/// A cut is kept when the hulls of both sides together are at most this share of the one hull
/// round them.
const GAIN: f64 = 0.9;
/// Hulls smaller than this, m³, are not cut any more.
const SMALLEST: f64 = 0.25;

/// Closed convex parts round the faces of one piece (each face a polygon): a single hull while
/// that is about as small as it gets, as for a box or a rock; otherwise the piece is cut in two
/// along x, y or z where the hulls of both sides come out smallest, again and again, so the space
/// inside an arch or a tube stays free.
pub fn parts(faces: Vec<Vec<[f32; 3]>>) -> Vec<(Vec<[f32; 3]>, Vec<[u32; 3]>)> {
    let mut out = Vec::new();
    let mut todo = vec![faces];
    while let Some(faces) = todo.pop() {
        let points = corners(&faces);
        let Some(whole) = solid(&points) else { continue };
        if out.len() + todo.len() + 2 <= MOST_PARTS {
            if let Some((a, b)) = best_cut(&faces, &points, volume(&whole.0, &whole.1)) {
                todo.push(a);
                todo.push(b);
                continue;
            }
        }
        out.push(whole);
    }
    out
}

type Faces = Vec<Vec<[f32; 3]>>;

/// The corners of `faces`, each once.
fn corners(faces: &[Vec<[f32; 3]>]) -> Vec<[f32; 3]> {
    let mut seen = HashSet::new();
    faces.iter().flatten().copied().filter(|p| seen.insert(p.map(f32::to_bits))).collect()
}

/// The two sides of the best cut of `faces` whose hull holds `whole` m³, if it is worth it.
fn best_cut(faces: &[Vec<[f32; 3]>], points: &[[f32; 3]], whole: f64) -> Option<(Faces, Faces)> {
    if whole < SMALLEST {
        return None;
    }
    let (lo, hi) = points.iter().fold(([f32::MAX; 3], [f32::MIN; 3]), |(lo, hi), q| ([0, 1, 2].map(|k| lo[k].min(q[k])), [0, 1, 2].map(|k| hi[k].max(q[k]))));
    // Something flat has no inside to keep free.
    if (0..3).any(|k| hi[k] - lo[k] < 0.3) {
        return None;
    }
    let mut best: Option<(f64, Faces, Faces)> = None;
    for k in 0..3 {
        if hi[k] - lo[k] < 0.2 {
            continue;
        }
        for share in [0.25, 0.5, 0.75] {
            let at = lo[k] + (hi[k] - lo[k]) * share;
            let (a, b) = cut(faces, k, at);
            if a.is_empty() || b.is_empty() {
                continue;
            }
            let size = |f: &Faces| solid(&corners(f)).map_or(0.0, |(p, t)| volume(&p, &t));
            let both = size(&a) + size(&b);
            if both < whole * GAIN && best.as_ref().is_none_or(|b| both < b.0) {
                best = Some((both, a, b));
            }
        }
    }
    best.map(|(_, a, b)| (a, b))
}

/// The faces on each side of the plane where coordinate `k` is `at`, cut along it.
fn cut(faces: &[Vec<[f32; 3]>], k: usize, at: f32) -> (Faces, Faces) {
    let (mut below, mut above) = (Vec::new(), Vec::new());
    for f in faces {
        let (mut b, mut a) = (Vec::new(), Vec::new());
        for i in 0..f.len() {
            let (p, q) = (f[i], f[(i + 1) % f.len()]);
            let (dp, dq) = (p[k] - at, q[k] - at);
            if dp <= 0.0 {
                b.push(p);
            }
            if dp >= 0.0 {
                a.push(p);
            }
            if (dp < 0.0 && dq > 0.0) || (dp > 0.0 && dq < 0.0) {
                let s = dp / (dp - dq);
                let x = [0, 1, 2].map(|j| p[j] + (q[j] - p[j]) * s);
                b.push(x);
                a.push(x);
            }
        }
        if b.len() >= 3 {
            below.push(b);
        }
        if a.len() >= 3 {
            above.push(a);
        }
    }
    (below, above)
}

/// The volume of a closed mesh whose triangles go round as [`hull`] gives them.
pub fn volume(points: &[[f32; 3]], triangles: &[[u32; 3]]) -> f64 {
    triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|k| points[k as usize].map(f64::from));
            dot(a, cross(b, c)) / 6.0
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_with_points_inside_is_its_corners() {
        let mut points = Vec::new();
        for x in [0.0, 2.0] {
            for y in [0.0, 3.0] {
                for z in [0.0, 4.0] {
                    points.push([x, y, z]);
                }
            }
        }
        points.push([1.0, 1.0, 1.0]);
        points.push([1.0, 1.5, 2.0]);
        // A point in the middle of a face counts for nothing either.
        points.push([1.0, 0.0, 2.0]);
        let (kept, tris) = hull(&points).unwrap();
        assert_eq!(kept.len(), 8);
        assert_eq!(tris.len(), 12);
        assert!((volume(&kept, &tris) - 24.0).abs() < 1e-6);
        // Closed: every edge is had by two faces, once each way.
        let edges: HashSet<(u32, u32)> = tris.iter().flat_map(|t| [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])]).collect();
        assert!(edges.iter().all(|(a, b)| edges.contains(&(*b, *a))));
    }

    #[test]
    fn a_round_cloud_is_closed_and_flat_points_are_not() {
        let points: Vec<[f32; 3]> = (0..400).map(|i| {
            let (t, u) = (i as f32 * 2.399, (i as f32 + 0.5) / 400.0 * 2.0 - 1.0);
            let r = (1.0 - u * u).sqrt();
            [r * t.cos(), u, r * t.sin()]
        }).collect();
        let (kept, tris) = hull(&points).unwrap();
        let v = volume(&kept, &tris);
        assert!(v > 3.9 && v < 4.19, "{v}");
        // The same points always make the same hull, so a kit made again is the same file.
        for _ in 0..4 {
            assert_eq!(hull(&points).unwrap(), (kept.clone(), tris.clone()));
        }
        assert!(hull(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0]]).is_none());
    }

    /// The faces of a box from `lo` to `hi`.
    fn cube(lo: [f32; 3], hi: [f32; 3]) -> Vec<Vec<[f32; 3]>> {
        let c = |i: usize| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }];
        [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]].iter().map(|f| f.iter().map(|&i| c(i)).collect()).collect()
    }

    #[test]
    fn a_box_stays_one_part_and_an_arch_is_cut_so_its_inside_is_free() {
        let one = parts(cube([0.0; 3], [2.0, 3.0, 4.0]));
        assert_eq!(one.len(), 1);
        assert!((volume(&one[0].0, &one[0].1) - 24.0).abs() < 1e-4);
        // A gate: two posts and a beam over them, 10 m long; under the beam is free.
        let mut gate = cube([-4.0, 0.0, 0.0], [-3.0, 5.0, 10.0]);
        gate.extend(cube([3.0, 0.0, 0.0], [4.0, 5.0, 10.0]));
        gate.extend(cube([-4.0, 5.0, 0.0], [4.0, 6.0, 10.0]));
        let made = parts(gate);
        assert!(made.len() >= 3 && made.len() <= MOST_PARTS, "{}", made.len());
        let total: f64 = made.iter().map(|(p, t)| volume(p, t)).sum();
        // Much less than the 480 m³ of one hull round it all.
        assert!(total > 179.9 && total < 190.0, "{total}");
        // Nothing of it is over the middle of the road under the beam.
        let inside = |p: [f32; 3], (pts, tris): &(Vec<[f32; 3]>, Vec<[u32; 3]>)| {
            tris.iter().all(|t| {
                let [a, b, c] = t.map(|k| pts[k as usize].map(f64::from));
                dot(cross(sub(b, a), sub(c, a)), sub(p.map(f64::from), a)) < 0.0
            })
        };
        for p in [[0.0, 2.5, 5.0], [2.5, 0.5, 1.0], [-2.5, 4.5, 9.0]] {
            assert!(!made.iter().any(|m| inside(p, m)), "{p:?}");
        }
    }
}
