//! The outlines of the fields round the places of a map.
//!
//! On the maps of the game the open land round a village is cut by its roads and tracks into a
//! handful of large blocks of fields. So the land within reach of each place is divided like a
//! cake, with a grass track between the pieces, and what roads, water, buildings and slopes take
//! from a piece is left out of it.
use crate::gen::KeepOut;
use crate::noise::Perlin;
use crate::places::Standing;
use crate::shapes::{MapShape, ShapeKind};
use crate::terrain::Heightmap;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Where fields are laid.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Farmland {
    /// How far from the edge of a place its fields reach, in metres.
    pub reach: f32,
    /// Share of the good land that is sown, 0 to 1.
    pub amount: f32,
    /// Steepest ground, in degrees.
    pub max_slope: f32,
    /// Metres between a field and a road, and a building.
    pub road_gap: f32,
    pub building_gap: f32,
    pub seed: u64,
    /// The outlines there are stay, as someone has changed them.
    pub keep: bool,
    /// The shape layer the outlines go to; empty before there is one.
    pub layer: String,
}

impl Default for Farmland {
    fn default() -> Self {
        Self { reach: 450.0, amount: 0.75, max_slope: 9.0, road_gap: 5.0, building_gap: 25.0, seed: 1, keep: false, layer: String::new() }
    }
}

impl Farmland {
    /// The name of its shape layer, chosen the first time so that no layer of someone else is
    /// written over.
    pub fn layer_in(&mut self, w: &World) -> String {
        if self.layer.is_empty() {
            let taken = |n: &str| w.shape_layers.iter().any(|l| l.name == n);
            self.layer = std::iter::once("Fields".to_string()).chain((2..).map(|k| format!("Fields {k}"))).find(|n| !taken(n)).unwrap_or_default();
        }
        self.layer.clone()
    }
}

/// What the fields go by, for working on another thread.
pub struct Survey {
    pub height: Heightmap,
    pub sea: f32,
    /// How high over the sea the beaches reach that the biomes paint.
    pub beach: f32,
    pub places: Vec<Standing>,
    /// Roads, buildings and water.
    pub keep_out: KeepOut,
    /// Optional shape polygons restricting the planner scope; empty means whole map.
    pub area: Vec<Vec<[f32; 2]>>,
}

impl Survey {
    /// Returns `true` when `p` lies inside the planner's area (or on the whole map when empty).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        crate::planner::in_polygons(&self.area, p)
    }

    /// The map as it is. The buildings are left to be put in, as they are measured by reading
    /// their models.
    pub fn of(w: &World, db: &crate::model_info::ModelDb) -> Self {
        let water: Vec<Vec<[f32; 2]>> = crate::gen::InlandWater::of(w, db).polygons().into_iter().map(|a| a.iter().map(|p| [p[0] as f32, p[1] as f32]).collect()).collect();
        let roads = w.road_lines().into_iter().map(|r| r.line).collect();
        // Without biomes yet it is what they come with.
        let biomes = w.generators.iter().filter_map(|g| if let crate::library::GeneratorKind::Biomes(b) = &g.kind { Some(b.beach.top()) } else { None });
        let beach = biomes.reduce(f32::max).unwrap_or_else(|| crate::biomes::BeachSettings::default().top());
        let area = w.meta.planner.as_ref().map(|p| p.area_polygons(w)).unwrap_or_default();
        let mut places = crate::places::everywhere(w);
        if !area.is_empty() {
            places.retain(|s| crate::planner::in_polygons(&area, s.pos));
        }
        Self { height: w.height.clone(), sea: w.meta.sea_level, beach, places, keep_out: KeepOut { roads, areas: water, ..Default::default() }, area }
    }
}

/// Fields smaller than this are not made, in square metres.
const LEAST: f32 = 9000.0;
/// Steep spots up to this size do not cut a field, in square metres.
const SPOT: f32 = 5000.0;
/// Half the grass track between two pieces of the land of a place, in metres.
const TRACK: f32 = 7.0;
/// Which place and piece a cell belongs to; none.
pub(super) const NOBODY: u32 = u32::MAX;

/// The outlines of the fields.
pub fn outlines(land: &Survey, f: &Farmland, job: &Job) -> Result<Vec<MapShape>> {
    job.stage("Finding land for the fields");
    let size = land.height.cols as f32 * land.height.cell;
    let cell = (size / 1600.0).clamp(6.0, 12.0);
    let side = (size / cell).floor() as usize;
    let keep_out = KeepOut { road_margin: f.road_gap.max(0.0), building_margin: f.building_gap.max(0.0), ..land.keep_out.clone() };
    let (fine, blocked) = keep_out.raster(size);
    let free = |x: f32, z: f32| {
        let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(fine - 1);
        land.contains([x, z]) && !blocked[at(z) * fine + at(x)]
    };
    let steep = f.max_slope.clamp(0.5, 60.0).to_radians().tan();
    // A field ends a little over the beach, never on it.
    let shore = land.sea + (land.beach + 0.5).max(1.0);
    let good = |x: f32, z: f32| {
        let h = |x: f32, z: f32| land.height.sample(x, z);
        // The lie of the land counts, not the furrows in it.
        let d = cell.max(land.height.cell).max(20.0);
        let slope = ((h(x + d, z) - h(x - d, z)) / (2.0 * d)).hypot((h(x, z + d) - h(x, z - d)) / (2.0 * d));
        let e = cell * 0.5;
        // The second one says whether nothing stands or flows there, however steep it is.
        let open = [[0.0, 0.0], [-e, -e], [e, -e], [e, e], [-e, e]].iter().all(|o| h(x + o[0] * 2.0, z + o[1] * 2.0) > shore && free(x + o[0], z + o[1]));
        (open && slope <= steep, open)
    };
    let mut taken = vec![true; side * side];
    job.check()?;
    let noise = Perlin::new(f.seed ^ 0xf1e1d);
    // How the land of each place is cut: where the first piece starts, and how many there are.
    let cuts: Vec<(f32, usize, Vec<bool>)> = land.places.iter().enumerate().map(|(k, p)| {
        let mut rng = StdRng::seed_from_u64(f.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (k as u64 + 1) ^ ((p.pos[0] as u64) << 32 | p.pos[1] as u64));
        let round = std::f32::consts::TAU * (p.radius + f.reach * 0.5);
        let n = ((round / rng.gen_range(320.0..480.0)).round() as usize).clamp(3, 16);
        (rng.gen_range(0.0..std::f32::consts::TAU), n, (0..n).map(|_| rng.gen::<f32>() < f.amount.clamp(0.0, 1.0)).collect())
    }).collect();
    let mut owner = vec![NOBODY; side * side];
    for (i, o) in owner.iter_mut().enumerate() {
        let (x, z) = ((i % side) as f32 * cell + cell * 0.5, (i / side) as f32 * cell + cell * 0.5);
        let from = |p: &Standing| (p.pos[0] - x).hypot(p.pos[1] - z) - p.radius;
        let Some((k, d)) = land.places.iter().enumerate().map(|(k, p)| (k, from(p))).min_by(|a, b| a.1.total_cmp(&b.1)) else { break };
        // Behind the houses the fields begin at once; the yards keep them off.
        let p = &land.places[k];
        let ragged = 1.0 + 0.45 * noise.fbm(x / 260.0, z / 260.0, 2, 0.5, 2.0);
        if d < -0.45 * p.radius || d > f.reach * ragged {
            continue;
        }
        let (start, n, sown) = &cuts[k];
        let away = d + p.radius;
        let wavy = noise.get(x / 180.0 + 31.0, z / 180.0 - 17.0) * 30.0 / away.max(60.0);
        let turn = ((z - p.pos[1]).atan2(x - p.pos[0]) + wavy - start).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * *n as f32;
        let piece = (turn as usize).min(n - 1);
        let edge = (turn.fract().min(1.0 - turn.fract())) / *n as f32 * std::f32::consts::TAU * away;
        let (level, open) = good(x, z);
        taken[i] = !open;
        if sown[piece] && edge > TRACK && level {
            *o = (k * 16 + piece) as u32;
        }
    }
    job.check()?;
    // Strips too thin to plough go: a cell stays when it is part of a block of three by three.
    let mut kept = vec![NOBODY; side * side];
    for j in 1..side.saturating_sub(1) {
        for i in 1..side - 1 {
            let me = owner[j * side + i];
            let block = || (j - 1..=j + 1).flat_map(move |b| (i - 1..=i + 1).map(move |a| b * side + a));
            if me != NOBODY && block().all(|c| owner[c] == me) {
                block().for_each(|c| kept[c] = me);
            }
        }
    }
    plough_over(&mut kept, &taken, side, cell);
    let mut out = Vec::new();
    let mut seen = vec![false; side * side];
    for first in 0..kept.len() {
        if kept[first] == NOBODY || seen[first] {
            continue;
        }
        let mut cells = vec![first];
        seen[first] = true;
        let mut k = 0;
        while k < cells.len() {
            let c = cells[k];
            for n in round(c, side) {
                if !seen[n] && kept[n] == kept[first] {
                    seen[n] = true;
                    cells.push(n);
                }
            }
            k += 1;
        }
        rings(cells, side, cell, &mut out);
        if out.len() % 64 == 0 {
            job.check()?;
        }
    }
    Ok(out.into_iter().map(|points| MapShape { kind: ShapeKind::Polygon, points, attributes: Vec::new(), holes: Vec::new(), heights: Vec::new(), spline: None }).collect())
}

/// Small steep spots inside a field are ploughed over when nothing stands in them.
pub(super) fn plough_over(kept: &mut [u32], taken: &[bool], side: usize, cell: f32) {
    let most = (SPOT / (cell * cell)) as usize;
    let mut seen = vec![false; kept.len()];
    for first in 0..kept.len() {
        if kept[first] != NOBODY || seen[first] {
            continue;
        }
        let (mut cells, mut k, mut whose, mut fits) = (vec![first], 0, NOBODY, true);
        seen[first] = true;
        while k < cells.len() {
            let c = cells[k];
            fits &= !taken[c] && c % side > 0 && c % side + 1 < side && c / side > 0 && c / side + 1 < side;
            for n in round(c, side) {
                if kept[n] != NOBODY {
                    fits &= whose == NOBODY || whose == kept[n];
                    whose = kept[n];
                } else if !seen[n] {
                    seen[n] = true;
                    cells.push(n);
                }
            }
            k += 1;
        }
        if fits && whose != NOBODY && cells.len() <= most {
            cells.iter().for_each(|c| kept[*c] = whose);
        }
    }
}

/// The cells beside a cell.
fn round(c: usize, side: usize) -> impl Iterator<Item = usize> {
    let (i, j) = (c % side, c / side);
    [(i > 0).then(|| c - 1), (i + 1 < side).then(|| c + 1), (j > 0).then(|| c - side), (j + 1 < side).then(|| c + side)].into_iter().flatten()
}

/// The outline of the block of cells, which are joined to each other. One with a hole in it, as
/// round a pond, is cut open there, since the fields know no holes.
fn rings(cells: Vec<usize>, side: usize, cell: f32, out: &mut Vec<Vec<[f32; 2]>>) {
    let mut waiting = vec![cells];
    while let Some(cells) = waiting.pop() {
        if cells.len() as f32 * cell * cell < LEAST {
            continue;
        }
        let (x0, x1) = cells.iter().fold((usize::MAX, 0), |(a, b), c| (a.min(c % side), b.max(c % side)));
        let (z0, z1) = cells.iter().fold((usize::MAX, 0), |(a, b), c| (a.min(c / side), b.max(c / side)));
        let (cols, rows) = (x1 - x0 + 1, z1 - z0 + 1);
        let mut on = vec![false; cols * rows];
        cells.iter().for_each(|c| on[(c / side - z0) * cols + c % side - x0] = true);
        let Some((outer, holes)) = crate::ponds::outline_with_holes(&on, cols, rows, cell) else { continue };
        if let Some(hole) = holes.first() {
            // The block is cut from the hole to the edge by the shortest way there is, and what
            // is left is looked at again.
            let cut = hole.iter().flat_map(|p| {
                let at = |v: f32, n: usize| ((v / cell).round().max(0.0) as i64).min(n as i64 - 1);
                let (i, j) = (at(p[0], cols), at(p[1], rows));
                [(1i64, 0i64), (-1, 0), (0, 1), (0, -1)].map(|(di, dj)| (i, j, di, dj))
            }).filter_map(|(i, j, di, dj)| {
                // The outline runs along the hole: the cells of the field begin next to it.
                let on = |k: i64| {
                    let (a, b) = (i + di * k, j + dj * k);
                    (a >= 0 && b >= 0 && a < cols as i64 && b < rows as i64 && on[b as usize * cols + a as usize]).then(|| b as usize * cols + a as usize)
                };
                let begin = (0..2).find(|k| on(*k).is_some())?;
                Some((begin..).map_while(on).collect::<Vec<usize>>())
            }).min_by_key(|c| c.len());
            let Some(cut) = cut else { continue };
            cut.iter().for_each(|c| on[*c] = false);
            let mut part: HashMap<usize, ()> = HashMap::new();
            for first in 0..on.len() {
                if !on[first] || part.contains_key(&first) {
                    continue;
                }
                let mut block = vec![first];
                part.insert(first, ());
                let mut k = 0;
                while k < block.len() {
                    for n in round_in(block[k], cols, rows) {
                        if on[n] && part.insert(n, ()).is_none() {
                            block.push(n);
                        }
                    }
                    k += 1;
                }
                waiting.push(block.into_iter().map(|c| (c / cols + z0) * side + c % cols + x0).collect());
            }
            continue;
        }
        let at = [x0 as f32 * cell + cell * 0.5, z0 as f32 * cell + cell * 0.5];
        let ring: Vec<[f32; 2]> = outer.iter().map(|p| [p[0] + at[0], p[1] + at[1]]).collect();
        out.push(smooth(&ring, cell));
    }
}

fn round_in(c: usize, cols: usize, rows: usize) -> impl Iterator<Item = usize> {
    let (i, j) = (c % cols, c / cols);
    [(i > 0).then(|| c - 1), (i + 1 < cols).then(|| c + 1), (j > 0).then(|| c - cols), (j + 1 < rows).then(|| c + cols)].into_iter().flatten()
}

/// The outline without the steps of the cells.
fn smooth(ring: &[[f32; 2]], cell: f32) -> Vec<[f32; 2]> {
    let far = (0..ring.len()).max_by(|a, b| {
        let d = |k: usize| (ring[k][0] - ring[0][0]).hypot(ring[k][1] - ring[0][1]);
        d(*a).total_cmp(&d(*b))
    }).unwrap_or(0);
    let mut out = crate::analysis::simplify(&ring[..=far], cell * 0.75);
    let back: Vec<[f32; 2]> = ring[far..].iter().chain(ring.first()).copied().collect();
    out.pop();
    out.extend(crate::analysis::simplify(&back, cell * 0.75));
    out.pop();
    if out.len() < 3 {
        return ring.to_vec();
    }
    // Corners are cut a little, never outwards of the outline by more than a cell.
    let n = out.len();
    (0..n).flat_map(|k| {
        let (a, b) = (out[k], out[(k + 1) % n]);
        let l = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
        let t = (cell / l).min(0.3);
        [[a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t], [b[0] - (b[0] - a[0]) * t, b[1] - (b[1] - a[1]) * t]]
    }).collect()
}
