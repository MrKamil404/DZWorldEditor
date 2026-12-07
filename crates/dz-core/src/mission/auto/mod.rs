//! Mission zones made from the layout of the map: where fresh players spawn and where the
//! animals live, worked out from the terrain, the sea, the forests and the towns of the map.
//!
//! What the game expects, read from the missions of Chernarus, Livonia and Sakhal:
//!
//! * `cfgplayerspawnpoints.xml` has three sections, `fresh`, `hop` and `travel`. Each holds
//!   `generator_posbubbles` with named groups of positions. Around each position the server
//!   lays a grid (`grid_width` by `grid_height` metres, `grid_density` points a side) and
//!   spawns a player on a free point of it. Chernarus has 11 fresh groups of 3 to 8 positions
//!   along the coast, each named after its town (`WestCherno`, `Kamyshovo`), with groups 400
//!   to 1200 m wide. Hop and travel use other positions in the same places, not the fresh ones.
//!   Livonia has no sea: its groups stand at the towns near the edges of the map.
//! * Animals live in `env/<animal>_territories.xml`. A file holds `<territory>` elements, one
//!   per herd, each a set of zones the herd moves between: `Graze`, `Rest` and `Water` (the
//!   wolves `HuntingGround`, `Rest` and `Water`, the bears only `Graze`). A file is used only
//!   when `cfgenvironment.xml` lists it under `<territories>` as a `<file path>` and a
//!   `<territory>` there names it in `<file usable>`; the `behavior` of that territory decides
//!   the animal (`DZDeerGroupBeh`, `DZWolfGroupBeh`, ...).
//! * Hens, hares and foxes are `Ambient`: small zones (`Zone_hen`, `Zone_Hare`, `Zone_fox`,
//!   radius 50 to 150 m, `dmax="2"`). Hares and foxes keep all their zones in one territory.
//! * On Chernarus (181 km² of land) there are 35 red deer herds, 40 roe deer, 30 wild
//!   boar, 24 wolf packs, 13 bears, 39 herds of cattle, 31 of sheep and goats, 30 of pigs, 127
//!   places with hens, 882 hare zones and 384 fox zones. A herd's zones lie 0.5 to 3 km apart
//!   and neighbouring herds about 1 to 1.3 km. The numbers of [`KINDS`] come from there.
//! * Other maps have animals of their own, in files of their own: reindeer on Sakhal
//!   (`DZDeerGroupBeh`, zones `Graze`, `Rest`, `Water`), mouflons and goats on Nasdara
//!   (`DZSheepGroupBeh`, `Graze`, `Rest`), dogs (`DZDogGroupBeh`, `HuntingGround`, `Rest`, as the
//!   wolves) and monitor lizards (`Ambient`, one zone name of their own, `Zone_Monitor`). The
//!   zones a herd needs follow from its `behavior`, so such an animal is laid out like the
//!   animal of [`KINDS`] with the same behaviour ([`OwnAnimal`]).
//! * `zombie_territories` (`ZombieTest`) holds infected, not animals.
//! * Deer, boar, wolves and bears live in the forest: on Chernarus trees stand on 61% of the land,
//!   their `Rest` zones lie in the forest and their `Graze` zones on the meadows at its edge. A
//!   map with less forest gets as many of them for its forest, not for its land. Their `Water`
//!   zones lie at ponds, lakes and rivers, never at the sea, and no zone reaches into the water.
pub mod events;
pub mod habitat;
pub mod infected;
pub mod tiers;

pub use events::{EventKind, EventPlan, OwnEvent, Place, EVENTS, OWN_PLACES};
use super::xml::{fmt_num, Element, Node};
use super::{file_edit, Mission, MissionEdit};
use crate::keypoints::KeyPoint;
use crate::model_info::ModelDb;
use crate::world::World;
use rand::{rngs::StdRng, seq::SliceRandom, Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Trees and bushes per hectare from which a place counts as forest. The forests of Chernarus
/// have 200 to 270, its fields under 30.
const FOREST: f32 = 100.0;
/// Buildings round a cell (in it and the eight round it) from which it is a farm or village;
/// a place with more than one is no wild land.
const FARM: u16 = 3;
const TOWN: u16 = 6;
/// Smallest island, in square kilometres, that gets animals (Skalisty off Chernarus has 2).
pub const ISLAND_KM2: f32 = 4.0;
/// Steepest ground, in degrees, a player spawns on.
const SPAWN_SLOPE: f32 = 15.0;
/// Habitat of an animal nothing is known about.
const HABITAT_FALLBACK: &str = "fields";
/// Share of the land of Chernarus that is forest ([`FOREST`] trees and bushes a hectare).
const CHERNARUS_FOREST: f32 = 0.61;

/// What the map is like, on a grid of cells over the whole map, row 0 on the south edge.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub cols: usize,
    pub rows: usize,
    /// Metres a cell.
    pub cell: f32,
    /// Trees and bushes per hectare round the cell.
    pub trees: Vec<f32>,
    /// Buildings in the cell and the cells round it.
    pub houses: Vec<u16>,
    /// Slope in degrees.
    pub slope: Vec<f32>,
    /// Under water: the sea, a pond or a river.
    pub wet: Vec<bool>,
    /// Metres to the sea (`f32::MAX` when the map has none).
    pub sea_dist: Vec<f32>,
    /// Metres to any water.
    pub water_dist: Vec<f32>,
    /// Metres to water that is not the sea: ponds, lakes, rivers. Animals drink there.
    pub fresh_dist: Vec<f32>,
    /// Metres to the forest.
    pub forest_dist: Vec<f32>,
    /// Metres into the forest: to the nearest cell that is not forest.
    pub inside: Vec<f32>,
    /// How high the cell lies among the land of the map: 0 the lowest, 1 the highest.
    pub high: Vec<f32>,
    /// Metres to a town or village.
    pub town_dist: Vec<f32>,
    /// Metres to a road.
    pub road_dist: Vec<f32>,
    /// Metres to land, for the cells of the sea.
    pub shore_dist: Vec<f32>,
    /// Points along the roads every few metres: x, z and the direction of the road, in degrees
    /// from the north towards the east. From the roads of the project and from the road parts
    /// placed as objects (the roads of the game's maps are objects).
    pub roads: Vec<[f32; 3]>,
    /// Indexes into `roads` by cell: those of cell `c` are `road_at[c]..road_at[c + 1]`.
    pub road_at: Vec<u32>,
    /// Which piece of land a cell is on: 2 the largest, 1 an island of at least
    /// [`ISLAND_KM2`], 0 the sea or a smaller island. Animals live on 1 and 2, players spawn
    /// only on 2.
    pub land: Vec<u8>,
    /// Square kilometres of land the animals use.
    pub land_km2: f32,
    /// The buildings of the map and what they are, for the infected.
    pub buildings: Vec<([f32; 2], infected::Built)>,
}

/// Where in the land a zone or a spawn goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    /// In the forest.
    Forest,
    /// At least 150 m inside the forest.
    DeepForest,
    /// Forest in the upper half of the land or on a slope.
    HighForest,
    /// Forest at most 600 m from a pond, lake or river.
    WetForest,
    /// Open ground at most 75 m from the forest.
    ForestEdge,
    /// Fields and meadows at most 300 m from the forest: the mix of woods and fields.
    Mosaic,
    /// Bushes, hedges and sparse woods.
    Scrub,
    /// Fields and meadows: few trees, no buildings, gentle slopes.
    Open,
    /// Open hills: the upper part of the land or sloping meadows.
    Hills,
    /// High, steep, rocky ground with few trees.
    Highland,
    /// Dry land at most 80 m from a pond, lake or river.
    Water,
    /// Flat land at most 150 m from a pond, lake or river.
    Wetland,
    /// Among buildings.
    Houses,
    /// Open ground round the houses of villages and farms.
    Yard,
    /// Any land that is not too steep and has no buildings.
    Wild,
    /// Wild land at least 1 km from towns and 150 m from roads.
    Remote,
}

impl Layout {
    /// The layout of a map from its heights, water, objects and key points. `db` tells
    /// buildings from props; without it every structure counts.
    pub fn of(w: &World, db: Option<&ModelDb>) -> Layout {
        let size = w.meta.size_m();
        let cell = (size / 1024.0).max(50.0);
        let (cols, rows) = ((size / cell).ceil() as usize, (size / cell).ceil() as usize);
        let n = cols * rows;
        let at = |x: f32, z: f32| -> Option<usize> {
            if x < 0.0 || z < 0.0 {
                return None;
            }
            let (i, j) = ((x / cell) as usize, (z / cell) as usize);
            (i < cols && j < rows).then(|| j * cols + i)
        };
        // What each model is, worked out once: 1 a plant, 2 a building.
        let kinds: Vec<(u8, infected::Built)> = w
            .objects
            .models
            .par_iter()
            .map(|m| {
                if crate::check::is_plant(&m.path) {
                    (1, infected::Built::Other)
                } else if crate::world::object_group(&m.path) == Some(1) {
                    let house = match db {
                        Some(db) => {
                            let info = db.get(&m.path);
                            !info.known || crate::check::is_house(&m.path, &info)
                        }
                        None => true,
                    };
                    if house { (2, infected::Built::of(&m.path)) } else { (0, infected::Built::Other) }
                } else {
                    (0, infected::Built::Other)
                }
            })
            .collect();
        let mut trees = vec![0u32; n];
        let mut houses_in = vec![0u16; n];
        let mut buildings = Vec::new();
        for (_, o) in w.objects.iter() {
            if !w.object_in_world(o) {
                continue;
            }
            let Some(c) = at(o.x, o.z) else { continue };
            match kinds.get(o.model as usize) {
                Some((1, _)) => trees[c] += 1,
                Some((2, b)) => {
                    houses_in[c] = houses_in[c].saturating_add(1);
                    buildings.push(([o.x, o.z], *b));
                }
                _ => {}
            }
        }
        // Averaged over the cell and the eight round it.
        let ha = cell * cell / 10_000.0;
        let around = |i: usize, j: usize, f: &dyn Fn(usize) -> f32| -> f32 {
            let mut s = 0.0;
            for dj in -1i64..=1 {
                for di in -1i64..=1 {
                    let (x, y) = (i as i64 + di, j as i64 + dj);
                    if x >= 0 && y >= 0 && (x as usize) < cols && (y as usize) < rows {
                        s += f(y as usize * cols + x as usize);
                    }
                }
            }
            s
        };
        // The cell itself or the nine round it, whichever is denser: averaging alone would
        // thin a wood of a few hectares into a field.
        let trees_ha: Vec<f32> = (0..n).into_par_iter().map(|c| (around(c % cols, c / cols, &|k| trees[k] as f32) / 9.0).max(trees[c] as f32) / ha).collect();
        let houses: Vec<u16> = (0..n).into_par_iter().map(|c| around(c % cols, c / cols, &|k| houses_in[k] as f32).min(u16::MAX as f32) as u16).collect();
        let centre = |c: usize| (((c % cols) as f32 + 0.5) * cell, ((c / cols) as f32 + 0.5) * cell);
        let sea_level = w.meta.sea_level;
        let slope: Vec<f32> = (0..n).into_par_iter().map(|c| {
            let (x, z) = centre(c);
            w.height.slope(x, z)
        }).collect();
        let sea: Vec<bool> = (0..n).into_par_iter().map(|c| {
            let (x, z) = centre(c);
            w.height.sample(x, z) < sea_level
        }).collect();
        let mut wet = sea.clone();
        let marks = crate::analysis::Landmarks::of(w);
        for p in &marks.water_points {
            if let Some(c) = at(p[0], p[1]) {
                wet[c] = true;
            }
        }
        for ring in &marks.ponds {
            let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in ring {
                (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
            }
            let (i0, j0) = ((x0 / cell).max(0.0) as usize, (z0 / cell).max(0.0) as usize);
            let (i1, j1) = (((x1 / cell) as usize).min(cols - 1), ((z1 / cell) as usize).min(rows - 1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let c = j * cols + i;
                    let (x, z) = centre(c);
                    if !wet[c] && crate::shapes::point_in_polygon(ring, x, z) {
                        wet[c] = true;
                    }
                }
            }
        }
        let mut towns: Vec<bool> = houses.iter().map(|h| *h >= TOWN).collect();
        for k in w.keypoints.iter().filter(|k| is_town(k)) {
            if let Some(c) = at(k.x, k.z) {
                towns[c] = true;
            }
        }
        let forest: Vec<bool> = trees_ha.iter().map(|t| *t >= FOREST).collect();
        // Points along the roads.
        let mut roads: Vec<[f32; 3]> = Vec::new();
        for r in w.road_lines() {
            for s in r.line.windows(2) {
                let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                let len = dx.hypot(dz);
                let heading = dx.atan2(dz).to_degrees();
                let steps = (len / 8.0).ceil().max(1.0) as usize;
                for k in 0..steps {
                    let t = k as f32 / steps as f32;
                    roads.push([s[0][0] + dx * t, s[0][1] + dz * t, heading]);
                }
            }
        }
        let road_parts: Vec<bool> = w.objects.models.iter().map(|m| is_road_part(&m.path)).collect();
        for (_, o) in w.objects.iter() {
            if w.object_in_world(o) && road_parts.get(o.model as usize).copied().unwrap_or(false) {
                roads.push([o.x, o.z, super::gen::heading(o)]);
            }
        }
        roads.retain(|r| at(r[0], r[1]).is_some());
        roads.sort_by_key(|r| at(r[0], r[1]).unwrap());
        let mut road_at = vec![0u32; n + 1];
        for r in &roads {
            road_at[at(r[0], r[1]).unwrap() + 1] += 1;
        }
        for c in 0..n {
            road_at[c + 1] += road_at[c];
        }
        let has_road: Vec<bool> = (0..n).map(|c| road_at[c + 1] > road_at[c]).collect();
        let land_cells: Vec<bool> = sea.iter().map(|s| !*s).collect();
        let fresh: Vec<bool> = wet.iter().zip(&sea).map(|(w, s)| *w && !*s).collect();
        let dist = |s: &[bool]| crate::analysis::distance_field(s, cols, rows, cell);
        let pieces = land_pieces(&sea, cols, rows, ((ISLAND_KM2 * 1e6) / (cell * cell)) as usize);
        let land = pieces.iter().filter(|s| **s > 0).count() as f32 * cell * cell / 1e6;
        // How high each cell lies among the land.
        let heights: Vec<f32> = (0..n).into_par_iter().map(|c| {
            let (x, z) = centre(c);
            w.height.sample(x, z)
        }).collect();
        let mut sorted: Vec<f32> = heights.iter().zip(&sea).filter(|(_, s)| !**s).map(|(h, _)| *h).collect();
        sorted.sort_by(|a, b| a.total_cmp(b));
        let high: Vec<f32> = heights.par_iter().map(|h| sorted.partition_point(|v| v < h) as f32 / sorted.len().max(1) as f32).collect();
        let not_forest: Vec<bool> = forest.iter().map(|f| !*f).collect();
        Layout {
            cols,
            rows,
            cell,
            sea_dist: dist(&sea),
            water_dist: dist(&wet),
            fresh_dist: dist(&fresh),
            forest_dist: dist(&forest),
            inside: dist(&not_forest),
            high,
            town_dist: dist(&towns),
            road_dist: dist(&has_road),
            shore_dist: dist(&land_cells),
            roads,
            road_at,
            trees: trees_ha,
            houses,
            slope,
            wet,
            land: pieces,
            land_km2: land,
            buildings,
        }
    }

    /// Middle of a cell.
    pub fn centre(&self, c: usize) -> [f32; 2] {
        [((c % self.cols) as f32 + 0.5) * self.cell, ((c / self.cols) as f32 + 0.5) * self.cell]
    }

    /// Whether a cell is the kind of place `s`.
    pub fn is(&self, c: usize, s: Spot) -> bool {
        if self.wet[c] || self.land[c] == 0 {
            return false;
        }
        let (t, h, sl) = (self.trees[c], self.houses[c], self.slope[c]);
        let wild = h < 2;
        let forest = t >= FOREST && sl <= 35.0;
        let high = self.high.get(c).copied().unwrap_or(0.0);
        match s {
            Spot::Forest => forest,
            Spot::DeepForest => forest && self.inside.get(c).copied().unwrap_or(0.0) >= 150.0,
            Spot::HighForest => forest && (high >= 0.5 || sl >= 12.0),
            Spot::WetForest => forest && self.fresh_dist[c] <= 600.0,
            Spot::Mosaic => t < FOREST * 0.5 && wild && sl <= 25.0 && self.forest_dist[c] <= 300.0 && self.sea_dist[c] >= 150.0,
            Spot::Scrub => (FOREST * 0.25..FOREST).contains(&t) && wild && sl <= 30.0 && self.sea_dist[c] >= 100.0,
            Spot::Hills => t < FOREST * 0.5 && wild && sl <= 30.0 && (high >= 0.6 || sl >= 8.0) && self.sea_dist[c] >= 150.0,
            Spot::Highland => t < FOREST && wild && sl <= 45.0 && (high >= 0.75 || sl >= 18.0) && self.sea_dist[c] >= 150.0,
            Spot::Wetland => self.fresh_dist[c] <= 150.0 && wild && sl <= 15.0 && self.sea_dist[c] >= 100.0,
            Spot::Yard => self.town_dist[c] <= 200.0 && h < TOWN && t < FOREST * 0.5 && sl <= 20.0,
            Spot::Remote => wild && sl <= 30.0 && self.town_dist[c] >= 1000.0 && self.road_dist.get(c).is_none_or(|d| *d >= 150.0) && self.sea_dist[c] >= 100.0,
            // The meadow right at the forest, so that a zone takes in its edge; not the beach.
            Spot::ForestEdge => t < FOREST * 0.5 && wild && sl <= 25.0 && self.forest_dist[c] <= 75.0 && self.sea_dist[c] >= 150.0,
            Spot::Open => t < FOREST * 0.25 && wild && sl <= 20.0 && self.sea_dist[c] >= 100.0,
            // Animals drink at ponds, lakes and rivers, not at the sea.
            Spot::Water => self.fresh_dist[c] <= 80.0 && wild && sl <= 25.0 && self.sea_dist[c] >= 100.0,
            Spot::Houses => h >= FARM && sl <= 25.0,
            Spot::Wild => wild && sl <= 30.0 && self.sea_dist[c] >= 100.0,
        }
    }

    /// Share of the land that is forest.
    pub fn forest_share(&self) -> f32 {
        let (mut land, mut forest) = (0usize, 0usize);
        for c in 0..self.cols * self.rows {
            if self.land[c] > 0 && !self.wet[c] {
                land += 1;
                forest += (self.trees[c] >= FOREST) as usize;
            }
        }
        forest as f32 / land.max(1) as f32
    }

    /// How far a zone round `p` may reach, up to `r`, before it gets into the water (into the
    /// sea only, with `sea_only`): the distance to the nearest edge of a wet cell. 0 when `p`
    /// is in the water.
    pub fn dry_reach(&self, p: [f32; 2], r: f32, sea_only: bool) -> f32 {
        let wet = |c: usize| if sea_only { self.sea_dist[c] == 0.0 } else { self.wet[c] };
        let rc = (r / self.cell).ceil() as i64 + 1;
        let (ci, cj) = ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64);
        let mut best = r;
        for j in (cj - rc).max(0)..=(cj + rc).min(self.rows as i64 - 1) {
            for i in (ci - rc).max(0)..=(ci + rc).min(self.cols as i64 - 1) {
                let c = j as usize * self.cols + i as usize;
                if !wet(c) {
                    continue;
                }
                let (x0, z0) = (i as f32 * self.cell, j as f32 * self.cell);
                let dx = (x0 - p[0]).max(p[0] - x0 - self.cell).max(0.0);
                let dz = (z0 - p[1]).max(p[1] - z0 - self.cell).max(0.0);
                best = best.min(dx.hypot(dz));
            }
        }
        best
    }

    /// The cell a point is in.
    pub fn cell_of(&self, p: [f32; 2]) -> Option<usize> {
        if p[0] < 0.0 || p[1] < 0.0 {
            return None;
        }
        let (i, j) = ((p[0] / self.cell) as usize, (p[1] / self.cell) as usize);
        (i < self.cols && j < self.rows).then(|| j * self.cols + i)
    }

    /// The point of a road nearest to `p` within `r` metres.
    pub fn road_near(&self, p: [f32; 2], r: f32) -> Option<[f32; 3]> {
        let rc = (r / self.cell).ceil() as i64;
        let (ci, cj) = ((p[0] / self.cell) as i64, (p[1] / self.cell) as i64);
        let mut best: Option<(f32, [f32; 3])> = None;
        for j in (cj - rc).max(0)..=(cj + rc).min(self.rows as i64 - 1) {
            for i in (ci - rc).max(0)..=(ci + rc).min(self.cols as i64 - 1) {
                let c = j as usize * self.cols + i as usize;
                for q in &self.roads[self.road_at[c] as usize..self.road_at[c + 1] as usize] {
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if d <= r && best.is_none_or(|b| d < b.0) {
                        best = Some((d, *q));
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Cells within `r` metres of a point.
    fn near(&self, p: [f32; 2], r: f32) -> Vec<usize> {
        let rc = (r / self.cell).ceil() as i64;
        let (ci, cj) = ((p[0] / self.cell) as i64, (p[1] / self.cell) as i64);
        let mut out = Vec::new();
        for j in (cj - rc).max(0)..=(cj + rc).min(self.rows as i64 - 1) {
            for i in (ci - rc).max(0)..=(ci + rc).min(self.cols as i64 - 1) {
                let c = j as usize * self.cols + i as usize;
                let q = self.centre(c);
                if (q[0] - p[0]).hypot(q[1] - p[1]) <= r {
                    out.push(c);
                }
            }
        }
        out
    }
}

/// Which piece of land each cell is on: 2 the largest, 1 one of at least `island` cells, 0 the
/// sea and smaller islands.
fn land_pieces(sea: &[bool], cols: usize, rows: usize, island: usize) -> Vec<u8> {
    let mut piece = vec![u32::MAX; sea.len()];
    let mut sizes: Vec<usize> = Vec::new();
    for start in 0..sea.len() {
        if sea[start] || piece[start] != u32::MAX {
            continue;
        }
        let id = sizes.len() as u32;
        let mut stack = vec![start];
        piece[start] = id;
        let mut n = 0;
        while let Some(c) = stack.pop() {
            n += 1;
            let (i, j) = (c % cols, c / cols);
            let mut go = |k: usize| {
                if !sea[k] && piece[k] == u32::MAX {
                    piece[k] = id;
                    stack.push(k);
                }
            };
            if i > 0 { go(c - 1); }
            if i + 1 < cols { go(c + 1); }
            if j > 0 { go(c - cols); }
            if j + 1 < rows { go(c + cols); }
        }
        sizes.push(n);
    }
    let Some(best) = (0..sizes.len()).max_by_key(|&i| sizes[i]) else { return vec![0; sea.len()] };
    piece
        .iter()
        .map(|&p| match p {
            u32::MAX => 0,
            p if p == best as u32 => 2,
            p if sizes[p as usize] >= island => 1,
            _ => 0,
        })
        .collect()
}

/// Whether a model is a piece of road (not a railway, a pavement or a crossing).
fn is_road_part(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let p = p.replace('/', "\\");
    p.contains("\\roads\\") && !p.contains("rail") && !p.contains("sidewalk") && !p.contains("crossing") && !p.contains("\\kr_")
}

fn is_town(k: &KeyPoint) -> bool {
    crate::keypoints::is_town(&k.kind)
}

/// A kind of zone of a territory: its name, how many a territory has and how big they are.
/// Where it goes follows from its name and the habitat: `Water` at ponds and rivers, `Rest`
/// where the animal rests, any other where it feeds.
#[derive(Clone, Copy, Debug)]
pub struct ZoneRole {
    pub name: &'static str,
    pub count: (u32, u32),
    pub radius: (f32, f32),
}

const fn role(name: &'static str, count: (u32, u32), radius: (f32, f32)) -> ZoneRole {
    ZoneRole { name, count, radius }
}

impl ZoneRole {
    /// Where the zone goes in a habitat.
    pub fn spots(&self, h: &habitat::Habitat) -> &'static [Spot] {
        match self.name {
            "Water" => &[Spot::Water],
            "Rest" => h.rest,
            _ => h.feed,
        }
    }
}

/// An animal of the game and how its territories are laid out.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// Shown in the editor.
    pub label: &'static str,
    /// The territory file, without `env/` and `.xml`.
    pub file: &'static str,
    /// `color` of the territories in the file, as the game's files have it.
    pub color: &'static str,
    /// Ambient animals keep their zones in one territory (hares, foxes).
    pub one_territory: bool,
    /// Wolves and bears: their numbers follow [`Settings::predators`].
    pub predator: bool,
    /// Territories (or zones, with `one_territory`) per square kilometre of land.
    pub per_km2: f32,
    /// Least metres between the middles of two territories (or zones).
    pub spacing: f32,
    /// How far from its middle a territory reaches.
    pub range: f32,
    /// The id of its [`habitat::Habitat`] by default.
    pub habitat: &'static str,
    pub zones: &'static [ZoneRole],
    /// `dmin` and `dmax` of the zones.
    pub dynamic: (i64, i64),
    /// The `<territory>` elements of `cfgenvironment.xml` that use the file.
    pub env: &'static str,
}

/// The animals of the game, with the numbers of Chernarus.
pub const KINDS: [Kind; 11] = [
    Kind {
        label: "Red deer",
        file: "red_deer_territories",
        color: "856817408",
        one_territory: false,
        predator: false,
        per_km2: 0.193,
        spacing: 1000.0,
        range: 750.0,
        habitat: "forest_edge",
        zones: &[role("Graze", (3, 5), (50.0, 165.0)), role("Rest", (2, 3), (50.0, 140.0)), role("Water", (1, 2), (50.0, 120.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Deer" behavior="DZDeerGroupBeh"><file usable="red_deer_territories" /></territory>"#,
    },
    Kind {
        label: "Roe deer",
        file: "roe_deer_territories",
        color: "1090576876",
        one_territory: false,
        predator: false,
        per_km2: 0.221,
        spacing: 900.0,
        range: 600.0,
        habitat: "woods_fields",
        zones: &[role("Graze", (3, 5), (55.0, 195.0)), role("Rest", (2, 3), (50.0, 150.0)), role("Water", (1, 2), (60.0, 120.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="RoeDeer" behavior="DZDeerGroupBeh"><file usable="roe_deer_territories" /></territory>"#,
    },
    Kind {
        label: "Wild boar",
        file: "wild_boar_territories",
        color: "1040187392",
        one_territory: false,
        predator: false,
        per_km2: 0.166,
        spacing: 1200.0,
        range: 800.0,
        habitat: "forest_water",
        zones: &[role("Graze", (3, 4), (50.0, 200.0)), role("Rest", (2, 3), (50.0, 150.0)), role("Water", (1, 1), (60.0, 120.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="WildBoar" behavior="DZDeerGroupBeh"><file usable="wild_boar_territories" /></territory>"#,
    },
    Kind {
        label: "Wolves",
        file: "wolf_territories",
        color: "4291611852",
        one_territory: false,
        predator: true,
        per_km2: 0.133,
        spacing: 1200.0,
        range: 1300.0,
        habitat: "remote_forest",
        zones: &[role("HuntingGround", (5, 9), (160.0, 300.0)), role("Rest", (2, 4), (160.0, 250.0)), role("Water", (1, 3), (45.0, 90.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Wolf" behavior="DZWolfGroupBeh"><file usable="wolf_territories" /></territory>"#,
    },
    Kind {
        label: "Bears",
        file: "bear_territories",
        color: "4294923520",
        one_territory: false,
        predator: true,
        per_km2: 0.072,
        spacing: 2000.0,
        range: 1000.0,
        habitat: "mountain_forest",
        zones: &[role("Graze", (4, 8), (100.0, 300.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Bear" behavior="BlissBearGroupBeh"><file usable="bear_territories" /></territory>"#,
    },
    Kind {
        label: "Cattle",
        file: "cattle_territories",
        color: "864420070",
        one_territory: false,
        predator: false,
        per_km2: 0.215,
        spacing: 1000.0,
        range: 450.0,
        habitat: "pasture",
        zones: &[role("Graze", (2, 3), (60.0, 200.0)), role("Rest", (1, 2), (50.0, 120.0)), role("Water", (1, 1), (60.0, 120.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Cow" behavior="DZdomesticGroupBeh"><file usable="cattle_territories" /></territory>"#,
    },
    Kind {
        label: "Sheep and goats",
        file: "sheep_goat_territories",
        color: "872412928",
        one_territory: false,
        predator: false,
        per_km2: 0.171,
        spacing: 900.0,
        range: 300.0,
        habitat: "hill_pasture",
        zones: &[role("Graze", (2, 3), (50.0, 150.0)), role("Rest", (1, 2), (60.0, 130.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Goat" behavior="DZSheepGroupBeh"><file usable="sheep_goat_territories" /></territory><territory type="Herd" name="Sheep" behavior="DZSheepGroupBeh"><file usable="sheep_goat_territories" /></territory>"#,
    },
    Kind {
        label: "Pigs",
        file: "pig_territories",
        color: "872381884",
        one_territory: false,
        predator: false,
        per_km2: 0.166,
        spacing: 1100.0,
        range: 270.0,
        habitat: "farmyard",
        zones: &[role("Graze", (2, 3), (50.0, 100.0)), role("Rest", (2, 2), (50.0, 90.0)), role("Water", (1, 1), (50.0, 80.0))],
        dynamic: (0, 0),
        env: r#"<territory type="Herd" name="Pig" behavior="DZSheepGroupBeh"><file usable="pig_territories" /></territory>"#,
    },
    Kind {
        label: "Hens",
        file: "hen_territories",
        color: "3556750600",
        one_territory: false,
        predator: false,
        per_km2: 0.7,
        spacing: 600.0,
        range: 150.0,
        habitat: "village",
        zones: &[role("Zone_hen", (1, 4), (75.0, 150.0))],
        dynamic: (0, 2),
        env: r#"<territory type="Ambient" name="AmbientHen" behavior="DZAmbientLifeGroupBeh">
			<file usable="hen_territories" />
			<agent type="Male" chance="1">
				<spawn configName="Animal_GallusGallusDomesticus" chance="1" />
			</agent>
			<agent type="Female" chance="3">
				<spawn configName="Animal_GallusGallusDomesticusF_Brown" chance="1" />
				<spawn configName="Animal_GallusGallusDomesticusF_Spotted" chance="10" />
				<spawn configName="Animal_GallusGallusDomesticusF_White" chance="20" />
			</agent>
			<item name="globalCountMax" val="50" />
			<item name="zoneCountMin" val="1" />
			<item name="zoneCountMax" val="1" />
			<item name="playerSpawnRadiusNear" val="25" />
			<item name="playerSpawnRadiusFar" val="75" />
		</territory>"#,
    },
    Kind {
        label: "Hares",
        file: "hare_territories",
        color: "4289352960",
        one_territory: true,
        predator: false,
        per_km2: 4.87,
        spacing: 150.0,
        range: 0.0,
        habitat: "fields",
        zones: &[role("Zone_Hare", (1, 1), (50.0, 50.0))],
        dynamic: (0, 2),
        env: r#"<territory type="Ambient" name="AmbientHare" behavior="DZAmbientLifeGroupBeh">
			<file usable="hare_territories" />
			<agent type="Male" chance="1">
				<spawn configName="Animal_LepusEuropaeus" chance="1" />
			</agent>
			<agent type="Female" chance="1">
				<spawn configName="Animal_LepusEuropaeus" chance="1" />
			</agent>
			<item name="zoneTouchDisableEditPeriodSec" val="300" />
		</territory>"#,
    },
    Kind {
        label: "Foxes",
        file: "fox_territories",
        color: "4294945280",
        one_territory: true,
        predator: false,
        per_km2: 2.12,
        spacing: 250.0,
        range: 0.0,
        habitat: "edges",
        zones: &[role("Zone_fox", (1, 1), (50.0, 50.0))],
        dynamic: (0, 2),
        env: r#"<territory type="Ambient" name="AmbientFox" behavior="DZAmbientLifeGroupBeh">
			<file usable="fox_territories" />
			<agent type="Male" chance="1">
				<spawn configName="Animal_VulpesVulpes" chance="1" />
			</agent>
			<agent type="Female" chance="1">
				<spawn configName="Animal_VulpesVulpes" chance="1" />
			</agent>
			<item name="zoneTouchDisableEditPeriodSec" val="450" />
		</territory>"#,
    },
];

/// What to make and how much of it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub player_spawns: bool,
    /// Most groups of fresh spawns.
    pub spawn_groups: usize,
    /// Positions of each group, in `fresh` and again in `hop` and `travel`.
    pub spawns_per_group: usize,
    /// Least metres between two groups.
    pub group_spacing: f32,
    /// Files of [`KINDS`] to fill.
    pub animals: Vec<String>,
    /// Territories against the numbers of Chernarus: 1 is as many for the land.
    pub density: f32,
    /// Wolves and bears against the other animals: 1 is as on Chernarus.
    pub predators: f32,
    /// Events of [`EVENTS`] to place.
    pub events: Vec<String>,
    /// Heli crashes, convoys and police situations against the numbers of Chernarus.
    pub event_density: f32,
    /// Spawns of vehicles and boats against the numbers of Chernarus.
    pub vehicle_density: f32,
    /// Clears the groups and territories that are there before adding the new ones.
    pub replace: bool,
    pub seed: u64,
    /// Kinds of [`infected::INFECTED`] to lay over the buildings.
    pub infected: Vec<String>,
    /// Infected in each zone against the numbers of Chernarus.
    pub infected_density: f32,
    /// Tiers painted into the value flags of `areaflags.map`.
    pub tiers: tiers::TierSettings,
    /// Events of the mission that are not in [`EVENTS`]; ticked ones are in `events`.
    pub own_events: Vec<OwnEvent>,
    /// Animals of the mission that are not in [`KINDS`]; ticked ones are in `animals`.
    pub own_animals: Vec<OwnAnimal>,
    /// The habitat chosen for an animal, by its territory file; the others have their own.
    pub habitats: std::collections::BTreeMap<String, String>,
    /// What [`Settings::sync`] last found in the mission.
    #[serde(skip)]
    pub found: Option<Vec<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            player_spawns: true,
            spawn_groups: 12,
            spawns_per_group: 4,
            group_spacing: 1500.0,
            animals: KINDS.iter().map(|k| k.file.to_string()).collect(),
            density: 1.0,
            predators: 1.0,
            events: EVENTS.iter().map(|e| e.event.to_string()).collect(),
            event_density: 1.0,
            vehicle_density: 1.0,
            replace: true,
            seed: 1,
            infected: infected::INFECTED.iter().map(|k| k.event.to_string()).collect(),
            infected_density: 1.0,
            tiers: Default::default(),
            own_events: Vec::new(),
            own_animals: Vec::new(),
            habitats: Default::default(),
            found: None,
        }
    }
}

impl Settings {
    /// Where the animal of a territory file lives: the habitat chosen for it, else its own (an
    /// animal of a mod: a guess from its name, else that of the animal it is laid out like).
    pub fn habitat(&self, file: &str) -> &'static habitat::Habitat {
        if let Some(h) = self.habitats.get(file).and_then(|id| habitat::get(id)) {
            return h;
        }
        habitat::get(self.default_habitat(file)).unwrap_or(&habitat::HABITATS[0])
    }

    /// The habitat an animal has when none is chosen.
    pub fn default_habitat(&self, file: &str) -> &'static str {
        if let Some(k) = KINDS.iter().find(|k| k.file == file) {
            return k.habitat;
        }
        let own = self.own_animals.iter().find(|a| a.file == file);
        own.and_then(|a| habitat::guess(&a.label).or_else(|| habitat::guess(&a.file)))
            .or_else(|| own.and_then(|a| a.like.as_deref()).and_then(|l| KINDS.iter().find(|k| k.file == l)).map(|k| k.habitat))
            .unwrap_or(HABITAT_FALLBACK)
    }

    /// Brings in the events and animals of the mission that are not the game's own, with a
    /// guess at where they go, and ticks the animals the mission has. Choices made for them
    /// stay as long as the mission keeps the same events and animals.
    pub fn sync(&mut self, m: &Mission) {
        self.tiers.sync(m);
        let events = events::own_events(m);
        let (animals, used) = own_animals(m);
        let found: Vec<String> = events.iter().map(|e| format!("e:{}", e.event)).chain(animals.iter().map(|a| format!("a:{}", a.file))).chain(used.iter().map(|f| format!("u:{f}"))).collect();
        if self.found.as_ref() == Some(&found) {
            return;
        }
        self.found = Some(found);
        let old_events = std::mem::take(&mut self.own_events);
        for e in events {
            match old_events.iter().find(|o| o.event == e.event) {
                Some(o) => self.own_events.push(o.clone()),
                None => {
                    if e.place.is_some() && !self.events.contains(&e.event) {
                        self.events.push(e.event.clone());
                    }
                    self.own_events.push(e);
                }
            }
        }
        // A mission with animals of its own keeps to them: the game's animals it does not
        // have (red deer on Sakhal) are left for the user to tick.
        if !used.is_empty() {
            self.animals.retain(|a| !KINDS.iter().any(|k| k.file == a) || used.contains(&a.as_str()));
            for f in &used {
                if !self.animals.iter().any(|a| a == f) {
                    self.animals.push(f.to_string());
                }
            }
        }
        let old_animals = std::mem::take(&mut self.own_animals);
        for a in animals {
            match old_animals.iter().find(|o| o.file == a.file) {
                Some(o) => self.own_animals.push(o.clone()),
                None => {
                    if a.like.is_some() && !self.animals.contains(&a.file) {
                        self.animals.push(a.file.clone());
                    }
                    self.own_animals.push(a);
                }
            }
        }
    }
}

/// An animal of the mission that is not one of [`KINDS`]: from another map or a mod.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnAnimal {
    /// The territory file, without `env/` and `.xml`.
    pub file: String,
    /// The names of its territories in `cfgenvironment.xml`.
    pub label: String,
    /// The file of the animal of [`KINDS`] it is laid out like; none places none.
    pub like: Option<String>,
    /// The name of its zones, for animals laid out like hens, hares or foxes.
    pub zone: String,
    /// `color` of its territories, from its file.
    pub color: Option<String>,
}

/// The animals of `cfgenvironment.xml` that are not in [`KINDS`], and the files of [`KINDS`]
/// it uses.
pub fn own_animals(m: &Mission) -> (Vec<OwnAnimal>, Vec<&'static str>) {
    let mut out: Vec<OwnAnimal> = Vec::new();
    let mut used: Vec<&'static str> = Vec::new();
    let Some(t) = m.key("cfgenvironment.xml").and_then(|f| m.xml(&f)).and_then(|d| d.root.child("territories")) else { return (out, used) };
    for e in t.children_named("territory") {
        let (kind, name, behavior) = (e.attr_or("type", ""), e.attr_or("name", ""), e.attr_or("behavior", ""));
        let lower = name.to_ascii_lowercase();
        if !(kind.eq_ignore_ascii_case("herd") || kind.eq_ignore_ascii_case("ambient")) || lower.contains("zombie") || lower.contains("infected") {
            continue;
        }
        for f in e.children_named("file").filter_map(|f| f.attr("usable")) {
            if let Some(k) = KINDS.iter().find(|k| k.file.eq_ignore_ascii_case(f)) {
                if !used.contains(&k.file) {
                    used.push(k.file);
                }
                continue;
            }
            let shown = name.strip_prefix("Ambient").filter(|n| !n.is_empty()).unwrap_or(name);
            if let Some(a) = out.iter_mut().find(|a| a.file.eq_ignore_ascii_case(f)) {
                if !a.label.split(", ").any(|l| l == shown) {
                    a.label = format!("{}, {shown}", a.label);
                }
                continue;
            }
            let like = like_of(kind.eq_ignore_ascii_case("ambient"), &lower, &behavior.to_ascii_lowercase());
            let file = m.key(&format!("env/{f}.xml")).and_then(|p| m.xml(&p));
            let first = file.and_then(|d| d.root.children_named("territory").next());
            let zone = first.and_then(|t| t.children_named("zone").find_map(|z| z.attr("name"))).map(str::to_string).unwrap_or_else(|| format!("Zone_{shown}"));
            let color = first.and_then(|t| t.attr("color")).map(str::to_string);
            out.push(OwnAnimal { file: f.to_string(), label: shown.to_string(), like: like.map(str::to_string), zone, color });
        }
    }
    (out, used)
}

/// The animal of [`KINDS`] whose zones an animal of a mod needs, from its behaviour.
fn like_of(ambient: bool, name: &str, behavior: &str) -> Option<&'static str> {
    if ambient {
        return Some(if name.contains("hen") || name.contains("chicken") {
            "hen_territories"
        } else if name.contains("fox") {
            "fox_territories"
        } else {
            "hare_territories"
        });
    }
    let has = |w: &str| behavior.contains(w);
    Some(if has("wolf") || has("dog") {
        "wolf_territories"
    } else if has("bear") {
        "bear_territories"
    } else if has("deer") {
        if name.contains("roe") {
            "roe_deer_territories"
        } else if name.contains("boar") {
            "wild_boar_territories"
        } else {
            "red_deer_territories"
        }
    } else if has("domestic") {
        "cattle_territories"
    } else if has("sheep") {
        if name.contains("pig") { "pig_territories" } else { "sheep_goat_territories" }
    } else {
        return None;
    })
}

/// Sets of numbers for the kind of server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// As many as on Chernarus.
    Vanilla,
    /// Less to eat and to drive, more wolves and bears, players spawn fewer and further apart.
    Hardcore,
    /// More crashes, convoys and vehicles, fewer predators, more spawns closer together.
    Pvp,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Vanilla, Preset::Hardcore, Preset::Pvp];
    pub fn name(self) -> &'static str {
        match self {
            Preset::Vanilla => "Vanilla",
            Preset::Hardcore => "Hardcore",
            Preset::Pvp => "PvP",
        }
    }
    pub fn summary(self) -> &'static str {
        match self {
            Preset::Vanilla => "As many spawns, animals, infected, crashes and vehicles for the land as Chernarus has.",
            Preset::Hardcore => "Fewer animals to hunt and vehicles to find, more wolves, bears and infected, fewer crashes and convoys, players spawn in fewer groups far apart.",
            Preset::Pvp => "More crashes, convoys and vehicles, fewer wolves, bears and infected, more spawn groups closer together.",
        }
    }
    /// The numbers of the preset; what to make (spawns, animals, events) and the seed stay.
    pub fn apply(self, s: &mut Settings) {
        let (density, predators, events, vehicles, infected, groups, per, spacing) = match self {
            Preset::Vanilla => (1.0, 1.0, 1.0, 1.0, 1.0, 12, 4, 1500.0),
            Preset::Hardcore => (0.6, 1.6, 0.6, 0.4, 1.5, 8, 3, 2500.0),
            Preset::Pvp => (1.2, 0.5, 1.6, 1.5, 0.7, 16, 4, 1000.0),
        };
        (s.density, s.predators, s.event_density, s.vehicle_density, s.infected_density) = (density, predators, events, vehicles, infected);
        (s.spawn_groups, s.spawns_per_group, s.group_spacing) = (groups, per, spacing);
    }
    /// The preset whose numbers the settings have.
    pub fn of(s: &Settings) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| {
            let mut t = s.clone();
            p.apply(&mut t);
            t == *s
        })
    }
}

/// A named group of player spawns.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnGroup {
    pub name: String,
    pub fresh: Vec<[f32; 2]>,
    /// Positions for players that change servers or travel, near the fresh ones.
    pub hop: Vec<[f32; 2]>,
}

/// A zone of a territory.
#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub name: &'static str,
    pub at: [f32; 2],
    pub r: f32,
}

/// What was worked out, before it goes into the mission.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub spawns: Vec<SpawnGroup>,
    /// Spawns stand along the coast; else along the edge of the map.
    pub on_coast: bool,
    /// The territories of each animal.
    pub territories: Vec<TerritoryPlan>,
    /// The spawns of each event.
    pub events: Vec<EventPlan>,
    pub infected: Vec<infected::InfectedZone>,
    pub tiers: Option<tiers::TierMap>,
}

/// The territories worked out for the animals of one file.
#[derive(Clone, Debug)]
pub struct TerritoryPlan {
    /// The animal of [`KINDS`] they are laid out like.
    pub kind: usize,
    /// The territory file, without `env/` and `.xml`.
    pub file: String,
    /// An animal of the mission, not one of [`KINDS`].
    pub own: bool,
    /// The name of the zones, for an animal of the mission laid out like hens, hares or foxes.
    pub zone: Option<String>,
    pub color: String,
    pub list: Vec<Vec<Zone>>,
}

impl Plan {
    pub fn spawn_count(&self) -> usize {
        self.spawns.iter().map(|g| g.fresh.len()).sum()
    }
    pub fn event_count(&self) -> usize {
        self.events.iter().map(|e| e.spawns.len()).sum()
    }
    pub fn zone_count(&self) -> usize {
        self.territories.iter().flat_map(|t| t.list.iter()).map(|t| t.len()).sum()
    }
}

/// Works out the spawns and territories for a map.
pub fn plan(w: &World, layout: &Layout, s: &Settings) -> Plan {
    let mut out = Plan::default();
    if s.player_spawns {
        let mut rng = StdRng::seed_from_u64(s.seed);
        (out.spawns, out.on_coast) = player_spawns(layout, &w.keypoints, s, &mut rng);
    }
    // (seed, kind, file, own animal)
    let mut wanted: Vec<(u64, usize, String, Option<&OwnAnimal>)> = Vec::new();
    for (i, k) in KINDS.iter().enumerate() {
        if s.animals.iter().any(|a| a == k.file) {
            wanted.push((i as u64, i, k.file.to_string(), None));
        }
    }
    for (j, a) in s.own_animals.iter().enumerate() {
        let Some(i) = a.like.as_deref().and_then(|l| KINDS.iter().position(|k| k.file == l)) else { continue };
        if s.animals.iter().any(|f| *f == a.file) {
            wanted.push((100 + j as u64, i, a.file.clone(), Some(a)));
        }
    }
    out.territories = wanted
        .into_par_iter()
        .map(|(seed, i, file, own)| {
            let k = &KINDS[i];
            let mut rng = StdRng::seed_from_u64(s.seed.wrapping_mul(1_000_003).wrapping_add(seed));
            let density = s.density * if k.predator { s.predators } else { 1.0 };
            // Hens, hares and foxes have one kind of zone, named after the animal.
            let zone = own.filter(|_| k.zones.len() == 1 && k.dynamic != (0, 0)).map(|a| a.zone.clone());
            let color = own.and_then(|a| a.color.clone()).unwrap_or_else(|| k.color.to_string());
            let list = territories(layout, k, s.habitat(&file), density, &mut rng);
            TerritoryPlan { kind: i, file, own: own.is_some(), zone, color, list }
        })
        .collect();
    out.events = events::plan(w, layout, s);
    out.infected = infected::plan(layout, s);
    // Tiers count from the spawns just made, else from those of the mission.
    let fresh: Vec<[f32; 2]> = out.spawns.iter().flat_map(|g| g.fresh.iter().copied()).collect();
    out.tiers = tiers::plan(layout, &w.meta, &s.tiers, if fresh.is_empty() { &s.tiers.spawns } else { &fresh });
    out
}

/// Events and infected kinds the settings ask for that `db/events.xml` does not have.
pub fn missing(m: &Mission, s: &Settings) -> Vec<&'static str> {
    let mut out = events::missing(m, s);
    out.extend(infected::missing(m, s));
    out
}

/// Points kept at least `spacing` apart, on a grid so that each test looks only at its
/// neighbours.
pub(crate) struct Spacer {
    spacing: f32,
    size: f32,
    cols: i64,
    grid: std::collections::HashMap<i64, Vec<[f32; 2]>>,
}

impl Spacer {
    pub(crate) fn new(spacing: f32, map: f32) -> Self {
        let size = spacing.max(1.0);
        Spacer { spacing, size, cols: (map / size).ceil() as i64 + 1, grid: Default::default() }
    }
    fn key(&self, i: i64, j: i64) -> i64 {
        j * self.cols + i
    }
    pub(crate) fn free(&self, p: [f32; 2]) -> bool {
        let (i, j) = ((p[0] / self.size) as i64, (p[1] / self.size) as i64);
        for dj in -1..=1 {
            for di in -1..=1 {
                if let Some(v) = self.grid.get(&self.key(i + di, j + dj)) {
                    if v.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < self.spacing) {
                        return false;
                    }
                }
            }
        }
        true
    }
    pub(crate) fn add(&mut self, p: [f32; 2]) {
        let k = self.key((p[0] / self.size) as i64, (p[1] / self.size) as i64);
        self.grid.entry(k).or_default().push(p);
    }
}

/// Picks points from `cells` (shuffled) at least `spacing` apart, also from `taken`, up to `n`.
fn spread(l: &Layout, cells: &[usize], spacing: f32, n: usize, taken: &[[f32; 2]], rng: &mut StdRng) -> Vec<[f32; 2]> {
    let mut out: Vec<[f32; 2]> = Vec::new();
    let mut sp = Spacer::new(spacing, l.cols as f32 * l.cell);
    for p in taken {
        sp.add(*p);
    }
    for &c in cells {
        if out.len() >= n {
            break;
        }
        let q = l.centre(c);
        // Somewhere in the cell, so that points do not line up on the grid.
        let p = [q[0] + rng.gen_range(-0.4..0.4) * l.cell, q[1] + rng.gen_range(-0.4..0.4) * l.cell];
        if sp.free(p) {
            sp.add(p);
            out.push(p);
        }
    }
    out
}

/// As [`spread`], but only points where a zone of `rmin` to `rmax` metres stays out of the
/// water (it may reach into ponds and rivers, not the sea, with `drink`), each with the radius
/// it may have.
fn spread_dry(l: &Layout, cells: &[usize], spacing: f32, n: usize, taken: &[[f32; 2]], (rmin, rmax): (f32, f32), drink: bool, rng: &mut StdRng) -> Vec<([f32; 2], f32)> {
    let mut out = Vec::new();
    let mut sp = Spacer::new(spacing, l.cols as f32 * l.cell);
    for p in taken {
        sp.add(*p);
    }
    for &c in cells {
        if out.len() >= n {
            break;
        }
        let q = l.centre(c);
        let p = [q[0] + rng.gen_range(-0.4..0.4) * l.cell, q[1] + rng.gen_range(-0.4..0.4) * l.cell];
        if !sp.free(p) {
            continue;
        }
        // A drinking place is on the shore, but its middle stays on dry land.
        if drink && l.dry_reach(p, 1.0, false) < 1.0 {
            continue;
        }
        let reach = l.dry_reach(p, rmax, drink);
        if reach < rmin {
            continue;
        }
        let r = if rmax > rmin { rng.gen_range(rmin..=rmax) } else { rmin };
        sp.add(p);
        out.push((p, r.min(reach)));
    }
    out
}

/// Cells of the first kind of place, then of the next and so on, each kind shuffled, so that
/// what an animal likes best is taken first and the rest fills in.
fn by_liking(l: &Layout, spots: &[Spot], keep: impl Fn(usize) -> bool, cells: impl Iterator<Item = usize> + Clone, rng: &mut StdRng) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for s in spots {
        let mut tier: Vec<usize> = cells.clone().filter(|&c| !seen.contains(&c) && keep(c) && l.is(c, *s)).collect();
        tier.shuffle(rng);
        seen.extend(tier.iter().copied());
        out.extend(tier);
    }
    out
}

fn territories(l: &Layout, k: &Kind, h: &habitat::Habitat, density: f32, rng: &mut StdRng) -> Vec<Vec<Zone>> {
    let mut n = k.per_km2 * l.land_km2 * density.max(0.0);
    // Forest animals: as many for the forest of the map as Chernarus has for its forest.
    if h.forest {
        n *= (l.forest_share() / CHERNARUS_FOREST).min(1.0);
    }
    let n = n.round() as usize;
    if n == 0 {
        return Vec::new();
    }
    let homes = by_liking(l, h.home, |c| (h.town.0..=h.town.1).contains(&l.town_dist[c]), 0..l.cols * l.rows, rng);
    let centres = spread(l, &homes, k.spacing, n, &[], rng);
    if k.one_territory {
        let r = k.zones[0];
        let dry = centres.into_iter().filter(|p| l.dry_reach(*p, r.radius.0, false) >= r.radius.0);
        return vec![dry.map(|p| Zone { name: r.name, at: p, r: r.radius.0 }).collect()];
    }
    let mut out = Vec::new();
    for c in centres {
        let mut zones: Vec<Zone> = Vec::new();
        let around = l.near(c, k.range);
        for r in k.zones {
            let want = rng.gen_range(r.count.0..=r.count.1) as usize;
            let spots = r.spots(h);
            let cells = by_liking(l, spots, |_| true, around.iter().copied(), rng);
            let taken: Vec<[f32; 2]> = zones.iter().map(|z| z.at).collect();
            let spacing = (r.radius.0 + r.radius.1) * 0.6;
            for (p, radius) in spread_dry(l, &cells, spacing, want, &taken, r.radius, r.name == "Water", rng) {
                // Radii in steps of 2.5 m, as the game's files have them.
                zones.push(Zone { name: r.name, at: p, r: (radius / 2.5).floor() * 2.5 });
            }
        }
        // A herd needs somewhere to feed and somewhere to rest.
        let needed = k.zones.iter().filter(|r| r.name != "Water");
        if needed.clone().all(|r| zones.iter().any(|z| z.name == r.name)) && !zones.is_empty() {
            out.push(zones);
        }
    }
    out
}

fn player_spawns(l: &Layout, keypoints: &[KeyPoint], s: &Settings, rng: &mut StdRng) -> (Vec<SpawnGroup>, bool) {
    let n = l.cols * l.rows;
    let size = l.cols as f32 * l.cell;
    let ground = |c: usize| l.land[c] == 2 && !l.wet[c] && l.water_dist[c] >= 30.0 && l.slope[c] <= SPAWN_SLOPE && l.houses[c] < 2 && l.trees[c] < FOREST * 0.5;
    let mut cells: Vec<usize> = (0..n).filter(|&c| ground(c) && l.sea_dist[c] >= 40.0 && l.sea_dist[c] <= 400.0).collect();
    let mut on_coast = true;
    if cells.len() < 20 {
        // No coast to speak of: along the edge of the map instead.
        on_coast = false;
        cells = (0..n)
            .filter(|&c| {
                let p = l.centre(c);
                let edge = p[0].min(p[1]).min(size - p[0]).min(size - p[1]);
                ground(c) && (150.0..=1500.0).contains(&edge)
            })
            .collect();
    }
    // Near towns first, as the game's spawns are.
    let mut scored: Vec<(f32, usize)> = cells.iter().map(|&c| (l.town_dist[c].min(3000.0) + rng.gen_range(0.0..600.0), c)).collect();
    scored.sort_by(|a, b| a.0.total_cmp(&b.0));
    let order: Vec<usize> = scored.into_iter().map(|(_, c)| c).collect();
    let centres = spread(l, &order, s.group_spacing, s.spawn_groups, &[], rng);
    let mut groups = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let per = s.spawns_per_group.max(1);
    for c in centres {
        // 450 m round the middle, as wide as the game's groups, wider where there is little room.
        let mut near: Vec<usize> = Vec::new();
        for wide in [450.0, 700.0, 1000.0] {
            near = cells.iter().copied().filter(|&k| {
                let q = l.centre(k);
                (q[0] - c[0]).hypot(q[1] - c[1]) <= wide
            }).collect();
            if near.len() >= per * 6 {
                break;
            }
        }
        near.shuffle(rng);
        let mut fresh = vec![c];
        fresh.extend(spread(l, &near, 120.0, per - 1, &fresh, rng));
        let hop = spread(l, &near, 120.0, per, &fresh, rng);
        let name = group_name(c, keypoints, &names, groups.len() + 1);
        names.push(name.clone());
        groups.push(SpawnGroup { name, fresh, hop });
    }
    (groups, on_coast)
}

/// The name of a group: the town nearest to it, with its side of the town when another group
/// has the name (`WestCherno` as the game names them).
/// The town, village or named place nearest to a point, within 2.5 km.
pub(crate) fn nearest_place<'a>(p: [f32; 2], keypoints: &'a [KeyPoint]) -> Option<&'a KeyPoint> {
    keypoints
        .iter()
        .filter(|k| is_town(k) || crate::keypoints::tb_kind(&k.kind) == "NameLocal")
        .map(|k| ((k.x - p[0]).hypot(k.z - p[1]), k))
        .filter(|(d, k)| *d <= 2500.0 && !crate::keypoints::ascii_name(k).is_empty())
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, k)| k)
}

fn group_name(p: [f32; 2], keypoints: &[KeyPoint], taken: &[String], number: usize) -> String {
    let Some(k) = nearest_place(p, keypoints) else { return unique(format!("Spawn{number}"), taken) };
    let base = crate::keypoints::ascii_name(k);
    if !taken.contains(&base) {
        return base;
    }
    let (dx, dz) = (p[0] - k.x, p[1] - k.z);
    let side = if dx.abs() > dz.abs() { if dx > 0.0 { "East" } else { "West" } } else if dz > 0.0 { "North" } else { "South" };
    unique(format!("{side}{base}"), taken)
}

pub(crate) fn unique(name: String, taken: &[String]) -> String {
    if !taken.contains(&name) {
        return name;
    }
    (2..).map(|i| format!("{name}{i}")).find(|n| !taken.contains(n)).unwrap()
}

fn coord(v: f32) -> String {
    super::gen::coord(v)
}

/// Writes a plan into the mission: player spawns into `cfgplayerspawnpoints.xml`, territories
/// into their files, which `cfgenvironment.xml` gets to know. With `replace` the groups of the
/// sections and the territories of the files written are cleared first.
pub fn apply(m: &mut Mission, plan: &Plan, replace: bool) -> Vec<MissionEdit> {
    let mut edits = Vec::new();
    events::apply(m, &plan.events, replace, &mut edits);
    infected::apply(m, &plan.infected, replace, &mut edits);
    if let Some(t) = &plan.tiers {
        tiers::apply(m, t, &mut edits);
    }
    if !plan.spawns.is_empty() {
        let file = m.key("cfgplayerspawnpoints.xml").unwrap_or_else(|| "cfgplayerspawnpoints.xml".into());
        edits.push(file_edit(m, &file, |m| {
            let d = m.ensure_xml(&file, "playerspawnpoints");
            for sec in ["fresh", "hop", "travel"] {
                if d.root.child(sec).is_none() {
                    d.root.push(super::templates::spawn_section(sec, None));
                }
                let b = d.root.child_mut(sec).unwrap().ensure_child("generator_posbubbles");
                if replace {
                    b.children.clear();
                }
                for g in &plan.spawns {
                    let list = if sec == "fresh" { &g.fresh } else { &g.hop };
                    if list.is_empty() {
                        continue;
                    }
                    let name = unique(g.name.clone(), &b.children_named("group").filter_map(|e| e.attr("name").map(str::to_string)).collect::<Vec<_>>());
                    let mut e = Element::new("group").with_attr("name", name);
                    for p in list {
                        e.push(Element::new("pos").with_attr("x", coord(p[0])).with_attr("z", coord(p[1])));
                    }
                    b.push(e);
                }
            }
        }));
    }
    let made: Vec<&TerritoryPlan> = plan.territories.iter().collect();
    if made.is_empty() {
        return edits;
    }
    let env = m.key("cfgenvironment.xml").unwrap_or_else(|| "cfgenvironment.xml".into());
    edits.push(file_edit(m, &env.clone(), |m| {
        let d = m.ensure_xml(&env, "env");
        let t = d.root.ensure_child("territories");
        for p in &made {
            // The territories of an animal of the mission are there already.
            register(t, &p.file, (!p.own).then_some(KINDS[p.kind].env));
        }
    }));
    for p in made {
        let (k, list) = (&KINDS[p.kind], &p.list);
        let rel = m.key(&format!("env/{}.xml", p.file)).unwrap_or_else(|| format!("env/{}.xml", p.file));
        let fresh = m.file(&rel).is_none();
        edits.push(file_edit(m, &rel.clone(), |m| {
            let d = m.ensure_xml(&rel, "territory-type");
            if replace || fresh {
                d.root.retain_elements(|e| e.name != "territory");
            }
            for zones in list {
                let mut t = Element::new("territory").with_attr("color", p.color.clone());
                for z in zones {
                    t.push(
                        Element::new("zone")
                            .with_attr("name", p.zone.as_deref().unwrap_or(z.name))
                            .with_attr("smin", "0")
                            .with_attr("smax", "0")
                            .with_attr("dmin", k.dynamic.0.to_string())
                            .with_attr("dmax", k.dynamic.1.to_string())
                            .with_attr("x", coord(z.at[0]))
                            .with_attr("z", coord(z.at[1]))
                            .with_attr("r", fmt_num(z.r as f64)),
                    );
                }
                d.root.push(t);
            }
        }));
    }
    edits
}

/// Lists a territory file under `<territories>` and adds the territories of the game that use
/// it (`env`), unless one there uses it already.
fn register(t: &mut Element, file: &str, env: Option<&str>) {
    let rel = format!("env/{file}.xml");
    if !t.children_named("file").any(|f| f.attr("path").is_some_and(|p| p.eq_ignore_ascii_case(&rel))) {
        let at = t.children.iter().rposition(|n| matches!(n, Node::Element(e) if e.name == "file")).map(|i| i + 1).unwrap_or(0);
        t.children.insert(at, Node::Element(Element::new("file").with_attr("path", rel)));
    }
    let used = t.children_named("territory").any(|e| e.children_named("file").any(|f| f.attr("usable").is_some_and(|u| u.eq_ignore_ascii_case(file))));
    let Some(env) = env.filter(|_| !used) else { return };
    let Ok(doc) = super::xml::parse_str(&format!("<territories>{env}</territories>")) else { return };
    for e in doc.root.elements() {
        t.push(e.normalized());
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::world::WorldMeta;

    #[test]
    fn presets_set_the_numbers_and_are_found_again() {
        let mut s = Settings::default();
        assert_eq!(Preset::of(&s), Some(Preset::Vanilla));
        for p in Preset::ALL {
            p.apply(&mut s);
            assert_eq!(Preset::of(&s), Some(p));
        }
        s.density = 2.5;
        assert_eq!(Preset::of(&s), None, "changed numbers belong to no preset");
        // Ticks and the seed are not part of a preset.
        Preset::Hardcore.apply(&mut s);
        s.seed = 7;
        s.animals.clear();
        assert_eq!(Preset::of(&s), Some(Preset::Hardcore));
    }

    /// A map 4 km a side: sea in the south, a coast, fields, a forest in the north-west and a
    /// village in the middle.
    pub(crate) fn layout() -> Layout {
        let cell = 50.0;
        let (cols, rows) = (80, 80);
        let n = cols * rows;
        let mut l = Layout { cols, rows, cell, ..Default::default() };
        l.trees = vec![0.0; n];
        l.houses = vec![0; n];
        l.slope = vec![3.0; n];
        l.wet = vec![false; n];
        let mut sea = vec![false; n];
        let mut forest = vec![false; n];
        let mut town = vec![false; n];
        for j in 0..rows {
            for i in 0..cols {
                let c = j * cols + i;
                // An island in the sea, which nothing should use.
                if j < 10 && !((3..6).contains(&j) && (70..75).contains(&i)) {
                    sea[c] = true;
                    l.wet[c] = true;
                }
                if j >= 45 && i < 40 {
                    l.trees[c] = 200.0;
                    forest[c] = true;
                }
                if (38..42).contains(&i) && (20..24).contains(&j) {
                    l.houses[c] = 6;
                    town[c] = true;
                }
                if i == 60 && j >= 30 {
                    l.wet[c] = true;
                }
            }
        }
        let wet: Vec<bool> = l.wet.clone();
        let dist = |s: &[bool]| crate::analysis::distance_field(s, cols, rows, cell);
        l.sea_dist = dist(&sea);
        l.water_dist = dist(&wet);
        let fresh: Vec<bool> = wet.iter().zip(&sea).map(|(w, s)| *w && !*s).collect();
        l.fresh_dist = dist(&fresh);
        l.forest_dist = dist(&forest);
        l.inside = dist(&forest.iter().map(|f| !*f).collect::<Vec<_>>());
        // The land rises to the north.
        l.high = (0..n).map(|c| (c / cols) as f32 / rows as f32).collect();
        l.town_dist = dist(&town);
        l.land = land_pieces(&sea, cols, rows, 100);
        l.land_km2 = 70.0 * 80.0 * cell * cell / 1e6;
        l
    }

    #[test]
    fn spawns_follow_the_coast_and_animals_their_land() {
        let l = layout();
        let s = Settings { density: 3.0, ..Default::default() };
        let mut rng = StdRng::seed_from_u64(1);
        let keys = vec![KeyPoint { name: "Village".into(), kind: "NameVillage".into(), text: "Bor".into(), x: 2000.0, z: 1100.0, ..Default::default() }];
        let (groups, coast) = player_spawns(&l, &keys, &s, &mut rng);
        assert!(coast);
        assert!(!groups.is_empty());
        assert_eq!(groups[0].name, "Bor");
        for g in &groups {
            assert_eq!(g.fresh.len(), 4, "{g:?}");
            for p in g.fresh.iter().chain(&g.hop) {
                // Between 40 and 400 m from the sea, which ends at z = 500.
                assert!(p[1] > 500.0 && p[1] < 950.0, "{p:?}");
            }
        }
        let names: std::collections::HashSet<&String> = groups.iter().map(|g| &g.name).collect();
        assert_eq!(names.len(), groups.len());

        for k in &KINDS {
            for z in territories(&l, k, habitat::get(k.habitat).unwrap(), 3.0, &mut rng).iter().flatten() {
                assert!(z.at[1] > 500.0, "{} on the island or in the sea: {z:?}", k.label);
                // No zone reaches into the sea; only drinking places touch the river.
                let drink = z.name == "Water";
                assert!(l.dry_reach(z.at, z.r, drink) >= z.r - 0.01, "{} {} reaches into the water: {z:?}", k.label, z.name);
                if drink {
                    // The river runs along x = 3000; the sea is 500 m or more away from it.
                    assert!((z.at[0] - 3025.0).abs() < 150.0, "{} drink at the river, not the sea: {z:?}", k.label);
                }
            }
        }
        let deer = KINDS.iter().find(|k| k.file == "red_deer_territories").unwrap();
        let herds = territories(&l, deer, habitat::get(deer.habitat).unwrap(), 3.0, &mut rng);
        assert!(!herds.is_empty());
        for h in &herds {
            for z in h.iter().filter(|z| z.name == "Rest") {
                let c = (z.at[1] / l.cell) as usize * l.cols + (z.at[0] / l.cell) as usize;
                assert!(l.trees[c] >= FOREST, "deer rest in the forest: {z:?}");
            }
            assert!(h.iter().any(|z| z.name == "Graze"));
        }
        let hens = KINDS.iter().find(|k| k.file == "hen_territories").unwrap();
        for h in territories(&l, hens, habitat::get(hens.habitat).unwrap(), 3.0, &mut rng) {
            for z in h {
                assert!((1800.0..2200.0).contains(&z.at[0]) && (900.0..1300.0).contains(&z.at[1]), "hens in the village: {z:?}");
            }
        }
    }

    #[test]
    fn the_habitat_decides_where_an_animal_lives() {
        let l = layout();
        let mut rng = StdRng::seed_from_u64(3);
        let sheep = KINDS.iter().find(|k| k.file == "sheep_goat_territories").unwrap();
        // The land rises to the north; the forest is in the north-west, so the bare high
        // ground is in the north-east.
        let high = habitat::get("highland").unwrap();
        let herds = territories(&l, sheep, high, 3.0, &mut rng);
        assert!(!herds.is_empty());
        for z in herds.iter().flatten() {
            let c = l.cell_of(z.at).unwrap();
            assert!(l.high[c] >= 0.6 && l.trees[c] < FOREST, "on the high ground: {z:?}");
        }
        // Hares put in the villages.
        let hares = KINDS.iter().find(|k| k.file == "hare_territories").unwrap();
        for z in territories(&l, hares, habitat::get("village").unwrap(), 3.0, &mut rng).iter().flatten() {
            assert!((1800.0..2200.0).contains(&z.at[0]) && (900.0..1300.0).contains(&z.at[1]), "in the village: {z:?}");
        }
        // A choice is kept by the file, an animal of a mod gets a guess from its name.
        let mut s = Settings::default();
        assert_eq!(s.habitat("wolf_territories").id, "remote_forest");
        s.habitats.insert("wolf_territories".into(), "highland".into());
        assert_eq!(s.habitat("wolf_territories").id, "highland");
        s.own_animals.push(OwnAnimal { file: "mouflon_territories".into(), label: "Mouflon".into(), like: Some("sheep_goat_territories".into()), zone: "Graze".into(), color: None });
        s.own_animals.push(OwnAnimal { file: "x_territories".into(), label: "Xyz".into(), like: Some("red_deer_territories".into()), zone: "Graze".into(), color: None });
        assert_eq!(s.habitat("mouflon_territories").id, "highland");
        assert_eq!(s.habitat("x_territories").id, "forest_edge", "else like the animal it is laid out like");
        // An id a newer version wrote falls back to the animal's own.
        s.habitats.insert("x_territories".into(), "from_the_future".into());
        assert_eq!(s.habitat("x_territories").id, "forest_edge");
    }

    #[test]
    fn maps_without_sea_spawn_along_the_edge() {
        let mut l = layout();
        l.wet = vec![false; l.cols * l.rows];
        l.land = vec![2; l.cols * l.rows];
        l.sea_dist = vec![f32::MAX; l.cols * l.rows];
        let mut rng = StdRng::seed_from_u64(2);
        let (groups, coast) = player_spawns(&l, &[], &Settings::default(), &mut rng);
        assert!(!coast);
        assert!(!groups.is_empty());
        let size = l.cols as f32 * l.cell;
        for p in groups.iter().flat_map(|g| g.fresh.iter()) {
            let edge = p[0].min(p[1]).min(size - p[0]).min(size - p[1]);
            assert!(edge <= 1600.0, "{p:?}");
        }
        assert!(groups[0].name.starts_with("Spawn"));
    }

    #[test]
    fn plan_goes_into_the_mission_files() {
        let mut m = super::super::templates::new_mission(&WorldMeta::new("T", 256, 16.0));
        let l = layout();
        let s = Settings { density: 2.0, ..Default::default() };
        let mut rng = StdRng::seed_from_u64(3);
        let (spawns, _) = player_spawns(&l, &[], &s, &mut rng);
        let deer = KINDS.iter().position(|k| k.file == "red_deer_territories").unwrap();
        let sheep = KINDS.iter().position(|k| k.file == "sheep_goat_territories").unwrap();
        let plan = Plan {
            spawns,
            on_coast: true,
            territories: [deer, sheep]
                .into_iter()
                .map(|i| TerritoryPlan { kind: i, file: KINDS[i].file.into(), own: false, zone: None, color: KINDS[i].color.into(), list: territories(&l, &KINDS[i], habitat::get(KINDS[i].habitat).unwrap(), 2.0, &mut rng) })
                .collect(),
            events: Vec::new(),
            infected: Vec::new(),
            tiers: None,
        };
        assert!(plan.zone_count() > 0);
        let edits = apply(&mut m, &plan, true);
        assert_eq!(edits.len(), 4);
        let sp = m.xml("cfgplayerspawnpoints.xml").unwrap();
        for sec in ["fresh", "hop", "travel"] {
            let groups: Vec<&Element> = sp.root.child(sec).unwrap().child("generator_posbubbles").unwrap().children_named("group").collect();
            assert_eq!(groups.len(), plan.spawns.len(), "{sec}");
            // The group of the new mission is gone.
            assert!(groups.iter().all(|g| g.attr("name") != Some("Spawn")));
        }
        assert!(m.territory_files().contains(&"env/red_deer_territories.xml".to_string()));
        let env = m.xml("cfgenvironment.xml").unwrap();
        let defs: Vec<&str> = env.root.child("territories").unwrap().children_named("territory").filter_map(|t| t.attr("name")).collect();
        assert_eq!(defs, vec!["Deer", "Goat", "Sheep"]);
        let zones = m.xml("env/red_deer_territories.xml").unwrap().root.children_named("territory").flat_map(|t| t.children_named("zone")).count();
        assert_eq!(zones, plan.territories[0].list.iter().map(|t| t.len()).sum::<usize>());
        assert!(super::super::validate::check(&m, Some(4000.0)).iter().all(|i| i.level != super::super::validate::Level::Error));

        // Again: nothing doubles, the definitions are not added twice.
        apply(&mut m, &plan, true);
        let env = m.xml("cfgenvironment.xml").unwrap();
        assert_eq!(env.root.child("territories").unwrap().children_named("territory").count(), 3);
        assert_eq!(env.root.child("territories").unwrap().children_named("file").count(), 2);
        let again = m.xml("env/red_deer_territories.xml").unwrap().root.children_named("territory").flat_map(|t| t.children_named("zone")).count();
        assert_eq!(again, zones);
        // Without replacing, the new ones come on top.
        apply(&mut m, &plan, false);
        let more = m.xml("env/red_deer_territories.xml").unwrap().root.children_named("territory").flat_map(|t| t.children_named("zone")).count();
        assert_eq!(more, zones * 2);
    }

    #[test]
    fn animals_of_the_mission_are_laid_out_like_the_games_own() {
        let mut m = super::super::templates::new_mission(&WorldMeta::new("T", 256, 16.0));
        let env = r#"<env><territories>
            <file path="env/wolf_territories.xml"/>
            <file path="env/reindeer_territories.xml"/>
            <file path="env/monitor_territories.xml"/>
            <territory type="Herd" name="Wolf" behavior="DZWolfGroupBeh"><file usable="wolf_territories"/></territory>
            <territory type="Herd" name="Reindeer" behavior="DZDeerGroupBeh"><file usable="reindeer_territories"/></territory>
            <territory type="Ambient" name="AmbientLizard" behavior="DZAmbientLifeGroupBeh"><file usable="monitor_territories"/></territory>
            <territory type="Herd" name="ZombieTest" behavior="DZdomesticGroupBeh"><file usable="zombie_territories"/></territory>
        </territories></env>"#;
        m.put("cfgenvironment.xml", super::super::FileData::Xml(super::super::xml::parse_str(env).unwrap()));
        m.put("env/monitor_territories.xml", super::super::FileData::Xml(super::super::xml::parse_str(r#"<territory-type><territory color="3428794500"><zone name="Zone_Monitor" smin="0" smax="0" dmin="0" dmax="2" x="1" z="1" r="50"/></territory></territory-type>"#).unwrap()));
        let mut s = Settings { density: 3.0, ..Default::default() };
        s.sync(&m);
        let own: Vec<(&str, Option<&str>, &str)> = s.own_animals.iter().map(|a| (a.file.as_str(), a.like.as_deref(), a.zone.as_str())).collect();
        assert_eq!(own, [("reindeer_territories", Some("red_deer_territories"), "Zone_Reindeer"), ("monitor_territories", Some("hare_territories"), "Zone_Monitor")]);
        // The game's animals the mission does not have are not ticked; its own are.
        assert_eq!(s.animals, ["wolf_territories", "reindeer_territories", "monitor_territories"]);
        // A choice stays while the mission is the same.
        s.own_animals[0].like = Some("roe_deer_territories".into());
        s.sync(&m);
        assert_eq!(s.own_animals[0].like.as_deref(), Some("roe_deer_territories"));

        let plan = plan(&World::new(WorldMeta::new("T", 256, 16.0), 0.0), &layout(), &Settings { player_spawns: false, events: Vec::new(), ..s });
        let files: Vec<&str> = plan.territories.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["wolf_territories", "reindeer_territories", "monitor_territories"]);
        assert!(plan.territories.iter().all(|t| !t.list.is_empty()), "{files:?}");
        apply(&mut m, &plan, true);
        let names = |f: &str| -> Vec<String> {
            let mut v: Vec<String> = m.xml(f).unwrap().root.children_named("territory").flat_map(|t| t.children_named("zone")).filter_map(|z| z.attr("name").map(str::to_string)).collect();
            v.sort();
            v.dedup();
            v
        };
        let deer = names("env/reindeer_territories.xml");
        assert!(deer.starts_with(&["Graze".to_string(), "Rest".to_string()]) && deer.iter().all(|n| ["Graze", "Rest", "Water"].contains(&n.as_str())), "{deer:?}");
        assert_eq!(names("env/monitor_territories.xml"), ["Zone_Monitor"]);
        assert_eq!(m.xml("env/monitor_territories.xml").unwrap().root.child("territory").unwrap().attr("color"), Some("3428794500"));
        // The territories of the mission are not added again.
        let t = m.xml("cfgenvironment.xml").unwrap().root.child("territories").unwrap().clone();
        assert_eq!(t.children_named("territory").count(), 4);
        assert_eq!(t.children_named("file").count(), 3);
    }
}
