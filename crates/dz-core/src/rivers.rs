//! Rivers and streams with a water mesh of their own, fitted to the bed they run in.
//!
//! What the game's maps do (measured with `examples/rivers_survey.rs` on the WRP files):
//! * Chernarus lays ready pieces: `dz\water\streams\river_24_*` (24 m wide) and `stream_14_*`
//!   (14 m), straight and bent. Each has three LODs: the visual one with the flow map
//!   `streams_flowmap_ca.paa` and `water_river.rvmat` or `water_stream.rvmat`, a memory LOD with
//!   the point `sound_waterstream_1`, and a roadway LOD with `water_ext.paa`. There is no
//!   geometry LOD. The water is wider than the river you see: the banks hide its edges, so only
//!   about 9 m of a river and 5 m of a stream show.
//! * Livonia has one big river made of 804 meshes (`dz\water_bliss\river\enoch_river_N`), each
//!   shaped to its stretch of bed and flat. Its flow map covers the whole river, so it cannot be
//!   used for another course.
//! * The water is 0.5 m deep in Chernarus (1 m at most) and about 2 m in Livonia. The ground
//!   5 m from the water stands 2 to 4 m above it and 15 m away 4 to 7 m: the valleys are cut
//!   like a V, not with a flat floor. Rivers drop about 2 m per 100 m, streams up to 12 m in
//!   the hills, and they wind little (the course is 1.1 to 1.3 times the straight distance).
//!
//! So the generator lays the course every few metres, lets the water only run downhill, cuts a
//! rounded bed with sloped banks (a line modifier with a [`crate::world::Channel`]), and builds
//! the water as a strip tucked a little under the banks. The strip is cut into tiles of 24 m
//! with the straight column of the Chernarus flow map on each, so the current runs along the
//! bends, and into models of two tiles. The models go into the folder of the generated ponds
//! and reach the game in its PBO on Build.

use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::ponds::PondStyle;
use crate::terrain::Heightmap;
use crate::world::{Channel, ModMode, ModShape, TerrainModifier, World};
use anyhow::Result;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_MEMORY, LOD_ROADWAY};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Spacing of the points of a course, in metres.
pub const STEP_M: f32 = 4.0;
/// Length of one stretch of the flow map, as on the game's pieces.
const TILE_M: f32 = 24.0;
/// Tiles in one model; Livonia's meshes are about as long.
const TILES_PER_MODEL: usize = 2;
/// Longest edge across the water.
const ACROSS_M: f32 = 8.0;
/// The straight column of `streams_flowmap_ca.paa` the game's pieces use: across, then along
/// 24 m with the current running toward the larger `v`.
const FLOW_U: [f32; 2] = [0.174_431_85, 0.284_530_64];
const FLOW_V: [f32; 2] = [0.178_369_88, 0.447_374_17];
const FLOW_TEXTURE: &str = r"dz\water\streams\data\streams_flowmap_ca.paa";
/// Still water is mapped like the ponds, a texture every 50 m.
const STILL_UV_M: f32 = 50.0;

/// What the water of a river looks like.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum RiverStyle {
    /// Chernarus river water, flowing.
    #[default]
    River,
    /// Chernarus stream water, flowing.
    Stream,
    /// Water of a pond, standing still (or ice).
    Still(PondStyle),
}

impl RiverStyle {
    pub fn all() -> Vec<RiverStyle> {
        let mut v = vec![Self::River, Self::Stream];
        v.extend(PondStyle::ALL.into_iter().map(Self::Still));
        v
    }
    /// The name of a flowing style; still ones are named after their pond style.
    pub fn name(self) -> &'static str {
        match self {
            Self::River => "Chernarus river (flowing)",
            Self::Stream => "Chernarus stream (flowing)",
            Self::Still(p) => p.name(),
        }
    }
    pub fn flowing(self) -> bool {
        !matches!(self, Self::Still(_))
    }
    fn material(self) -> &'static str {
        match self {
            Self::River => r"dz\water\streams\data\water_river.rvmat",
            Self::Stream => r"dz\water\streams\data\water_stream.rvmat",
            Self::Still(p) => p.material(),
        }
    }
    fn texture(self) -> &'static str {
        match self {
            Self::River | Self::Stream => FLOW_TEXTURE,
            Self::Still(p) => p.texture(),
        }
    }
    fn roadway(self) -> &'static str {
        match self {
            Self::River | Self::Stream => r"dz\surfaces\data\roadway\water_ext.paa",
            Self::Still(p) => p.roadway(),
        }
    }
    fn tag(self) -> String {
        match self {
            Self::River => "river".into(),
            Self::Stream => "stream".into(),
            Self::Still(p) => format!("still_{}", p.name()),
        }
    }
}

/// How the upper end (source) of a river is shaped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RiverSource {
    /// Tapers smoothly to a narrow tip tucked under the ground.
    #[default]
    Spring,
    /// Widens into a small natural source pond at the head of the river.
    Pond,
    /// Keeps the initial width right up to the first point.
    Flat,
}

impl RiverSource {
    pub const ALL: [Self; 3] = [Self::Spring, Self::Pond, Self::Flat];
    pub fn name(self) -> &'static str {
        match self {
            Self::Spring => "Tapered spring",
            Self::Pond => "Source pond",
            Self::Flat => "Flat end",
        }
    }
}

/// Which banks of a river get levees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LeveeSide {
    /// The left bank, looking downstream.
    Left,
    /// The right bank, looking downstream.
    Right,
    /// Both banks. Also a side from a newer version.
    #[default]
    #[serde(other)]
    Both,
}

impl LeveeSide {
    pub const ALL: [Self; 3] = [Self::Both, Self::Left, Self::Right];
    pub fn name(self) -> &'static str {
        match self {
            Self::Both => "Both banks",
            Self::Left => "Left bank",
            Self::Right => "Right bank",
        }
    }
}

/// Earth banks raised along a river to keep its floods in, set in the River generator.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Levees {
    pub on: bool,
    /// Height of the top above the water, in metres.
    pub height: f32,
    /// From the edge of the water to the middle of the top, in metres.
    pub gap: f32,
    /// Width of the top, in metres.
    pub top: f32,
    /// Slope of the faces, in degrees.
    pub slope: f32,
    pub side: LeveeSide,
}

impl Default for Levees {
    fn default() -> Self {
        Self { on: false, height: 3.0, gap: 12.0, top: 4.0, slope: 25.0, side: LeveeSide::Both }
    }
}

impl Levees {
    /// The levees as the bed of the river raises them, or none when they are off.
    pub fn levee(&self) -> Option<crate::world::Levee> {
        let side = match self.side {
            LeveeSide::Left => -1,
            LeveeSide::Right => 1,
            LeveeSide::Both => 0,
        };
        self.on.then(|| crate::world::Levee { height: self.height.max(0.1), gap: self.gap.max(0.0), top: self.top.max(0.0), slope: self.slope.clamp(5.0, 60.0).to_radians().tan(), side, gaps: Vec::new() })
    }
}

/// The water of one river: its middle line downstream, every [`STEP_M`] metres, with the
/// water level and half the width of the water at each point. Kept with the generator, so the
/// models can be made again where their files are missing.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Course {
    pub points: Vec<[f32; 2]>,
    pub level: Vec<f32>,
    pub half: Vec<f32>,
    /// How far the water reaches under the banks beyond its edge, in metres.
    pub tuck: f32,
    pub style: RiverStyle,
}

/// The line every `step` metres, keeping both ends.
fn resample(line: &[[f32; 2]], step: f32) -> Vec<[f32; 2]> {
    let length: f32 = line.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
    let n = (length / step).ceil().max(1.0) as usize;
    let step = length / n as f32;
    let mut out = Vec::with_capacity(n + 1);
    out.push(line[0]);
    let (mut k, mut run) = (0, 0.0);
    for i in 1..n {
        let want = i as f32 * step;
        while k + 1 < line.len() - 1 && run + (line[k + 1][0] - line[k][0]).hypot(line[k + 1][1] - line[k][1]) < want {
            run += (line[k + 1][0] - line[k][0]).hypot(line[k + 1][1] - line[k][1]);
            k += 1;
        }
        let (a, b) = (line[k], line[k + 1]);
        let seg = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
        let t = ((want - run) / seg).clamp(0.0, 1.0);
        out.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
    }
    out.push(*line.last().unwrap());
    out
}

/// Unit directions across the course at each point (to the right going downstream).
fn sides(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    (0..points.len())
        .map(|k| {
            let (a, b) = (points[k.saturating_sub(1)], points[(k + 1).min(points.len() - 1)]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let l = dx.hypot(dz).max(1e-4);
            [dz / l, -dx / l]
        })
        .collect()
}

/// The course of a river along `line`: downhill whichever way the line was drawn (unless
/// `reverse_flow`), its water `sink` metres under the lowest ground beside it, smoothed and
/// never rising, and its width changing slowly along it.
pub fn course(base: &Heightmap, line: &[[f32; 2]], g: &crate::library::RiverGen) -> Option<Course> {
    course_by(base, line, g, |_| 1.0)
}

/// [`course`] with the width at each point scaled by `share` (0 to 1), which may only grow
/// downstream: a stream that gathers water as it goes.
pub fn course_by(base: &Heightmap, line: &[[f32; 2]], g: &crate::library::RiverGen, share: impl Fn([f32; 2]) -> f32) -> Option<Course> {
    if line.len() < 2 {
        return None;
    }
    let mut points = resample(line, STEP_M);
    if points.len() < 3 {
        return None;
    }
    let half = (g.width * 0.5).max(0.5);
    let ground = |points: &[[f32; 2]]| -> Vec<f32> {
        let side = sides(points);
        let raw: Vec<f32> = points
            .iter()
            .zip(&side)
            .map(|(p, s)| [-1.0f32, 0.0, 1.0].iter().map(|o| base.sample(p[0] + s[0] * half * o, p[1] + s[1] * half * o)).fold(f32::MAX, f32::min))
            .collect();
        let mut v = raw.clone();
        for _ in 0..24 {
            let prev = v.clone();
            for k in 1..prev.len() - 1 {
                v[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) / 4.0;
            }
        }
        // Smoothing may cut through humps, but never lift the water above the actual ground in hollows.
        for (s, r) in v.iter_mut().zip(&raw) {
            *s = s.min(*r);
        }
        v
    };
    let mut surface = ground(&points);
    // Water runs downhill: the line is turned when it was drawn from the low end.
    if (surface[surface.len() - 1] > surface[0]) != g.reverse_flow {
        points.reverse();
        surface.reverse();
    }
    for k in 1..surface.len() {
        surface[k] = surface[k].min(surface[k - 1]);
    }
    let min_sink = -0.5 * g.depth.max(0.0);
    let sink = if g.modify_terrain { g.sink.max(min_sink) } else { 0.0 };
    let mut level: Vec<f32> = surface.iter().map(|h| h - sink + g.water_offset).collect();
    let noise = crate::noise::Perlin::new(g.seed);
    let mut grown = 0.0f32;
    let mut run = 0.0;
    let mut dists = Vec::with_capacity(points.len());
    let mut halves = Vec::with_capacity(points.len());
    for k in 0..points.len() {
        if k > 0 {
            run += (points[k][0] - points[k - 1][0]).hypot(points[k][1] - points[k - 1][1]);
        }
        dists.push(run);
        let n = noise.get(run / 70.0, 0.37);
        grown = grown.max(share(points[k]).clamp(0.05, 4.0));
        // A bed narrower than the points of the heightmap would leave the ground between them
        // over the water, so the water is never narrower than they allow.
        halves.push((half * grown * (1.0 + g.width_change.clamp(0.0, 1.0) * 0.6 * n)).max(0.4).max(base.cell * 0.75));
    }
    shape_source(&dists, &mut halves, &mut level, g, &noise);
    let bank = g.bank_slope.clamp(5.0, 80.0).to_radians().tan();
    // The water reaches under the banks far enough that they hide its edge, also where the
    // ground between the points of the heightmap runs straight.
    let tuck = (0.6 / bank).max(base.cell * 0.5).clamp(0.5, 2.5);
    Some(Course { points, level, half: halves, tuck, style: g.style })
}

/// Shapes the upper end (source) of a river according to `g.source`: either tapering to a
/// narrow tip tucked under the ground (`Spring`), opening into a small source pond (`Pond`),
/// or leaving a straight end (`Flat`).
fn shape_source(dists: &[f32], halves: &mut [f32], level: &mut [f32], g: &crate::library::RiverGen, noise: &crate::noise::Perlin) {
    let n = dists.len();
    if n < 3 {
        return;
    }
    let total = dists[n - 1];
    if total < STEP_M * 2.0 {
        return;
    }
    let start_half = halves[0];
    match g.source {
        RiverSource::Flat => {}
        RiverSource::Spring => {
            let taper_m = (start_half * 4.5).clamp(18.0, 60.0).min(total * 0.35);
            for k in 0..n {
                let d = dists[k];
                if d >= taper_m {
                    break;
                }
                let u = (d / taper_m).clamp(0.0, 1.0);
                let s = u * u * (3.0 - 2.0 * u);
                halves[k] *= s;
            }
            halves[0] = 0.0;
        }
        RiverSource::Pond => {
            let r = (start_half * 2.2).clamp(9.0, 24.0).min(total * 0.16);
            let pool_len = r * 2.2;
            let end_idx = dists.iter().position(|&d| d >= pool_len).unwrap_or(n - 1).max(2);
            let pool_level = level[end_idx];
            for k in 0..=end_idx {
                let u = (dists[k] / pool_len).clamp(0.0, 1.0);
                let oval = (1.0 - (2.0 * u - 1.0).powi(2)).max(0.0).sqrt();
                let neck = u * u * (3.0 - 2.0 * u);
                let wave = 1.0 + 0.16 * noise.get(u * 4.0, 7.13);
                let pond_half = r * oval * wave;
                halves[k] = pond_half.max(halves[k] * neck);
                level[k] = pool_level;
            }
            halves[0] = 0.0;
        }
    }
}

/// The bed under a course: a line modifier with the cross-section of a river. Older versions,
/// which do not know the cross-section, level a flat strip at the bottom of the bed instead.
pub fn bed_modifier(c: &Course, g: &crate::library::RiverGen, id: u64, name: &str) -> TerrainModifier {
    bed_modifier_of(std::slice::from_ref(c), g, id, name, &[])
}

/// One bed under several courses: their lines follow each other in one strip, and the
/// segments that join one course to the next are left alone.
pub fn bed_modifier_of(courses: &[Course], g: &crate::library::RiverGen, id: u64, name: &str, fords: &[[f32; 3]]) -> TerrainModifier {
    let (mut points, mut level, mut half, mut gaps) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for c in courses.iter().filter(|c| c.points.len() >= 2) {
        if !points.is_empty() {
            gaps.push(points.len() as u32 - 1);
        }
        points.extend_from_slice(&c.points);
        level.extend(c.level.iter().map(|l| l - g.water_offset));
        half.extend_from_slice(&c.half);
    }
    let heights: Vec<f32> = level.iter().map(|l| l - g.depth).collect();
    let widest = half.iter().copied().fold(0.0, f32::max);
    let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &points {
        (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
    }
    let channel = Channel { level, half, depth: g.depth.max(0.0), bank: g.bank_slope.clamp(5.0, 80.0).to_radians().tan(), fords: fords.to_vec(), levee: g.levees.levee() };
    TerrainModifier {
        id,
        name: name.to_string(),
        enabled: true,
        x: (x0 + x1) * 0.5,
        z: (z0 + z1) * 0.5,
        yaw: 0.0,
        shape: ModShape::Line { points, heights, half_width: widest, gaps, bank: None, channel: Some(channel) },
        mode: ModMode::Flatten,
        target: None,
        amount: 0.0,
        // A ford's gentle banks need room to climb out of the bed.
        falloff: if fords.is_empty() { g.falloff.max(1.0) } else { g.falloff.max(1.0).max((g.sink.max(-0.5 * g.depth.max(0.0)) + g.depth).max(0.0) / crate::world::FORD_BANK * 1.3) },
        attached: None,
        follow: false,
    }
}

/// One row of the water across the course.
struct Row {
    s: f32,
    at: [f32; 2],
    side: [f32; 2],
    level: f32,
    edge: f32,
}

/// The course cut into rows: one at each point and one at each end of a tile.
fn rows(c: &Course) -> Vec<Row> {
    let side = sides(&c.points);
    let mut out = Vec::new();
    let mut s = 0.0;
    for k in 0..c.points.len() {
        if k > 0 {
            let (a, b) = (c.points[k - 1], c.points[k]);
            let seg = (b[0] - a[0]).hypot(b[1] - a[1]);
            // Tile ends between the two points.
            let mut cut = ((s / TILE_M).floor() + 1.0) * TILE_M;
            while cut < s + seg - 1e-3 {
                let t = (cut - s) / seg.max(1e-4);
                let mix = |u: f32, v: f32| u + (v - u) * t;
                let sd = [mix(side[k - 1][0], side[k][0]), mix(side[k - 1][1], side[k][1])];
                let l = sd[0].hypot(sd[1]).max(1e-4);
                let half = mix(c.half[k - 1], c.half[k]);
                let tuck = if half < 0.05 { 0.0 } else { c.tuck * (half / 1.0).min(1.0) };
                let tip_dip = if half < 1.0 { let u = 1.0 - half.max(0.0); 0.25 * u * u } else { 0.0 };
                out.push(Row { s: cut, at: [mix(a[0], b[0]), mix(a[1], b[1])], side: [sd[0] / l, sd[1] / l], level: mix(c.level[k - 1], c.level[k]) - tip_dip, edge: half + tuck });
                cut += TILE_M;
            }
            s += seg;
        }
        let tuck = if c.half[k] < 0.05 { 0.0 } else { c.tuck * (c.half[k] / 1.0).min(1.0) };
        let tip_dip = if c.half[k] < 1.0 { let u = 1.0 - c.half[k].max(0.0); 0.25 * u * u } else { 0.0 };
        out.push(Row { s, at: c.points[k], side: side[k], level: c.level[k] - tip_dip, edge: c.half[k] + tuck });
    }
    out
}

/// The models of the water of a course, each with its place: `(file name, model, [x, y, z])`.
/// Neighbouring models share their end rows, so no gap opens between them.
pub fn build_models(c: &Course) -> Vec<(String, Model, [f32; 3])> {
    if c.points.len() < 2 {
        return Vec::new();
    }
    let rows = rows(c);
    let tile_of = |s: f32| (s / TILE_M + 1e-4).floor() as usize;
    let last_tile = tile_of(rows.last().unwrap().s - 1e-3);
    let mut out = Vec::new();
    let mut first = 0;
    while first <= last_tile {
        let end = first + TILES_PER_MODEL;
        let (mut pts, mut uv, mut tris) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new(), Vec::<[u32; 3]>::new());
        let mut sounds = Vec::new();
        for tile in first..end.min(last_tile + 1) {
            let (lo, hi) = (tile as f32 * TILE_M, (tile + 1) as f32 * TILE_M);
            let mine: Vec<&Row> = rows.iter().filter(|r| r.s >= lo - 1e-3 && r.s <= hi + 1e-3).collect();
            if mine.len() < 2 {
                continue;
            }
            let across = mine.iter().map(|r| (2.0 * r.edge / ACROSS_M).ceil() as usize).max().unwrap_or(1).max(1);
            let start = pts.len() as u32;
            for r in &mine {
                for i in 0..=across {
                    let f = i as f32 / across as f32;
                    let o = -r.edge + 2.0 * r.edge * f;
                    let p = [r.at[0] + r.side[0] * o, r.level, r.at[1] + r.side[1] * o];
                    pts.push(p);
                    uv.push(if c.style.flowing() {
                        [FLOW_U[0] + (FLOW_U[1] - FLOW_U[0]) * f, FLOW_V[0] + (FLOW_V[1] - FLOW_V[0]) * ((r.s - lo) / TILE_M).clamp(0.0, 1.0)]
                    } else {
                        [p[0] / STILL_UV_M, -p[2] / STILL_UV_M]
                    });
                }
            }
            let w = across as u32 + 1;
            for j in 0..mine.len() as u32 - 1 {
                for i in 0..across as u32 {
                    let (a, b) = (start + j * w + i, start + (j + 1) * w + i);
                    // Faces turn up seen from above: the side runs right going downstream.
                    tris.push([a, a + 1, b]);
                    tris.push([a + 1, b + 1, b]);
                }
            }
            let mid = mine[mine.len() / 2];
            sounds.push([mid.at[0], mid.level, mid.at[1]]);
        }
        first = end;
        if tris.is_empty() {
            continue;
        }
        let b = pts.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[2]), b[2].max(p[0]), b[3].max(p[2])]);
        let origin = [(b[0] + b[2]) * 0.5, pts[0][1], (b[1] + b[3]) * 0.5];
        let local = |p: &[f32; 3]| [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
        let pts3: Vec<[f32; 3]> = pts.iter().map(local).collect();
        out.push((file_name(c.style, &pts3, origin), model(c.style, &pts3, &uv, &tris, &sounds.iter().map(local).collect::<Vec<_>>()), origin));
    }
    out
}

fn model(style: RiverStyle, pts: &[[f32; 3]], uv: &[[f32; 2]], tris: &[[u32; 3]], sounds: &[[f32; 3]]) -> Model {
    let mut visual = Lod::new(1.0);
    visual.add_triangles(pts, uv, tris, 0, style.texture(), style.material());
    visual.add_uv_set();
    visual.set_property("lodnoshadow", "1");
    let mut roadway = Lod::new(LOD_ROADWAY);
    roadway.add_triangles(pts, uv, tris, 0, style.roadway(), "");
    let mut geo = Lod::new(LOD_GEOMETRY);
    geo.set_property("autocenter", "0");
    let mut lods = vec![visual];
    if style.flowing() {
        let mut memory = Lod::new(LOD_MEMORY);
        memory.add_points(sounds, 0);
        for k in 0..sounds.len() {
            memory.add_selection(&format!("sound_waterstream_{}", k + 1), &[k as u32]);
        }
        lods.push(memory);
        geo.add_empty_tag("#Mass#");
    } else {
        geo.set_property("class", "pond");
        if style == RiverStyle::Still(PondStyle::SakhalIce) {
            add_ice(&mut geo, pts, tris);
        } else {
            geo.add_empty_tag("#Mass#");
        }
    }
    lods.push(roadway);
    lods.push(geo);
    Model { lods }
}

/// Solid ice to walk on: a thin prism under each face.
fn add_ice(geo: &mut Lod, pts: &[[f32; 3]], tris: &[[u32; 3]]) {
    const THICK: f32 = 0.25;
    for t in tris {
        let top = t.map(|i| pts[i as usize]);
        let bot = top.map(|p| [p[0], p[1] - THICK, p[2]]);
        let prism = [top[0], top[1], top[2], bot[0], bot[1], bot[2]];
        let faces: [[u32; 3]; 8] = [[0, 1, 2], [3, 5, 4], [0, 3, 4], [0, 4, 1], [1, 4, 5], [1, 5, 2], [2, 5, 3], [2, 3, 0]];
        geo.add_triangles(&prism, &[[0.0, 0.0]; 6], &faces, 0, "", r"dz\data\data\penetration\ice.rvmat");
    }
    if geo.faces.is_empty() {
        geo.add_empty_tag("#Mass#");
    } else {
        geo.add_components();
        geo.add_mass(1000.0);
    }
}

/// A name from what the model holds, so the same water keeps its file.
fn file_name(style: RiverStyle, pts: &[[f32; 3]], origin: [f32; 3]) -> String {
    let mut h = sha1_smol::Sha1::new();
    h.update(b"dzwe_river_v1:");
    h.update(style.tag().as_bytes());
    for v in origin.iter().chain(pts.iter().flatten()) {
        h.update(&((v * 100.0).round() as i64).to_le_bytes());
    }
    format!("river_{}.p3d", &h.digest().to_string()[..12])
}

/// Writes the models of a course under `root/<map id>/generated_ponds/` (when `root` is given)
/// and returns them placed: `(model path, object)`.
pub fn generate(map_id: &str, root: Option<&Path>, c: &Course) -> Result<Vec<(String, Obj)>> {
    let dir = root.map(|r| r.join(map_id).join(crate::ponds::FOLDER));
    let mut out = Vec::new();
    let models = build_models(c);
    if let Some(d) = &dir {
        if !models.is_empty() {
            std::fs::create_dir_all(d)?;
            crate::fsutil::atomic_write(&d.join("config.cpp"), crate::ponds::config_cpp(map_id).as_bytes())?;
        }
    }
    for (name, model, at) in models {
        if let Some(d) = &dir {
            let file = d.join(&name);
            if !file.is_file() {
                crate::fsutil::atomic_write(&file, &model.write())?;
            }
        }
        let path = format!("{}\\{}\\{name}", map_id.to_ascii_lowercase(), crate::ponds::FOLDER);
        out.push((path, Obj { x: at[0], z: at[2], elevation: at[1], yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: 0, flags: FLAG_ABSOLUTE }));
    }
    Ok(out)
}

/// Writes the model files of `courses` that `used` names and that are missing.
pub(crate) fn restore(dir: &Path, courses: &[Course], used: &std::collections::HashSet<String>) -> Result<()> {
    for c in courses {
        for (name, model, _) in build_models(c) {
            let file = dir.join(&name);
            if used.contains(&name.to_ascii_lowercase()) && !file.is_file() {
                crate::fsutil::atomic_write(&file, &model.write())?;
            }
        }
    }
    Ok(())
}

/// How streams and rivers are found on the terrain.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CourseFind {
    /// How much water must gather (0 to 1) for a stream to begin.
    pub min_wetness: f32,
    /// Shorter streams are left out, in metres.
    pub min_length: f32,
    /// Width of the water where a stream begins, against the width set for the river.
    pub source_width: f32,
    /// Steepest slope along a stream, in degrees; steeper mountain stretches are left out so
    /// streams begin below steep slopes instead of running like waterfalls. `0` disables.
    pub max_slope: f32,
}

impl Default for CourseFind {
    fn default() -> Self {
        Self { min_wetness: 0.62, min_length: 500.0, source_width: 0.35, max_slope: 10.0 }
    }
}

/// Streams found on the terrain, with where the water gathers.
pub struct Found {
    pub lines: Vec<Vec<[f32; 2]>>,
    grid: Heightmap,
    wet: Vec<f32>,
}

impl Found {
    /// Metres between the places the water was followed over.
    pub fn cell(&self) -> f32 {
        self.grid.cell
    }

    /// How wide the water is at a point, against the width set for the river: narrow where a
    /// stream begins, full where most water has gathered.
    pub fn share(&self, f: &CourseFind, p: [f32; 2]) -> f32 {
        let (i, j) = ((p[0] / self.grid.cell).round().max(0.0) as usize, (p[1] / self.grid.cell).round().max(0.0) as usize);
        let wet = self.wet.get(j.min(self.grid.rows - 1) * self.grid.cols + i.min(self.grid.cols - 1)).copied().unwrap_or(0.0);
        let t = ((wet - f.min_wetness) / (1.0 - f.min_wetness).max(0.05)).clamp(0.0, 1.0);
        f.source_width.clamp(0.05, 1.0) + (1.0 - f.source_width.clamp(0.05, 1.0)) * t
    }
}

/// Where water runs on `h`: from where enough of it gathers down to the sea or into another
/// stream that reaches it, smoothed; streams that end in a hollow or at the edge of the map are
/// left out. With `areas` only the stretches inside them are kept.
pub fn find(h: &Heightmap, sea: f32, areas: &[Vec<[f32; 2]>], f: &CourseFind) -> Found {
    find_where(h, sea, f, |p| areas.is_empty() || areas.iter().any(|a| crate::shapes::point_in_polygon(a, p[0], p[1])))
}

/// Drops the upper part of a stream down to the last point steeper than `max_slope_deg`,
/// so rivers begin below steep mountain slopes instead of running like waterfalls.
fn trim_steep<'a>(h: &Heightmap, fine: &'a [[f32; 2]], max_slope_deg: f32) -> &'a [[f32; 2]] {
    if fine.len() < 2 || max_slope_deg <= 0.0 || max_slope_deg >= 89.5 {
        return fine;
    }
    let limit = max_slope_deg.to_radians().tan();
    let n = fine.len();
    let mut dist = Vec::with_capacity(n);
    dist.push(0.0f32);
    for k in 1..n {
        let seg = (fine[k][0] - fine[k - 1][0]).hypot(fine[k][1] - fine[k - 1][1]);
        dist.push(dist[k - 1] + seg);
    }
    let mut hs: Vec<f32> = fine.iter().map(|p| h.sample(p[0], p[1])).collect();
    for k in 1..n {
        hs[k] = hs[k].min(hs[k - 1]);
    }
    let step = (dist[n - 1] / (n - 1) as f32).max(1.0);
    let half_win = (20.0 / step).round().max(1.0) as usize;
    let mut start = 0;
    for k in 0..n {
        let a = k.saturating_sub(half_win);
        let b = (k + half_win).min(n - 1);
        let ds = dist[b] - dist[a];
        if ds > 1e-3 && (hs[a] - hs[b]) / ds > limit {
            start = k + 1;
        }
    }
    if start >= n { &[] } else { &fine[start..] }
}

/// Smooths grid stair-stepping and tight zig-zags along a river line while keeping both ends fixed.
fn smooth_course_line(pts: &[[f32; 2]], passes: usize) -> Vec<[f32; 2]> {
    let mut cur = pts.to_vec();
    let n = cur.len();
    if n < 3 || passes == 0 {
        return cur;
    }
    let mut next = cur.clone();
    for _ in 0..passes {
        for k in 1..n - 1 {
            let avg_x = 0.5 * (cur[k - 1][0] + cur[k + 1][0]);
            let avg_z = 0.5 * (cur[k - 1][1] + cur[k + 1][1]);
            next[k] = [cur[k][0] + (avg_x - cur[k][0]) * 0.45, cur[k][1] + (avg_z - cur[k][1]) * 0.45];
        }
        std::mem::swap(&mut cur, &mut next);
    }
    cur
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Breaks up ruler-straight D8 grid runs on flat plains by adding gentle, low-frequency meanders
/// where the terrain beside the river is flat and the course is unusually straight. Ends stay fixed.
fn meander_flat(h: &Heightmap, pts: &[[f32; 2]], seed: u64) -> Vec<[f32; 2]> {
    let n = pts.len();
    if n < 6 {
        return pts.to_vec();
    }
    let mut dists = Vec::with_capacity(n);
    dists.push(0.0f32);
    for k in 1..n {
        dists.push(dists[k - 1] + (pts[k][0] - pts[k - 1][0]).hypot(pts[k][1] - pts[k - 1][1]));
    }
    let total = dists[n - 1];
    if total < 160.0 {
        return pts.to_vec();
    }
    let side = sides(pts);
    let noise = crate::noise::Perlin::new(seed ^ 0x51a7_cafe);
    let step = (total / (n - 1) as f32).max(1.0);
    let half_win = (80.0 / step).round().max(2.0) as usize;
    let fade_m = (total * 0.25).clamp(40.0, 120.0);
    let mut out = pts.to_vec();
    for k in 1..n - 1 {
        let end_fade = smoothstep(0.0, fade_m, dists[k]) * smoothstep(0.0, fade_m, total - dists[k]);
        if end_fade <= 1e-3 {
            continue;
        }
        let a = k.saturating_sub(half_win);
        let b = (k + half_win).min(n - 1);
        let arc = (dists[b] - dists[a]).max(1e-3);
        let chord = (pts[b][0] - pts[a][0]).hypot(pts[b][1] - pts[a][1]);
        let straight = smoothstep(0.955, 0.995, chord / arc);
        if straight <= 1e-3 {
            continue;
        }
        let p = pts[k];
        let s = side[k];
        let hp = h.sample(p[0], p[1]);
        let probe = 28.0f32;
        let hl = h.sample(p[0] - s[0] * probe, p[1] - s[1] * probe);
        let hr = h.sample(p[0] + s[0] * probe, p[1] + s[1] * probe);
        let cross_slope = ((hl - hp).abs().max((hr - hp).abs())) / probe;
        let flat = 1.0 - smoothstep(0.015, 0.06, cross_slope);
        if flat <= 1e-3 {
            continue;
        }
        let amp = 30.0 * flat * straight * end_fade;
        let wave = noise.fbm(dists[k] / 240.0, (seed % 997) as f32 * 0.37, 2, 0.5, 2.0);
        let mut off = amp * wave;
        // Never push the river uphill onto a bank.
        let cand = [p[0] + s[0] * off, p[1] + s[1] * off];
        if h.sample(cand[0], cand[1]) > hp + 1.2 {
            off *= 0.25;
        }
        out[k] = [p[0] + s[0] * off, p[1] + s[1] * off];
    }
    smooth_course_line(&out, 4)
}

/// Drops secondary streams that run closely parallel to an already kept longer river on flat
/// ground (D8 parallel channel artifact), while keeping genuine tributaries that only meet near
/// their downstream end.
fn drop_parallel_runs(mut lines: Vec<Vec<[f32; 2]>>, min_sep: f32) -> Vec<Vec<[f32; 2]>> {
    if lines.len() < 2 || min_sep <= 0.0 {
        return lines;
    }
    let length = |l: &[[f32; 2]]| l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>();
    lines.sort_by(|a, b| length(b).total_cmp(&length(a)));
    let cell = min_sep.max(8.0);
    let mut grid: std::collections::HashMap<(i32, i32), Vec<[f32; 2]>> = std::collections::HashMap::new();
    let sep2 = min_sep * min_sep;
    let mut kept: Vec<Vec<[f32; 2]>> = Vec::with_capacity(lines.len());
    for line in lines {
        let total = length(&line);
        let ignore_tail = (total - 75.0).max(total * 0.4);
        let mut run = 0.0f32;
        let (mut near, mut tested) = (0usize, 0usize);
        for k in 0..line.len() {
            if k > 0 {
                run += (line[k][0] - line[k - 1][0]).hypot(line[k][1] - line[k - 1][1]);
            }
            if run > ignore_tail {
                break;
            }
            tested += 1;
            let p = line[k];
            let (cx, cz) = ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
            let mut close = false;
            'nb: for dz in -1..=1 {
                for dx in -1..=1 {
                    if let Some(pts) = grid.get(&(cx + dx, cz + dz)) {
                        for q in pts {
                            let d2 = (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2);
                            if d2 < sep2 {
                                close = true;
                                break 'nb;
                            }
                        }
                    }
                }
            }
            if close {
                near += 1;
            }
        }
        if tested > 0 && near as f32 / tested as f32 > 0.45 {
            continue;
        }
        for &p in &line {
            let (cx, cz) = ((p[0] / cell).floor() as i32, (p[1] / cell).floor() as i32);
            grid.entry((cx, cz)).or_default().push(p);
        }
        kept.push(line);
    }
    kept
}

/// [`find`] keeping the stretches where `keep` holds.
pub fn find_where(h: &Heightmap, sea: f32, f: &CourseFind, keep: impl Fn([f32; 2]) -> bool) -> Found {
    let grid = crate::analysis::downsample(h, crate::analysis::MAX_SIDE);
    let drainage = crate::analysis::Drainage::new(&grid, sea);
    let wet = crate::analysis::wetness_of(&drainage, sea);
    // A river that reaches neither the sea nor another river is left out.
    let raw = crate::analysis::water_courses_of(&drainage, &wet, sea, f.min_wetness, f.min_length, true);
    let inside = |p: &[f32; 2]| keep(*p);
    let length = |l: &[[f32; 2]]| l.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum::<f32>();
    let smooth = crate::library::LineOptions { mode: crate::library::LineMode::Bezier, offset: 0.0 };
    let mut candidates = Vec::new();
    for (idx, l) in raw.into_iter().enumerate() {
        // Fine enough that the cut at the edge of an area falls near it.
        let fine = resample(&l, grid.cell.max(STEP_M));
        let gentle = trim_steep(h, &fine, f.max_slope);
        let mut run: Vec<[f32; 2]> = Vec::new();
        for p in gentle.iter().chain(std::iter::once(&[f32::NAN, f32::NAN])) {
            if !p[0].is_nan() && inside(p) {
                run.push(*p);
                continue;
            }
            if run.len() >= 2 && length(&run) >= f.min_length {
                let smoothed = smooth_course_line(&run, 14);
                let natural = meander_flat(h, &smoothed, idx as u64 + 1);
                candidates.push(crate::gen::prepare_line(&crate::analysis::simplify(&natural, grid.cell * 1.1), &smooth));
            }
            run.clear();
        }
    }
    let lines = drop_parallel_runs(candidates, (grid.cell * 3.0).max(45.0));
    Found { lines, grid, wet }
}

/// Lets each course that ends in another one meet its water cleanly: the tributary's end is
/// matched to the main river's level (both raising when lower and smoothly sloping down when
/// higher so it never overhangs like a shelf) and gently tapered inside the junction.
fn join(courses: &mut [Course], reach: f32) {
    for i in 1..courses.len() {
        let (done, rest) = courses.split_at_mut(i);
        let c = &mut rest[0];
        let Some(end) = c.points.last().copied() else { continue };
        let c_end_half = c.half.last().copied().unwrap_or(0.0);
        let mut best: Option<(f32, f32, f32)> = None; // (dist, main_level, main_half)
        for o in done.iter() {
            for ((p, l), h) in o.points.iter().zip(&o.level).zip(&o.half) {
                let d = (p[0] - end[0]).hypot(p[1] - end[1]);
                let lim = reach.max(*h + c_end_half);
                if d < lim && best.is_none_or(|(bd, _, _)| d < bd) {
                    best = Some((d, *l, *h));
                }
            }
        }
        let Some((_, meets, main_half)) = best else { continue };
        let n = c.level.len();
        if n == 0 { continue; }
        let end_l = c.level[n - 1];
        if end_l < meets {
            for l in c.level.iter_mut().rev() {
                if *l >= meets { break; }
                *l = meets;
            }
        } else if end_l > meets {
            // Smoothly ramp the last 60 m down to the main river's level.
            let diff = end_l - meets;
            let blend_m = 60.0f32;
            let mut run = 0.0f32;
            for k in (0..n).rev() {
                if k + 1 < n {
                    let (a, b) = (c.points[k], c.points[k + 1]);
                    run += (b[0] - a[0]).hypot(b[1] - a[1]);
                }
                if run >= blend_m { break; }
                let t = (run / blend_m).clamp(0.0, 1.0);
                let s = 1.0 - t * t * (3.0 - 2.0 * t);
                c.level[k] -= diff * s;
            }
            for k in 1..n {
                c.level[k] = c.level[k].min(c.level[k - 1]);
            }
        }
        // Sit a hair below the main surface at the very tip to avoid z-fighting, and taper
        // the last ~12 m so the tributary's end tucks neatly inside the main river.
        let mut run = 0.0f32;
        let taper_m = (main_half * 0.9).clamp(6.0, 16.0);
        for k in (0..n).rev() {
            if k + 1 < n {
                let (a, b) = (c.points[k], c.points[k + 1]);
                run += (b[0] - a[0]).hypot(b[1] - a[1]);
            }
            if run >= taper_m { break; }
            let t = (run / taper_m).clamp(0.0, 1.0);
            c.half[k] = c.half[k].min(main_half * 0.85) * (0.45 + 0.55 * t);
        }
    }
}

/// Where the water of rivers lies, with `margin` metres round it, for keeping trees and rocks
/// out of it.
pub struct Footprint {
    cell: f32,
    cols: usize,
    bits: Vec<bool>,
}

impl Footprint {
    pub fn new(courses: &[Course], size: f32, margin: f32) -> Self {
        let cell = 2.0f32;
        let cols = (size / cell).ceil().max(1.0) as usize + 1;
        let mut bits = vec![false; cols * cols];
        for c in courses {
            for (p, h) in c.points.iter().zip(&c.half) {
                let r = h + margin;
                let n = (r / cell).ceil() as i64;
                let (ci, cj) = ((p[0] / cell).round() as i64, (p[1] / cell).round() as i64);
                for j in cj - n..=cj + n {
                    for i in ci - n..=ci + n {
                        if i < 0 || j < 0 || i >= cols as i64 || j >= cols as i64 {
                            continue;
                        }
                        if (i as f32 * cell - p[0]).hypot(j as f32 * cell - p[1]) <= r {
                            bits[j as usize * cols + i as usize] = true;
                        }
                    }
                }
            }
        }
        Self { cell, cols, bits }
    }

    pub fn contains(&self, x: f32, z: f32) -> bool {
        let (i, j) = ((x / self.cell).round(), (z / self.cell).round());
        i >= 0.0 && j >= 0.0 && (i as usize) < self.cols && self.bits.get(j as usize * self.cols + i as usize).is_some_and(|b| *b)
    }
}

/// The courses along `lines`, those that run into another meeting its water. With `found` (the
/// streams of the terrain) they widen as they gather water; `scale` makes them wider or
/// narrower in places and `style` picks the look of each one's water by its middle.
pub fn courses_of(base: &Heightmap, lines: &[Vec<[f32; 2]>], g: &crate::library::RiverGen, found: Option<&Found>, scale: impl Fn([f32; 2]) -> f32, style: impl Fn([f32; 2]) -> RiverStyle) -> Vec<Course> {
    let mut courses: Vec<Course> = lines
        .iter()
        .filter_map(|l| course_by(base, l, g, |p| found.map_or(1.0, |f| f.share(&g.find, p)) * scale(p)))
        .map(|mut c| {
            c.style = style(c.points[c.points.len() / 2]);
            c
        })
        .collect();
    join(&mut courses, (base.cell * 2.0).max(STEP_M * 2.0));
    courses
}

/// The water models of `courses`, with the models put in `w`'s list of models.
pub fn water_objects(w: &mut World, root: Option<&Path>, courses: &[Course]) -> Result<Vec<Obj>> {
    let mut objects = Vec::new();
    for c in courses {
        for (path, mut o) in generate(&w.meta.map_id, root, c)? {
            o.model = w.objects.intern(&crate::objects::ObjectStore::normalize_path(&path));
            objects.push(o);
        }
    }
    Ok(objects)
}

/// What the water does where it crosses a generated road.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RoadCrossing {
    /// Roads are changed where the water crosses them.
    pub on: bool,
    /// Water at least this wide, in metres, gets a bridge; narrower water a ford.
    pub bridge_from: f32,
    /// The kind of bridge, one of `road_net::bridge::KINDS`.
    pub bridge: String,
}

impl Default for RoadCrossing {
    fn default() -> Self {
        Self { on: true, bridge_from: 6.0, bridge: "timber".into() }
    }
}

/// Where the courses cross the generated roads of `net`: wide water gets the road on a bridge
/// over it, narrow water a ford, where the road leaves its graded bed and runs on the ground
/// through the shallow water. Returns the fords, for the bed to be made gentle there, and how
/// many bridges were made. Roads on bridges or in tunnels and railways are left alone.
pub fn cross_roads(net: &mut crate::road_net::RoadNet, courses: &[Course], s: &RoadCrossing) -> (Vec<[f32; 3]>, usize) {
    let mut fords = Vec::new();
    let mut bridges = 0;
    if !s.on {
        return (fords, bridges);
    }
    let mut done: std::collections::HashSet<u64> = std::collections::HashSet::new();
    // Each change splits a road, so the crossings are looked for again after it.
    for _ in 0..10_000 {
        let mut hit = None;
        'edges: for e in &net.edges {
            if done.contains(&e.id) || e.bridge.is_some() || e.tunnel.is_some() || crate::road_net::rail::is_rail(&e.family) {
                continue;
            }
            let (Some(a), Some(b)) = (net.node(e.a), net.node(e.b)) else { continue };
            let (a, b) = (a.pos, b.pos);
            let length = (b[0] - a[0]).hypot(b[1] - a[1]);
            if length < 0.5 {
                continue;
            }
            let dir = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
            for c in courses {
                for k in 0..c.points.len().saturating_sub(1) {
                    let (p, q) = (c.points[k], c.points[k + 1]);
                    let Some((t, u)) = intersect(a, b, p, q) else { continue };
                    let half = c.half[k] + (c.half[k + 1] - c.half[k]) * u;
                    let (rx, rz) = (q[0] - p[0], q[1] - p[1]);
                    let sin = ((dir[0] * rz - dir[1] * rx).abs() / rx.hypot(rz).max(1e-4)).max(0.3);
                    let bridge = half * 2.0 >= s.bridge_from;
                    // A bridge stands on both banks; a ford comes down to the water gently.
                    let reach = if bridge { (half + c.tuck + 3.0) / sin } else { (half + 12.0) / sin };
                    hit = Some((e.id, a, dir, length, t * length, reach, bridge, [p[0] + rx * u, p[1] + rz * u]));
                    break 'edges;
                }
            }
        }
        let Some((id, a, dir, length, along, reach, bridge, at)) = hit else { break };
        fords.extend((!bridge).then_some([at[0], at[1], reach + 2.0]));
        if !bridge && net.edge(id).is_some_and(|e| e.grade.is_none()) {
            // A road that keeps its ground runs through the water as it is.
            done.insert(id);
            continue;
        }
        let point = |m: f32| [a[0] + dir[0] * m, a[1] + dir[1] * m];
        let mut middle = id;
        if along - reach > 1.0 {
            let Some(n) = net.split_edge(id, point(along - reach)) else { break };
            match net.edges.iter().find(|e| e.a == n && e.id != id) {
                Some(e) => middle = e.id,
                None => break,
            }
        }
        if along + reach < length - 1.0 {
            net.split_edge(middle, point(along + reach));
        }
        if bridge {
            net.set_built(middle, Some(crate::road_net::bridge::Bridge::new(&s.bridge)), None);
            bridges += 1;
        } else if let Some(e) = net.edges.iter_mut().find(|e| e.id == middle) {
            e.grade = None;
        }
        done.insert(middle);
    }
    (fords, bridges)
}

/// Where segments `a`-`b` and `p`-`q` cross, as parts of the way along each.
pub(crate) fn intersect(a: [f32; 2], b: [f32; 2], p: [f32; 2], q: [f32; 2]) -> Option<(f32, f32)> {
    let (r, s) = ([b[0] - a[0], b[1] - a[1]], [q[0] - p[0], q[1] - p[1]]);
    let den = r[0] * s[1] - r[1] * s[0];
    if den.abs() < 1e-9 {
        return None;
    }
    let (dx, dz) = (p[0] - a[0], p[1] - a[1]);
    let t = (dx * s[1] - dz * s[0]) / den;
    let u = (dx * r[1] - dz * r[0]) / den;
    ((0.0..=1.0).contains(&t) && (0.0..1.0).contains(&u)).then_some((t, u))
}

/// `courses` with the stretches that run in the water behind a dam or under its body left out:
/// a river ends in the reservoir (one point past its shore, so its water goes under the lake's)
/// and starts again at the foot of the dam, where the outlet lets the water out. Stretches too
/// short for water are dropped.
pub fn through_dams(base: &Heightmap, courses: Vec<Course>, dams: &[crate::dams::Barrier]) -> Vec<Course> {
    if dams.is_empty() {
        return courses;
    }
    let mut out = Vec::with_capacity(courses.len());
    for c in courses {
        let held: Vec<bool> = c.points.iter().map(|p| dams.iter().any(|d| d.holds(base, *p))).collect();
        if !held.contains(&true) {
            out.push(c);
            continue;
        }
        let mut k = 0;
        while k < held.len() {
            if held[k] {
                k += 1;
                continue;
            }
            let start = k;
            while k < held.len() && !held[k] {
                k += 1;
            }
            // Into the lake, not out from under the dam.
            let end = if k < held.len() && dams.iter().any(|d| d.in_lake(c.points[k])) { k + 1 } else { k };
            if end - start >= 3 {
                out.push(Course { points: c.points[start..end].to_vec(), level: c.level[start..end].to_vec(), half: c.half[start..end].to_vec(), tuck: c.tuck, style: c.style });
            }
        }
    }
    out
}

/// What a river with its own water makes.
pub struct Output {
    /// The water models, then the stones and plants of the banks.
    pub objects: Vec<Obj>,
    /// The mask with the bed and banks painted, when they are.
    pub mask: Option<Vec<u8>>,
    /// The bed, when the generator cuts one.
    pub modifier: Option<TerrainModifier>,
    pub courses: Vec<Course>,
    /// The generated roads with their bridges and fords, when they were changed.
    pub roads: Option<crate::road_net::RoadNet>,
    pub bridges: usize,
}

/// A river along `line` on `w`: its course, bed, water models and banks, with the models put
/// in `w`'s list of models. The object sets of `g.shore` must have their presets filled in;
/// `paint` lets the banks into the mask.
pub fn run(w: &mut World, root: Option<&Path>, line: &[[f32; 2]], g: &crate::library::RiverGen, paint: bool) -> Result<Output> {
    let dams = crate::dams::Barrier::all(w);
    run_many(w, root, &[line.to_vec()], g, paint, None, &dams)
}

/// The fords and bridges of `courses` on the roads of `w`, and the bed with its fords: the
/// roads are returned only when changed.
pub fn bed_and_crossings(w: &World, courses: &[Course], g: &crate::library::RiverGen) -> (Option<TerrainModifier>, Option<crate::road_net::RoadNet>, usize) {
    let mut net = w.road_net.clone();
    let (fords, bridges) = if g.modify_terrain { cross_roads(&mut net, courses, &g.cross) } else { (Vec::new(), 0) };
    let modifier = g.modify_terrain.then(|| {
        let mut m = bed_modifier_of(courses, g, 0, "", &fords);
        if let ModShape::Line { channel: Some(Channel { levee: Some(l), .. }), .. } = &mut m.shape {
            l.gaps = levee_gaps(&net, courses, l);
        }
        m
    });
    (modifier, (net != w.road_net).then_some(net), bridges)
}

/// Where the roads and railways of the network cross the courses, with how far round the
/// levees are left out there so the roads keep their way over the river.
pub fn levee_gaps(net: &crate::road_net::RoadNet, courses: &[Course], l: &crate::world::Levee) -> Vec<[f32; 3]> {
    let mut gaps = Vec::new();
    for e in &net.edges {
        let (Some(a), Some(b)) = (net.node(e.a), net.node(e.b)) else { continue };
        let (a, b) = (a.pos, b.pos);
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        if length < 0.5 {
            continue;
        }
        for c in courses {
            for k in 0..c.points.len().saturating_sub(1) {
                let (p, q) = (c.points[k], c.points[k + 1]);
                let Some((_, u)) = intersect(a, b, p, q) else { continue };
                let (rx, rz) = (q[0] - p[0], q[1] - p[1]);
                // A road crossing at a slant meets the levee farther along the river.
                let sin = (((b[0] - a[0]) * rz - (b[1] - a[1]) * rx).abs() / (length * rx.hypot(rz).max(1e-4))).max(0.3);
                let half = c.half[k] + (c.half[k + 1] - c.half[k]) * u;
                gaps.push([p[0] + rx * u, p[1] + rz * u, (half + l.gap + l.top * 0.5) / sin + 8.0]);
            }
        }
    }
    gaps
}

/// Rivers along each of `lines`; with `found` (the streams of the terrain) they widen as they
/// gather water, and a stream that runs into another meets its water. They go through `dams`
/// (see [`through_dams`]).
pub fn run_many(w: &mut World, root: Option<&Path>, lines: &[Vec<[f32; 2]>], g: &crate::library::RiverGen, paint: bool, found: Option<&Found>, dams: &[crate::dams::Barrier]) -> Result<Output> {
    use crate::pond_shore::{self, ShoreKind, Water};
    let courses = courses_of(&w.base, lines, g, found, |_| 1.0, |_| g.style);
    let courses = through_dams(&w.base, courses, dams);
    if courses.is_empty() {
        anyhow::bail!("The line is too short");
    }
    let (modifier, roads, bridges) = bed_and_crossings(w, &courses, g);
    let mut objects = water_objects(w, root, &courses)?;
    let waters: Vec<(Water, ShoreKind)> = courses.iter().map(|c| (Water::River(c), ShoreKind::from(c.style))).collect();
    let mut mask = None;
    if paint && g.shore.paint {
        let before = w.mask.data.clone();
        let mut data = before.clone();
        pond_shore::paint_waters(w, &mut data, &waters, &g.shore, |_, _| false);
        let protected = pond_shore::painted_layers_of(&w.layers, waters.iter().map(|x| x.1), &g.shore);
        w.mask.data = data;
        crate::mask_limit::enforce_changed(w, &before, &protected);
        mask = Some(w.mask.data.clone());
    }
    objects.extend(pond_shore::objects_of(w, &waters, &g.shore, |_, _| true)?);
    drop(waters);
    Ok(Output { objects, mask, modifier, courses, roads, bridges })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::RiverGen;

    /// A valley running down to the east, 2 m per 100 m, with its floor along z = 100.
    fn valley() -> Heightmap {
        let mut h = Heightmap::new(129, 129, 2.0, 0.0);
        for j in 0..129 {
            for i in 0..129 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                h.set(i, j, 50.0 - x * 0.02 + ((z - 128.0).abs() * 0.15));
            }
        }
        h
    }

    fn line() -> Vec<[f32; 2]> {
        vec![[20.0, 128.0], [120.0, 140.0], [230.0, 120.0]]
    }

    #[test]
    fn water_runs_downhill_whichever_way_the_line_was_drawn() {
        let h = valley();
        let g = RiverGen::default();
        let mut back = line();
        back.reverse();
        for l in [line(), back] {
            let c = course(&h, &l, &g).unwrap();
            assert!(c.points[0][0] < c.points.last().unwrap()[0], "starts at the high west end");
            assert!(c.level.windows(2).all(|w| w[1] <= w[0] + 1e-4), "never rises");
            for (p, level) in c.points.iter().zip(&c.level) {
                assert!(*level < h.sample(p[0], p[1]), "the water lies under the land");
            }
        }
    }

    #[test]
    fn the_water_has_no_gaps_and_its_pieces_meet() {
        let h = valley();
        let c = course(&h, &line(), &RiverGen::default()).unwrap();
        let models = build_models(&c);
        let length: f32 = c.points.windows(2).map(|w| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])).sum();
        assert_eq!(models.len(), (length / (TILE_M * TILES_PER_MODEL as f32)).ceil() as usize);
        // Every model ends where the next one starts, at the same height.
        let ends: Vec<(Vec<[f32; 3]>, Vec<[f32; 3]>)> = models
            .iter()
            .map(|(_, m, o)| {
                let vis = m.lod(1.0).unwrap();
                let world: Vec<[f32; 3]> = vis.points.iter().map(|(p, _)| [p[0] + o[0], p[1] + o[1], p[2] + o[2]]).collect();
                (world.clone(), world)
            })
            .collect();
        for k in 1..ends.len() {
            let shared = ends[k].0.iter().filter(|p| ends[k - 1].1.iter().any(|q| (p[0] - q[0]).abs() < 0.01 && (p[1] - q[1]).abs() < 0.01 && (p[2] - q[2]).abs() < 0.01)).count();
            assert!(shared >= 2, "model {k} shares {shared} points with the one before");
        }
        // The same course gives the same files.
        let again = build_models(&c);
        assert_eq!(models.iter().map(|m| &m.0).collect::<Vec<_>>(), again.iter().map(|m| &m.0).collect::<Vec<_>>());
        // Faces look up, and the water is as wide as asked with its tuck.
        let (_, m, _) = &models[0];
        let vis = m.lod(1.0).unwrap();
        let (lo, hi) = vis.bounds().unwrap();
        assert!(hi[2] - lo[2] > RiverGen::default().width * 0.5, "{lo:?}..{hi:?}");
        assert_eq!(vis.faces[0].material, RiverStyle::River.material());
        assert_eq!(m.lod(LOD_ROADWAY).unwrap().faces[0].texture, RiverStyle::River.roadway());
        assert!(m.lod(LOD_MEMORY).unwrap().selections().any(|(n, _)| n == "sound_waterstream_1"));
        let back = Model::read(&m.write()).expect("valid MLOD");
        assert_eq!(back.lod(LOD_GEOMETRY).unwrap().property("autocenter").as_deref(), Some("0"));
    }

    #[test]
    fn the_bed_is_rounded_under_the_water_with_banks_beside_it() {
        let mut w = World::new(crate::world::WorldMeta::new("t", 129, 2.0), 0.0);
        w.base = valley();
        w.height = w.base.clone();
        let g = RiverGen { width: 8.0, depth: 1.0, sink: 1.5, falloff: 20.0, bank_slope: 30.0, width_change: 0.0, ..Default::default() };
        let c = course(&w.base, &line(), &g).unwrap();
        w.modifiers.push(bed_modifier(&c, &g, 1, "river"));
        w.recompose(None);
        let k = c.points.len() / 2;
        let (p, level, side) = (c.points[k], c.level[k], sides(&c.points)[k]);
        let at = |o: f32| w.height.sample(p[0] + side[0] * o, p[1] + side[1] * o);
        assert!((at(0.0) - (level - 1.0)).abs() < 0.35, "middle {} for floor {}", at(0.0), level - 1.0);
        assert!(at(2.0) > at(0.0) && at(2.0) < level, "the bed rises toward the shore");
        for o in [-8.0, 8.0] {
            assert!(at(o) > level && at(o) < level + 4.0 * 0.58 + 0.5, "bank at {o}: {} over water {level}", at(o));
        }
    }

    #[test]
    fn levees_rise_along_the_banks_and_not_round_the_ends() {
        // A flat floor falling to the east, with no valley to hide the levees in.
        let mut flat = Heightmap::new(129, 129, 2.0, 0.0);
        for j in 0..129 {
            for i in 0..129 {
                flat.set(i, j, 50.0 - i as f32 * 2.0 * 0.02);
            }
        }
        let line = vec![[30.0, 128.0], [230.0, 128.0]];
        let run = |side: LeveeSide| {
            let mut w = World::new(crate::world::WorldMeta::new("t", 129, 2.0), 0.0);
            w.base = flat.clone();
            w.height = w.base.clone();
            let g = RiverGen { width: 8.0, width_change: 0.0, levees: Levees { on: true, side, ..Default::default() }, ..Default::default() };
            let c = course(&w.base, &line, &g).unwrap();
            w.modifiers.push(bed_modifier(&c, &g, 1, "river"));
            w.recompose(None);
            (w, c)
        };
        let l = Levees::default();
        let (w, c) = run(LeveeSide::Both);
        let k = c.points.len() / 2;
        let (p, level, half) = (c.points[k], c.level[k], c.half[k]);
        // Looking downstream (east), the right bank is to the south (-z).
        let at = |w: &World, o: f32| w.height.sample(p[0], p[1] - o);
        for o in [half + l.gap, -(half + l.gap)] {
            assert!((at(&w, o) - (level + l.height)).abs() < 0.3, "top at {o}: {} for {}", at(&w, o), level + l.height);
        }
        // Past its outer foot the ground is as it was.
        let far = half + l.gap + l.top * 0.5 + 6.0 / l.slope.to_radians().tan() + 2.0;
        assert!((at(&w, far) - flat.sample(p[0], p[1] - far)).abs() < 0.05);
        // Behind the start of the river there is no levee curling round its end.
        let behind = [c.points[0][0] - half - l.gap, c.points[0][1]];
        assert!((w.height.sample(behind[0], behind[1]) - flat.sample(behind[0], behind[1])).abs() < 0.05);
        // One side only.
        let (right, _) = run(LeveeSide::Right);
        assert!((at(&right, half + l.gap) - (level + l.height)).abs() < 0.3);
        assert!(at(&right, -(half + l.gap)) < level + 1.5);
        let (left, _) = run(LeveeSide::Left);
        assert!(at(&left, half + l.gap) < level + 1.5);
        // A road crossing the river keeps its way: the levee is left out round it and comes
        // back farther along.
        let mut net = crate::road_net::RoadNet::default();
        let (a, b) = (net.add_node([130.0, 40.0]), net.add_node([130.0, 220.0]));
        net.connect(a, b, "asf2").unwrap();
        let mut gw = World::new(crate::world::WorldMeta::new("t", 129, 2.0), 0.0);
        gw.base = flat.clone();
        gw.height = gw.base.clone();
        gw.road_net = net;
        let g = RiverGen { width: 8.0, width_change: 0.0, levees: Levees { on: true, ..Default::default() }, cross: RoadCrossing { on: false, ..Default::default() }, ..Default::default() };
        let gc = course(&gw.base, &line, &g).unwrap();
        let (m, _, _) = bed_and_crossings(&gw, std::slice::from_ref(&gc), &g);
        gw.modifiers.push(m.unwrap());
        gw.recompose(None);
        let k = gc.points.iter().position(|p| (p[0] - 130.0).abs() < 2.1).unwrap();
        let (p, level, half) = (gc.points[k], gc.level[k], gc.half[k]);
        let on_road = gw.height.sample(130.0, p[1] - half - l.gap);
        assert!(on_road < level + 1.5, "{on_road} over water {level}");
        let away = gw.height.sample(200.0, p[1] - half - l.gap);
        assert!((away - (gc.level[gc.points.iter().position(|q| (q[0] - 200.0).abs() < 2.1).unwrap()] + l.height)).abs() < 0.3, "{away}");
        // A bed with levees still reads in a version that knows none, without them.
        let m = bed_modifier(&c, &RiverGen { levees: Levees { on: true, ..Default::default() }, ..Default::default() }, 1, "river");
        let mut v = serde_json::to_value(&m.shape).unwrap();
        let channel = v["Line"]["channel"].as_object_mut().unwrap();
        assert!(channel.remove("levee").is_some());
        let plain: ModShape = serde_json::from_value(v).unwrap();
        assert!(matches!(plain, ModShape::Line { channel: Some(crate::world::Channel { levee: None, .. }), .. }));
        // Without levees nothing new is written.
        let none = serde_json::to_value(&bed_modifier(&c, &RiverGen::default(), 1, "river").shape).unwrap();
        assert!(none["Line"]["channel"].get("levee").is_none());
    }

    /// An older version that saved the project dropped the generator's link to its bed: the
    /// bed is found again by its name, and a bed some generator owns is not.
    #[test]
    fn a_bed_whose_generator_lost_it_is_found_again() {
        let mut w = World::new(crate::world::WorldMeta::new("t", 129, 2.0), 0.0);
        w.base = valley();
        let g = RiverGen::default();
        let c = course(&w.base, &line(), &g).unwrap();
        w.modifiers.push(bed_modifier(&c, &g, 7, "Biomes"));
        w.modifiers.push(TerrainModifier { id: 8, name: "Biomes".into(), ..w.modifiers[0].clone() });
        let mut inst = crate::library::GeneratorInstance { id: 1, name: "Biomes".into(), kind: crate::library::GeneratorKind::River(g), target: crate::library::GenTarget::Map, objects: Vec::new(), modifier: None, mask_modifier: None, sat_modifier: None, removed: Vec::new(), holes: Vec::new(), courses: Vec::new(), river_modifier: Some(8), ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() };
        w.generators.push(inst.clone());
        assert_eq!(w.lost_bed("Biomes"), Some(7));
        assert_eq!(w.lost_bed("Other"), None);
        inst.modifier = Some(7);
        w.generators[0] = inst;
        assert_eq!(w.lost_bed("Biomes"), None);
    }

    #[test]
    fn streams_are_found_in_the_valleys_and_widen_downstream() {
        let h = valley();
        let f = CourseFind { min_wetness: 0.5, min_length: 100.0, source_width: 0.3, ..Default::default() };
        // With no sea the water runs off the edge of the map: no river.
        assert!(find(&h, -10.0, &[], &f).lines.is_empty());
        // The east end of the valley is under the sea.
        let sea = 45.5;
        let found = find(&h, sea, &[], &f);
        assert!(!found.lines.is_empty());
        let long = found.lines.iter().max_by_key(|l| l.len()).unwrap();
        // It runs down the floor of the valley, along z = 128.
        let mid = long[long.len() / 2];
        assert!((mid[1] - 128.0).abs() < 12.0, "{mid:?}");
        let g = RiverGen { width: 10.0, width_change: 0.0, ..Default::default() };
        let mut w = World::new(crate::world::WorldMeta::new("t", 129, 2.0), 0.0);
        w.base = h.clone();
        w.height = h.clone();
        let out = run_many(&mut w, None, &found.lines, &g, false, Some(&found), &[]).unwrap();
        let c = out.courses.iter().max_by_key(|c| c.points.len()).unwrap();
        assert!(c.half.windows(2).all(|p| p[1] >= p[0] - 1e-4), "the water only widens downstream");
        assert!(c.half[0] < c.half[c.half.len() - 1], "narrow at the source");
        // Only the stretches inside an area are kept.
        let west = vec![[0.0, 0.0], [120.0, 0.0], [120.0, 256.0], [0.0, 256.0]];
        let part = find(&h, sea, &[west], &CourseFind { min_length: 40.0, ..f });
        assert!(part.lines.iter().flatten().all(|p| p[0] <= 121.0));
    }

    #[test]
    fn a_stream_meets_the_water_it_runs_into_and_one_bed_holds_both() {
        let main = Course { points: (0..20).map(|i| [i as f32 * 10.0, 0.0]).collect(), level: (0..20).map(|i| 20.0 - i as f32 * 0.5).collect(), half: vec![5.0; 20], tuck: 1.0, style: RiverStyle::River };
        let side = Course { points: (0..10).map(|i| [100.0, 90.0 - i as f32 * 10.0]).collect(), level: (0..10).map(|i| 18.0 - i as f32).collect(), half: vec![2.0; 10], tuck: 1.0, style: RiverStyle::River };
        let mut both = vec![main, side];
        join(&mut both, 8.0);
        // The main river is at 15 m where the stream ends: its end is raised to that.
        assert_eq!(*both[1].level.last().unwrap(), 15.0);
        assert!(both[1].level.windows(2).all(|p| p[1] <= p[0]));
        let m = bed_modifier_of(&both, &RiverGen::default(), 1, "r", &[]);
        let ModShape::Line { points, gaps, channel: Some(c), .. } = &m.shape else { panic!() };
        assert_eq!(points.len(), 30);
        assert_eq!(gaps, &vec![19]);
        assert_eq!(c.level.len(), 30);
    }

    #[test]
    fn a_wide_river_takes_the_road_on_a_bridge_and_a_stream_gets_a_ford() {
        let net = || {
            let mut net = crate::road_net::RoadNet::default();
            let (a, b) = (net.add_node([0.0, 100.0]), net.add_node([400.0, 100.0]));
            let e = net.connect(a, b, "asf2").unwrap();
            net.edges.iter_mut().find(|x| x.id == e).unwrap().grade = Some(Default::default());
            net
        };
        let across = |half: f32| Course { points: (0..20).map(|i| [200.0, i as f32 * 10.0]).collect(), level: vec![10.0; 20], half: vec![half; 20], tuck: 1.0, style: RiverStyle::River };
        let s = RoadCrossing::default();
        // A river 10 m wide: the road runs on a bridge from bank to bank, on the ground beside.
        let mut wide = net();
        let (fords, bridges) = cross_roads(&mut wide, &[across(5.0)], &s);
        assert!(fords.is_empty() && bridges == 1);
        assert_eq!(wide.edges.len(), 3);
        let on: Vec<_> = wide.edges.iter().filter(|e| e.bridge.is_some()).collect();
        assert_eq!(on.len(), 1);
        let xs: Vec<f32> = [on[0].a, on[0].b].iter().map(|n| wide.node(*n).unwrap().pos[0]).collect();
        assert!(xs.iter().all(|x| (x - 200.0).abs() > 5.0 && (x - 200.0).abs() < 15.0), "{xs:?}");
        assert_eq!(on[0].bridge.as_ref().unwrap().kind, "timber");
        // A second run finds the bridge there and changes nothing.
        let again = wide.clone();
        cross_roads(&mut wide, &[across(5.0)], &s);
        assert_eq!(wide, again);
        // A stream 3 m wide: a ford, where the road keeps to the ground.
        let mut narrow = net();
        let (fords, bridges) = cross_roads(&mut narrow, &[across(1.5)], &s);
        assert_eq!((fords.len(), bridges), (1, 0));
        assert_eq!(narrow.edges.iter().filter(|e| e.grade.is_none()).count(), 1);
        assert!(narrow.edges.iter().all(|e| e.bridge.is_none()));
        // The bed is gentle and shallow at the ford.
        let mut w = World::new(crate::world::WorldMeta::new("t", 201, 2.0), 0.0);
        w.base = Heightmap::new(201, 201, 2.0, 14.0);
        w.modifiers.push(bed_modifier_of(std::slice::from_ref(&across(1.5)), &RiverGen::default(), 1, "r", &fords));
        w.recompose(None);
        let h = &w.height;
        let (ford, away) = (h.sample(200.0 + 8.0, 100.0), h.sample(200.0 + 8.0, 30.0));
        assert!(ford < away - 0.5, "the ground beside the ford comes down to it: {ford} {away}");
        assert!(h.sample(200.0, 100.0) > 10.0 - crate::world::FORD_DEPTH - 0.1, "shallow at the ford");
        // Switched off, roads stay as they are.
        let mut off = net();
        cross_roads(&mut off, &[across(5.0)], &RoadCrossing { on: false, ..s });
        assert_eq!(off, net());
    }

    #[test]
    fn old_rivers_keep_their_pieces_and_old_versions_see_a_flat_bed() {
        // A river saved before this version has no `mesh`: it stays one of pieces.
        let old: RiverGen = serde_json::from_str(r#"{"width":24.0,"depth":3.0,"falloff":8.0,"model":"dz\\water\\streams\\river_24_24.p3d"}"#).unwrap();
        assert!(!old.mesh);
        assert!(RiverGen::default().mesh);
        // The bed of a new river reads in a version that knows no cross-section as a strip.
        let c = course(&valley(), &line(), &RiverGen::default()).unwrap();
        let m = bed_modifier(&c, &RiverGen::default(), 1, "river");
        let mut v = serde_json::to_value(&m.shape).unwrap();
        let fields = v.get_mut("Line").and_then(|l| l.as_object_mut()).unwrap();
        for key in ["points", "heights", "half_width", "gaps", "bank"] {
            assert!(fields.contains_key(key), "{key}");
        }
        assert!(fields.remove("channel").is_some());
        let plain: ModShape = serde_json::from_value(v).unwrap();
        assert!(matches!(plain, ModShape::Line { channel: None, .. }));
        // Older CourseFind without `max_slope` loads with the default limit.
        let old_find: CourseFind = serde_json::from_str(r#"{"min_wetness":0.55,"min_length":400.0,"source_width":0.4}"#).unwrap();
        assert_eq!(old_find.max_slope, CourseFind::default().max_slope);
    }

    #[test]
    fn steep_mountain_headwaters_are_trimmed_by_max_slope() {
        // High plateau (x in 0..70, ~1.7°), steep mountain drop (x in 70..110, ~22°), then a gentle valley (x in 110..256, ~1.7°).
        let mut h = Heightmap::new(129, 129, 2.0, 0.0);
        for j in 0..129 {
            for i in 0..129 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                let along = if x < 70.0 {
                    66.0 + (70.0 - x) * 0.03
                } else if x < 110.0 {
                    50.0 + (110.0 - x) * 0.40
                } else {
                    50.0 - (x - 110.0) * 0.03
                };
                h.set(i, j, along + (z - 128.0).abs() * 0.15);
            }
        }
        let sea = 46.5;
        let unlimited = find(&h, sea, &[], &CourseFind { min_wetness: 0.4, min_length: 80.0, max_slope: 0.0, ..Default::default() });
        let capped = find(&h, sea, &[], &CourseFind { min_wetness: 0.4, min_length: 80.0, max_slope: 8.0, ..Default::default() });
        let start_x = |f: &Found| f.lines.iter().max_by_key(|l| l.len()).unwrap()[0][0];
        assert!(start_x(&unlimited) < 60.0, "without limit it starts on the high plateau: {}", start_x(&unlimited));
        assert!(start_x(&capped) >= 105.0, "with 8° limit it begins below the steep drop: {}", start_x(&capped));
        // A limit tighter than even the gentle valley drops the stream completely.
        let flat_only = find(&h, sea, &[], &CourseFind { min_wetness: 0.4, min_length: 80.0, max_slope: 0.5, ..Default::default() });
        assert!(flat_only.lines.is_empty());
    }

    #[test]
    fn source_styles_shape_the_head_of_the_river() {
        let h = valley();
        let l = vec![[10.0, 128.0], [240.0, 128.0]];
        let spring = course(&h, &l, &RiverGen { width: 10.0, width_change: 0.0, source: RiverSource::Spring, ..Default::default() }).unwrap();
        let pond = course(&h, &l, &RiverGen { width: 10.0, width_change: 0.0, source: RiverSource::Pond, ..Default::default() }).unwrap();
        let flat = course(&h, &l, &RiverGen { width: 10.0, width_change: 0.0, source: RiverSource::Flat, ..Default::default() }).unwrap();
        assert_eq!(spring.half[0], 0.0, "spring tapers to a point");
        assert!(spring.half[spring.half.len() / 2] > 4.5);
        assert!(spring.level.windows(2).all(|w| w[1] <= w[0] + 1e-4), "course level never rises");
        let spring_rows = rows(&spring);
        assert!(spring_rows[0].level < spring.level[0] - 0.1, "water mesh tip tucks under the bed");
        assert_eq!(spring_rows[0].edge, 0.0, "water mesh tip closes to a point");
        assert_eq!(pond.half[0], 0.0, "pond closes cleanly at the back");
        assert!(pond.level.windows(2).all(|w| w[1] <= w[0] + 1e-4), "pond course level never rises");
        let pond_peak = pond.half.iter().take(12).copied().fold(0.0f32, f32::max);
        assert!(pond_peak > flat.half[0] * 1.4, "source pond widens wider than the river: {pond_peak} vs {}", flat.half[0]);
        assert!(flat.half[0] > 4.5, "flat end keeps the full initial width");
        // Older projects without `source` load with the default tapered spring.
        let old: RiverGen = serde_json::from_str(r#"{"width":10.0}"#).unwrap();
        assert_eq!(old.source, RiverSource::Spring);
    }

    #[test]
    fn flat_straight_courses_meander_and_parallel_duplicates_are_dropped() {
        // Completely flat plain: a ruler-straight 1 km diagonal should gain gentle meanders while keeping ends fixed.
        let flat = Heightmap::new(128, 128, 16.0, 20.0);
        let straight: Vec<[f32; 2]> = (0..=80).map(|i| [100.0 + i as f32 * 10.0, 100.0 + i as f32 * 10.0]).collect();
        let bent = meander_flat(&flat, &straight, 1);
        assert_eq!(bent[0], straight[0]);
        assert_eq!(bent.last(), straight.last());
        let max_dev = bent.iter().zip(&straight).map(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1])).fold(0.0f32, f32::max);
        assert!(max_dev > 3.0 && max_dev < 35.0, "gentle meander deviation expected, got {max_dev}");

        // Tight zig-zag is smoothed down.
        let zigzag: Vec<[f32; 2]> = (0..=40).map(|i| [i as f32 * 12.0, 100.0 + if i % 2 == 0 { 15.0 } else { -15.0 }]).collect();
        let sm = smooth_course_line(&zigzag, 14);
        let amp = sm[5..35].iter().map(|p| (p[1] - 100.0).abs()).fold(0.0f32, f32::max);
        assert!(amp < 2.0, "zig-zag should be smoothed out, got amp={amp}");

        // Parallel duplicate 25 m away is dropped, while a perpendicular tributary is kept.
        let main: Vec<[f32; 2]> = (0..=50).map(|i| [100.0 + i as f32 * 15.0, 500.0]).collect();
        let parallel: Vec<[f32; 2]> = (0..=45).map(|i| [100.0 + i as f32 * 15.0, 525.0]).collect();
        let trib: Vec<[f32; 2]> = (0..=30).map(|i| [450.0, 100.0 + i as f32 * 13.0]).collect();
        let kept = drop_parallel_runs(vec![main, parallel, trib], 45.0);
        assert_eq!(kept.len(), 2, "main river and side tributary kept, parallel duplicate dropped");
    }
}
