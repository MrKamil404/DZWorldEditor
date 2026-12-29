//! Extraction of 3D snapping features (sharp vertices, key edges, dominant faces and sliced
//! ground outline) from a model's mesh or bounding box.
//!
//! Built once on worker threads when a model loads (`ModelLoader`) so snapping during viewport
//! interaction allocates minimally and never inspects raw triangle soups per frame.

use std::collections::HashMap;

/// A 3D edge extracted from a model, in model-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapEdge {
    pub a: [f32; 3],
    pub b: [f32; 3],
}

impl SnapEdge {
    #[inline]
    pub fn mid(&self) -> [f32; 3] {
        [
            (self.a[0] + self.b[0]) * 0.5,
            (self.a[1] + self.b[1]) * 0.5,
            (self.a[2] + self.b[2]) * 0.5,
        ]
    }

    #[inline]
    pub fn len(&self) -> f32 {
        let dx = self.b[0] - self.a[0];
        let dy = self.b[1] - self.a[1];
        let dz = self.b[2] - self.a[2];
        (dx * dx + dy * dy + dz * dz).sqrt()
    }
}

/// A dominant flat face (wall, floor, roof, tabletop) of a model, in model-local coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapFace {
    /// Outward unit normal in model-local space.
    pub normal: [f32; 3],
    /// Centroid of the face in model-local space.
    pub center: [f32; 3],
    /// Four corners of the face's oriented bounding rectangle in model-local space (CCW seen
    /// from outside along `normal`).
    pub quad: [[f32; 3]; 4],
    /// Approximate surface area in square metres.
    pub area: f32,
}

/// An end-to-end connection socket automatically extracted for elongated DayZ models
/// (walls, fences, barriers, sidewalks, rail tracks).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SnapSocket {
    /// Local 3D position of the end midpoint at base height.
    pub pos: [f32; 3],
    /// Outward unit direction along the elongated axis in model-local XZ.
    pub dir: [f32; 3],
}

/// Precomputed 3D and 2D snapping geometry for a model, in model-local coordinates.
#[derive(Clone, Debug, Default)]
pub struct SnapGeometry {
    /// Local axis-aligned bounding box.
    pub min: [f32; 3],
    pub max: [f32; 3],
    /// 2D convex outline taken from the lower body slice (avoids roof eaves, antennas, chimneys).
    pub outline: Vec<[f32; 2]>,
    /// Key 3D vertices (sharp corners + bounding box corners), spatially deduplicated.
    pub vertices: Vec<[f32; 3]>,
    /// Key 3D edges (sharp or boundary edges merged along collinear runs).
    pub edges: Vec<SnapEdge>,
    /// Dominant flat surfaces (walls, floors, roofs) sorted by area descending.
    pub faces: Vec<SnapFace>,
    /// Automatic end-to-end sockets for elongated models (walls, fences, barriers, tracks).
    pub sockets: Vec<SnapSocket>,
}

const MAX_VERTICES: usize = 48;
const MAX_EDGES: usize = 48;
const MAX_FACES: usize = 16;
/// Minimum dihedral angle (degrees) between adjacent triangles to consider an edge "sharp".
const SHARP_ANGLE_DEG: f32 = 35.0;
/// Minimum edge length (metres) to keep as a snapping feature.
const MIN_EDGE_LEN: f32 = 0.15;
/// Minimum face cluster area (m^2) to keep as a dominant face.
const MIN_FACE_AREA: f32 = 0.08;

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn add3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[inline]
fn mul3(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

#[inline]
fn len3(a: [f32; 3]) -> f32 {
    dot3(a, a).sqrt()
}

#[inline]
fn norm3(a: [f32; 3]) -> Option<[f32; 3]> {
    let l = len3(a);
    (l > 1e-6).then(|| [a[0] / l, a[1] / l, a[2] / l])
}

/// Builds an orthonormal tangent frame `(u, v)` perpendicular to unit normal `n`.
fn face_basis(n: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let ref_v = if n[1].abs() < 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
    let u = norm3(cross3(ref_v, n)).unwrap_or([1.0, 0.0, 0.0]);
    let v = cross3(n, u);
    (u, v)
}

/// Quantised spatial key for welding nearly-coincident vertices.
#[inline]
fn quant_key(p: [f32; 3], inv_cell: f32) -> [i32; 3] {
    [
        (p[0] * inv_cell).round() as i32,
        (p[1] * inv_cell).round() as i32,
        (p[2] * inv_cell).round() as i32,
    ]
}

/// Extracts end-to-end sockets when a model's horizontal footprint is elongated (aspect >= 2.2),
/// such as DayZ walls, fences, barriers, pipes, sidewalks and rail tracks.
fn extract_sockets(min: [f32; 3], max: [f32; 3]) -> Vec<SnapSocket> {
    let dx = (max[0] - min[0]).max(0.0);
    let dz = (max[2] - min[2]).max(0.0);
    let mid_x = (min[0] + max[0]) * 0.5;
    let mid_z = (min[2] + max[2]) * 0.5;
    let base_y = min[1];
    if dx >= 0.8 && dx >= dz * 2.2 {
        vec![
            SnapSocket { pos: [min[0], base_y, mid_z], dir: [-1.0, 0.0, 0.0] },
            SnapSocket { pos: [max[0], base_y, mid_z], dir: [1.0, 0.0, 0.0] },
        ]
    } else if dz >= 0.8 && dz >= dx * 2.2 {
        vec![
            SnapSocket { pos: [mid_x, base_y, min[2]], dir: [0.0, 0.0, -1.0] },
            SnapSocket { pos: [mid_x, base_y, max[2]], dir: [0.0, 0.0, 1.0] },
        ]
    } else {
        Vec::new()
    }
}

impl SnapGeometry {
    /// Fallback snapping geometry built solely from a model's axis-aligned bounding box.
    pub fn from_box(min: [f32; 3], max: [f32; 3]) -> Self {
        let corners = [
            [min[0], min[1], min[2]],
            [max[0], min[1], min[2]],
            [max[0], min[1], max[2]],
            [min[0], min[1], max[2]],
            [min[0], max[1], min[2]],
            [max[0], max[1], min[2]],
            [max[0], max[1], max[2]],
            [min[0], max[1], max[2]],
        ];
        let edge_idx = [
            (0, 1), (1, 2), (2, 3), (3, 0), // bottom
            (4, 5), (5, 6), (6, 7), (7, 4), // top
            (0, 4), (1, 5), (2, 6), (3, 7), // verticals
        ];
        let edges = edge_idx
            .iter()
            .map(|&(i, j)| SnapEdge { a: corners[i], b: corners[j] })
            .filter(|e| e.len() >= 1e-3)
            .collect();

        let dx = (max[0] - min[0]).max(0.0);
        let dy = (max[1] - min[1]).max(0.0);
        let dz = (max[2] - min[2]).max(0.0);
        let mid = [
            (min[0] + max[0]) * 0.5,
            (min[1] + max[1]) * 0.5,
            (min[2] + max[2]) * 0.5,
        ];
        let raw_faces = [
            ([1.0, 0.0, 0.0], [max[0], mid[1], mid[2]], [corners[1], corners[2], corners[6], corners[5]], dy * dz),
            ([-1.0, 0.0, 0.0], [min[0], mid[1], mid[2]], [corners[3], corners[0], corners[4], corners[7]], dy * dz),
            ([0.0, 0.0, 1.0], [mid[0], mid[1], max[2]], [corners[2], corners[3], corners[7], corners[6]], dx * dy),
            ([0.0, 0.0, -1.0], [mid[0], mid[1], min[2]], [corners[0], corners[1], corners[5], corners[4]], dx * dy),
            ([0.0, 1.0, 0.0], [mid[0], max[1], mid[2]], [corners[4], corners[5], corners[6], corners[7]], dx * dz),
            ([0.0, -1.0, 0.0], [mid[0], min[1], mid[2]], [corners[0], corners[3], corners[2], corners[1]], dx * dz),
        ];
        let faces = raw_faces
            .into_iter()
            .filter(|(_, _, _, area)| *area > 1e-4)
            .map(|(normal, center, quad, area)| SnapFace { normal, center, quad, area })
            .collect();

        Self {
            min,
            max,
            outline: super::box_outline(min, max),
            vertices: corners.to_vec(),
            edges,
            faces,
            sockets: extract_sockets(min, max),
        }
    }

    /// Extracts 3D snapping features and a base-sliced 2D outline from a triangle mesh.
    pub fn from_mesh(positions: &[[f32; 3]], triangles: &[u32]) -> Self {
        if positions.is_empty() || triangles.len() < 3 {
            return Self::default();
        }
        let (mut mn, mut mx) = ([f32::MAX; 3], [f32::MIN; 3]);
        for &p in positions {
            if !p[0].is_finite() || !p[1].is_finite() || !p[2].is_finite() {
                continue;
            }
            for c in 0..3 {
                mn[c] = mn[c].min(p[c]);
                mx[c] = mx[c].max(p[c]);
            }
        }
        if mn[0] > mx[0] {
            return Self::default();
        }
        let height = (mx[1] - mn[1]).max(0.0);
        let extent = (mx[0] - mn[0]).max(mx[2] - mn[2]).max(height).max(0.1);

        // 1. Base-sliced 2D outline: take vertices from the lower body slice so overhanging roofs,
        // eaves, antennas and chimneys do not bloat wall outlines.
        let slice_top = if height > 3.0 {
            mn[1] + (height * 0.4).clamp(1.2, 2.8)
        } else {
            mx[1] + 0.01
        };
        let mut slice_pts: Vec<[f32; 2]> = positions
            .iter()
            .filter(|p| p[0].is_finite() && p[1].is_finite() && p[2].is_finite() && p[1] <= slice_top)
            .map(|p| [p[0], p[2]])
            .collect();
        if slice_pts.len() < 3 {
            slice_pts = positions
                .iter()
                .filter(|p| p[0].is_finite() && p[2].is_finite())
                .map(|p| [p[0], p[2]])
                .collect();
        }
        let outline = super::hull(&slice_pts);

        // 2. Weld vertices on a fine grid so split UV seams share edges properly.
        let weld_cell = (extent * 0.001).clamp(0.005, 0.02);
        let inv_weld = 1.0 / weld_cell;
        let mut weld_map: HashMap<[i32; 3], u32> = HashMap::with_capacity(positions.len().min(4096));
        let mut welded: Vec<[f32; 3]> = Vec::new();
        let mut remap: Vec<u32> = Vec::with_capacity(positions.len());
        for &p in positions {
            let k = quant_key(p, inv_weld);
            let id = *weld_map.entry(k).or_insert_with(|| {
                let idx = welded.len() as u32;
                welded.push(p);
                idx
            });
            remap.push(id);
        }

        // 3. Gather per-edge adjacent face normals & accumulate planar face clusters.
        let mut edge_normals: HashMap<(u32, u32), Vec<[f32; 3]>> = HashMap::new();
        // Planar cluster key: (quantised normal, quantised plane distance).
        struct PlaneAcc {
            n_sum: [f32; 3],
            area: f32,
            pts: Vec<[f32; 3]>,
        }
        let mut planes: HashMap<([i8; 3], i32), PlaneAcc> = HashMap::new();
        let plane_dist_inv = 1.0 / (extent * 0.015).clamp(0.04, 0.15);

        for tri in triangles.chunks_exact(3) {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 >= remap.len() || i1 >= remap.len() || i2 >= remap.len() {
                continue;
            }
            let (v0, v1, v2) = (remap[i0], remap[i1], remap[i2]);
            if v0 == v1 || v1 == v2 || v2 == v0 {
                continue;
            }
            let (p0, p1, p2) = (welded[v0 as usize], welded[v1 as usize], welded[v2 as usize]);
            let cr = cross3(sub3(p1, p0), sub3(p2, p0));
            let area2 = len3(cr);
            if area2 < 1e-5 {
                continue;
            }
            let n = mul3(cr, 1.0 / area2);
            let area = area2 * 0.5;

            for (a, b) in [(v0, v1), (v1, v2), (v2, v0)] {
                let key = if a < b { (a, b) } else { (b, a) };
                let list = edge_normals.entry(key).or_default();
                if list.len() < 4 {
                    list.push(n);
                }
            }

            // Bin triangle into its planar cluster.
            let nq = [
                (n[0] * 12.0).round().clamp(-12.0, 12.0) as i8,
                (n[1] * 12.0).round().clamp(-12.0, 12.0) as i8,
                (n[2] * 12.0).round().clamp(-12.0, 12.0) as i8,
            ];
            let d = (dot3(n, p0) * plane_dist_inv).round() as i32;
            let acc = planes.entry((nq, d)).or_insert_with(|| PlaneAcc {
                n_sum: [0.0; 3],
                area: 0.0,
                pts: Vec::new(),
            });
            acc.n_sum = add3(acc.n_sum, mul3(n, area));
            acc.area += area;
            if acc.pts.len() < 96 {
                acc.pts.push(p0);
                acc.pts.push(p1);
                acc.pts.push(p2);
            }
        }

        // 4. Collect sharp and boundary edges + sharp corner vertices.
        let cos_sharp = SHARP_ANGLE_DEG.to_radians().cos();
        let mut raw_edges: Vec<(f32, SnapEdge)> = Vec::new();
        let mut vert_valence: HashMap<u32, u16> = HashMap::new();
        for ((a, b), normals) in edge_normals {
            let is_boundary = normals.len() == 1;
            let is_sharp = !is_boundary && normals.iter().enumerate().any(|(i, n1)| {
                normals[i + 1..].iter().any(|n2| dot3(*n1, *n2) < cos_sharp)
            });
            if !is_boundary && !is_sharp {
                continue;
            }
            let e = SnapEdge { a: welded[a as usize], b: welded[b as usize] };
            let l = e.len();
            if l < MIN_EDGE_LEN {
                continue;
            }
            *vert_valence.entry(a).or_insert(0) += 1;
            *vert_valence.entry(b).or_insert(0) += 1;
            raw_edges.push((l, e));
        }

        // Keep the longest/most prominent edges, deduplicating near-duplicates.
        raw_edges.sort_by(|a, b| b.0.total_cmp(&a.0));
        let dedup_dist = (extent * 0.015).clamp(0.03, 0.15);
        let mut edges: Vec<SnapEdge> = Vec::with_capacity(MAX_EDGES);
        for (_, e) in raw_edges {
            if edges.len() >= MAX_EDGES {
                break;
            }
            let dup = edges.iter().any(|o| {
                (len3(sub3(e.a, o.a)) < dedup_dist && len3(sub3(e.b, o.b)) < dedup_dist)
                    || (len3(sub3(e.a, o.b)) < dedup_dist && len3(sub3(e.b, o.a)) < dedup_dist)
            });
            if !dup {
                edges.push(e);
            }
        }

        // 5. Key vertices: prioritize sharp corners with valence >= 2, plus outline & box corners.
        let mut scored_verts: Vec<(u16, [f32; 3])> = vert_valence
            .into_iter()
            .map(|(v, deg)| (deg, welded[v as usize]))
            .collect();
        scored_verts.sort_by(|a, b| b.0.cmp(&a.0));

        let mut vertices: Vec<[f32; 3]> = Vec::with_capacity(MAX_VERTICES);
        let mut push_vert = |p: [f32; 3]| {
            if vertices.len() >= MAX_VERTICES {
                return;
            }
            if !vertices.iter().any(|q| len3(sub3(*q, p)) < dedup_dist) {
                vertices.push(p);
            }
        };
        // Always include outline corners at base height so ground snapping never misses a corner.
        for o in &outline {
            push_vert([o[0], mn[1], o[1]]);
        }
        for (_, p) in scored_verts {
            push_vert(p);
        }
        // Ensure the 8 AABB corners exist as a reliable fallback.
        for x in [mn[0], mx[0]] {
            for y in [mn[1], mx[1]] {
                for z in [mn[2], mx[2]] {
                    push_vert([x, y, z]);
                }
            }
        }

        // 6. Build dominant faces sorted by area.
        let mut face_list: Vec<SnapFace> = Vec::new();
        for (_, acc) in planes {
            if acc.area < MIN_FACE_AREA || acc.pts.len() < 3 {
                continue;
            }
            let Some(n) = norm3(acc.n_sum) else { continue };
            let (u, v) = face_basis(n);
            let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
            let mut d_sum = 0.0;
            for &p in &acc.pts {
                let pu = dot3(p, u);
                let pv = dot3(p, v);
                u0 = u0.min(pu);
                u1 = u1.max(pu);
                v0 = v0.min(pv);
                v1 = v1.max(pv);
                d_sum += dot3(p, n);
            }
            if (u1 - u0) < 0.08 || (v1 - v0) < 0.08 {
                continue;
            }
            let d_avg = d_sum / acc.pts.len() as f32;
            let at = |pu: f32, pv: f32| {
                add3(add3(mul3(n, d_avg), mul3(u, pu)), mul3(v, pv))
            };
            let quad = [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)];
            let center = at((u0 + u1) * 0.5, (v0 + v1) * 0.5);
            face_list.push(SnapFace { normal: n, center, quad, area: acc.area });
        }
        face_list.sort_by(|a, b| b.area.total_cmp(&a.area));
        face_list.truncate(MAX_FACES);

        Self { min: mn, max: mx, outline, vertices, edges, faces: face_list, sockets: extract_sockets(mn, mx) }
    }
}
