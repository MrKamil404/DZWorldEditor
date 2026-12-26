//! Lakes in the hollows of the ground: the Lakes generator finds the closed hollows of the map,
//! the places water has no way out of, and fills them with water up to a share of the height
//! where they would spill over.
//!
//! * The hollows come from [`crate::analysis::drained_to`]: the ground filled up so that water
//!   runs off everywhere. Where the filled ground is higher than the ground, water would stand:
//!   the difference is its depth, and the cells next to each other with water make one hollow.
//! * A hollow spills over where it is lowest on its rim: that is its spill point, and its level
//!   when full is the filled height there.
//! * The water stands at `fill` of the way from the bottom of the hollow to that level, so the
//!   shore keeps off the rim. A lower level can split a hollow in parts: each big enough part is
//!   a lake of its own.
//! * Hollows too small, too shallow, too large, at the sea, at the edge of the map (where the
//!   edge only looks like a rim, the land going on past it), or with roads in the water are left.
//! * The water, bed, shore, stones and reeds are those of a lake of the Pond generator (the same
//!   models, packed by Build in `generated_ponds`). The lakes are kept on the generator
//!   (`GeneratorInstance::ponds`), so Biomes keeps its trees out of them and paints their shores,
//!   and their models are made again when missing. Islands inside a lake become holes in the water
//!   mesh, so trees and rocks stay on them.
//! * The realistic terrain generator fills every hollow unless told to keep lakes, so on its
//!   land there is nothing to find without that.

use crate::pond_shore::PondShore;
use crate::ponds::PondStyle;
use crate::terrain::Heightmap;
use anyhow::Result;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// The Lakes generator.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct LakeGen {
    /// The look of the water.
    pub style: PondStyle,
    /// When true and the project has a Biomes generator, each lake takes the water look of the
    /// biome at its centre (e.g. ice lakes in cold biomes); otherwise [`Self::style`] is used.
    pub from_biomes: bool,
    /// The smallest lake, in hectares.
    pub min_ha: f32,
    /// The largest hollow filled, in hectares.
    pub max_ha: f32,
    /// The least depth of a hollow, in metres.
    pub min_depth: f32,
    /// How full the hollows are, 0 to 1: 1 is up to where they would spill over.
    pub fill: f32,
    /// Added to the height of the water, in metres.
    pub offset: f32,
    /// The most lakes made, the largest first.
    pub most: u32,
    /// Metres kept between the water and roads.
    pub road_gap: f32,
    /// The ground under the water and on its shore, and the stones and reeds along it.
    pub shore: PondShore,
}

impl Default for LakeGen {
    fn default() -> Self {
        Self { style: PondStyle::default(), from_biomes: false, min_ha: 0.2, max_ha: 300.0, min_depth: 1.0, fill: 0.9, offset: 0.0, most: 100, road_gap: 6.0, shore: PondShore::default() }
    }
}

/// A lake found in a hollow.
#[derive(Clone, Debug, PartialEq)]
pub struct Lake {
    /// Its shore, an anticlockwise ring in metres.
    pub points: Vec<[f32; 2]>,
    /// Any islands inside the lake, each a clockwise ring in metres.
    pub holes: Vec<Vec<[f32; 2]>>,
    /// The height of its water.
    pub level: f32,
    /// Where its hollow spills over, and the height there.
    pub spill: [f32; 2],
    pub spill_level: f32,
    /// The deepest water, in metres.
    pub depth: f32,
    pub hectares: f32,
}

/// Minimum dry cell count and area (m²) for a dry region inside a lake to stay as an island hole.
/// Smaller bumps (such as rocks or single grid cells poking slightly above the water) are covered
/// by the water sheet so they poke through naturally instead of leaving square cutouts.
const MIN_ISLAND_CELLS: usize = 4;
const MIN_ISLAND_M2: f32 = 100.0;

/// Fills interior dry components smaller than [`MIN_ISLAND_CELLS`] or [`MIN_ISLAND_M2`] so tiny
/// terrain bumps and rocks never punch square holes in the water mesh.
fn fill_small_holes(cells: &mut [bool], cols: usize, rows: usize, cell: f32) {
    let mut seen = vec![false; cells.len()];
    let mut stack = Vec::new();
    let mut comp = Vec::new();
    let cell_m2 = cell * cell;
    for start in 0..cells.len() {
        if cells[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        comp.clear();
        let mut touches_border = false;
        while let Some(c) = stack.pop() {
            comp.push(c);
            let (i, j) = (c % cols, c / cols);
            if i == 0 || j == 0 || i + 1 == cols || j + 1 == rows {
                touches_border = true;
            }
            for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
                let (ni, nj) = (i as i64 + di, j as i64 + dj);
                if ni >= 0 && nj >= 0 && (ni as usize) < cols && (nj as usize) < rows {
                    let n = nj as usize * cols + ni as usize;
                    if !cells[n] && !seen[n] {
                        seen[n] = true;
                        stack.push(n);
                    }
                }
            }
        }
        if !touches_border && (comp.len() < MIN_ISLAND_CELLS || comp.len() as f32 * cell_m2 < MIN_ISLAND_M2) {
            for &c in &comp {
                cells[c] = true;
            }
        }
    }
}

/// Expands the exterior shoreline of `cells` by one grid cell (8-connected) so the water sheet
/// tucks cleanly beneath the bank and meets the terrain smoothly along the actual water level.
/// Interior island holes are left untouched.
fn dilate_exterior(cells: &mut [bool], cols: usize, rows: usize) {
    let mut exterior = vec![false; cells.len()];
    let mut stack = Vec::new();
    for j in 0..rows {
        for i in 0..cols {
            if i == 0 || j == 0 || i + 1 == cols || j + 1 == rows {
                let c = j * cols + i;
                if !cells[c] && !exterior[c] {
                    exterior[c] = true;
                    stack.push(c);
                }
            }
        }
    }
    while let Some(c) = stack.pop() {
        let (i, j) = (c % cols, c / cols);
        for (di, dj) in [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)] {
            let (ni, nj) = (i as i64 + di, j as i64 + dj);
            if ni >= 0 && nj >= 0 && (ni as usize) < cols && (nj as usize) < rows {
                let n = nj as usize * cols + ni as usize;
                if !cells[n] && !exterior[n] {
                    exterior[n] = true;
                    stack.push(n);
                }
            }
        }
    }
    let orig = cells.to_vec();
    for j in 0..rows {
        for i in 0..cols {
            let c = j * cols + i;
            if !exterior[c] {
                continue;
            }
            let touches = [(-1i64, -1i64), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)].iter().any(|&(di, dj)| {
                let (ni, nj) = (i as i64 + di, j as i64 + dj);
                ni >= 0 && nj >= 0 && (ni as usize) < cols && (nj as usize) < rows && orig[nj as usize * cols + ni as usize]
            });
            if touches {
                cells[c] = true;
            }
        }
    }
}

/// One Chaikin corner-cutting pass on a closed ring to remove blocky 90-degree grid steps.
fn smooth_ring(ring: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = ring.len();
    if n < 3 {
        return ring.to_vec();
    }
    let mut out = Vec::with_capacity(n * 2);
    for i in 0..n {
        let a = ring[i];
        let b = ring[(i + 1) % n];
        out.push([a[0] * 0.75 + b[0] * 0.25, a[1] * 0.75 + b[1] * 0.25]);
        out.push([a[0] * 0.25 + b[0] * 0.75, a[1] * 0.25 + b[1] * 0.75]);
    }
    out
}

/// The cells of `cells` (row by row, `cols` wide) that touch, as lists of cell indices.
pub(crate) fn groups(cells: &[bool], cols: usize) -> Vec<Vec<usize>> {
    let rows = cells.len() / cols.max(1);
    let mut seen = vec![false; cells.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..cells.len() {
        if !cells[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let mut group = Vec::new();
        while let Some(c) = stack.pop() {
            group.push(c);
            let (i, j) = (c % cols, c / cols);
            let mut visit = |n: usize| {
                if cells[n] && !seen[n] {
                    seen[n] = true;
                    stack.push(n);
                }
            };
            if i > 0 { visit(c - 1); }
            if i + 1 < cols { visit(c + 1); }
            if j > 0 { visit(c - cols); }
            if j + 1 < rows { visit(c + cols); }
        }
        out.push(group);
    }
    out
}

/// The lakes `g` makes in the hollows of `h`, the largest first. Hollows at or under `sea` + 1 m
/// are the sea's. `inside` says whether a place is in the area the generator works on, and
/// `roads` are the lines of the roads, which stay dry.
pub fn find(h: &Heightmap, sea: f32, g: &LakeGen, inside: &(dyn Fn(f32, f32) -> bool + Sync), roads: &[Vec<[f32; 2]>], job: &crate::Job) -> Vec<Lake> {
    let (cols, rows, cell) = (h.cols, h.rows, h.cell);
    if cols < 3 || rows < 3 {
        return Vec::new();
    }
    job.stage("Finding the hollows");
    // Filled flat, so a wide flat plain is not taken for a shallow hollow.
    let filled = crate::analysis::filled_up(h, sea, None, 0.0);
    let wet: Vec<bool> = (0..cols * rows).map(|c| filled.data[c] - h.data[c] > 0.05 && h.data[c] >= sea).collect();
    let hollows = groups(&wet, cols);
    let size = (cols - 1) as f32 * cell;
    let keep_out = crate::gen::KeepOut { roads: roads.to_vec(), road_margin: g.road_gap.max(0.0), ..Default::default() };
    let (side, blocked) = keep_out.raster(size);
    let dry = |x: f32, z: f32| {
        let (i, j) = ((x / 2.0).round().max(0.0) as usize, (z / 2.0).round().max(0.0) as usize);
        !blocked.get(j.min(side - 1) * side + i.min(side - 1)).copied().unwrap_or(false)
    };
    let ha = |n: usize| n as f32 * cell * cell / 10_000.0;
    let point = |c: usize| [(c % cols) as f32 * cell, (c / cols) as f32 * cell];
    job.stage("Filling the hollows");
    let mut lakes: Vec<Lake> = hollows
        .par_iter()
        .filter(|cells| ha(cells.len()) >= g.min_ha && ha(cells.len()) <= g.max_ha)
        .flat_map_iter(|cells| {
            let bottom = cells.iter().map(|&c| h.data[c]).fold(f32::MAX, f32::min);
            let lowest = *cells.iter().min_by(|a, b| h.data[**a].total_cmp(&h.data[**b])).unwrap();
            let full = cells.iter().map(|&c| filled.data[c]).fold(f32::MIN, f32::max);
            let mut parts = Vec::new();
            let at = point(lowest);
            let edge = cells.iter().any(|&c| { let (i, j) = (c % cols, c / cols); i <= 1 || j <= 1 || i + 2 >= cols || j + 2 >= rows });
            if edge || full - bottom < g.min_depth || full <= sea + 1.0 || !inside(at[0], at[1]) {
                return parts.into_iter();
            }
            // Where it spills over: the lowest ground round it.
            let around = cells.iter().flat_map(|&c| {
                let (i, j) = ((c % cols) as i64, (c / cols) as i64);
                [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].into_iter().map(move |(di, dj)| (i + di, j + dj))
            });
            let spill = around
                .filter(|&(i, j)| i >= 0 && j >= 0 && (i as usize) < cols && (j as usize) < rows)
                .map(|(i, j)| j as usize * cols + i as usize)
                .filter(|&n| !wet[n])
                .min_by(|a, b| h.data[*a].total_cmp(&h.data[*b]))
                .unwrap_or(lowest);
            // One that spills over at the edge of the map is held only by the edge.
            let (si, sj) = (spill % cols, spill / cols);
            if si <= 2 || sj <= 2 || si + 3 >= cols || sj + 3 >= rows {
                return parts.into_iter();
            }
            let spill_level = h.data[spill].max(bottom);
            let level = (bottom + g.fill.clamp(0.0, 1.0) * (spill_level - bottom) + g.offset).min(spill_level);
            // The cells under the water, on a grid round the hollow.
            let (mut i0, mut j0, mut i1, mut j1) = (usize::MAX, usize::MAX, 0, 0);
            for &c in cells {
                let (i, j) = (c % cols, c / cols);
                (i0, j0, i1, j1) = (i0.min(i), j0.min(j), i1.max(i), j1.max(j));
            }
            let (i0, j0) = (i0.saturating_sub(1), j0.saturating_sub(1));
            let (w, hh) = ((i1 + 2).min(cols) - i0, (j1 + 2).min(rows) - j0);
            let mut under = vec![false; w * hh];
            for &c in cells {
                let (i, j) = (c % cols, c / cols);
                if h.data[c] < level {
                    under[(j - j0) * w + (i - i0)] = true;
                }
            }
            for part in groups(&under, w) {
                if ha(part.len()) < g.min_ha {
                    continue;
                }
                let global = |k: usize| (j0 + k / w) * cols + i0 + k % w;
                if !part.iter().all(|&k| { let p = point(global(k)); dry(p[0], p[1]) }) {
                    continue;
                }
                let mut mine = vec![false; w * hh];
                for &k in &part {
                    mine[k] = true;
                }
                fill_small_holes(&mut mine, w, hh, cell);
                dilate_exterior(&mut mine, w, hh);
                let Some((ring, raw_holes)) = crate::ponds::outline_with_holes(&mine, w, hh, cell) else { continue };
                let shift = |p: [f32; 2]| [p[0] + i0 as f32 * cell, p[1] + j0 as f32 * cell];
                let points = smooth_ring(&ring).into_iter().map(shift).collect();
                let holes = raw_holes.into_iter().map(|r| smooth_ring(&r).into_iter().map(shift).collect()).collect();
                let deepest = part.iter().map(|&k| level - h.data[global(k)]).fold(0.0, f32::max);
                parts.push(Lake { points, holes, level, spill: point(spill), spill_level, depth: deepest, hectares: ha(part.len()) });
            }
            parts.into_iter()
        })
        .collect();
    lakes.sort_by(|a, b| b.hectares.total_cmp(&a.hectares).then(a.spill[0].total_cmp(&b.spill[0])).then(a.spill[1].total_cmp(&b.spill[1])));
    lakes.truncate(g.most as usize);
    lakes
}

/// What the Lakes generator makes.
pub struct Made {
    /// The water and the stones and reeds of the shores.
    pub objects: Vec<crate::objects::Obj>,
    /// The mask with the beds and shores painted, when they are painted.
    pub mask: Option<Vec<u8>>,
    pub lakes: Vec<Lake>,
}

/// The shape of a lake, for the pond code.
pub fn shape(lake: &Lake) -> crate::shapes::MapShape {
    crate::shapes::MapShape { holes: lake.holes.clone(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: lake.points.clone(), attributes: Vec::new() }
}

/// Picks a [`PondStyle`] for each lake from the biome at its centre when a `biome_gen` is given,
/// falling back to `fallback` otherwise.
pub fn styles_from_biomes(
    w: &crate::world::World,
    biome_gen: Option<&crate::biomes::BiomeGen>,
    chosen: &[(usize, crate::shapes::MapShape)],
    lakes: &[Lake],
    fallback: PondStyle,
    job: &crate::Job,
) -> Vec<PondStyle> {
    let Some(bg) = biome_gen else {
        return vec![fallback; lakes.len()];
    };
    let Ok(map) = crate::biomes::map::BiomeMap::build(w, bg, &crate::analysis::Landmarks::default(), None, chosen, job) else {
        return vec![fallback; lakes.len()];
    };
    lakes
        .iter()
        .map(|l| {
            let n = l.points.len().max(1) as f32;
            let c = l.points.iter().fold([0.0f32; 2], |a, p| [a[0] + p[0] / n, a[1] + p[1] / n]);
            map.at(c[0], c[1]).map_or(fallback, |b| crate::biomes::ponds::style_for(bg, b))
        })
        .collect()
}

/// Makes the water of `lakes` as lakes of the Pond generator, written under `root`, with their
/// beds and shores (`shore` is `g.shore` with its presets resolved). `ground` says whether the
/// mask may change (a map of the game keeps its own).
pub fn run(w: &mut crate::world::World, root: Option<&std::path::Path>, lakes: Vec<Lake>, g: &LakeGen, shore: &PondShore, ground: bool) -> Result<Made> {
    let styles = vec![g.style; lakes.len()];
    run_styled(w, root, lakes, &styles, shore, ground)
}

/// Same as [`run`], giving each lake its own [`PondStyle`] (e.g. from the biome at its centre).
pub fn run_styled(w: &mut crate::world::World, root: Option<&std::path::Path>, lakes: Vec<Lake>, styles: &[PondStyle], shore: &PondShore, ground: bool) -> Result<Made> {
    let shapes: Vec<crate::shapes::MapShape> = lakes.iter().map(shape).collect();
    let levels: Vec<f32> = lakes.iter().map(|l| l.level).collect();
    let mut objects = Vec::new();
    for (i, sh) in shapes.iter().enumerate() {
        let style = styles.get(i).copied().unwrap_or_default();
        for (rel, mut obj) in crate::ponds::generate(&w.meta.map_id, root, std::slice::from_ref(sh), &levels[i..=i], style)? {
            obj.model = w.objects.intern(&crate::objects::ObjectStore::normalize_path(&rel));
            objects.push(obj);
        }
    }
    let shore = PondShore { paint: shore.paint && ground, ..shore.clone() };
    let ponds: Vec<(&crate::shapes::MapShape, PondStyle)> = shapes.iter().enumerate().map(|(i, s)| (s, styles.get(i).copied().unwrap_or_default())).collect();
    let (mask, stones) = crate::pond_shore::make(w, &ponds, &shore)?;
    objects.extend(stones);
    Ok(Made { objects, mask: ground.then_some(mask), lakes })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 200 × 200 cells of 2 m, a slope down to the south with bowls dug in it at `bowls`
    /// (centre, radius, depth).
    fn ground(bowls: &[([f32; 2], f32, f32)]) -> Heightmap {
        let mut h = Heightmap::new(200, 200, 2.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                let mut v = 20.0 + z / 40.0;
                for (c, r, d) in bowls {
                    let k = ((x - c[0]).hypot(z - c[1]) / r).min(1.0);
                    v -= d * (1.0 - k * k);
                }
                h.set(i, j, v);
            }
        }
        h
    }

    fn everywhere(_: f32, _: f32) -> bool {
        true
    }

    #[test]
    fn a_bowl_holds_a_lake_up_to_a_share_of_its_rim() {
        let h = ground(&[([200.0, 200.0], 60.0, 8.0)]);
        let g = LakeGen { fill: 1.0, ..Default::default() };
        let lakes = find(&h, 0.0, &g, &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 1);
        let l = &lakes[0];
        // It spills over on the south side, the lower one, about where the bowl ends.
        assert!(l.spill[1] < 200.0, "{:?}", l.spill);
        assert!((l.level - l.spill_level).abs() < 0.01);
        assert!(crate::shapes::point_in_polygon(&l.points, 200.0, 200.0));
        assert!(!crate::shapes::point_in_polygon(&l.points, 200.0, 290.0));
        assert!(l.depth > 6.0 && l.depth < 8.5, "{}", l.depth);
        // Half full: lower and smaller.
        let half = find(&h, 0.0, &LakeGen { fill: 0.5, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(half.len(), 1);
        assert!(half[0].level < l.level - 2.0 && half[0].hectares < l.hectares);
    }

    #[test]
    fn two_bowls_are_two_lakes_and_small_or_shallow_ones_are_left() {
        let h = ground(&[([100.0, 200.0], 50.0, 6.0), ([300.0, 200.0], 50.0, 6.0), ([200.0, 330.0], 10.0, 3.0), ([200.0, 80.0], 50.0, 0.5)]);
        let lakes = find(&h, 0.0, &LakeGen::default(), &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 2, "{:?}", lakes.iter().map(|l| (l.spill, l.hectares)).collect::<Vec<_>>());
        let mut xs: Vec<f32> = lakes.iter().map(|l| l.points.iter().map(|p| p[0]).sum::<f32>() / l.points.len() as f32).collect();
        xs.sort_by(f32::total_cmp);
        assert!((xs[0] - 100.0).abs() < 15.0 && (xs[1] - 300.0).abs() < 15.0, "{xs:?}");
        // Only the most of them, the largest first.
        let one = find(&h, 0.0, &LakeGen { most: 1, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(one.len(), 1);
    }

    #[test]
    fn hollows_at_the_sea_on_roads_or_outside_the_area_stay_dry() {
        let h = ground(&[([200.0, 200.0], 60.0, 8.0)]);
        let g = LakeGen::default();
        let job = crate::Job::default();
        assert!(find(&h, 30.0, &g, &everywhere, &[], &job).is_empty(), "under the sea");
        let road = vec![vec![[100.0, 200.0], [300.0, 200.0]]];
        assert!(find(&h, 0.0, &g, &everywhere, &road, &job).is_empty(), "a road through it");
        assert!(find(&h, 0.0, &g, &|x, _| x > 300.0, &[], &job).is_empty(), "outside the area");
        let at_the_edge = ground(&[([10.0, 200.0], 60.0, 8.0)]);
        assert!(find(&at_the_edge, 0.0, &g, &everywhere, &[], &job).is_empty(), "at the edge of the map");
    }

    #[test]
    fn a_river_ends_in_a_lake_and_starts_again_where_it_leaves() {
        let h = ground(&[([200.0, 200.0], 60.0, 8.0)]);
        let lakes = find(&h, 0.0, &LakeGen { fill: 1.0, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        let barrier = crate::dams::Barrier::lakes(lakes.iter().map(|l| l.points.clone()).collect());
        let river = crate::rivers::course(&h, &[[200.0, 390.0], [200.0, 10.0]], &crate::library::RiverGen::default()).unwrap();
        let pieces = crate::rivers::through_dams(&h, vec![river], &[barrier.clone()]);
        assert_eq!(pieces.len(), 2, "into the lake and out of it");
        // The first ends one point into the water; the second starts out of it.
        assert!(barrier.in_lake(*pieces[0].points.last().unwrap()));
        assert!(!barrier.in_lake(pieces[1].points[0]));
        assert!(pieces[1].points[0][1] < 200.0);
    }

    #[test]
    fn an_island_in_a_bowl_becomes_a_hole() {
        let mut h = ground(&[([200.0, 200.0], 80.0, 10.0)]);
        // Raise a peak in the middle of the bowl above the spill level.
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                let k = ((x - 200.0).hypot(z - 200.0) / 18.0).min(1.0);
                if k < 1.0 {
                    h.set(i, j, h.data[j * 200 + i] + 18.0 * (1.0 - k * k));
                }
            }
        }
        let lakes = find(&h, 0.0, &LakeGen { fill: 1.0, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 1);
        assert_eq!(lakes[0].holes.len(), 1, "island inside the lake should become a hole");
        assert!(crate::shapes::point_in_polygon(&lakes[0].holes[0], 200.0, 200.0));
        // An object standing inside the island hole is not drowned, even on a low spot inside it.
        assert!(!crate::ponds::drowns_with_holes(&h, &lakes[0].points, &lakes[0].holes, lakes[0].level, 200.0, 200.0));
    }

    #[test]
    fn tiny_dry_bumps_do_not_punch_holes_in_a_lake() {
        let mut h = ground(&[([200.0, 200.0], 80.0, 10.0)]);
        // A single-cell spike and a 2x2 bump (16 m^2 at 2 m cell) poking well above the water.
        h.set(95, 100, 40.0);
        for dj in 0..2 {
            for di in 0..2 {
                h.set(105 + di, 100 + dj, 40.0);
            }
        }
        let lakes = find(&h, 0.0, &LakeGen { fill: 1.0, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 1);
        assert!(lakes[0].holes.is_empty(), "tiny bumps should not create holes, got {:?}", lakes[0].holes);
        assert!(crate::shapes::point_in_polygon(&lakes[0].points, 190.0, 200.0));
        assert!(crate::shapes::point_in_polygon(&lakes[0].points, 211.0, 201.0));
    }

    #[test]
    fn drowned_lakes_remove_biomes_and_forest_trees_but_keep_water_and_islands() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("laketest", 200, 2.0), 0.0);
        w.base = ground(&[([200.0, 200.0], 80.0, 10.0)]);
        for j in 0..200 {
            for i in 0..200 {
                let (x, z) = (i as f32 * 2.0, j as f32 * 2.0);
                let k = ((x - 200.0).hypot(z - 200.0) / 18.0).min(1.0);
                if k < 1.0 {
                    w.base.set(i, j, w.base.data[j * 200 + i] + 18.0 * (1.0 - k * k));
                }
            }
        }
        w.recompose(None);
        let lakes = find(&w.base, 0.0, &LakeGen { fill: 1.0, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 1);
        let tree_model = w.objects.intern(r"dz\plants\tree\t_piceaabies_2f.p3d");
        let water_model = w.objects.intern(r"laketest\generated_ponds\pond_abc.p3d");
        let in_water = w.objects.insert(crate::objects::Obj { x: 240.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree_model, flags: 0 });
        let on_island = w.objects.insert(crate::objects::Obj { x: 200.0, z: 200.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree_model, flags: 0 });
        let water_obj = w.objects.insert(crate::objects::Obj { x: 240.0, z: 200.0, elevation: lakes[0].level, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: water_model, flags: crate::objects::FLAG_ABSOLUTE });
        w.generators.push(crate::library::GeneratorInstance {
            id: 1,
            name: "Biomes".into(),
            target: crate::library::GenTarget::Map,
            holes: Vec::new(),
            kind: crate::library::GeneratorKind::Biomes(Box::default()),
            objects: vec![in_water, on_island],
            modifier: None,
            river_modifier: None,
            mask_modifier: None,
            sat_modifier: None,
            removed: Vec::new(),
            courses: Vec::new(),
            ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new(),
        });
        let waters = [(lakes[0].points.as_slice(), lakes[0].holes.as_slice(), lakes[0].level)];
        let gone = crate::ponds::drowned_with_holes(&w, &waters);
        assert!(gone.contains(&in_water), "tree generated by Biomes inside lake should be removed");
        assert!(!gone.contains(&on_island), "tree on real island should stay");
        assert!(!gone.contains(&water_obj), "water model should never be removed");
    }

    #[test]
    fn water_style_follows_biome_when_requested() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("laketest", 200, 2.0), 0.0);
        w.base = ground(&[([200.0, 200.0], 60.0, 8.0)]);
        w.recompose(None);
        let lakes = find(&w.base, 0.0, &LakeGen { fill: 1.0, ..Default::default() }, &everywhere, &[], &crate::Job::default());
        assert_eq!(lakes.len(), 1);
        let mut arctic = crate::biomes::Biome::default();
        arctic.name = "Arctic".into();
        arctic.pond_style = Some(PondStyle::SakhalIce);
        let bg = crate::biomes::BiomeGen::only(arctic);
        let styles = styles_from_biomes(&w, Some(&bg), &[], &lakes, PondStyle::ChernarusLake, &crate::Job::default());
        assert_eq!(styles, vec![PondStyle::SakhalIce]);
        // Without a Biomes generator, the fallback style is kept.
        let fallback = styles_from_biomes(&w, None, &[], &lakes, PondStyle::LivoniaClear, &crate::Job::default());
        assert_eq!(fallback, vec![PondStyle::LivoniaClear]);
    }

    #[test]
    fn the_lakes_get_water_and_a_shore() {
        let mut w = crate::world::World::new(crate::world::WorldMeta::new("laketest", 200, 2.0), 0.0);
        w.base = ground(&[([200.0, 200.0], 60.0, 8.0)]);
        let dir = tempfile::tempdir().unwrap();
        let g = LakeGen::default();
        let lakes = find(&w.base, 0.0, &g, &everywhere, &[], &crate::Job::default());
        let made = run(&mut w, Some(dir.path()), lakes, &g, &g.shore, true).unwrap();
        let water: Vec<_> = made.objects.iter().filter(|o| crate::objects::is_water_model(&w.objects.models[o.model as usize].path)).collect();
        assert_eq!(water.len(), 1);
        assert!((water[0].elevation - made.lakes[0].level).abs() < 0.01);
        assert!(made.mask.is_some());
        assert!(dir.path().join("laketest").join(crate::ponds::FOLDER).join("config.cpp").is_file());
        assert!(run(&mut w, Some(dir.path()), made.lakes.clone(), &g, &g.shore, false).unwrap().mask.is_none());
    }
}
