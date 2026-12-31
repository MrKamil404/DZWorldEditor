//! Where a place can lie: level, dry ground, rather in valleys and by the water than on ridges.
use super::{PlacesGen, Survey};
use crate::analysis::{Needs, TerrainMaps};
use crate::terrain::Heightmap;

/// Metres between two spots a place could stand at.
const STRIDE: f32 = 48.0;
/// Metres above the sea, and from inland water, that count as dry.
const ABOVE_SEA: f32 = 2.5;
const FROM_WATER: f32 = 20.0;

/// The land of a map as the search for places sees it.
pub struct Land {
    cols: usize,
    rows: usize,
    cell: f32,
    sea: f32,
    height: Heightmap,
    /// Sums over all cells to the south-west: ground that can be built on, and its slope.
    level: Vec<f64>,
    slope: Vec<f64>,
    maps: TerrainMaps,
    top: f32,
    area_m2: f32,
}

/// A spot with how good it is; more is better.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub pos: [f32; 2],
    pub score: f32,
    /// Share of the ground of the place that can be built on.
    pub share: f32,
}

impl Land {
    pub fn read(survey: &Survey, g: &PlacesGen) -> Land {
        let sea = survey.sea;
        let maps = TerrainMaps::of(&survey.height, sea, &survey.marks, Needs { hollow: true, water: true, ..Default::default() }, 600.0);
        let height = crate::analysis::downsample(&survey.height, crate::analysis::MAX_SIDE);
        let (cols, rows, cell) = (height.cols, height.rows, height.cell);
        // Slope over a stretch as long as a plot, so a ditch does not count as a hillside.
        let step = ((24.0 / cell).round() as usize).max(1);
        let most = g.max_slope.to_radians().tan();
        let (mut level, mut slope) = (vec![0.0f64; (cols + 1) * (rows + 1)], vec![0.0f64; (cols + 1) * (rows + 1)]);
        let mut area_m2 = 0.0f32;
        for j in 0..rows {
            let (mut a, mut b) = (0.0, 0.0);
            for i in 0..cols {
                let k = j * cols + i;
                let inside = survey.area.is_empty() || crate::planner::in_polygons(&survey.area, [i as f32 * cell, j as f32 * cell]);
                let at = |i: usize, j: usize| height.at(i.min(cols - 1), j.min(rows - 1));
                let run = |a: usize, b: usize| (b - a).max(1) as f32 * cell;
                let (x0, x1, y0, y1) = (i.saturating_sub(step), (i + step).min(cols - 1), j.saturating_sub(step), (j + step).min(rows - 1));
                let s = ((at(x1, j) - at(x0, j)) / run(x0, x1)).hypot((at(i, y1) - at(i, y0)) / run(y0, y1));
                if inside && height.data[k] > sea {
                    area_m2 += cell * cell;
                }
                let dry = inside && height.data[k] > sea + ABOVE_SEA && maps.water_dist.get(k).is_none_or(|d| *d > FROM_WATER);
                a += f64::from(u8::from(dry && s <= most));
                b += s as f64;
                let to = (j + 1) * (cols + 1) + i + 1;
                level[to] = level[to - cols - 1] + a;
                slope[to] = slope[to - cols - 1] + b;
            }
        }
        let top = height.data.iter().copied().fold(sea + 1.0, f32::max);
        Land { cols, rows, cell, sea, height, level, slope, maps, top, area_m2 }
    }

    /// Square metres of the map (or chosen shape) that lie above the sea.
    pub fn area(&self) -> f32 {
        self.area_m2
    }

    /// Share of the ground within `r` metres that can be built on, and its mean slope.
    pub fn round(&self, p: [f32; 2], r: f32) -> (f32, f32) {
        // A square as large as the circle.
        let half = ((r * 0.886 / self.cell).round() as i64).max(1);
        let (i, j) = ((p[0] / self.cell).round() as i64, (p[1] / self.cell).round() as i64);
        let x = |v: i64| v.clamp(0, self.cols as i64) as usize;
        let y = |v: i64| v.clamp(0, self.rows as i64) as usize;
        let (x0, x1, y0, y1) = (x(i - half), x(i + half + 1), y(j - half), y(j + half + 1));
        let sum = |v: &[f64]| { let at = |x: usize, y: usize| v[y * (self.cols + 1) + x]; at(x1, y1) - at(x0, y1) - at(x1, y0) + at(x0, y0) };
        // Ground past the edge of the map counts as ground that cannot be built on.
        let all = ((2 * half + 1) * (2 * half + 1)) as f64;
        let inside = ((x1 - x0) * (y1 - y0)).max(1) as f64;
        ((sum(&self.level) / all) as f32, (sum(&self.slope) / inside) as f32)
    }

    /// The spots for a place of radius `r`, the best first. `least` is the share of its ground
    /// that has to be fit for building; `draw` adds a little chance to each spot.
    pub fn spots(&self, g: &PlacesGen, r: f32, least: f32, mut draw: impl FnMut() -> f32) -> Vec<Spot> {
        let size = (self.cols as f32 * self.cell, self.rows as f32 * self.cell);
        let edge = r + g.border;
        let mut out = Vec::new();
        let mut z = edge;
        while z < size.1 - edge {
            let mut x = edge;
            while x < size.0 - edge {
                let (chance, pos) = (draw(), [x, z]);
                x += STRIDE;
                let (i, j) = ((pos[0] / self.cell) as usize, (pos[1] / self.cell) as usize);
                let k = j.min(self.rows - 1) * self.cols + i.min(self.cols - 1);
                // The middle itself stands on dry, even ground.
                let (here, _) = self.round(pos, 45.0);
                if here < 0.8 {
                    continue;
                }
                let (share, slope) = self.round(pos, r);
                if share < least {
                    continue;
                }
                let water = self.maps.water_dist.get(k).map_or(0.0, |d| (-(d - r).max(0.0) / 500.0).exp());
                let hollow = self.maps.hollow.get(k).map_or(0.0, |h| (h / 25.0).clamp(-1.0, 1.0));
                let up = (self.height.data[k] - self.sea) / (self.top - self.sea);
                let score = share * 1.6 - slope * 5.0 + water * g.water + hollow * g.valleys * 0.7 - up * g.valleys * 0.5 + chance * 0.45;
                out.push(Spot { pos, score, share });
            }
            z += STRIDE;
        }
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }
}
