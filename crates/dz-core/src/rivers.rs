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
        let mut v: Vec<f32> = points
            .iter()
            .zip(&side)
            .map(|(p, s)| [-1.0f32, 0.0, 1.0].iter().map(|o| base.sample(p[0] + s[0] * half * o, p[1] + s[1] * half * o)).fold(f32::MAX, f32::min))
            .collect();
        for _ in 0..24 {
            let prev = v.clone();
            for k in 1..prev.len() - 1 {
                v[k] = (prev[k - 1] + 2.0 * prev[k] + prev[k + 1]) / 4.0;
            }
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
    let sink = if g.modify_terrain { g.sink } else { 0.0 };
    let level: Vec<f32> = surface.iter().map(|h| h - sink + g.water_offset).collect();
    let noise = crate::noise::Perlin::new(g.seed);
    let mut run = 0.0;
    let mut halves = Vec::with_capacity(points.len());
    for k in 0..points.len() {
        if k > 0 {
            run += (points[k][0] - points[k - 1][0]).hypot(points[k][1] - points[k - 1][1]);
        }
        let n = noise.get(run / 70.0, 0.37);
        // A bed narrower than the points of the heightmap would leave the ground between them
        // over the water, so the water is never narrower than they allow.
        halves.push((half * (1.0 + g.width_change.clamp(0.0, 1.0) * 0.6 * n)).max(0.4).max(base.cell * 0.75));
    }
    let bank = g.bank_slope.clamp(5.0, 80.0).to_radians().tan();
    // The water reaches under the banks far enough that they hide its edge, also where the
    // ground between the points of the heightmap runs straight.
    let tuck = (0.6 / bank).max(base.cell * 0.6).clamp(0.5, 6.0);
    Some(Course { points, level, half: halves, tuck, style: g.style })
}

/// The bed under a course: a line modifier with the cross-section of a river. Older versions,
/// which do not know the cross-section, level a flat strip at the bottom of the bed instead.
pub fn bed_modifier(c: &Course, g: &crate::library::RiverGen, id: u64, name: &str) -> TerrainModifier {
    let level: Vec<f32> = c.level.iter().map(|l| l - g.water_offset).collect();
    let heights: Vec<f32> = level.iter().map(|l| l - g.depth).collect();
    let widest = c.half.iter().copied().fold(0.0, f32::max);
    let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in &c.points {
        (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
    }
    let channel = Channel { level, half: c.half.clone(), depth: g.depth.max(0.0), bank: g.bank_slope.clamp(5.0, 80.0).to_radians().tan() };
    TerrainModifier {
        id,
        name: name.to_string(),
        enabled: true,
        x: (x0 + x1) * 0.5,
        z: (z0 + z1) * 0.5,
        yaw: 0.0,
        shape: ModShape::Line { points: c.points.clone(), heights, half_width: widest, gaps: Vec::new(), bank: None, channel: Some(channel) },
        mode: ModMode::Flatten,
        target: None,
        amount: 0.0,
        falloff: g.falloff.max(1.0),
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
                out.push(Row { s: cut, at: [mix(a[0], b[0]), mix(a[1], b[1])], side: [sd[0] / l, sd[1] / l], level: mix(c.level[k - 1], c.level[k]), edge: mix(c.half[k - 1], c.half[k]) + c.tuck });
                cut += TILE_M;
            }
            s += seg;
        }
        out.push(Row { s, at: c.points[k], side: side[k], level: c.level[k], edge: c.half[k] + c.tuck });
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

/// What a river with its own water makes.
pub struct Output {
    /// The water models, then the stones and plants of the banks.
    pub objects: Vec<Obj>,
    /// The mask with the bed and banks painted, when they are.
    pub mask: Option<Vec<u8>>,
    /// The bed, when the generator cuts one.
    pub modifier: Option<TerrainModifier>,
    pub course: Course,
}

/// A river along `line` on `w`: its course, bed, water models and banks, with the models put
/// in `w`'s list of models. The object sets of `g.shore` must have their presets filled in;
/// `paint` lets the banks into the mask.
pub fn run(w: &mut World, root: Option<&Path>, line: &[[f32; 2]], g: &crate::library::RiverGen, paint: bool) -> Result<Output> {
    use crate::pond_shore::{self, ShoreKind, Water};
    let course = course(&w.base, line, g).ok_or_else(|| anyhow::anyhow!("The line is too short"))?;
    let modifier = g.modify_terrain.then(|| bed_modifier(&course, g, 0, ""));
    let mut objects = Vec::new();
    for (path, mut o) in generate(&w.meta.map_id, root, &course)? {
        o.model = w.objects.intern(&crate::objects::ObjectStore::normalize_path(&path));
        objects.push(o);
    }
    let waters = [(Water::River(&course), ShoreKind::from(course.style))];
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
    Ok(Output { objects, mask, modifier, course })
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
    }
}
