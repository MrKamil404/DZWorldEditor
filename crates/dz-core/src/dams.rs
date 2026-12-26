//! Dams across a valley and the water they hold back.
//!
//! What the game has (measured with `examples/dams_survey.rs`):
//! * Three models in `dz\structures\industrial\Dams`, none of a big dam:
//!   - `Dam_Concrete_20` and `Dam_Concrete_20_Floodgate`: a piece of concrete dam 20 m long
//!     (x), 20 m high (y, from -10 to 10 round the origin) and 21 to 23.5 m thick (z), with a
//!     walkway on top (its roadway, `concrete_ext.paa`, 9 m above the origin). The floodgate
//!     piece has the gate and the steel of its machinery (`metal_thick_ext.paa`).
//!   - `Dam_Stone_40`: a low stone weir 40 m long, 8 m high and 4 m thick.
//! * Chernarus has four dams of concrete pieces: one floodgate and two to four plain pieces side
//!   by side, all at one height and turned alike, across a valley with a lake (`lake_50x50`,
//!   `pond_50x50`) on the side the models face (+z). They stand deep in the ground: the crest is
//!   about level with the valley sides. Stone weirs (12 in Chernarus, 7 in Livonia) stand by
//!   ponds and a river.
//!
//! So the generator raises an earth dam with the line modifier of roads (a flat crest and sloped
//! faces), fills the valley behind it with water up to a little under the crest, and makes that
//! water with the meshes and shore of the Pond generator, so it reaches the game in the same
//! `generated_ponds` PBO on Build. Where a river crosses the line (or else at the lowest point
//! of the valley) the floodgate piece stands in the crest as the outlet, turned to face the
//! lake as in Chernarus, with plain pieces under it down to the ground when the dam is higher
//! than one piece. A river of the River or Biomes generator ends in the reservoir and starts
//! again at the foot of the dam ([`crate::rivers::through_dams`]).
//!
//! A dam can also be built of the game's own pieces ([`DamKind`]), laid along the line with
//! the code of the Fence generator, all at the height of the crest and facing the lake:
//! * a stone weir of `Dam_Stone_40` (its top 4.08 m above its origin; the maps stand it about
//!   a metre into the ground with the water 1 to 2 m under its top), with earth filled in under
//!   it where the valley is deeper than the weir;
//! * a concrete dam of `Dam_Concrete_20`, the floodgate piece where the river goes through and
//!   plain pieces stacked under each piece down to the ground, as the maps stand them deep in a
//!   valley.

use crate::library::LineOptions;
use crate::pond_shore::PondShore;
use crate::ponds::PondStyle;
use crate::terrain::Heightmap;
use crate::world::{PondArea, RoadGrading, TerrainModifier};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

/// What a dam is built of.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum DamKind {
    /// The game's low stone weir laid along the line.
    Stone,
    /// The game's concrete dam pieces laid along the line.
    Concrete,
    /// A concrete dam of a power station, made as models of its own.
    Hydro,
    /// A bank of earth with sloped faces. Also a kind from a newer version.
    #[default]
    #[serde(other)]
    Earth,
}

impl DamKind {
    pub const ALL: [DamKind; 4] = [DamKind::Earth, DamKind::Stone, DamKind::Concrete, DamKind::Hydro];
    pub fn name(self) -> &'static str {
        match self {
            DamKind::Earth => "Earth dam",
            DamKind::Stone => "Stone weir",
            DamKind::Concrete => "Concrete dam",
            DamKind::Hydro => "Large concrete dam",
        }
    }
}

/// A dam drawn as a line across a valley, and the reservoir behind it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DamGen {
    pub kind: DamKind,
    /// Use `crest` instead of the lower end of the line.
    pub fixed: bool,
    /// Height of the top of the dam, in metres above the sea of the map's heights.
    pub crest: f32,
    /// How far the water stays under the crest, in metres.
    pub freeboard: f32,
    /// Width of the top of the dam, in metres.
    pub crest_width: f32,
    /// Steepest face of the dam, in degrees.
    pub slope: f32,
    /// Holds the water on the other side of the line.
    pub flip: bool,
    /// The most water may cover, in hectares, so that a dam on the wrong side does not flood
    /// half the map.
    pub most_area: f32,
    /// What the water looks like.
    pub style: PondStyle,
    /// The ground under the water and on its shore, and the stones and reeds along it.
    pub shore: PondShore,
    pub line: LineOptions,
    /// Puts the floodgate of the game in the crest where the river goes through.
    pub outlet: bool,
    /// The body and spillway of a hydro dam.
    pub hydro: crate::hydro_dam::HydroDam,
}

/// The floodgate piece of the game and the plain piece put under it.
pub const FLOODGATE: &str = "dz\\structures\\industrial\\dams\\dam_concrete_20_floodgate.p3d";
pub const DAM_PIECE: &str = "dz\\structures\\industrial\\dams\\dam_concrete_20.p3d";
/// How far the walkway on top of those pieces is above their origin, how far their bottom extends
/// below it, and the vertical drop / downstream run per stacked tier so lower blocks continue the
/// sloped face seamlessly (`dam_concrete_20.p3d` ODOL bounds: y -10.07..10.07, roadway z
/// 0.06..10.26, downstream toe z -10.34).
const PIECE_TOP: f32 = 8.99;
const PIECE_BOTTOM: f32 = 10.07;
#[cfg(test)]
const PIECE_HEIGHT: f32 = 20.0;
const PIECE_STEP: f32 = 19.0;
const PIECE_RUN: f32 = 10.4;
/// The stone weir of the game, how far its top is above its origin, and its height.
pub const DAM_STONE: &str = "dz\\structures\\industrial\\dams\\dam_stone_40.p3d";
const STONE_TOP: f32 = 4.08;
const STONE_HEIGHT: f32 = 8.16;

impl Default for DamGen {
    fn default() -> Self {
        Self { kind: DamKind::Earth, hydro: crate::hydro_dam::HydroDam::default(), outlet: true, fixed: false, crest: 0.0, freeboard: 1.5, crest_width: 6.0, slope: 26.0, flip: false, most_area: 500.0, style: PondStyle::default(), shore: PondShore::default(), line: LineOptions::default() }
    }
}

/// The height of the top of the dam: set, or that of the lower end of the line, where the dam
/// meets the side of the valley.
pub fn crest(h: &Heightmap, line: &[[f32; 2]], g: &DamGen) -> f32 {
    if g.fixed {
        return g.crest;
    }
    let (a, b) = (line[0], line[line.len() - 1]);
    h.sample(a[0], a[1]).min(h.sample(b[0], b[1]))
}

/// The lowest point of the line, the bottom of the valley, with the unit vector to the right of
/// the line there.
fn bottom(h: &Heightmap, line: &[[f32; 2]]) -> ([f32; 2], [f32; 2]) {
    let mut best = (f32::MAX, line[0], [1.0, 0.0]);
    for s in line.windows(2) {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let len = dx.hypot(dz);
        if len < 1e-3 {
            continue;
        }
        let right = [dz / len, -dx / len];
        let steps = (len / h.cell).ceil() as usize;
        for k in 0..=steps {
            let t = k as f32 / steps as f32;
            let p = [s[0][0] + dx * t, s[0][1] + dz * t];
            let y = h.sample(p[0], p[1]);
            if y < best.0 {
                best = (y, p, right);
            }
        }
    }
    (best.1, best.2)
}

/// Which side of the line holds the water: 1 to the right of it, -1 to the left. Up the valley,
/// where the ground is higher, unless the dam is flipped.
pub fn side(h: &Heightmap, line: &[[f32; 2]], g: &DamGen) -> f32 {
    let (p, r) = bottom(h, line);
    let ground = |d: f32| (1..=4).map(|k| h.sample(p[0] + r[0] * d * k as f32 / 4.0, p[1] + r[1] * d * k as f32 / 4.0)).sum::<f32>();
    let s = if ground(60.0) >= ground(-60.0) { 1.0 } else { -1.0 };
    if g.flip { -s } else { s }
}

/// Distance from `p` to the polyline.
fn distance(line: &[[f32; 2]], p: [f32; 2]) -> f32 {
    line.windows(2).map(|s| {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let t = (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
        (s[0][0] + dx * t - p[0]).hypot(s[0][1] + dz * t - p[1])
    }).fold(f32::MAX, f32::min)
}

/// Where a dam of a generator stands and what it holds back, for the rivers that run into it.
/// Taken from the whole world before a generator runs on a light copy of it, which has no
/// generators.
#[derive(Clone, Debug, Default)]
pub struct Barrier {
    line: Vec<[f32; 2]>,
    lakes: Vec<Vec<[f32; 2]>>,
    crest: f32,
    half: f32,
    /// Metres the foot of a face reaches out per metre of height.
    run: f32,
}

impl Barrier {
    /// The dams of `w`'s generators that hold water, and the lakes of hollows, which hold the
    /// rivers that run into them as a reservoir does.
    pub fn all(w: &crate::world::World) -> Vec<Barrier> {
        let ground = w.ground();
        w.generators.iter().filter_map(|gen| {
            if matches!(gen.kind, crate::library::GeneratorKind::Lakes(_)) {
                return (!gen.ponds.is_empty()).then(|| Barrier::lakes(gen.ponds.iter().map(|p| p.points.clone()).collect()));
            }
            let crate::library::GeneratorKind::Dam(g) = &gen.kind else { return None };
            if gen.ponds.is_empty() {
                return None;
            }
            let shape = gen.target.shapes(w, crate::shapes::ShapeKind::Polyline).into_iter().next()?;
            let line = crate::gen::prepare_line(&shape.points, &g.line);
            (line.len() >= 2).then(|| Barrier::new(&ground, line, gen.ponds.iter().map(|p| p.points.clone()).collect(), g))
        }).collect()
    }

    pub fn new(h: &Heightmap, line: Vec<[f32; 2]>, lakes: Vec<Vec<[f32; 2]>>, g: &DamGen) -> Self {
        let crest = crest(h, &line, g);
        let run = 1.0 / g.slope.clamp(5.0, 80.0).to_radians().tan();
        // Half the thickness of the top and how far the faces reach out per metre of height:
        // earth slopes, earth under a weir, upright concrete.
        let (half, run) = match g.kind {
            DamKind::Earth => (g.crest_width * 0.5, run),
            DamKind::Stone => (2.04, run),
            DamKind::Concrete => (11.75, 0.0),
            DamKind::Hydro => (g.crest_width * 0.5, g.hydro.batter),
        };
        Barrier { line, lakes, crest, half, run }
    }

    /// Lakes without a dam: a river ends in them and starts again where it leaves them.
    pub fn lakes(lakes: Vec<Vec<[f32; 2]>>) -> Self {
        Barrier { lakes, ..Default::default() }
    }

    pub fn in_lake(&self, p: [f32; 2]) -> bool {
        self.lakes.iter().any(|l| crate::shapes::point_in_polygon(l, p[0], p[1]))
    }

    /// Whether `p` is in the water behind the dam or under its body.
    pub fn holds(&self, h: &Heightmap, p: [f32; 2]) -> bool {
        self.in_lake(p) || distance(&self.line, p) <= self.half + (self.crest - h.sample(p[0], p[1])).max(0.0) * self.run
    }
}

/// The generators of `w` whose rivers run where a dam now stands or holds water, so they are
/// made again to end in the reservoir and start below the dam.
pub fn held_rivers(w: &crate::world::World) -> Vec<u64> {
    let dams = Barrier::all(w);
    let ground = w.ground();
    w.generators.iter().filter(|g| !g.courses.is_empty() && crate::rivers::through_dams(&ground, g.courses.clone(), &dams) != g.courses).map(|g| g.id).collect()
}

/// Where the water goes through the dam: where a river crosses the line, or else the lowest
/// point of the line; and the normal to the right of the line there.
fn outlet_at(h: &Heightmap, line: &[[f32; 2]], courses: &[&crate::rivers::Course]) -> ([f32; 2], [f32; 2]) {
    for c in courses {
        for s in line.windows(2) {
            for q in c.points.windows(2) {
                if let Some((t, _)) = crate::rivers::intersect(s[0], s[1], q[0], q[1]) {
                    let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                    let len = dx.hypot(dz).max(1e-3);
                    return ([s[0][0] + dx * t, s[0][1] + dz * t], [dz / len, -dx / len]);
                }
            }
        }
    }
    // A river already let through starts again at the foot of the dam: the outlet is across
    // from where it starts.
    let mut best: Option<(f32, [f32; 2], [f32; 2])> = None;
    for c in courses {
        let Some(&p) = c.points.first() else { continue };
        for s in line.windows(2) {
            let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let l2 = (dx * dx + dz * dz).max(1e-6);
            let t = (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dz) / l2).clamp(0.0, 1.0);
            let q = [s[0][0] + dx * t, s[0][1] + dz * t];
            let d = (q[0] - p[0]).hypot(q[1] - p[1]);
            if d < 80.0 && best.is_none_or(|b| d < b.0) {
                let len = l2.sqrt();
                best = Some((d, q, [dz / len, -dx / len]));
            }
        }
    }
    best.map_or_else(|| bottom(h, line), |b| (b.1, b.2))
}

/// A piece of the dam at `at` with its top at `top`, facing `yaw`, and when `stack`, plain
/// pieces stepped downstream along the slope under it down into the lowest ground along its width.
fn column(w: &mut crate::world::World, at: [f32; 2], yaw: f32, top: f32, model: u32, half: f32, stack: bool) -> Vec<crate::objects::Obj> {
    let (sin, cos) = yaw.to_radians().sin_cos();
    let (mut cur, mut origin, mut model) = (at, top, model);
    let mut out = Vec::new();
    loop {
        out.push(crate::objects::Obj { x: cur[0], z: cur[1], elevation: origin, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
        let ground = [-1.0f32, -0.5, 0.0, 0.5, 1.0]
            .iter()
            .flat_map(|&k| [0.0f32, PIECE_RUN * 0.5, PIECE_RUN].into_iter().map(move |back| (k, back)))
            .map(|(k, back)| w.base.sample(cur[0] + cos * half * k - sin * back, cur[1] - sin * half * k - cos * back))
            .fold(f32::MAX, f32::min);
        if !stack || origin - PIECE_BOTTOM <= ground - 2.0 || out.len() >= 8 {
            break;
        }
        cur = [cur[0] - sin * PIECE_RUN, cur[1] - cos * PIECE_RUN];
        origin -= PIECE_STEP;
        model = w.objects.intern(DAM_PIECE);
    }
    out
}

/// The floodgate in the crest at `at`, facing the lake (`toward`), and plain pieces under it
/// down to the ground.
fn outlet(w: &mut crate::world::World, at: [f32; 2], toward: [f32; 2], crest: f32) -> Vec<crate::objects::Obj> {
    let model = w.objects.intern(FLOODGATE);
    column(w, at, toward[0].atan2(toward[1]).to_degrees(), crest - PIECE_TOP, model, 0.0, true)
}

/// Metres along the line to the point of it nearest `p`, and the normal to the right of the
/// line there.
fn along(line: &[[f32; 2]], p: [f32; 2]) -> (f32, [f32; 2]) {
    let mut best = (f32::MAX, 0.0, [1.0, 0.0]);
    let mut start = 0.0;
    for s in line.windows(2) {
        let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
        let len = dx.hypot(dz);
        if len < 1e-3 {
            continue;
        }
        let t = (((p[0] - s[0][0]) * dx + (p[1] - s[0][1]) * dz) / (len * len)).clamp(0.0, 1.0);
        let d = (s[0][0] + dx * t - p[0]).hypot(s[0][1] + dz * t - p[1]);
        if d < best.0 {
            best = (d, start + len * t, [dz / len, -dx / len]);
        }
        start += len;
    }
    (best.1, best.2)
}

/// The point `s` metres along the line, going on straight past its ends, and the normal to the
/// right of the line there.
pub fn point_along(line: &[[f32; 2]], s: f32) -> ([f32; 2], [f32; 2]) {
    let segments: Vec<([f32; 2], [f32; 2], f32)> = line.windows(2).map(|w| (w[0], w[1], (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]))).filter(|w| w.2 > 1e-3).collect();
    let mut start = 0.0;
    for (k, (a, b, len)) in segments.iter().enumerate() {
        if s <= start + len || k + 1 == segments.len() {
            let t = (s - start) / len;
            let (dx, dz) = ((b[0] - a[0]) / len, (b[1] - a[1]) / len);
            return ([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], [dz, -dx]);
        }
        start += len;
    }
    (line[0], [1.0, 0.0])
}

/// The game's pieces of a stone weir or concrete dam laid end to end along the line at the
/// height of the crest, facing the lake. Whole pieces only: the first and last reach into the
/// sides of the valley, as on the maps of the game. On a concrete dam the floodgate piece
/// stands at `gate` and plain pieces are stacked under each piece down to the ground.
fn laid(w: &mut crate::world::World, line: &[[f32; 2]], g: &DamGen, crest: f32, gate: Option<[f32; 2]>) -> Vec<crate::objects::Obj> {
    let concrete = g.kind == DamKind::Concrete;
    let (piece, top, length) = if concrete { (DAM_PIECE, PIECE_TOP, 20.0) } else { (DAM_STONE, STONE_TOP, 40.0) };
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    // The middle of one piece: the floodgate, or else the pieces are spread evenly about the
    // middle of the line.
    let gate = gate.filter(|_| concrete).map(|p| along(line, p).0);
    let anchor = gate.unwrap_or_else(|| {
        let n = (total / length).ceil().max(1.0);
        (total - (n - 1.0) * length) * 0.5
    });
    // Every piece that covers more than a metre of the line.
    let first = ((1.0 - length * 0.5 - anchor) / length).floor() as i32 + 1;
    let last = ((total - 1.0 + length * 0.5 - anchor) / length).ceil() as i32 - 1;
    let (plain, floodgate) = (w.objects.intern(piece), w.objects.intern(FLOODGATE));
    let s = side(&w.base, line, g);
    let mut out = Vec::new();
    for k in first.min(0)..=last.max(0) {
        let (p, right) = point_along(line, anchor + k as f32 * length);
        let yaw = (right[0] * s).atan2(right[1] * s).to_degrees();
        let model = if k == 0 && gate.is_some() { floodgate } else { plain };
        out.extend(column(w, p, yaw, crest - top, model, length * 0.45, concrete));
    }
    out
}

/// Earth under a stone weir where the valley is deeper than the weir, up to a metre into it.
fn fill_under(h: &Heightmap, line: &[[f32; 2]], crest: f32, g: &DamGen) -> Option<TerrainModifier> {
    let fill = crest - STONE_HEIGHT + 1.0;
    let mut points = Vec::new();
    for s in line.windows(2) {
        let steps = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / h.cell).ceil().max(1.0) as usize;
        points.extend((0..steps).map(|k| {
            let t = k as f32 / steps as f32;
            [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t]
        }));
    }
    points.push(line[line.len() - 1]);
    let profile: Vec<[f32; 3]> = points.iter().map(|p| [p[0], p[1], h.sample(p[0], p[1]).max(fill)]).collect();
    let deepest = profile.iter().map(|p| fill - h.sample(p[0], p[1])).fold(0.0f32, f32::max);
    if deepest < 0.3 {
        return None;
    }
    // The ground along the line is not cut where it is above the fill: its height is kept there.
    let grading = RoadGrading { shoulder: 0.0, embankment: true, fill_slope: g.slope, cut_slope: 80.0, max_bank: deepest / g.slope.to_radians().tan().max(0.05) + 5.0, ditch_depth: 0.0, ditch_width: 0.0, smooth: 0.0, max_grade: 0.0, raise: 0.0 };
    crate::gen::road_modifier(h, 0, "", &points, 4.0, 6.0, &[], &grading, &profile)
}

/// Why a dam holds no water, for the editor to say in the language of the interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamError {
    /// The line has fewer than two points.
    Short,
    /// The ground at the foot of the dam, on the side of the water, is above the water.
    AboveWater,
    /// The water would cover more than this many hectares.
    TooMuch(f32),
    /// The water would reach the edge of the map.
    OffMap,
}

impl std::fmt::Display for DamError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            DamError::Short => write!(f, "The line is too short"),
            DamError::AboveWater => write!(f, "The ground behind the dam is above its water: draw the dam lower down the valley, raise its crest or flip its side"),
            DamError::TooMuch(ha) => write!(f, "The water would cover more than {ha} ha: lower the crest, flip the side or allow more water"),
            DamError::OffMap => write!(f, "The water would run off the edge of the map: lower the crest or flip the side"),
        }
    }
}

impl std::error::Error for DamError {}

/// The water a dam holds back.
#[derive(Clone, Debug, PartialEq)]
pub struct Reservoir {
    pub area: PondArea,
    pub crest: f32,
    /// Hectares of water.
    pub hectares: f32,
}

/// The water behind the dam: the ground under the water level that is joined to the foot of the
/// dam on its side, without crossing the dam. Fails when the ground there is above the water, or
/// the water would spread over more than `most_area` or reach the edge of the map.
pub fn reservoir(h: &Heightmap, line: &[[f32; 2]], g: &DamGen) -> Result<Reservoir> {
    if line.len() < 2 {
        return Err(DamError::Short.into());
    }
    let crest = crest(h, line, g);
    let level = crest - g.freeboard;
    let (p, r) = bottom(h, line);
    let s = side(h, line, g);
    let (cols, rows, cell) = (h.cols, h.rows, h.cell);
    // The body of the dam keeps the water from running round to the other side.
    let wall = g.crest_width * 0.5 + cell * 1.5;
    let (lo, hi) = line.iter().fold(([f32::MAX; 2], [f32::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
    let cell_of = |x: f32, z: f32| ((x / cell).round() as i64, (z / cell).round() as i64);
    let near_wall = |i: i64, j: i64| {
        let (x, z) = (i as f32 * cell, j as f32 * cell);
        x > lo[0] - wall && x < hi[0] + wall && z > lo[1] - wall && z < hi[1] + wall && distance(line, [x, z]) < wall
    };
    let most = (g.most_area.max(0.01) * 10_000.0 / (cell * cell)).ceil() as usize;
    let start = cell_of(p[0] + r[0] * s * (wall + cell), p[1] + r[1] * s * (wall + cell));
    let inside = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows;
    if !inside(start.0, start.1) || h.at(start.0 as usize, start.1 as usize) >= level {
        return Err(DamError::AboveWater.into());
    }
    let mut wet = vec![false; cols * rows];
    let mut queue = VecDeque::from([start]);
    wet[start.1 as usize * cols + start.0 as usize] = true;
    let mut count = 1usize;
    while let Some((i, j)) = queue.pop_front() {
        for (di, dj) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            let (a, b) = (i + di, j + dj);
            if !inside(a, b) {
                continue;
            }
            let k = b as usize * cols + a as usize;
            if wet[k] || h.data[k] >= level || near_wall(a, b) {
                continue;
            }
            wet[k] = true;
            count += 1;
            if a == 0 || b == 0 || a as usize == cols - 1 || b as usize == rows - 1 {
                return Err(DamError::OffMap.into());
            }
            if count > most {
                return Err(DamError::TooMuch(g.most_area).into());
            }
            queue.push_back((a, b));
        }
    }
    // Extend the drawn water up to the dam axis on the reservoir side (so no dry strip shows
    // against the wall) and one cell under the natural shore (so the mesh always tucks cleanly
    // into beaches without gaps or jagged step cutouts).
    let water_side = |x: f32, z: f32| {
        let mut best_d2 = f32::MAX;
        let mut best_dot = 0.0f32;
        for seg in line.windows(2) {
            let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
            let len2 = (dx * dx + dz * dz).max(1e-6);
            let t = (((x - seg[0][0]) * dx + (z - seg[0][1]) * dz) / len2).clamp(0.0, 1.0);
            let (qx, qz) = (seg[0][0] + dx * t, seg[0][1] + dz * t);
            let d2 = (x - qx) * (x - qx) + (z - qz) * (z - qz);
            if d2 < best_d2 {
                best_d2 = d2;
                let n = [dz, -dx];
                let orient = if n[0] * r[0] + n[1] * r[1] >= 0.0 { 1.0 } else { -1.0 };
                best_dot = ((x - qx) * n[0] + (z - qz) * n[1]) * orient * s;
            }
        }
        best_dot >= 0.0
    };
    let mut drawn = wet.clone();
    // 1. Fill the flooded strip held back by `near_wall`, up to the dam line.
    let fill_passes = ((wall / cell).ceil() as usize).clamp(1, 8);
    for _ in 0..fill_passes {
        let prev = drawn.clone();
        let mut any = false;
        for j in 0..rows as i64 {
            for i in 0..cols as i64 {
                let k = j as usize * cols + i as usize;
                if prev[k] || h.data[k] >= level || !near_wall(i, j) {
                    continue;
                }
                let (x, z) = (i as f32 * cell, j as f32 * cell);
                if !water_side(x, z) {
                    continue;
                }
                let touches = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(di, dj)| {
                    let (a, b) = (i + di, j + dj);
                    inside(a, b) && prev[b as usize * cols + a as usize]
                });
                if touches {
                    drawn[k] = true;
                    any = true;
                }
            }
        }
        if !any {
            break;
        }
    }
    // 2. Tuck one cell into the natural shore and into the dam face (staying off the dry back).
    let base = drawn.clone();
    for j in 0..rows as i64 {
        for i in 0..cols as i64 {
            let k = j as usize * cols + i as usize;
            if base[k] {
                continue;
            }
            let touches = [(1, 0), (-1, 0), (0, 1), (0, -1), (1, 1), (-1, 1), (1, -1), (-1, -1)].iter().any(|&(di, dj)| {
                let (a, b) = (i + di, j + dj);
                inside(a, b) && base[b as usize * cols + a as usize]
            });
            if !touches {
                continue;
            }
            let (x, z) = (i as f32 * cell, j as f32 * cell);
            // Keep the water from spilling through the dry back of the dam wall.
            if near_wall(i, j) && !water_side(x, z) {
                continue;
            }
            drawn[k] = true;
        }
    }
    // Clamp the outline on the reservoir side so no water vertex crosses the dam axis or pokes
    // through a thin or sloped dam wall (even on curved dams or coarse heightmap grids).
    let safe_off = match g.kind {
        DamKind::Hydro | DamKind::Earth => (g.crest_width * 0.5 - 1.8).max(0.5),
        DamKind::Stone | DamKind::Concrete => 0.4,
    };
    let ring = crate::ponds::outline(&drawn, cols, rows, cell).ok_or(DamError::AboveWater)?;
    let ring = clamp_ring_to_dam(&ring, line, r, s, safe_off, wall * 2.0, cell.min(4.0));
    if ring.len() < 3 {
        return Err(DamError::AboveWater.into());
    }
    Ok(Reservoir { area: PondArea { points: ring, level, depth: None, blend: None, bank: None }, crest, hectares: count as f32 * cell * cell / 10_000.0 })
}

/// Keeps the edge of the reservoir polygon behind `safe_off` metres on the water side of the dam
/// line, subdividing nearby edges first so chords across a curved dam cannot poke through its back.
fn clamp_ring_to_dam(ring: &[[f32; 2]], line: &[[f32; 2]], r: [f32; 2], s: f32, safe_off: f32, reach: f32, max_step: f32) -> Vec<[f32; 2]> {
    let closest = |p: [f32; 2]| {
        let mut best_d2 = f32::MAX;
        let mut best_q = p;
        let mut best_n = [r[0] * s, r[1] * s];
        for seg in line.windows(2) {
            let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
            let len2 = (dx * dx + dz * dz).max(1e-6);
            let t = (((p[0] - seg[0][0]) * dx + (p[1] - seg[0][1]) * dz) / len2).clamp(0.0, 1.0);
            let q = [seg[0][0] + dx * t, seg[0][1] + dz * t];
            let d2 = (p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1]);
            if d2 < best_d2 {
                best_d2 = d2;
                best_q = q;
                let len = len2.sqrt();
                let n = [dz / len, -dx / len];
                let orient = if n[0] * r[0] + n[1] * r[1] >= 0.0 { 1.0 } else { -1.0 };
                best_n = [n[0] * orient * s, n[1] * orient * s];
            }
        }
        (best_d2.sqrt(), best_q, best_n)
    };
    let step = max_step.max(1.0);
    let mut dense = Vec::with_capacity(ring.len());
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let seg_len = (b[0] - a[0]).hypot(b[1] - a[1]);
        let near = closest(a).0 < reach || closest(b).0 < reach || closest(mid).0 < reach;
        if near && seg_len > step {
            let parts = (seg_len / step).ceil() as usize;
            for k in 0..parts {
                let t = k as f32 / parts as f32;
                dense.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        } else {
            dense.push(a);
        }
    }
    let mut out: Vec<[f32; 2]> = Vec::with_capacity(dense.len());
    for p in dense {
        let (d, q, n) = closest(p);
        let signed = (p[0] - q[0]) * n[0] + (p[1] - q[1]) * n[1];
        let clamped = if d < reach && signed < safe_off {
            [q[0] + n[0] * safe_off, q[1] + n[1] * safe_off]
        } else {
            p
        };
        if out.last().is_none_or(|prev| (prev[0] - clamped[0]).hypot(prev[1] - clamped[1]) > 0.1) {
            out.push(clamped);
        }
    }
    while out.len() >= 2 && (out[0][0] - out[out.len() - 1][0]).hypot(out[0][1] - out[out.len() - 1][1]) <= 0.1 {
        out.pop();
    }
    out
}

/// The ground footprint of the dam body (with a small margin), so trees, bushes and rocks
/// standing inside the dam are taken off the map just like those under its water.
pub fn footprint(h: &Heightmap, line: &[[f32; 2]], crest: f32, g: &DamGen) -> Vec<[f32; 2]> {
    let total: f32 = line.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    if total < 1.0 {
        return Vec::new();
    }
    let s = side(h, line, g);
    let pad_ends = match g.kind {
        DamKind::Hydro if g.hydro.body == crate::hydro_dam::DamBody::Kirov => 26.0,
        DamKind::Hydro => 8.0,
        DamKind::Earth | DamKind::Stone => 6.0,
        DamKind::Concrete => 11.0,
    };
    let (from, to) = (-pad_ends, total + pad_ends);
    let n = ((to - from) / 4.0).ceil().max(2.0) as usize;
    let mut front = Vec::with_capacity(n + 1);
    let mut back = Vec::with_capacity(n + 1);
    for k in 0..=n {
        let along = from + (to - from) * k as f32 / n as f32;
        let (p, right) = point_along(line, along);
        let nx = right[0] * s;
        let nz = right[1] * s;
        let drop = (crest - h.sample(p[0], p[1])).max(0.0);
        let (water_w, dry_w) = match g.kind {
            DamKind::Hydro if g.hydro.body == crate::hydro_dam::DamBody::Kirov => (45.0, 68.0),
            DamKind::Hydro => {
                let half = (g.crest_width * 0.5).max(1.5);
                let batter = g.hydro.batter.clamp(0.2, 2.0);
                let mut foot = crest - drop - 1.5;
                let mut reach = half + (crest - foot).max(0.0) * batter;
                for _ in 0..3 {
                    let lowest = (0..=6).map(|j| {
                        let d = half - (half + reach) * j as f32 / 6.0;
                        h.sample(p[0] + nx * d, p[1] + nz * d)
                    }).fold(f32::MAX, f32::min);
                    foot = lowest - 1.5;
                    reach = half + (crest - foot).max(0.0) * batter;
                }
                (half + 2.0, reach + 3.0)
            }
            DamKind::Earth => {
                let half = (g.crest_width * 0.5).max(1.0);
                let reach = half + drop / g.slope.max(5.0).to_radians().tan().max(0.08) + 2.5;
                (reach, reach)
            }
            DamKind::Stone => {
                let reach = 4.0 + drop / g.slope.max(5.0).to_radians().tan().max(0.08) + 2.5;
                (reach, reach)
            }
            DamKind::Concrete => (10.0, 10.0),
        };
        front.push([p[0] + nx * water_w, p[1] + nz * water_w]);
        back.push([p[0] - nx * dry_w, p[1] - nz * dry_w]);
    }
    front.extend(back.into_iter().rev());
    front
}

/// The body of the dam: the ground along the line raised to the crest, with faces of the set
/// slope, as a road's embankment is made.
pub fn body(h: &Heightmap, id: u64, name: &str, line: &[[f32; 2]], crest: f32, g: &DamGen) -> Option<TerrainModifier> {
    let lowest = line.windows(2).flat_map(|s| (0..=8).map(move |k| { let t = k as f32 / 8.0; [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t] })).map(|p| h.sample(p[0], p[1])).fold(f32::MAX, f32::min);
    let grading = RoadGrading { shoulder: 0.0, embankment: true, fill_slope: g.slope, cut_slope: g.slope.max(35.0), max_bank: (crest - lowest).max(1.0) / g.slope.to_radians().tan().max(0.05) + 5.0, ditch_depth: 0.0, ditch_width: 0.0, smooth: 0.0, max_grade: 0.0, raise: 0.0 };
    let profile: Vec<[f32; 3]> = line.iter().map(|p| [p[0], p[1], crest]).collect();
    crate::gen::road_modifier(h, id, name, line, g.crest_width, 6.0, &[], &grading, &profile)
}

/// What a dam makes.
pub struct Made {
    /// The water and the stones and reeds of its shore.
    pub objects: Vec<crate::objects::Obj>,
    /// The body of the dam.
    pub modifier: Option<TerrainModifier>,
    /// The mask with the bed and shore of the water painted, when they are painted.
    pub mask: Option<Vec<u8>>,
    /// The ground footprint of the dam body, cleared of trees, bushes and rocks like the water.
    pub footprint: Vec<[f32; 2]>,
    pub reservoir: Reservoir,
}

/// The models of a hydro dam, the side its water is on and how far along the line its spillway
/// is: where the river crosses, or the lowest point of the valley.
fn hydro_layout(h: &Heightmap, line: &[[f32; 2]], g: &DamGen, reservoir: &Reservoir, courses: &[&crate::rivers::Course], map_id: &str) -> (Vec<crate::road_net::Piece>, f32, f32) {
    let at = along(line, outlet_at(h, line, courses).0).0;
    let s = side(h, line, g);
    let pieces = if g.hydro.body == crate::hydro_dam::DamBody::Kirov { Vec::new() } else { crate::hydro_dam::pieces(h, line, reservoir.crest, reservoir.area.level + 0.3, s, Some(at), g, map_id) };
    (pieces, s, at)
}

/// The models of the hydro dam `g` along `line`, as running it makes them: to make them again.
pub fn hydro_pieces(h: &Heightmap, line: &[[f32; 2]], g: &DamGen, rivers: &[crate::rivers::Course], map_id: &str) -> Result<Vec<crate::road_net::Piece>> {
    let reservoir = reservoir(h, line, g)?;
    let courses: Vec<&crate::rivers::Course> = rivers.iter().collect();
    Ok(hydro_layout(h, line, g, &reservoir, &courses, map_id).0)
}

/// Raises the dam along `line` and fills the valley behind it: the water is a pond of the Pond
/// generator at the level of the reservoir, written under `root` like the generated ponds.
/// `shore` is `g.shore` with its presets resolved; `ground` says whether the ground and mask
/// may change (a map of the game keeps its own). `rivers` are the courses of the world's
/// rivers, to put the outlet where one crosses the line.
pub fn run(w: &mut crate::world::World, root: Option<&std::path::Path>, line: &[[f32; 2]], g: &DamGen, shore: &PondShore, ground: bool, rivers: &[crate::rivers::Course]) -> Result<Made> {
    let reservoir = reservoir(&w.base, line, g)?;
    let shape = crate::shapes::MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: reservoir.area.points.clone(), attributes: Vec::new() };
    let pond = crate::library::PondGen { style: g.style, fixed: true, level: reservoir.area.level, offset: 0.0, modify_terrain: false, ..Default::default() };
    let mut objects = crate::gen::pond_objects(w, root, std::slice::from_ref(&shape), &pond)?;
    let shore = PondShore { paint: shore.paint && ground, ..shore.clone() };
    let (mask, stones) = crate::pond_shore::make(w, &[(&shape, g.style)], &shore)?;
    objects.extend(stones);
    let courses: Vec<&crate::rivers::Course> = rivers.iter().collect();
    let gate = g.outlet.then(|| outlet_at(&w.base, line, &courses));
    let modifier = match g.kind {
        DamKind::Earth => {
            if let Some((at, right)) = gate {
                let s = side(&w.base, line, g);
                let pieces = outlet(w, at, [right[0] * s, right[1] * s], reservoir.crest);
                objects.extend(pieces);
            }
            body(&w.base, 0, "", line, reservoir.crest, g)
        }
        DamKind::Stone => {
            objects.extend(laid(w, line, g, reservoir.crest, None));
            fill_under(&w.base, line, reservoir.crest, g)
        }
        DamKind::Concrete => {
            objects.extend(laid(w, line, g, reservoir.crest, gate.map(|g| g.0)));
            None
        }
        DamKind::Hydro => {
            let (pieces, s, at) = hydro_layout(&w.base, line, g, &reservoir, &courses, &w.meta.map_id);
            if g.hydro.body == crate::hydro_dam::DamBody::Kirov {
                objects.extend(crate::hydro_dam::kirov(w, line, reservoir.crest, s, at));
            }
            objects.extend(crate::hydro_dam::place(w, root, pieces)?);
            None
        }
    };
    let modifier = if ground { modifier } else { None };
    let footprint = footprint(&w.base, line, reservoir.crest, g);
    Ok(Made { objects, modifier, mask: ground.then_some(mask), footprint, reservoir })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A valley running north (z), falling 1 m per 20 m, its sides rising 1 m per 4 m.
    fn valley() -> Heightmap {
        let mut h = Heightmap::new(200, 200, 2.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                h.set(i, j, 50.0 + z / 20.0 + (x - 200.0).abs() / 4.0);
            }
        }
        h
    }

    #[test]
    fn the_satellite_is_painted_under_the_water_and_its_shore_only() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        w.mask = crate::terrain::MaskMap::new(400, 400, 0);
        for (name, material) in [("grass", r"dz\surfaces\data\terrain\cp_grass.rvmat"), ("cp_dirt", r"dz\surfaces\data\terrain\cp_dirt.rvmat"), ("cp_gravel", r"dz\surfaces\data\terrain\cp_gravel.rvmat")] {
            w.layers.push(crate::world::SurfaceLayer { name: name.into(), texture: String::new(), material: material.into(), color: [0; 3] });
        }
        let dir = tempfile::tempdir().unwrap();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen::default();
        let made = run(&mut w, None, &line, &g, &g.shore, true, &[]).unwrap();
        w.mask.data = made.mask.unwrap();
        let sat = crate::satgen::SatGenSettings { style: crate::satgen::SatGenStyle::Colours, ..Default::default() };
        let colours = vec![[90, 140, 60], [120, 90, 60], [160, 160, 150]];
        let (looks, _) = crate::satgen::read_looks(dir.path(), &w.layers, &colours, &sat, 1.0);
        let lake = &made.reservoir.area.points;
        let tiles = crate::ponds::satellite(&w, &[lake], g.style, &g.shore, &sat, &looks, 400, 400, &crate::Job::default());
        let pixel = |x: f32, z: f32| {
            let (px, py) = ((x / 400.0 * 400.0) as usize, ((1.0 - z / 400.0) * 400.0) as usize);
            tiles.get(&((px / crate::satmod::TILE) as u16, (py / crate::satmod::TILE) as u16)).map(|t| {
                let i = ((py % crate::satmod::TILE) * crate::satmod::TILE + px % crate::satmod::TILE) * 4;
                [t[i], t[i + 1], t[i + 2], t[i + 3]]
            })
        };
        // In the middle of the lake: the dark water of a Chernarus lake.
        let middle = pixel(200.0, 140.0).expect("a tile under the water");
        assert_eq!(middle[3], 255);
        assert!(middle[0] < 60 && middle[1] < 70, "{middle:?}");
        // Below the dam, far from the water, nothing is painted.
        assert!(pixel(200.0, 20.0).is_none_or(|p| p[3] == 0));
    }

    #[test]
    fn a_dam_fills_the_valley_above_it() {
        let h = valley();
        // Across the valley at z 100, from x 140 to 260: the ends stand at 70 m.
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen::default();
        let r = reservoir(&h, &line, &g).unwrap();
        assert_eq!(r.crest, 70.0);
        assert_eq!(r.area.level, 68.5);
        // The water is up the valley, north of the dam, and reaches where the floor is at its level.
        let ring = &r.area.points;
        assert!(ring.iter().all(|p| p[1] > 100.0 - 6.0), "{ring:?}");
        let far = ring.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        assert!((far - 100.0 - (68.5 - 55.0) * 20.0).abs() < 8.0, "{far}");
        // At the dam it is as wide as the valley at that height: (68.5 - 55) * 4 each way.
        let at_dam: Vec<f32> = ring.iter().filter(|p| p[1] < 110.0).map(|p| p[0]).collect();
        let width = at_dam.iter().fold(f32::MIN, |a, &b| a.max(b)) - at_dam.iter().fold(f32::MAX, |a, &b| a.min(b));
        assert!((width - 13.5 * 8.0).abs() < 10.0, "{width}");
        assert!(r.hectares > 1.0);
    }

    #[test]
    fn a_flipped_dam_holds_water_down_the_valley_or_says_why_not() {
        let h = valley();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        // Down the valley the ground goes on falling, so the water runs off the map.
        let g = DamGen { flip: true, ..Default::default() };
        assert_eq!(reservoir(&h, &line, &g).unwrap_err().downcast_ref(), Some(&DamError::OffMap));
        // Up the valley it covers about 2.5 ha, more than allowed here.
        let g = DamGen { most_area: 1.0, ..Default::default() };
        assert_eq!(reservoir(&h, &line, &g).unwrap_err().downcast_ref(), Some(&DamError::TooMuch(1.0)));
        // A dam lower than the ground behind it holds nothing.
        let g = DamGen { fixed: true, crest: 50.0, ..Default::default() };
        assert_eq!(reservoir(&h, &line, &g).unwrap_err().downcast_ref(), Some(&DamError::AboveWater));
    }

    #[test]
    fn the_body_raises_the_crest_across_the_valley() {
        let h = valley();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let m = body(&h, 1, "Dam", &line, 70.0, &DamGen::default()).unwrap();
        let mut w = h.clone();
        crate::world::apply_modifier(&mut w, &h, &m, h.full_rect());
        assert!((w.sample(200.0, 100.0) - 70.0).abs() < 0.3, "{}", w.sample(200.0, 100.0));
        // The faces come down at the slope: 15 m out the ground is lower than the crest.
        let face = w.sample(200.0, 100.0 - 3.0 - 15.0);
        assert!(face < 70.0 - 5.0 && face > 55.0, "{face}");
    }

    #[test]
    fn a_dam_makes_its_water_its_body_and_its_shore() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let dir = tempfile::tempdir().unwrap();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen::default();
        let made = run(&mut w, Some(dir.path()), &line, &g, &g.shore, true, &[]).unwrap();
        let water: Vec<_> = made.objects.iter().filter(|o| crate::objects::is_water_model(&w.objects.models[o.model as usize].path)).collect();
        assert!(water.len() > 1, "large reservoir splits into tiles");
        assert!(water.iter().all(|o| o.elevation == 68.5));
        assert!(dir.path().join("damtest").join(crate::ponds::FOLDER).join("config.cpp").is_file());
        assert!(made.modifier.is_some() && made.mask.is_some());
        // On a map of the game the ground and mask stay as they are.
        let kept = run(&mut w, Some(dir.path()), &line, &g, &g.shore, false, &[]).unwrap();
        assert!(kept.modifier.is_none() && kept.mask.is_none());
    }

    #[test]
    fn two_projects_of_one_map_keep_each_others_water() {
        let dir = tempfile::tempdir().unwrap();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let water_files = || -> Vec<String> {
            let mut v: Vec<String> = std::fs::read_dir(dir.path().join("damtest").join(crate::ponds::FOLDER)).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".p3d")).collect()).unwrap_or_default();
            v.sort();
            v
        };
        let make = |freeboard: f32| {
            let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
            w.base = valley();
            let g = DamGen { freeboard, ..Default::default() };
            let made = run(&mut w, Some(dir.path()), &line, &g, &g.shore, false, &[]).unwrap();
            let water: Vec<_> = made.objects.into_iter().filter(|o| crate::objects::is_water_model(&w.objects.models[o.model as usize].path)).collect();
            w.objects.insert_many(water, 1);
            crate::ponds::sync_folder(&w, dir.path()).unwrap();
            w
        };
        let a = make(1.5);
        let mut b = make(3.0);
        let a_count = a.objects.iter().count();
        let b_count = b.objects.iter().count();
        assert_ne!(a.meta.project_id, b.meta.project_id);
        // Each keeps the other's water.
        assert_eq!(water_files().len(), a_count + b_count);
        crate::ponds::sync_folder(&a, dir.path()).unwrap();
        assert_eq!(water_files().len(), a_count + b_count);
        // B without its dam takes only its own water away.
        let ids: Vec<u32> = b.objects.iter().map(|(i, _)| i).collect();
        b.objects.remove_many(&ids);
        crate::ponds::sync_folder(&b, dir.path()).unwrap();
        let left = water_files();
        assert_eq!(left.len(), a_count);
        assert!(left.iter().all(|f| a.objects.iter().any(|(_, o)| a.objects.model_path(o).ends_with(f))));
    }

    #[test]
    fn kept_ponds_come_back_when_their_files_are_gone() {
        let dir = tempfile::tempdir().unwrap();
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let g = DamGen::default();
        let made = run(&mut w, Some(dir.path()), &[[140.0, 100.0], [260.0, 100.0]], &g, &g.shore, false, &[]).unwrap();
        let ids: Vec<u32> = w.objects.insert_many(made.objects, 1).into_iter().map(|(i, _)| i).collect();
        let folder = dir.path().join("damtest").join(crate::ponds::FOLDER);
        let file = std::fs::read_dir(&folder).unwrap().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|x| x == "p3d")).unwrap();
        std::fs::remove_file(&file).unwrap();
        // Without the outline kept, nothing can make it again.
        crate::ponds::sync_folder(&w, dir.path()).unwrap();
        assert!(!file.is_file());
        w.generators.push(crate::library::GeneratorInstance {
            id: 1,
            name: "Biomes".into(),
            kind: crate::library::GeneratorKind::Dam(g.clone()),
            target: crate::library::GenTarget::Map,
            net_roads: Vec::new(), routes: Vec::new(),
            objects: ids,
            modifier: None,
            removed: Vec::new(),
            mask_modifier: None,
            sat_modifier: None,
            holes: Vec::new(),
            courses: Vec::new(),
            river_modifier: None,
            ponds: vec![crate::ponds::KeptPond { points: made.reservoir.area.points.clone(), holes: Vec::new(), style: g.style }],
        });
        crate::ponds::sync_folder(&w, dir.path()).unwrap();
        assert!(file.is_file());
    }

    #[test]
    fn the_floodgate_stands_in_the_crest_facing_the_lake() {
        let line = [[140.0, 100.0], [260.0, 100.0]];
        for (crest, pieces) in [(None, 1), (Some(78.0), 2)] {
            let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
            w.base = valley();
            let g = DamGen { fixed: crest.is_some(), crest: crest.unwrap_or(0.0), freeboard: if crest.is_some() { 10.0 } else { 1.5 }, ..Default::default() };
            let made = run(&mut w, None, &line, &g, &g.shore, false, &[]).unwrap();
            let gate: Vec<_> = made.objects.iter().filter(|o| w.objects.models[o.model as usize].path.contains("dams")).collect();
            assert_eq!(gate.len(), pieces, "crest {crest:?}");
            assert!(w.objects.models[gate[0].model as usize].path.ends_with("floodgate.p3d"));
            assert!((gate[0].x - 200.0).abs() < 2.5 && gate[0].z == 100.0);
            assert!((gate[0].elevation + PIECE_TOP - made.reservoir.crest).abs() < 0.01);
            // The lake is to the north (+z), which the pieces face.
            assert!(gate[0].yaw.abs() < 0.1, "yaw {}", gate[0].yaw);
            assert!(gate.last().unwrap().elevation - PIECE_HEIGHT * 0.5 <= 55.5);
        }
    }

    #[test]
    fn a_river_ends_in_the_lake_and_starts_again_below_the_dam() {
        let h = valley();
        let line = vec![[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen::default();
        let r = reservoir(&h, &line, &g).unwrap();
        let barrier = Barrier::new(&h, line.clone(), vec![r.area.points.clone()], &g);
        let river = crate::rivers::course(&h, &[[200.0, 390.0], [200.0, 10.0]], &crate::library::RiverGen::default()).unwrap();
        let pieces = crate::rivers::through_dams(&h, vec![river.clone()], &[barrier]);
        assert_eq!(pieces.len(), 2);
        // Down the valley: from the north into the lake, then out at the foot of the dam.
        let (upper, lower) = (&pieces[0], &pieces[1]);
        let last = *upper.points.last().unwrap();
        assert!(crate::shapes::point_in_polygon(&r.area.points, last[0], last[1]));
        assert!(!crate::shapes::point_in_polygon(&r.area.points, upper.points[upper.points.len() - 2][0], upper.points[upper.points.len() - 2][1]));
        let foot = 100.0 - g.crest_width * 0.5 - (r.crest - 55.0) / g.slope.to_radians().tan();
        assert!(lower.points[0][1] < foot && lower.points[0][1] > foot - 10.0, "starts at {:?}, foot {foot}", lower.points[0]);
        assert_eq!(lower.points.last(), river.points.last());
        // No dam, no change.
        assert_eq!(crate::rivers::through_dams(&h, vec![river.clone()], &[]), vec![river]);
    }

    /// The dam pieces of the game among `objects`, by the end of their file name.
    fn pieces<'a>(w: &crate::world::World, objects: &'a [crate::objects::Obj]) -> Vec<(&'a crate::objects::Obj, String)> {
        objects.iter().map(|o| (o, w.objects.models[o.model as usize].path.rsplit('\\').next().unwrap_or("").to_string())).filter(|(_, n)| n.starts_with("dam_")).collect()
    }

    #[test]
    fn a_stone_weir_is_laid_along_the_line_at_the_crest() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Stone, ..Default::default() };
        let made = run(&mut w, None, &line, &g, &g.shore, true, &[]).unwrap();
        let laid = pieces(&w, &made.objects);
        // 120 m of 40 m pieces, end to end, with no floodgate.
        assert_eq!(laid.len(), 3, "{laid:?}");
        assert!(laid.iter().all(|(_, n)| n == "dam_stone_40.p3d"));
        let mut xs: Vec<f32> = laid.iter().map(|(o, _)| o.x).collect();
        xs.sort_by(f32::total_cmp);
        assert!(xs.iter().zip([160.0, 200.0, 240.0]).all(|(a, b)| (a - b).abs() < 0.2), "{xs:?}");
        for (o, _) in &laid {
            assert!(o.z == 100.0 && o.flags & crate::objects::FLAG_ABSOLUTE != 0);
            assert!((o.elevation + STONE_TOP - 70.0).abs() < 0.01, "{}", o.elevation);
            // Facing the lake to the north.
            assert!(o.yaw.abs() < 0.1, "yaw {}", o.yaw);
        }
        // The valley is 15 m deep at the weir: earth fills in under it, a metre into it.
        let m = made.modifier.unwrap();
        let mut h = w.base.clone();
        crate::world::apply_modifier(&mut h, &w.base, &m, w.base.full_rect());
        let fill = 70.0 - STONE_HEIGHT + 1.0;
        assert!((h.sample(200.0, 100.0) - fill).abs() < 0.3, "{}", h.sample(200.0, 100.0));
        // The sides of the valley above the fill are not cut.
        assert!((h.sample(145.0, 100.0) - w.base.sample(145.0, 100.0)).abs() < 0.05);
        // Rivers go through a weir as through an earth dam.
        let b = Barrier::new(&w.base, line.to_vec(), vec![made.reservoir.area.points.clone()], &g);
        assert!(b.holds(&w.base, [200.0, 99.0]) && !b.holds(&w.base, [200.0, 60.0]));
    }

    #[test]
    fn a_concrete_dam_has_its_floodgate_at_the_river_and_pieces_down_to_the_ground() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("damtest", 200, 2.0), 0.0);
        w.base = valley();
        let line = [[140.0, 100.0], [260.0, 100.0]];
        let g = DamGen { kind: DamKind::Concrete, fixed: true, crest: 78.0, freeboard: 10.0, ..Default::default() };
        // A river crossing the line at x 220.
        let river = crate::rivers::Course { points: vec![[220.0, 300.0], [220.0, 20.0]], ..Default::default() };
        let made = run(&mut w, None, &line, &g, &g.shore, true, &[river]).unwrap();
        assert!(made.modifier.is_none());
        let laid = pieces(&w, &made.objects);
        let gates: Vec<_> = laid.iter().filter(|(_, n)| n.ends_with("floodgate.p3d")).collect();
        assert_eq!(gates.len(), 1);
        assert!((gates[0].0.x - 220.0).abs() < 0.2, "{}", gates[0].0.x);
        let top = 78.0 - PIECE_TOP;
        let tops: Vec<_> = laid.iter().filter(|(o, _)| (o.elevation - top).abs() < 0.01).collect();
        // Whole 20 m pieces every 20 m from the floodgate, to the ends of the line and a little
        // past them into the sides of the valley.
        let mut xs: Vec<f32> = tops.iter().map(|(o, _)| o.x).collect();
        xs.sort_by(f32::total_cmp);
        assert_eq!(xs, vec![140.0, 160.0, 180.0, 200.0, 220.0, 240.0, 260.0], "{laid:?}");
        assert!(tops.iter().all(|(o, _)| o.yaw.abs() < 0.1));
        // In the middle of the valley, at 55 m, a plain piece stands stepped downstream under the top one.
        let under: Vec<_> = laid.iter().filter(|(o, _)| (o.elevation - (top - PIECE_STEP)).abs() < 0.01).collect();
        assert!(!under.is_empty() && under.iter().all(|(o, n)| n == "dam_concrete_20.p3d" && (o.x - 200.0).abs() < 30.0 && (o.z - (100.0 - PIECE_RUN)).abs() < 0.1), "{under:?}");
        assert!(laid.iter().all(|(o, _)| o.elevation > top - 2.0 * PIECE_HEIGHT));
    }

    #[test]
    fn water_never_passes_behind_a_curved_hydro_dam() {
        let mut h = Heightmap::new(200, 200, 5.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 5.0, j as f32 * 5.0);
                h.set(i, j, 40.0 + z / 25.0 + (x - 500.0).abs() / 6.0);
            }
        }
        // Curved dam arcing into the reservoir.
        let line = [[360.0, 260.0], [450.0, 235.0], [550.0, 235.0], [640.0, 260.0]];
        let g = DamGen { kind: DamKind::Hydro, fixed: true, crest: 64.0, freeboard: 1.5, crest_width: 6.0, ..Default::default() };
        let r = reservoir(&h, &line, &g).unwrap();
        let (_, rad) = bottom(&h, &line);
        let s = side(&h, &line, &g);
        let safe_off = (g.crest_width * 0.5 - 1.8).max(0.5);
        for &p in &r.area.points {
            if distance(&line, p) < 10.0 {
                // Closest segment normal pointing toward the water.
                let (mut best_d2, mut best_s) = (f32::MAX, 0.0f32);
                for seg in line.windows(2) {
                    let (dx, dz) = (seg[1][0] - seg[0][0], seg[1][1] - seg[0][1]);
                    let len2 = (dx * dx + dz * dz).max(1e-6);
                    let t = (((p[0] - seg[0][0]) * dx + (p[1] - seg[0][1]) * dz) / len2).clamp(0.0, 1.0);
                    let q = [seg[0][0] + dx * t, seg[0][1] + dz * t];
                    let d2 = (p[0] - q[0]) * (p[0] - q[0]) + (p[1] - q[1]) * (p[1] - q[1]);
                    if d2 < best_d2 {
                        best_d2 = d2;
                        let len = len2.sqrt();
                        let n = [dz / len, -dx / len];
                        let orient = if n[0] * rad[0] + n[1] * rad[1] >= 0.0 { 1.0 } else { -1.0 };
                        best_s = (p[0] - q[0]) * n[0] * orient * s + (p[1] - q[1]) * n[1] * orient * s;
                    }
                }
                assert!(best_s >= safe_off - 0.05, "water poked behind dam at {p:?}: signed={best_s}, safe_off={safe_off}");
            }
        }
    }

    #[test]
    fn an_unknown_kind_of_dam_opens_as_earth() {
        let g: DamGen = serde_json::from_str(r#"{"kind":"Arch","freeboard":2.0}"#).unwrap();
        assert_eq!((g.kind, g.freeboard), (DamKind::Earth, 2.0));
        let g: DamGen = serde_json::from_str(r#"{"freeboard":2.0}"#).unwrap();
        assert_eq!(g.kind, DamKind::Earth);
    }

    #[test]
    fn the_outline_goes_round_the_cells_anticlockwise() {
        let mut cells = vec![false; 25];
        for j in 1..4 {
            for i in 1..4 {
                cells[j * 5 + i] = true;
            }
        }
        let ring = crate::ponds::outline(&cells, 5, 5, 2.0).unwrap();
        assert_eq!(ring.len(), 4, "{ring:?}");
        let area: f32 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() * 0.5;
        assert!((area - 36.0).abs() < 1e-3, "{area}");
    }
}
