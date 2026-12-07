//! The convex hull of points in space: the smallest closed convex part around them, which is
//! what the game's collision (geometry LOD) is made of.
//!
//! Points are added one by one to a first tetrahedron. A point outside takes off every face it
//! sees and closes the hole with faces to itself from the hole's rim.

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
    for (i, &q) in p.iter().enumerate() {
        if [a, b, c, d].contains(&i) {
            continue;
        }
        let seen: Vec<bool> = faces.iter().map(|f| outside(f, q)).collect();
        if !seen.contains(&true) {
            continue;
        }
        let edges: HashSet<(usize, usize)> = faces.iter().zip(&seen).filter(|(_, s)| **s).flat_map(|(f, _)| [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])]).collect();
        let mut kept: Vec<[usize; 3]> = faces.iter().zip(&seen).filter(|(_, s)| !**s).map(|(f, _)| *f).collect();
        // The rim: edges of seen faces whose other side is not seen.
        kept.extend(edges.iter().filter(|(u, v)| !edges.contains(&(*v, *u))).map(|&(u, v)| [u, v, i]));
        faces = kept;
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
        assert!(hull(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 1.0]]).is_none());
    }
}
