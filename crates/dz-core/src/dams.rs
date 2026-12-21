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

use crate::library::LineOptions;
use crate::pond_shore::PondShore;
use crate::ponds::PondStyle;
use crate::terrain::Heightmap;
use crate::world::{PondArea, RoadGrading, TerrainModifier};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// An earth dam drawn as a line across a valley, and the reservoir behind it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DamGen {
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
}

/// The floodgate piece of the game and the plain piece put under it.
pub const FLOODGATE: &str = "dz\\structures\\industrial\\dams\\dam_concrete_20_floodgate.p3d";
pub const DAM_PIECE: &str = "dz\\structures\\industrial\\dams\\dam_concrete_20.p3d";
/// How far the walkway on top of those pieces is above their origin, and their height.
const PIECE_TOP: f32 = 8.99;
const PIECE_HEIGHT: f32 = 20.0;

impl Default for DamGen {
    fn default() -> Self {
        Self { outlet: true, fixed: false, crest: 0.0, freeboard: 1.5, crest_width: 6.0, slope: 26.0, flip: false, most_area: 500.0, style: PondStyle::default(), shore: PondShore::default(), line: LineOptions::default() }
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
    /// The dams of `w`'s generators that hold water.
    pub fn all(w: &crate::world::World) -> Vec<Barrier> {
        let ground = w.ground();
        w.generators.iter().filter_map(|gen| {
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
        Barrier { line, lakes, crest, half: g.crest_width * 0.5, run: 1.0 / g.slope.clamp(5.0, 80.0).to_radians().tan() }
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

/// The floodgate in the crest at `at`, facing the lake (`toward`), and plain pieces under it
/// down to the ground.
fn outlet(w: &mut crate::world::World, at: [f32; 2], toward: [f32; 2], crest: f32) -> Vec<crate::objects::Obj> {
    let yaw = toward[0].atan2(toward[1]).to_degrees();
    let ground = w.base.sample(at[0], at[1]);
    let mut out = Vec::new();
    let mut origin = crest - PIECE_TOP;
    let mut model = w.objects.intern(FLOODGATE);
    loop {
        out.push(crate::objects::Obj { x: at[0], z: at[1], elevation: origin, yaw, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: crate::objects::FLAG_ABSOLUTE });
        if origin - PIECE_HEIGHT * 0.5 <= ground + 0.5 || out.len() >= 8 {
            break;
        }
        origin -= PIECE_HEIGHT;
        model = w.objects.intern(DAM_PIECE);
    }
    out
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
    let ring = outline(&wet, cols, rows, cell).ok_or(DamError::AboveWater)?;
    Ok(Reservoir { area: PondArea { points: ring, level }, crest, hectares: count as f32 * cell * cell / 10_000.0 })
}

/// The outer edge of the `true` cells of a grid (each cell a square round its point), as an
/// anticlockwise ring in metres, with points that do not change its shape left out.
pub fn outline(cells: &[bool], cols: usize, rows: usize, cell: f32) -> Option<Vec<[f32; 2]>> {
    let on = |i: i64, j: i64| i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows && cells[j as usize * cols + i as usize];
    // Edges between a wet and a dry cell, between corners (corner (i, j) is the lower left one
    // of cell (i, j)), each going round the wet cell anticlockwise.
    let mut next: HashMap<(i64, i64), Vec<(i64, i64)>> = HashMap::new();
    for j in 0..rows as i64 {
        for i in 0..cols as i64 {
            if !on(i, j) {
                continue;
            }
            for (dry, from, to) in [((0, -1), (i, j), (i + 1, j)), ((1, 0), (i + 1, j), (i + 1, j + 1)), ((0, 1), (i + 1, j + 1), (i, j + 1)), ((-1, 0), (i, j + 1), (i, j))] {
                if !on(i + dry.0, j + dry.1) {
                    next.entry(from).or_default().push(to);
                }
            }
        }
    }
    let mut rings: Vec<Vec<(i64, i64)>> = Vec::new();
    while let Some(&first) = next.keys().min() {
        let mut ring = vec![first];
        let mut at = first;
        loop {
            let Some(outs) = next.get_mut(&at) else { break };
            let to = outs.pop().unwrap();
            if outs.is_empty() {
                next.remove(&at);
            }
            if to == first {
                break;
            }
            ring.push(to);
            at = to;
        }
        rings.push(ring);
    }
    let area = |r: &[(i64, i64)]| r.iter().zip(r.iter().cycle().skip(1)).map(|(a, b)| (a.0 * b.1 - b.0 * a.1) as f64).sum::<f64>() * 0.5;
    let outer = rings.into_iter().filter(|r| area(r) > 0.0).max_by(|a, b| area(a).total_cmp(&area(b)))?;
    let half = cell * 0.5;
    let points: Vec<[f32; 2]> = outer.iter().map(|&(i, j)| [i as f32 * cell - half, j as f32 * cell - half]).collect();
    // A closed ring is simplified as two lines: to the point farthest from its first and back.
    let far = (0..points.len()).max_by(|&a, &b| {
        let d = |k: usize| (points[k][0] - points[0][0]).hypot(points[k][1] - points[0][1]);
        d(a).total_cmp(&d(b))
    })?;
    let mut ring = crate::analysis::simplify(&points[..=far], cell * 0.5);
    let back: Vec<[f32; 2]> = points[far..].iter().chain(std::iter::once(&points[0])).copied().collect();
    ring.pop();
    ring.extend(crate::analysis::simplify(&back, cell * 0.5));
    ring.pop();
    (ring.len() >= 3).then_some(ring)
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
    pub reservoir: Reservoir,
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
    if g.outlet {
        let courses: Vec<&crate::rivers::Course> = rivers.iter().collect();
        let (at, right) = outlet_at(&w.base, line, &courses);
        let s = side(&w.base, line, g);
        let toward = [right[0] * s, right[1] * s];
        let gate = outlet(w, at, toward, reservoir.crest);
        objects.extend(gate);
    }
    let modifier = if ground { body(&w.base, 0, "", line, reservoir.crest, g) } else { None };
    Ok(Made { objects, modifier, mask: ground.then_some(mask), reservoir })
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
        assert_eq!(water.len(), 1);
        assert_eq!(water[0].elevation, 68.5);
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
        let mut make = |freeboard: f32| {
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
        assert_ne!(a.meta.project_id, b.meta.project_id);
        // Each keeps the other's water.
        assert_eq!(water_files().len(), 2);
        crate::ponds::sync_folder(&a, dir.path()).unwrap();
        assert_eq!(water_files().len(), 2);
        // B without its dam takes only its own water away.
        let ids: Vec<u32> = b.objects.iter().map(|(i, _)| i).collect();
        b.objects.remove_many(&ids);
        crate::ponds::sync_folder(&b, dir.path()).unwrap();
        let left = water_files();
        assert_eq!(left.len(), 1);
        assert!(a.objects.iter().any(|(_, o)| a.objects.model_path(o).ends_with(&left[0])));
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
            objects: ids,
            modifier: None,
            removed: Vec::new(),
            mask_modifier: None,
            sat_modifier: None,
            holes: Vec::new(),
            courses: Vec::new(),
            river_modifier: None,
            ponds: vec![crate::ponds::KeptPond { points: made.reservoir.area.points.clone(), style: g.style }],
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

    #[test]
    fn the_outline_goes_round_the_cells_anticlockwise() {
        let mut cells = vec![false; 25];
        for j in 1..4 {
            for i in 1..4 {
                cells[j * 5 + i] = true;
            }
        }
        let ring = outline(&cells, 5, 5, 2.0).unwrap();
        assert_eq!(ring.len(), 4, "{ring:?}");
        let area: f32 = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() * 0.5;
        assert!((area - 36.0).abs() < 1e-3, "{area}");
    }
}
