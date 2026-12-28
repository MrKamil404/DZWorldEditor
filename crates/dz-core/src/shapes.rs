//! Vector shapes: polygons, polylines and points, with Terrain Builder and ESRI files.
use crate::tv4l::Cursor;
use crate::world::{World, WorldMeta};
use anyhow::{bail, ensure, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ShapeKind {
    Point,
    Polyline,
    Polygon,
}

impl ShapeKind {
    /// Vertices the shape needs to exist.
    pub fn min_points(self) -> usize {
        match self {
            ShapeKind::Point => 1,
            ShapeKind::Polyline => 2,
            ShapeKind::Polygon => 3,
        }
    }
}

/// Control points of a smooth (spline) shape.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SplineData {
    /// Control points in map metres.
    pub points: Vec<[f32; 2]>,
    /// Optional absolute 3D heights matching `points`. Empty means clinging to the ground.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heights: Vec<f32>,
    /// Samples per control segment (`2..=24`, default 8).
    #[serde(default = "default_spline_steps")]
    pub steps: u8,
    /// Optional cubic Bezier tangent offsets `[in_dx, in_dz, out_dx, out_dz]` per control point.
    /// Empty means smooth tangents are computed automatically from neighbouring points.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub handles: Vec<[f32; 4]>,
}

fn default_spline_steps() -> u8 {
    8
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MapShape {
    pub kind: ShapeKind,
    /// Map metres; a polygon is not closed by repeating its first point.
    /// For a spline shape (`spline.is_some()`), this holds the sampled smooth curve so every
    /// generator, export and older editor version reads the smooth geometry directly.
    pub points: Vec<[f32; 2]>,
    #[serde(default)]
    pub attributes: Vec<(String, String)>,
    /// Holes of a polygon (a clearing in a forest), each a ring like `points`. Written only
    /// when there are any, so older versions read the shape as before, without its holes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<[f32; 2]>>,
    /// Optional absolute elevation (metres) for each point in `points`. Empty means the shape
    /// follows the terrain surface; when set, points can sit above or below ground (e.g. for
    /// underground passages). Written only when present so older versions still open the project.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub heights: Vec<f32>,
    /// Control points when this shape is an editable smooth spline. Written only when present
    /// so older versions still open the project cleanly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spline: Option<SplineData>,
}

/// Computes automatic smooth cubic Bezier tangent offsets `[in_dx, in_dz, out_dx, out_dz]`
/// for each control point of `pts`.
pub fn auto_spline_handles(pts: &[[f32; 2]], closed: bool) -> Vec<[f32; 4]> {
    let n = pts.len();
    if n < 2 {
        return vec![[0.0; 4]; n];
    }
    let mut out = vec![[0.0; 4]; n];
    for i in 0..n {
        let cur = pts[i];
        let prev = if i > 0 {
            Some(pts[i - 1])
        } else if closed {
            Some(pts[n - 1])
        } else {
            None
        };
        let next = if i + 1 < n {
            Some(pts[i + 1])
        } else if closed {
            Some(pts[0])
        } else {
            None
        };
        match (prev, next) {
            (Some(p), Some(q)) => {
                let dx = q[0] - p[0];
                let dz = q[1] - p[1];
                let len = dx.hypot(dz).max(1e-5);
                let (tx, tz) = (dx / len, dz / len);
                let d_in = (cur[0] - p[0]).hypot(cur[1] - p[1]) / 3.0;
                let d_out = (q[0] - cur[0]).hypot(q[1] - cur[1]) / 3.0;
                out[i] = [-tx * d_in, -tz * d_in, tx * d_out, tz * d_out];
            }
            (None, Some(q)) => {
                let d_out = 1.0 / 3.0;
                out[i] = [0.0, 0.0, (q[0] - cur[0]) * d_out, (q[1] - cur[1]) * d_out];
            }
            (Some(p), None) => {
                let d_in = 1.0 / 3.0;
                out[i] = [(p[0] - cur[0]) * d_in, (p[1] - cur[1]) * d_in, 0.0, 0.0];
            }
            (None, None) => {}
        }
    }
    out
}

#[inline]
fn cubic_bezier_2(p0: [f32; 2], c0: [f32; 2], c1: [f32; 2], p1: [f32; 2], t: f32) -> [f32; 2] {
    let u = 1.0 - t;
    let (u2, t2) = (u * u, t * t);
    let (w0, w1, w2, w3) = (u2 * u, 3.0 * u2 * t, 3.0 * u * t2, t2 * t);
    [
        p0[0] * w0 + c0[0] * w1 + c1[0] * w2 + p1[0] * w3,
        p0[1] * w0 + c0[1] * w1 + c1[1] * w2 + p1[1] * w3,
    ]
}

/// Samples a smooth spline through `pts` (and optional `heights`). When `handles` is empty,
/// automatic smooth tangents are used; when non-empty, cubic Bezier handles shape each arc.
pub fn sample_spline_with_handles(
    pts: &[[f32; 2]],
    heights: &[f32],
    handles: &[[f32; 4]],
    closed: bool,
    steps: u8,
) -> (Vec<[f32; 2]>, Vec<f32>) {
    let n = pts.len();
    let has_h = heights.len() == n && n > 0;
    if n < 2 || (closed && n < 3) {
        return (pts.to_vec(), if has_h { heights.to_vec() } else { Vec::new() });
    }
    let steps = steps.clamp(2, 24) as usize;
    let auto;
    let h = if handles.len() == n {
        handles
    } else {
        auto = auto_spline_handles(pts, closed);
        &auto
    };
    let mut out_p = Vec::with_capacity(n * steps + 1);
    let mut out_h = if has_h { Vec::with_capacity(n * steps + 1) } else { Vec::new() };
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let j = (i + 1) % n;
        let p0 = pts[i];
        let p1 = pts[j];
        let c0 = [p0[0] + h[i][2], p0[1] + h[i][3]];
        let c1 = [p1[0] + h[j][0], p1[1] + h[j][1]];
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            out_p.push(cubic_bezier_2(p0, c0, c1, p1, t));
            if has_h {
                let y0 = heights[i];
                let y1 = heights[j];
                // Smoothstep-like cubic height interpolation between control points.
                let st = t * t * (3.0 - 2.0 * t);
                out_h.push(y0 + (y1 - y0) * st);
            }
        }
    }
    if !closed {
        out_p.push(pts[n - 1]);
        if has_h {
            out_h.push(heights[n - 1]);
        }
    }
    (out_p, out_h)
}

/// Samples a smooth spline through `pts` (and optional `heights`) using automatic tangents.
pub fn sample_spline(pts: &[[f32; 2]], heights: &[f32], closed: bool, steps: u8) -> (Vec<[f32; 2]>, Vec<f32>) {
    sample_spline_with_handles(pts, heights, &[], closed, steps)
}

impl MapShape {
    /// User-given name of this shape, stored in `attributes` under `"name"` so older versions
    /// keep it and shape files carry it along.
    pub fn name(&self) -> &str {
        self.attributes.iter().find(|(k, _)| k.eq_ignore_ascii_case("name")).map(|(_, v)| v.as_str()).unwrap_or("")
    }

    /// Sets or clears the user-given name of this shape in `attributes`.
    pub fn set_name(&mut self, name: String) {
        let name = name.trim().to_string();
        if let Some((_, v)) = self.attributes.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("name")) {
            if name.is_empty() {
                self.attributes.retain(|(k, _)| !k.eq_ignore_ascii_case("name"));
            } else {
                *v = name;
            }
        } else if !name.is_empty() {
            self.attributes.push(("name".to_string(), name));
        }
    }

    /// Whether this shape is driven by spline control points.
    pub fn is_spline(&self) -> bool {
        self.spline.as_ref().is_some_and(|s| !s.points.is_empty())
    }

    /// Recomputes `points` (and `heights`) from `spline` when this shape is a spline.
    pub fn rebuild_spline(&mut self) {
        let Some(sp) = &self.spline else { return };
        if sp.points.is_empty() || self.kind == ShapeKind::Point {
            return;
        }
        let closed = self.kind == ShapeKind::Polygon;
        let (pts, hs) = sample_spline_with_handles(&sp.points, &sp.heights, &sp.handles, closed, sp.steps);
        self.points = pts;
        self.heights = hs;
    }

    /// World-space XZ position of the incoming (`out == false`) or outgoing (`out == true`)
    /// Bezier tangent handle at control point `i`. Returns `None` for open polyline endpoints
    /// on the missing side or non-spline shapes.
    pub fn spline_handle_world(&self, i: usize, out: bool) -> Option<[f32; 2]> {
        let sp = self.spline.as_ref().filter(|s| !s.points.is_empty())?;
        let n = sp.points.len();
        if i >= n || n < 2 {
            return None;
        }
        let closed = self.kind == ShapeKind::Polygon;
        if !closed && ((!out && i == 0) || (out && i + 1 == n)) {
            return None;
        }
        let h = if sp.handles.len() == n {
            sp.handles[i]
        } else {
            auto_spline_handles(&sp.points, closed)[i]
        };
        let p = sp.points[i];
        Some(if out { [p[0] + h[2], p[1] + h[3]] } else { [p[0] + h[0], p[1] + h[1]] })
    }

    /// Moves the incoming (`out == false`) or outgoing (`out == true`) Bezier tangent handle of
    /// control point `i` to `world_pos`. Unless `break_corner` is true, keeps the opposite handle
    /// aligned smoothly (preserving its length).
    pub fn set_spline_handle(&mut self, i: usize, out: bool, world_pos: [f32; 2], break_corner: bool) {
        let closed = self.kind == ShapeKind::Polygon;
        let Some(sp) = self.spline.as_mut().filter(|s| !s.points.is_empty()) else { return };
        let n = sp.points.len();
        if i >= n {
            return;
        }
        if sp.handles.len() != n {
            sp.handles = auto_spline_handles(&sp.points, closed);
        }
        let p = sp.points[i];
        let dx = world_pos[0] - p[0];
        let dz = world_pos[1] - p[1];
        if out {
            sp.handles[i][2] = dx;
            sp.handles[i][3] = dz;
            if !break_corner {
                let len = dx.hypot(dz);
                let opp_len = sp.handles[i][0].hypot(sp.handles[i][1]);
                if len > 1e-4 && opp_len > 1e-4 {
                    sp.handles[i][0] = -dx / len * opp_len;
                    sp.handles[i][1] = -dz / len * opp_len;
                }
            }
        } else {
            sp.handles[i][0] = dx;
            sp.handles[i][1] = dz;
            if !break_corner {
                let len = dx.hypot(dz);
                let opp_len = sp.handles[i][2].hypot(sp.handles[i][3]);
                if len > 1e-4 && opp_len > 1e-4 {
                    sp.handles[i][2] = -dx / len * opp_len;
                    sp.handles[i][3] = -dz / len * opp_len;
                }
            }
        }
        self.rebuild_spline();
    }

    /// Resets custom tangent handles back to automatic smooth curves.
    pub fn reset_spline_handles(&mut self) {
        if let Some(sp) = &mut self.spline {
            sp.handles.clear();
        }
        self.rebuild_spline();
    }

    /// Turns a regular polygon or polyline into a smooth spline using its current vertices as
    /// control points.
    pub fn convert_to_spline(&mut self, steps: u8) {
        if self.kind == ShapeKind::Point || self.is_spline() {
            return;
        }
        self.spline = Some(SplineData {
            points: self.points.clone(),
            heights: self.heights.clone(),
            steps: steps.clamp(2, 24),
            handles: Vec::new(),
        });
        self.rebuild_spline();
    }

    /// Freezes the sampled spline curve into ordinary editable vertices.
    pub fn bake_spline(&mut self) {
        self.spline = None;
    }

    /// Points shown as editable handles: control points for a spline, or `points` otherwise.
    pub fn edit_points(&self) -> &[[f32; 2]] {
        match &self.spline {
            Some(sp) if !sp.points.is_empty() => &sp.points,
            _ => &self.points,
        }
    }

    /// Whether the editable points carry explicit 3D heights.
    pub fn edit_has_heights(&self) -> bool {
        match &self.spline {
            Some(sp) if !sp.points.is_empty() => !sp.heights.is_empty(),
            _ => !self.heights.is_empty(),
        }
    }

    /// Elevation of editable point `i` in metres.
    pub fn edit_point_y(&self, i: usize, height: &crate::terrain::Heightmap) -> f32 {
        if let Some(sp) = self.spline.as_ref().filter(|s| !s.points.is_empty()) {
            if let Some(&y) = sp.heights.get(i) {
                if y.is_finite() {
                    return y;
                }
            }
            return sp.points.get(i).map_or(0.0, |p| height.sample(p[0], p[1]));
        }
        self.point_y(i, height)
    }

    /// Populates explicit 3D heights on the editable points (and rebuilds the spline if needed).
    pub fn ensure_edit_heights(&mut self, height: &crate::terrain::Heightmap) {
        if let Some(sp) = self.spline.as_mut().filter(|s| !s.points.is_empty()) {
            if sp.heights.len() < sp.points.len() {
                let start = sp.heights.len();
                for p in &sp.points[start..] {
                    sp.heights.push(height.sample(p[0], p[1]));
                }
            } else if sp.heights.len() > sp.points.len() {
                sp.heights.truncate(sp.points.len());
            }
            self.rebuild_spline();
        } else {
            self.ensure_heights(height);
        }
    }

    /// Translates the whole shape (including spline control points and holes) in XZ.
    pub fn translate(&mut self, dx: f32, dz: f32) {
        for p in &mut self.points {
            p[0] += dx;
            p[1] += dz;
        }
        for h in &mut self.holes {
            for p in h {
                p[0] += dx;
                p[1] += dz;
            }
        }
        if let Some(sp) = &mut self.spline {
            for p in &mut sp.points {
                p[0] += dx;
                p[1] += dz;
            }
        }
    }

    /// Offsets the 3D elevation of every point in the shape.
    pub fn offset_heights(&mut self, dy: f32, height: &crate::terrain::Heightmap) {
        if self.is_spline() {
            self.ensure_edit_heights(height);
            if let Some(sp) = &mut self.spline {
                for y in &mut sp.heights {
                    *y += dy;
                }
            }
            self.rebuild_spline();
        } else {
            self.ensure_heights(height);
            for y in &mut self.heights {
                *y += dy;
            }
        }
    }

    /// Moves editable point `i` by `(dx, dz)` and updates the sampled curve if this is a spline.
    pub fn move_edit_point(&mut self, i: usize, dx: f32, dz: f32) {
        if let Some(sp) = self.spline.as_mut().filter(|s| !s.points.is_empty()) {
            if let Some(p) = sp.points.get_mut(i) {
                p[0] += dx;
                p[1] += dz;
                self.rebuild_spline();
            }
        } else if let Some(p) = self.points.get_mut(i) {
            p[0] += dx;
            p[1] += dz;
        }
    }

    /// Sets editable point `i`'s XZ position and updates the sampled curve if this is a spline.
    pub fn set_edit_point(&mut self, i: usize, p: [f32; 2]) {
        if let Some(sp) = self.spline.as_mut().filter(|s| !s.points.is_empty()) {
            if let Some(slot) = sp.points.get_mut(i) {
                *slot = p;
                self.rebuild_spline();
            }
        } else if let Some(slot) = self.points.get_mut(i) {
            *slot = p;
        }
    }

    /// Sets editable point `i`'s explicit 3D height and updates the sampled curve if this is a spline.
    pub fn set_edit_height(&mut self, i: usize, y: f32, height: &crate::terrain::Heightmap) {
        self.ensure_edit_heights(height);
        if let Some(sp) = self.spline.as_mut().filter(|s| !s.points.is_empty()) {
            if let Some(slot) = sp.heights.get_mut(i) {
                *slot = y;
                self.rebuild_spline();
            }
        } else if let Some(slot) = self.heights.get_mut(i) {
            *slot = y;
        }
    }

    /// Whether a point lies inside the polygon and outside its holes.
    pub fn contains(&self, x: f32, z: f32) -> bool {
        point_in_polygon(&self.points, x, z) && !self.holes.iter().any(|h| point_in_polygon(h, x, z))
    }

    /// Whether this shape has explicit per-point 3D elevations instead of clinging to the ground.
    pub fn has_heights(&self) -> bool {
        !self.heights.is_empty()
    }

    /// Elevation of vertex `i` in metres: its explicit height when set, otherwise the ground height.
    pub fn point_y(&self, i: usize, height: &crate::terrain::Heightmap) -> f32 {
        if let Some(&y) = self.heights.get(i) {
            if y.is_finite() {
                return y;
            }
        }
        self.points.get(i).map_or(0.0, |p| height.sample(p[0], p[1]))
    }

    /// Populates `heights` from the terrain for any missing vertices so individual points can be
    /// raised or sunk independently.
    pub fn ensure_heights(&mut self, height: &crate::terrain::Heightmap) {
        if self.heights.len() < self.points.len() {
            let start = self.heights.len();
            for p in &self.points[start..] {
                self.heights.push(height.sample(p[0], p[1]));
            }
        } else if self.heights.len() > self.points.len() {
            self.heights.truncate(self.points.len());
        }
    }

    /// Returns the shape to clinging to the terrain surface.
    pub fn snap_to_ground(&mut self) {
        self.heights.clear();
        if let Some(sp) = &mut self.spline {
            sp.heights.clear();
        }
    }

    /// Inserts an editable point at `idx`, keeping heights and sampled spline points aligned.
    pub fn insert_point(&mut self, idx: usize, p: [f32; 2], y: Option<f32>, height: &crate::terrain::Heightmap) {
        if self.is_spline() {
            let use_h = self.edit_has_heights() || y.is_some();
            if use_h {
                self.ensure_edit_heights(height);
            }
            if let Some(sp) = &mut self.spline {
                let idx = idx.min(sp.points.len());
                if use_h {
                    let py = y.unwrap_or_else(|| height.sample(p[0], p[1]));
                    sp.heights.insert(idx, py);
                }
                let had_handles = !sp.handles.is_empty();
                sp.points.insert(idx, p);
                if had_handles {
                    let auto = auto_spline_handles(&sp.points, self.kind == ShapeKind::Polygon);
                    sp.handles.insert(idx, auto[idx]);
                }
            }
            self.rebuild_spline();
            return;
        }
        let idx = idx.min(self.points.len());
        if !self.heights.is_empty() || y.is_some() {
            self.ensure_heights(height);
            let py = y.unwrap_or_else(|| height.sample(p[0], p[1]));
            self.heights.insert(idx, py);
        }
        self.points.insert(idx, p);
    }

    /// Removes editable point `idx`, keeping heights and sampled spline points aligned.
    pub fn remove_point(&mut self, idx: usize) {
        if self.is_spline() {
            if let Some(sp) = &mut self.spline {
                if idx < sp.points.len() {
                    sp.points.remove(idx);
                    if idx < sp.heights.len() {
                        sp.heights.remove(idx);
                    }
                    if idx < sp.handles.len() {
                        sp.handles.remove(idx);
                    }
                }
            }
            self.rebuild_spline();
            return;
        }
        if idx < self.points.len() {
            self.points.remove(idx);
            if idx < self.heights.len() {
                self.heights.remove(idx);
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ShapeLayer {
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    pub shapes: Vec<MapShape>,
}

fn yes() -> bool {
    true
}

/// A shape as read from a file, in the file's own coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct RawShape {
    pub kind: ShapeKind,
    pub points: Vec<[f64; 2]>,
    pub attributes: Vec<(String, String)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawLayer {
    pub name: String,
    pub visible: bool,
    pub shapes: Vec<RawShape>,
}

/// The area inside a ring, whichever way it runs.
pub fn ring_area(ring: &[[f32; 2]]) -> f32 {
    (0..ring.len()).map(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum::<f32>().abs() * 0.5
}

pub fn point_in_polygon(ring: &[[f32; 2]], x: f32, z: f32) -> bool {
    let mut inside = false;
    let mut j = ring.len().wrapping_sub(1);
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[j]);
        if (a[1] > z) != (b[1] > z) && x < (b[0] - a[0]) * (z - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
        j = i;
    }
    inside
}

const INDEX_CELL: f32 = 256.0;

/// Quick "is this point inside any polygon" over a whole layer.
#[derive(Clone, Default)]
pub struct PolygonIndex {
    rings: Vec<Vec<[f32; 2]>>,
    holes: Vec<Vec<Vec<[f32; 2]>>>,
    grid: HashMap<(i32, i32), Vec<u32>>,
}

impl PolygonIndex {
    pub fn new(layer: &ShapeLayer) -> Self {
        let mut out = Self::default();
        for s in layer.shapes.iter().filter(|s| s.kind == ShapeKind::Polygon && s.points.len() >= 3) {
            out.add(s.points.clone(), s.holes.clone());
        }
        out
    }
    /// An index of plain rings, for [`Self::first`].
    pub fn of_rings<'a>(rings: impl IntoIterator<Item = &'a Vec<[f32; 2]>>) -> Self {
        let mut out = Self::default();
        rings.into_iter().for_each(|r| out.add(r.clone(), Vec::new()));
        out
    }
    fn add(&mut self, ring: Vec<[f32; 2]>, holes: Vec<Vec<[f32; 2]>>) {
        let cell = |v: f32| (v / INDEX_CELL).floor() as i32;
        let id = self.rings.len() as u32;
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &ring {
            (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
        }
        for gz in cell(z0)..=cell(z1) {
            for gx in cell(x0)..=cell(x1) {
                self.grid.entry((gx, gz)).or_default().push(id);
            }
        }
        self.rings.push(ring);
        self.holes.push(holes);
    }
    pub fn is_empty(&self) -> bool {
        self.rings.is_empty()
    }
    pub fn contains(&self, x: f32, z: f32) -> bool {
        self.first(x, z).is_some()
    }
    /// The first of the polygons that has the point in it, by its place among them.
    pub fn first(&self, x: f32, z: f32) -> Option<usize> {
        let key = ((x / INDEX_CELL).floor() as i32, (z / INDEX_CELL).floor() as i32);
        self.grid.get(&key)?.iter().map(|i| *i as usize).find(|i| point_in_polygon(&self.rings[*i], x, z) && !self.holes[*i].iter().any(|h| point_in_polygon(h, x, z)))
    }
}

// ---- Terrain Builder

fn skip_value(c: &mut Cursor, ty: u8) -> Result<()> {
    match ty {
        0x0b => {
            let n = c.u16()? as usize;
            c.take(n)?;
        }
        0x05..=0x08 | 0x0a => {
            c.take(4)?;
        }
        0x01 | 0x09 => {
            c.take(1)?;
        }
        0x14 => {
            c.take(8)?;
        }
        0x15 => {
            let n = c.u8()? as usize;
            c.take(n * 8)?;
        }
        0x0c | 0x0d => {
            let n = c.u32()? as usize;
            c.take(n)?;
        }
        t => bail!("Unknown field type {t} in shape file"),
    }
    Ok(())
}

fn read_vertices(c: &mut Cursor, names: &HashMap<u16, String>) -> Result<Vec<[f64; 2]>> {
    c.u32()?;
    let count = c.u32()? as usize;
    let mut out = Vec::with_capacity(count.min(1 << 20));
    for _ in 0..count {
        c.take(3)?;
        let len = c.u32()? as usize;
        let end = c.p + len;
        c.take(6)?;
        while c.p < end {
            let tag = c.u16()?;
            let ty = c.u8()?;
            if ty == 0x15 && names.get(&tag).map(String::as_str) == Some("center") {
                let n = c.u8()? as usize;
                ensure!(n >= 2, "Damaged shape vertex");
                let (x, z) = (c.f64()?, c.f64()?);
                c.take((n - 2) * 8)?;
                out.push([x, z]);
            } else {
                skip_value(c, ty)?;
            }
        }
        ensure!(c.p == end, "Damaged shape vertex");
    }
    Ok(out)
}

/// Reads a Terrain Builder area layer (`.tv4s`).
pub fn parse_tv4s(b: &[u8]) -> Result<RawLayer> {
    let mut c = Cursor { b, p: 0 };
    ensure!(c.take(4)? == b"ALB1", "Not a Terrain Builder shape file");
    c.take(12)?;
    let names = c.dictionary()?;
    let classes = c.dictionary()?;
    c.take(6)?;
    let mut out = RawLayer { visible: true, ..Default::default() };
    while c.p < b.len() {
        let tag = c.u16()?;
        let ty = c.u8()?;
        let name = names.get(&tag).map(String::as_str).unwrap_or("");
        match (name, ty) {
            ("mname", 0x0b) => {
                let n = c.u16()? as usize;
                out.name = String::from_utf8_lossy(c.take(n)?).into_owned();
            }
            ("mbVisible", 0x09) => out.visible = c.u8()? != 0,
            ("mareas", 0x0c) => {
                c.u32()?;
                for _ in 0..c.u32()? {
                    c.take(3)?;
                    let len = c.u32()? as usize;
                    let end = c.p + len;
                    let class = classes.get(&c.u16()?).map(String::as_str).unwrap_or("");
                    c.take(4)?;
                    let kind = match class {
                        "CPointArea" => Some(ShapeKind::Point),
                        "CPolylineArea" => Some(ShapeKind::Polyline),
                        "CPolygonalArea" => Some(ShapeKind::Polygon),
                        _ => None,
                    };
                    let (mut points, mut deleted) = (Vec::new(), false);
                    while c.p < end {
                        let tag = c.u16()?;
                        let ty = c.u8()?;
                        match (names.get(&tag).map(String::as_str).unwrap_or(""), ty) {
                            ("mpVertices", 0x0c) => points = read_vertices(&mut c, &names)?,
                            ("mdeleted", 0x01 | 0x09) => deleted = c.u8()? != 0,
                            _ => skip_value(&mut c, ty)?,
                        }
                    }
                    ensure!(c.p == end, "Damaged shape record");
                    if let Some(kind) = kind.filter(|k| !deleted && points.len() >= k.min_points()) {
                        out.shapes.push(RawShape { kind, points, attributes: Vec::new() });
                    }
                }
            }
            _ => skip_value(&mut c, ty)?,
        }
    }
    Ok(out)
}

// ---- ESRI shapefile

fn le32(b: &[u8], p: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(b.get(p..p + 4).context("Truncated shapefile")?.try_into()?))
}

fn point_at(b: &[u8], p: usize) -> Result<[f64; 2]> {
    let v = b.get(p..p + 16).context("Truncated shapefile")?;
    Ok([f64::from_le_bytes(v[..8].try_into()?), f64::from_le_bytes(v[8..].try_into()?)])
}

/// Shoelace sum; negative for clockwise rings, which is how outer rings are stored.
fn signed_area(ring: &[[f64; 2]]) -> f64 {
    (0..ring.len()).map(|i| { let (a, b) = (ring[i], ring[(i + 1) % ring.len()]); a[0] * b[1] - b[0] * a[1] }).sum::<f64>() * 0.5
}

fn parse_dbf(b: &[u8]) -> Result<Vec<Vec<(String, String)>>> {
    ensure!(b.len() > 32, "Truncated attribute table");
    let records = le32(b, 4)? as usize;
    let header = u16::from_le_bytes(b[8..10].try_into()?) as usize;
    let size = u16::from_le_bytes(b[10..12].try_into()?) as usize;
    let mut fields = Vec::new();
    let mut p = 32;
    while p + 32 <= header && b[p] != 0x0d {
        let raw = &b[p..p + 11];
        let name = String::from_utf8_lossy(&raw[..raw.iter().position(|c| *c == 0).unwrap_or(11)]).into_owned();
        fields.push((name, b[p + 16] as usize));
        p += 32;
    }
    let mut out = Vec::with_capacity(records);
    for r in 0..records {
        let Some(row) = b.get(header + r * size..header + (r + 1) * size) else { break };
        let (mut q, mut attrs) = (1, Vec::with_capacity(fields.len()));
        for (name, len) in &fields {
            let text: String = row.get(q..q + len).unwrap_or(&[]).iter().map(|c| *c as char).collect();
            attrs.push((name.clone(), text.trim().to_string()));
            q += len;
        }
        out.push(attrs);
    }
    Ok(out)
}

/// Reads an ESRI shapefile; `attributes` is the matching `.dbf`, when there is one.
pub fn parse_shp(b: &[u8], attributes: Option<&[u8]>) -> Result<Vec<RawShape>> {
    ensure!(b.len() >= 100 && b[..4] == [0, 0, 0x27, 0x0a], "Not a shapefile");
    let table = attributes.and_then(|d| parse_dbf(d).ok()).unwrap_or_default();
    let mut out = Vec::new();
    let (mut p, mut record) = (100, 0);
    while p + 8 <= b.len() {
        let words = u32::from_be_bytes(b[p + 4..p + 8].try_into()?) as usize;
        let body = b.get(p + 8..p + 8 + words * 2).context("Truncated shapefile")?;
        p += 8 + words * 2;
        let attrs = table.get(record).cloned().unwrap_or_default();
        record += 1;
        if body.len() < 4 {
            continue;
        }
        match le32(body, 0)? {
            1 | 11 | 21 => out.push(RawShape { kind: ShapeKind::Point, points: vec![point_at(body, 4)?], attributes: attrs }),
            t @ (3 | 13 | 23 | 5 | 15 | 25) => {
                let (parts, total) = (le32(body, 36)? as usize, le32(body, 40)? as usize);
                let polygon = matches!(t, 5 | 15 | 25);
                let first = 44 + parts * 4;
                for k in 0..parts {
                    let a = le32(body, 44 + k * 4)? as usize;
                    let e = if k + 1 < parts { le32(body, 44 + (k + 1) * 4)? as usize } else { total };
                    ensure!(a <= e && e <= total, "Damaged shapefile part");
                    let mut points = Vec::with_capacity(e - a);
                    for i in a..e {
                        points.push(point_at(body, first + i * 16)?);
                    }
                    if polygon {
                        if points.len() > 1 && points.first() == points.last() {
                            points.pop();
                        }
                        // Counter-clockwise rings are holes, which areas here do not model.
                        if parts > 1 && signed_area(&points) > 0.0 {
                            continue;
                        }
                    }
                    let kind = if polygon { ShapeKind::Polygon } else { ShapeKind::Polyline };
                    if points.len() >= kind.min_points() {
                        out.push(RawShape { kind, points, attributes: attrs.clone() });
                    }
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn stem(path: &Path) -> String {
    path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "Shapes".into())
}

/// Loads a `.tv4s` or `.shp` by its extension.
pub fn load(path: &Path) -> Result<RawLayer> {
    let bytes = std::fs::read(path).with_context(|| path.display().to_string())?;
    let shp = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shp"));
    let mut layer = if shp {
        let dbf = std::fs::read(path.with_extension("dbf")).ok();
        RawLayer { name: stem(path), visible: true, shapes: parse_shp(&bytes, dbf.as_deref()).with_context(|| path.display().to_string())? }
    } else {
        parse_tv4s(&bytes).with_context(|| path.display().to_string())?
    };
    if layer.name.is_empty() {
        layer.name = stem(path);
    }
    Ok(layer)
}

/// Offset of the file's frame: the project's first, then the usual ones.
pub fn frame_offset(points: &[[f64; 2]], meta: &WorldMeta) -> Option<(f64, f64)> {
    if points.is_empty() {
        return Some((meta.easting, meta.northing));
    }
    let size = meta.size_m() as f64;
    let inside = |ex: f64, ey: f64| {
        let n = points.iter().filter(|p| (-size * 0.05..=size * 1.05).contains(&(p[0] - ex)) && (-size * 0.05..=size * 1.05).contains(&(p[1] - ey))).count();
        n as f64 >= points.len() as f64 * 0.9
    };
    [(meta.easting, meta.northing), (200_000.0, 0.0), (0.0, 0.0), (meta.easting, 0.0)].into_iter().find(|(x, y)| inside(*x, *y))
}

/// Converts file layers to map metres and appends them. Returns how many shapes were added.
pub fn add_layers(w: &mut World, layers: Vec<RawLayer>) -> (usize, Option<String>) {
    let sample: Vec<[f64; 2]> = layers.iter().flat_map(|l| l.shapes.iter().flat_map(|s| s.points.iter().copied())).take(20_000).collect();
    let (offset, warning) = match frame_offset(&sample, &w.meta) {
        Some(o) => (o, None),
        None => ((w.meta.easting, w.meta.northing), Some("Shape coordinates do not match the map frame; check the easting and northing in the project settings.".to_string())),
    };
    let mut total = 0;
    for l in layers {
        total += l.shapes.len();
        let shapes = l.shapes.into_iter().map(|s| MapShape {
            holes: Vec::new(),
            heights: Vec::new(),
            spline: None,
            kind: s.kind,
            points: s.points.iter().map(|p| [(p[0] - offset.0) as f32, (p[1] - offset.1) as f32]).collect(),
            attributes: s.attributes,
        }).collect();
        w.shape_layers.push(ShapeLayer { name: l.name, visible: l.visible, shapes });
    }
    (total, warning)
}

/// A layer name as a file name. Letters of every alphabet stay, or layers named in Cyrillic
/// would all become underscores and overwrite each other's files.
fn safe_name(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() { "shapes".into() } else { s }
}

fn write_dbf(shapes: &[&MapShape]) -> Vec<u8> {
    let mut columns: BTreeSet<String> = shapes.iter().flat_map(|s| s.attributes.iter().map(|(k, _)| k.chars().take(10).collect::<String>())).collect();
    // The format needs at least one column.
    columns.insert("ID".into());
    let columns: Vec<String> = columns.into_iter().take(250).collect();
    const WIDTH: usize = 64;
    let size = 1 + columns.len() * WIDTH;
    let header = 32 + columns.len() * 32 + 1;
    let mut b = vec![0u8; 32];
    b[0] = 3;
    b[1..4].copy_from_slice(&[126, 1, 1]);
    b[4..8].copy_from_slice(&(shapes.len() as u32).to_le_bytes());
    b[8..10].copy_from_slice(&(header as u16).to_le_bytes());
    b[10..12].copy_from_slice(&(size as u16).to_le_bytes());
    for c in &columns {
        let mut f = [0u8; 32];
        f[..c.len().min(10)].copy_from_slice(&c.as_bytes()[..c.len().min(10)]);
        f[11] = b'C';
        f[16] = WIDTH as u8;
        b.extend_from_slice(&f);
    }
    b.push(0x0d);
    for (i, s) in shapes.iter().enumerate() {
        b.push(b' ');
        for c in &columns {
            let value = s.attributes.iter().find(|(k, _)| k.chars().take(10).eq(c.chars())).map(|(_, v)| v.clone()).unwrap_or_else(|| if c == "ID" { (i + 1).to_string() } else { String::new() });
            let mut cell = [b' '; WIDTH];
            for (k, ch) in value.chars().take(WIDTH).enumerate() {
                cell[k] = if ch.is_ascii() { ch as u8 } else { b'?' };
            }
            b.extend_from_slice(&cell);
        }
    }
    b.push(0x1a);
    b
}

fn write_kind(base: &Path, kind: ShapeKind, shapes: &[&MapShape], easting: f64, northing: f64) -> Result<()> {
    let code: u32 = match kind { ShapeKind::Point => 1, ShapeKind::Polyline => 3, ShapeKind::Polygon => 5 };
    let mut records: Vec<Vec<u8>> = Vec::with_capacity(shapes.len());
    let mut bounds = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for s in shapes {
        let mut pts: Vec<[f64; 2]> = s.points.iter().map(|p| [p[0] as f64 + easting, p[1] as f64 + northing]).collect();
        if kind == ShapeKind::Polygon {
            if signed_area(&pts) > 0.0 {
                pts.reverse();
            }
            pts.push(pts[0]);
        }
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for p in &pts {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        bounds = [bounds[0].min(b[0]), bounds[1].min(b[1]), bounds[2].max(b[2]), bounds[3].max(b[3])];
        let mut r = code.to_le_bytes().to_vec();
        if kind != ShapeKind::Point {
            for v in b {
                r.extend_from_slice(&v.to_le_bytes());
            }
            r.extend_from_slice(&1u32.to_le_bytes());
            r.extend_from_slice(&(pts.len() as u32).to_le_bytes());
            r.extend_from_slice(&0u32.to_le_bytes());
        }
        for p in &pts {
            r.extend_from_slice(&p[0].to_le_bytes());
            r.extend_from_slice(&p[1].to_le_bytes());
        }
        records.push(r);
    }
    let header = |length_words: usize| {
        let mut h = vec![0u8; 100];
        h[..4].copy_from_slice(&9994u32.to_be_bytes());
        h[24..28].copy_from_slice(&(length_words as u32).to_be_bytes());
        h[28..32].copy_from_slice(&1000u32.to_le_bytes());
        h[32..36].copy_from_slice(&code.to_le_bytes());
        for (i, v) in bounds.iter().enumerate() {
            h[36 + i * 8..44 + i * 8].copy_from_slice(&v.to_le_bytes());
        }
        h
    };
    let total: usize = records.iter().map(|r| r.len() + 8).sum();
    let mut shp = header((100 + total) / 2);
    let mut shx = header((100 + records.len() * 8) / 2);
    for (i, r) in records.iter().enumerate() {
        shx.extend_from_slice(&((shp.len() / 2) as u32).to_be_bytes());
        shx.extend_from_slice(&((r.len() / 2) as u32).to_be_bytes());
        shp.extend_from_slice(&(i as u32 + 1).to_be_bytes());
        shp.extend_from_slice(&((r.len() / 2) as u32).to_be_bytes());
        shp.extend_from_slice(r);
    }
    crate::fsutil::atomic_write(&base.with_extension("shp"), &shp)?;
    crate::fsutil::atomic_write(&base.with_extension("shx"), &shx)?;
    crate::fsutil::atomic_write(&base.with_extension("dbf"), &write_dbf(shapes))
}

/// Writes a layer as shapefiles in the map frame. A shapefile holds one geometry type, so a
/// mixed layer becomes one file per type.
pub fn write_layer(dir: &Path, layer: &ShapeLayer, easting: f64, northing: f64) -> Result<Vec<PathBuf>> {
    std::fs::create_dir_all(dir)?;
    let kinds = [(ShapeKind::Polygon, "polygons"), (ShapeKind::Polyline, "lines"), (ShapeKind::Point, "points")];
    let used = kinds.iter().filter(|(k, _)| layer.shapes.iter().any(|s| s.kind == *k)).count();
    let name = safe_name(&layer.name);
    let mut out = Vec::new();
    for (kind, suffix) in kinds {
        let shapes: Vec<&MapShape> = layer.shapes.iter().filter(|s| s.kind == kind).collect();
        if shapes.is_empty() {
            continue;
        }
        let base = dir.join(if used > 1 { format!("{name}_{suffix}") } else { name.clone() });
        write_kind(&base, kind, &shapes, easting, northing)?;
        out.push(base.with_extension("shp"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32) -> MapShape {
        MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[x, 0.0], [x + 10.0, 0.0], [x + 10.0, 10.0], [x, 10.0]], attributes: vec![("KIND".into(), "wood".into())] }
    }

    #[test]
    fn the_index_finds_the_same_first_ring_as_looking_through_all() {
        let ring = |x: f32, z: f32, r: f32| (0..9).map(|k| { let a = k as f32 * 0.698; [x + r * a.cos(), z + r * a.sin() * 0.6] }).collect::<Vec<[f32; 2]>>();
        let rings: Vec<_> = (0..60).map(|k| ring((k * 137 % 1500) as f32 - 100.0, (k * 251 % 1300) as f32, 40.0 + (k % 7) as f32 * 45.0)).collect();
        let index = PolygonIndex::of_rings(&rings);
        let mut twice = 0;
        for k in 0..20_000 {
            let (x, z) = ((k * 97 % 1700) as f32 - 150.5, (k * 61 % 1500) as f32 - 100.25);
            let all: Vec<usize> = (0..rings.len()).filter(|i| point_in_polygon(&rings[*i], x, z)).collect();
            assert_eq!(index.first(x, z), all.first().copied(), "{x}, {z}");
            twice += usize::from(all.len() > 1);
        }
        assert!(twice > 100, "rings lie on each other: {twice}");
    }

    #[test]
    fn points_inside_polygons_are_found_through_the_index() {
        let i = PolygonIndex::new(&ShapeLayer { name: "a".into(), visible: true, shapes: vec![square(0.0), square(600.0)] });
        assert!(i.contains(5.0, 5.0) && i.contains(605.0, 5.0));
        assert!(!i.contains(50.0, 5.0) && !i.contains(-1.0, 5.0));
    }

    #[test]
    fn layers_named_in_other_alphabets_get_files_of_their_own() {
        let d = tempfile::tempdir().unwrap();
        let files: Vec<_> = ["Леса", "Поля"].iter().map(|name| {
            let layer = ShapeLayer { name: name.to_string(), visible: true, shapes: vec![square(0.0)] };
            write_layer(d.path(), &layer, 200000.0, 0.0).unwrap().remove(0)
        }).collect();
        assert_ne!(files[0], files[1]);
        assert_eq!(load(&files[0]).unwrap().name, "Леса");
    }

    #[test]
    fn shapefile_round_trip_keeps_geometry_and_attributes() {
        let d = tempfile::tempdir().unwrap();
        let layer = ShapeLayer { name: "Las 1".into(), visible: true, shapes: vec![
            square(100.0),
            MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polyline, points: vec![[1.0, 2.0], [3.0, 4.0], [5.0, 9.0]], attributes: vec![] },
            MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Point, points: vec![[7.5, 8.5]], attributes: vec![] },
        ] };
        let files = write_layer(d.path(), &layer, 200000.0, 0.0).unwrap();
        assert_eq!(files.len(), 3);
        let poly = load(&files[0]).unwrap();
        assert_eq!(poly.name, "Las_1_polygons");
        assert_eq!(poly.shapes.len(), 1);
        assert_eq!(poly.shapes[0].points.len(), 4);
        assert!(poly.shapes[0].points.contains(&[200110.0, 10.0]));
        assert!(poly.shapes[0].attributes.contains(&("KIND".to_string(), "wood".to_string())));
        let line = load(&files[1]).unwrap();
        assert_eq!(line.shapes[0].points, vec![[200001.0, 2.0], [200003.0, 4.0], [200005.0, 9.0]]);
        assert_eq!(load(&files[2]).unwrap().shapes[0].kind, ShapeKind::Point);
    }

    #[test]
    fn frames_are_detected() {
        let m = WorldMeta::new("A", 1024, 4.0);
        assert_eq!(frame_offset(&[[201000.0, 500.0]], &m), Some((200_000.0, 0.0)));
        assert_eq!(frame_offset(&[[1000.0, 500.0]], &m), Some((0.0, 0.0)));
        assert_eq!(frame_offset(&[[900000.0, 500.0]], &m), None);
    }

    #[test]
    fn broken_files_fail_cleanly() {
        assert!(parse_tv4s(b"ALB1").is_err());
        assert!(parse_shp(&[0; 20], None).is_err());
        let mut b = vec![0u8; 100];
        b[..4].copy_from_slice(&[0, 0, 0x27, 0x0a]);
        b.extend_from_slice(&[0, 0, 0, 1, 0, 0, 0xff, 0xff]);
        assert!(parse_shp(&b, None).is_err());
    }

    /// Reads every shape layer of the real projects when P: is mounted.
    #[test]
    fn real_shape_files_parse() {
        if std::env::var("DZ_SLOW_TESTS").is_err() { return; }
        for dir in ["P:/BalticrusSource/TerrainBuilder/balticrus.Shapes", "P:/DolinaBobru_Source/dolinabobru.Shapes"] {
            let Ok(rd) = std::fs::read_dir(dir) else { continue };
            for e in rd.flatten() {
                if e.path().extension().is_some_and(|x| x == "tv4s") {
                    let l = load(&e.path()).unwrap();
                    let n: usize = l.shapes.iter().map(|s| s.points.len()).sum();
                    println!("{} visible {} shapes {} vertices {n}", l.name, l.visible, l.shapes.len());
                    assert!(!l.shapes.is_empty() || n == 0);
                }
            }
        }
    }

    #[test]
    fn shape_heights_stay_optional_for_older_versions() {
        let old = r#"{"kind":"Polyline","points":[[10.0,20.0],[30.0,40.0]]}"#;
        let mut s: MapShape = serde_json::from_str(old).unwrap();
        assert!(!s.has_heights());
        let json_plain = serde_json::to_string(&s).unwrap();
        assert!(!json_plain.contains("heights"));
        let h = crate::terrain::Heightmap::new(16, 16, 4.0, 50.0);
        assert_eq!(s.point_y(0, &h), 50.0);
        s.ensure_heights(&h);
        s.heights[1] = 42.0;
        assert_eq!(s.point_y(1, &h), 42.0);
        s.insert_point(1, [20.0, 30.0], Some(46.0), &h);
        assert_eq!(s.points.len(), 3);
        assert_eq!(s.heights, vec![50.0, 46.0, 42.0]);
        s.remove_point(1);
        assert_eq!(s.heights, vec![50.0, 42.0]);
        s.snap_to_ground();
        assert!(!s.has_heights());
    }

    #[test]
    fn spline_shapes_sample_smoothly_and_keep_backwards_compatibility() {
        let mut poly = square(0.0);
        assert!(!poly.is_spline());
        assert!(!serde_json::to_string(&poly).unwrap().contains("spline"));

        poly.convert_to_spline(8);
        assert!(poly.is_spline());
        assert_eq!(poly.edit_points().len(), 4);
        assert_eq!(poly.points.len(), 4 * 8, "closed spline samples 8 segments per control edge");
        // Sampled curve passes through each control point.
        assert!((poly.points[0][0] - 0.0).abs() < 1e-4 && (poly.points[0][1] - 0.0).abs() < 1e-4);
        assert!((poly.points[8][0] - 10.0).abs() < 1e-4 && (poly.points[8][1] - 0.0).abs() < 1e-4);
        // Midpoint of top edge bows smoothly outward (rounded square).
        assert!(poly.points[4][1] < -0.5, "rounded edge should curve smoothly: {:?}", poly.points[4]);

        // Open polyline spline ends at the last control point.
        let mut line = MapShape {
            kind: ShapeKind::Polyline,
            points: vec![[0.0, 0.0], [10.0, 10.0], [20.0, 0.0]],
            attributes: Vec::new(),
            holes: Vec::new(),
            heights: Vec::new(),
            spline: None,
        };
        line.convert_to_spline(6);
        assert_eq!(line.points.len(), 2 * 6 + 1);
        assert_eq!(*line.points.last().unwrap(), [20.0, 0.0]);

        // Pulling a Bezier handle bends the curve outward and aligns the opposite handle.
        let before_mid = poly.points[4];
        poly.set_spline_handle(0, true, [5.0, -8.0], false);
        assert!(poly.points[4][1] < before_mid[1] - 1.0, "pulled handle should deepen the arc");
        poly.reset_spline_handles();
        assert!((poly.points[4][1] - before_mid[1]).abs() < 1e-4);

        // Baking drops control points while keeping the smooth sampled geometry.
        let sampled_len = poly.points.len();
        poly.bake_spline();
        assert!(!poly.is_spline());
        assert_eq!(poly.points.len(), sampled_len);
    }

    #[test]
    fn shape_name_round_trips_through_attributes() {
        let mut s = square(10.0);
        assert_eq!(s.name(), "");
        s.set_name("  North forest  ".into());
        assert_eq!(s.name(), "North forest");
        let saved = serde_json::to_string(&s).unwrap();
        let loaded: MapShape = serde_json::from_str(&saved).unwrap();
        assert_eq!(loaded.name(), "North forest");
        s.set_name("   ".into());
        assert_eq!(s.name(), "");
        assert!(!s.attributes.iter().any(|(k, _)| k.eq_ignore_ascii_case("name")));
    }
}
