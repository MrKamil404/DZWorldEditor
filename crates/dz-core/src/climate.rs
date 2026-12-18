//! The climate of a map, shared by the Biomes generator (which biome goes where) and the
//! Realistic terrain generator (how hard the rain wears the ground).
//!
//! Rain comes with the wind. Air that blows in from the sea is full of water. Where it has to
//! rise over hills it cools and loses that water as rain, so the slopes that face the wind are
//! wet. Behind a range the air comes down dry: the "rain shadow". A little rain falls
//! everywhere along the way too, so the land far from the sea is drier.
//!
//! [`relative_rain`] follows the air across the map, cell by cell from the side the wind comes
//! from, and gives the rain of each place against the mean rain of the land (1 is the mean).
use crate::terrain::Heightmap;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// The climate of a map.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Climate {
    /// Mean temperature of a year at the sea level in the middle of the map, °C.
    pub temperature: f32,
    /// How much colder it gets every 100 m up, °C.
    pub drop_per_100m: f32,
    /// How much colder the cold side of the map is than the opposite one, °C.
    pub north_south: f32,
    /// Where the cold side is, in degrees from north.
    pub cold_side: f32,
    /// 0 desert to 1 swamp.
    pub moisture: f32,
    /// How much wetter it is near water and in valleys, 0 to 1.
    pub water: f32,
    pub valleys: f32,
    /// Where the rainy wind comes from, in degrees from north (270 is from the west).
    pub wind_from: f32,
    /// How much the wind and the hills share out the rain, 0 to 1: wet slopes facing the wind,
    /// dry land behind the ranges. 0 leaves the rain even, as before there was any.
    pub rain_shadow: f32,
}

impl Default for Climate {
    fn default() -> Self {
        Self { temperature: 9.0, drop_per_100m: 1.2, north_south: 5.0, cold_side: 0.0, moisture: 0.5, water: 0.5, valleys: 0.5, wind_from: 270.0, rain_shadow: 0.0 }
    }
}

/// Metres of rise over which the air loses about two thirds of its water.
const RISE_FOR_RAIN: f32 = 450.0;
/// Metres of flat land over which it loses about two thirds of its water.
const RUN_FOR_RAIN: f32 = 60_000.0;
/// Metres of sea over which dry air takes up two thirds of the water it can hold.
const SEA_FOR_WATER: f32 = 15_000.0;

/// The rain of each vertex of `h` against the mean rain of its land, shared out by the wind
/// and the hills as [`Climate::rain_shadow`] says. `None` when it is 0 and rain is even.
pub fn relative_rain(h: &Heightmap, sea: f32, c: &Climate) -> Option<Vec<f32>> {
    if c.rain_shadow <= 0.0 {
        return None;
    }
    let raw = orographic_rain(h, sea, c.wind_from);
    let land: Vec<f32> = raw.iter().zip(&h.data).filter(|(_, v)| **v >= sea).map(|(r, _)| *r).collect();
    let mean = if land.is_empty() { 1.0 } else { land.iter().sum::<f32>() / land.len() as f32 }.max(1e-9);
    let s = c.rain_shadow.clamp(0.0, 1.0);
    Some(raw.par_iter().map(|r| (1.0 + s * (r / mean - 1.0)).max(0.05)).collect())
}

/// The rain that falls on each vertex of `h` from air blowing in from `wind_from` degrees, in
/// parts of the water the air brings in.
fn orographic_rain(h: &Heightmap, sea: f32, wind_from: f32) -> Vec<f32> {
    let (cols, rows, cell) = (h.cols, h.rows, h.cell);
    let n = cols * rows;
    // The way the wind blows, in cells.
    let (s, co) = wind_from.to_radians().sin_cos();
    let (wx, wz) = (-s, -co);
    // Cells in the order the air reaches them.
    let mut order: Vec<u32> = (0..n as u32).collect();
    let along = |c: u32| (c as usize % cols) as f32 * wx + (c as usize / cols) as f32 * wz;
    order.par_sort_unstable_by(|a, b| along(*a).total_cmp(&along(*b)));
    // The air at each vertex comes from two cells upwind; all four vertices round that point
    // lie earlier in the order, so their water is known.
    const BACK: f32 = 2.0;
    let step = BACK * cell;
    let ground = |c: usize| h.data[c].max(sea);
    let mut water = vec![1.0f32; n];
    let mut rain = vec![0.0f32; n];
    for &c in &order {
        let c = c as usize;
        let (i, j) = ((c % cols) as f32, (c / cols) as f32);
        let (x, z) = (i - wx * BACK, j - wz * BACK);
        if x < 0.0 || z < 0.0 || x > (cols - 1) as f32 || z > (rows - 1) as f32 {
            // Air from beyond the map is full.
            water[c] = 1.0;
            continue;
        }
        let (i0, j0) = (x.floor() as usize, z.floor() as usize);
        let (i1, j1) = ((i0 + 1).min(cols - 1), (j0 + 1).min(rows - 1));
        let (u, v) = (x - i0 as f32, z - j0 as f32);
        let mix = |f: &dyn Fn(usize) -> f32| {
            f(j0 * cols + i0) * (1.0 - u) * (1.0 - v) + f(j0 * cols + i1) * u * (1.0 - v) + f(j1 * cols + i0) * (1.0 - u) * v + f(j1 * cols + i1) * u * v
        };
        let q = mix(&|k| water[k]);
        let up = mix(&|k| ground(k));
        if h.data[c] < sea {
            // Over the sea the air takes up water again.
            water[c] = q + (1.0 - q) * (1.0 - (-step / SEA_FOR_WATER).exp());
            continue;
        }
        let rise = (ground(c) - up).max(0.0);
        let falls = q * (1.0 - (-(step / RUN_FOR_RAIN + rise / RISE_FOR_RAIN)).exp());
        water[c] = q - falls;
        rain[c] = falls / step;
    }
    // Rain drifts a little with the wind and the clouds, so it does not follow every gully.
    blur(&rain, cols, rows, 3)
}

/// The mean over a square of `2 r + 1` cells round each cell.
fn blur(v: &[f32], cols: usize, rows: usize, r: usize) -> Vec<f32> {
    let mut across = vec![0.0f32; v.len()];
    across.par_chunks_mut(cols).enumerate().for_each(|(j, out)| {
        for (i, o) in out.iter_mut().enumerate() {
            let (a, b) = (i.saturating_sub(r), (i + r).min(cols - 1));
            *o = (a..=b).map(|k| v[j * cols + k]).sum::<f32>() / (b - a + 1) as f32;
        }
    });
    let mut out = vec![0.0f32; v.len()];
    out.par_chunks_mut(cols).enumerate().for_each(|(j, o)| {
        let (a, b) = (j.saturating_sub(r), (j + r).min(rows - 1));
        for (i, x) in o.iter_mut().enumerate() {
            *x = (a..=b).map(|k| across[k * cols + i]).sum::<f32>() / (b - a + 1) as f32;
        }
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A ridge running north to south in the middle of a map of land, 200 cells of 20 m.
    fn ridge() -> Heightmap {
        let mut h = Heightmap::new(200, 200, 20.0, 0.0);
        for j in 0..200 {
            for i in 0..200 {
                let d = (i as f32 - 100.0).abs();
                h.set(i, j, 20.0 + (600.0 - d * 12.0).max(0.0));
            }
        }
        h
    }

    #[test]
    fn even_rain_without_a_rain_shadow() {
        assert!(relative_rain(&ridge(), 0.0, &Climate::default()).is_none());
    }

    #[test]
    fn the_slope_facing_the_wind_is_wetter_than_the_one_behind() {
        let h = ridge();
        let c = Climate { rain_shadow: 1.0, wind_from: 270.0, ..Default::default() };
        let rain = relative_rain(&h, 0.0, &c).unwrap();
        let at = |i: usize| rain[100 * 200 + i];
        // West of the crest the air rises, east of it it comes down dry.
        assert!(at(80) > 1.5 * at(120), "{} {}", at(80), at(120));
        assert!(at(80) > 1.0 && at(120) < 1.0);
        // The wind from the east turns it round.
        let east = relative_rain(&h, 0.0, &Climate { wind_from: 90.0, ..c }).unwrap();
        assert!(east[100 * 200 + 120] > east[100 * 200 + 80]);
    }

    #[test]
    fn half_a_rain_shadow_shares_out_half_as_much() {
        let h = ridge();
        let full = relative_rain(&h, 0.0, &Climate { rain_shadow: 1.0, ..Default::default() }).unwrap();
        let half = relative_rain(&h, 0.0, &Climate { rain_shadow: 0.5, ..Default::default() }).unwrap();
        let k = 100 * 200 + 80;
        assert!(((half[k] - 1.0) * 2.0 - (full[k] - 1.0)).abs() < 1e-3);
    }

    #[test]
    fn a_climate_of_an_older_project_reads_with_even_rain() {
        let c: Climate = serde_json::from_str(r#"{"temperature":12.0,"drop_per_100m":1.0,"north_south":0.0,"cold_side":0.0,"moisture":0.4,"water":0.5,"valleys":0.5}"#).unwrap();
        assert_eq!(c.rain_shadow, 0.0);
        assert_eq!(c.temperature, 12.0);
    }
}
