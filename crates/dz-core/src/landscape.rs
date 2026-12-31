//! Generators of whole landscapes: coasts with beaches and stones, cliffs of rock on steep
//! slopes, fields in strips, and the verges of roads with their bushes and signs.
//!
//! Each gives objects and a new surface mask (what changed becomes the generator's mask
//! modifier); the coast can also shape the ground of its beaches.
use crate::analysis::TerrainMaps;
use crate::gen::slope_angles;
use crate::library::ObjectSet;
use crate::modules::{Picker, Spacing};
use crate::noise::Perlin;
use crate::objects::Obj;
use crate::satgen::{FieldLook, Plot};
use crate::shapes::PolygonIndex;
use crate::terrain::Heightmap;
use crate::world::World;
use crate::Job;
use anyhow::Result;
use rand::{rngs::StdRng, Rng, SeedableRng};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// The surface layer called `name`, or else the first whose name holds one of `guesses`.
pub fn find_layer(w: &World, name: &str, guesses: &[&str]) -> Option<u8> {
    if !name.is_empty() {
        return w.layer_index(name).map(|i| i as u8);
    }
    w.layers.iter().position(|l| {
        let n = l.name.to_ascii_lowercase();
        guesses.iter().any(|g| n.contains(g))
    }).map(|i| i as u8)
}

/// Paints the mask where `pick` gives a layer for the pixel's world x and z.
fn paint_mask(w: &World, pick: impl Fn(f32, f32) -> Option<u8> + Sync) -> Vec<u8> {
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let mut out = w.mask.data.clone();
    out.par_chunks_mut(mw).enumerate().for_each(|(y, row)| {
        let z = (1.0 - (y as f32 + 0.5) / mh as f32) * size;
        for (x, v) in row.iter_mut().enumerate() {
            if let Some(l) = pick((x as f32 + 0.5) / mw as f32 * size, z) {
                *v = l;
            }
        }
    });
    out
}

/// The mask with `layer` painted inside the polygons.
pub fn polygons_mask(w: &World, polygons: &[Vec<[f32; 2]>], layer: u8) -> Vec<u8> {
    let boxes: Vec<[f32; 4]> = polygons.iter().map(|p| p.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, q| [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])])).collect();
    paint_mask(w, |x, z| {
        polygons.iter().zip(&boxes).any(|(p, b)| x >= b[0] && x <= b[2] && z >= b[1] && z <= b[3] && crate::shapes::point_in_polygon(p, x, z)).then_some(layer)
    })
}

/// The pixels of a mask modifier that paints each layer inside its polygons, later ones over
/// earlier ones. Only the pixels round each polygon are looked at, so thousands of small ones
/// are quick.
pub fn polygon_tiles(w: &World, paint: &[(u8, &[Vec<[f32; 2]>])]) -> HashMap<crate::maskmod::Key, crate::maskmod::Tile> {
    use crate::maskmod::{NONE, TILE};
    let (mw, mh, size) = (w.mask.width, w.mask.height, w.meta.size_m());
    let (sx, sz) = (mw as f32 / size, mh as f32 / size);
    let mut tiles: HashMap<crate::maskmod::Key, Vec<u8>> = HashMap::new();
    let mut xs: Vec<f32> = Vec::new();
    for (layer, polygons) in paint {
        for p in polygons.iter().filter(|p| p.len() > 2) {
            let b = p.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, q| {
                [b[0].min(q[0]), b[1].min(q[1]), b[2].max(q[0]), b[3].max(q[1])]
            });
            let (x0_b, x1_b) = ((b[0] * sx).floor().max(0.0) as usize, (b[2] * sx).ceil().clamp(0.0, mw as f32) as usize);
            let (y0, y1) = (((size - b[3]) * sz).floor().max(0.0) as usize, ((size - b[1]) * sz).ceil().clamp(0.0, mh as f32) as usize);
            if x0_b >= x1_b || y0 >= y1 {
                continue;
            }
            let n = p.len();
            for y in y0..y1 {
                let z = size - (y as f32 + 0.5) / sz;
                xs.clear();
                let mut prev = p[n - 1];
                for &cur in p {
                    let (az, bz) = (prev[1], cur[1]);
                    if (az > z) != (bz > z) {
                        let t = (z - az) / (bz - az);
                        xs.push(prev[0] + (cur[0] - prev[0]) * t);
                    }
                    prev = cur;
                }
                if xs.len() < 2 {
                    continue;
                }
                xs.sort_unstable_by(|a, b| a.total_cmp(b));
                let ty = (y / TILE) as u16;
                let row_off = (y % TILE) * TILE;
                for pair in xs.chunks_exact(2) {
                    let ix0 = (pair[0] * sx - 0.5).ceil().max(x0_b as f32) as usize;
                    let ix1 = ((pair[1] * sx - 0.5).ceil().max(0.0) as usize).min(x1_b);
                    let mut x = ix0;
                    while x < ix1 {
                        let tx = (x / TILE) as u16;
                        let run_end = (((tx as usize) + 1) * TILE).min(ix1);
                        let tile = tiles.entry((tx, ty)).or_insert_with(|| vec![NONE; TILE * TILE]);
                        let lx0 = x % TILE;
                        let lx1 = lx0 + (run_end - x);
                        tile[row_off + lx0..row_off + lx1].fill(*layer);
                        x = run_end;
                    }
                }
            }
        }
    }
    tiles.into_iter().map(|(k, t)| (k, std::sync::Arc::new(t))).collect()
}

/// A little noise that moves an edge by up to `metres`.
fn ragged(noise: &Perlin, x: f32, z: f32, metres: f32) -> f32 {
    if metres <= 0.0 {
        return 0.0;
    }
    noise.fbm(x / (metres * 3.0), z / (metres * 3.0), 3, 0.5, 2.0) * metres
}

fn in_area(area: Option<&PolygonIndex>, x: f32, z: f32) -> bool {
    area.is_none_or(|a| a.contains(x, z))
}

// ---------------------------------------------------------------- coast

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CoastGen {
    /// Surface of beaches and of shallow sea floor; empty takes a layer named like sand.
    pub sand: String,
    /// Surface of steep shores; empty takes a layer named like rock.
    pub rock: String,
    /// How far inland beaches reach from the water, in metres, and how high above the sea.
    pub width: f32,
    pub max_height: f32,
    /// Shores steeper than this, in degrees, are rock rather than beach.
    pub cliff_slope: f32,
    /// Stones and driftwood along the water, per hectare of beach.
    pub objects: ObjectSet,
    pub density: f32,
    /// The ground of the beaches is laid to a gentle slope.
    pub shape: bool,
    pub beach_slope: f32,
    /// How ragged the edge of the beach is, in metres.
    pub edge_noise: f32,
    pub seed: u64,
}

impl Default for CoastGen {
    fn default() -> Self {
        let stones = ["stone1", "stone2", "stone3", "stone4", "stone5"].iter().map(|s| (format!("dz\\rocks\\{s}.p3d"), 1.0)).collect();
        Self {
            sand: String::new(), rock: String::new(), width: 28.0, max_height: 3.5, cliff_slope: 32.0,
            objects: ObjectSet { models: stones, scale_min: 0.5, scale_max: 1.4, align: true, ..Default::default() },
            density: 6.0, shape: true, beach_slope: 4.0, edge_noise: 8.0, seed: 1,
        }
    }
}

/// The surface of the beaches: the one chosen, or one named like sand, or else like gravel.
pub fn coast_sand(w: &World, g: &CoastGen) -> Option<u8> {
    find_layer(w, &g.sand, &["sand", "beach"]).or_else(|| if g.sand.is_empty() { find_layer(w, "", &["gravel", "pebble", "shingle"]) } else { None })
}

/// The mask with beaches, shallow sea floor and rocky shores painted.
pub fn coast_mask(w: &World, g: &CoastGen, maps: &TerrainMaps, area: Option<&PolygonIndex>) -> Vec<u8> {
    let sand = coast_sand(w, g);
    let rock = find_layer(w, &g.rock, &["rock", "stone", "cliff"]);
    let sea = w.meta.sea_level;
    let noise = Perlin::new(g.seed);
    paint_mask(w, |x, z| {
        if !in_area(area, x, z) {
            return None;
        }
        let h = w.height.sample(x, z);
        let edge = ragged(&noise, x, z, g.edge_noise);
        if h < sea {
            // The floor of shallow water near the shore.
            return (h > sea - 4.0 + edge * 0.2).then_some(sand).flatten();
        }
        let d = maps.water_dist_at(x, z) + edge;
        let slope = w.height.slope(x, z);
        if slope >= g.cliff_slope && d <= g.width * 2.0 && h <= sea + g.max_height * 6.0 {
            rock
        } else if d <= g.width && h <= sea + g.max_height + edge * 0.1 {
            sand
        } else {
            None
        }
    })
}

/// Stones and driftwood along the water's edge.
pub fn coast_objects(w: &mut World, g: &CoastGen, maps: &TerrainMaps, area: Option<&PolygonIndex>, job: &Job) -> Result<Vec<Obj>> {
    let picker = Picker::new(w, &g.objects)?;
    let mut rng = StdRng::seed_from_u64(g.seed);
    let sea = w.meta.sea_level;
    let mut spacing = Spacing::new(2.0);
    let mut out = Vec::new();
    let cell = maps.cell;
    let per_cell = g.density * cell * cell / 10_000.0;
    for j in 0..maps.rows {
        if j % 64 == 0 {
            job.check()?;
            job.set_progress(j as f32 / maps.rows as f32);
        }
        for i in 0..maps.cols {
            let d = maps.water_dist[j * maps.cols + i];
            if d <= 0.0 || d > g.width * 0.6 {
                continue;
            }
            // Most stones lie close to the water.
            let k = per_cell * (1.0 - d / (g.width * 0.6)) * 2.0;
            let mut n = k.floor() as usize + (rng.gen::<f32>() < k.fract()) as usize;
            while n > 0 {
                n -= 1;
                let (x, z) = ((i as f32 + rng.gen::<f32>()) * cell, (j as f32 + rng.gen::<f32>()) * cell);
                if !in_area(area, x, z) || w.height.sample(x, z) < sea - 0.3 || !spacing.claim(x, z) {
                    continue;
                }
                let model = picker.model(&mut rng);
                let mut o = picker.object(w, &mut rng, model, x, z, None);
                // Half in the sand.
                o.elevation = -0.15 * o.scale;
                out.push(o);
            }
        }
    }
    Ok(out)
}

/// Lays the ground of beaches to a gentle slope rising from the water.
pub fn coast_heights(h: &mut Heightmap, sea: f32, g: &CoastGen) {
    let maps = TerrainMaps::sea(h, sea);
    let rise = g.beach_slope.to_radians().tan();
    let cell = h.cell;
    let cols = h.cols;
    h.data.par_chunks_mut(cols).enumerate().for_each(|(j, row)| {
        for (i, v) in row.iter_mut().enumerate() {
            if *v < sea || *v > sea + g.max_height * 3.0 {
                continue;
            }
            let d = maps.water_dist_at(i as f32 * cell, j as f32 * cell);
            if d >= g.width {
                continue;
            }
            let target = sea + 0.15 + d * rise;
            // Full near the water, fading out at the back of the beach.
            let t = 1.0 - smooth(g.width * 0.5, g.width, d);
            *v += (target - *v) * t;
        }
    });
}

fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------- cliffs

fn default_cliff_slope_align() -> f32 {
    0.65
}
fn default_cliff_random_tilt() -> f32 {
    8.0
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct CliffGen {
    pub objects: ObjectSet,
    /// Slopes at least this steep, in degrees, get rocks.
    pub min_slope: f32,
    /// Rocks per hectare of steep ground.
    pub density: f32,
    pub min_distance: f32,
    /// How deep each rock is sunk into the slope, as a share of its size.
    pub sink: f32,
    /// How strongly rocks tilt to follow the terrain normal (0 = upright, 1 = flush with slope).
    #[serde(default = "default_cliff_slope_align")]
    pub slope_align: f32,
    /// Random pitch and roll variation in degrees, so neighbouring rocks do not share one angle.
    #[serde(default = "default_cliff_random_tilt")]
    pub random_tilt: f32,
    /// Surface painted under the rocks; empty takes a layer named like rock.
    pub surface: String,
    pub seed: u64,
}

impl Default for CliffGen {
    fn default() -> Self {
        let rocks = ["rock_monolith1", "rock_monolith2", "rock_monolith3", "rock_wallh1", "rock_wallh2", "rock_wallh3", "rock_spike1", "rock_apart1"].iter().map(|s| (format!("dz\\rocks\\{s}.p3d"), 1.0)).collect();
        Self { objects: ObjectSet { models: rocks, scale_min: 0.6, scale_max: 1.3, align: false, ..Default::default() }, min_slope: 38.0, density: 12.0, min_distance: 9.0, sink: 0.55, slope_align: default_cliff_slope_align(), random_tilt: default_cliff_random_tilt(), surface: String::new(), seed: 1 }
    }
}

/// Measured `(width_x, height_y, depth_z)` in metres of the vanilla DayZ rock models (visual
/// LOD 0). All of them keep their pivot at the mesh centre (`y ≈ -height_y / 2 .. +height_y / 2`).
/// Used so cliff placement embeds each rock according to its own size and runs long walls along
/// the slope contour, matching how Chernarus and Livonia place them.
fn rock_dims(model_path: &str) -> [f32; 3] {
    let low = model_path.to_ascii_lowercase();
    let stem = low.rsplit('\\').next().unwrap_or(&low).trim_end_matches(".p3d");
    let stem = stem
        .replace("_bright_", "_")
        .replace("_sand_", "_")
        .trim_end_matches("_snow")
        .trim_end_matches("_int")
        .to_string();
    match stem.as_str() {
        "rock_wallh1" => [25.4, 28.3, 69.8],
        "rock_wallh2" => [26.2, 28.0, 70.3],
        "rock_wallh3" => [27.4, 13.4, 12.4],
        "rock_wallh4" => [13.4, 8.3, 13.3],
        "rock_wallh5" => [23.7, 12.4, 16.7],
        "rock_wallh6" => [19.7, 8.9, 15.5],
        "rock_wallh7_long" => [45.7, 22.9, 18.6],
        "rock_wallh7_round" => [26.8, 30.3, 18.3],
        "rock_wallh7_tall" => [31.8, 44.6, 19.2],
        "rock_wallv" => [43.5, 79.2, 39.1],
        "rock_monolith1" => [18.5, 19.5, 27.8],
        "rock_monolith2" => [10.8, 10.1, 14.0],
        "rock_monolith3" => [9.9, 5.4, 11.0],
        "rock_monolith4" => [7.9, 5.1, 10.6],
        "rock_monolith5" => [8.8, 7.3, 16.0],
        "rock_spike1" => [19.6, 27.0, 22.0],
        "rock_spike2" => [15.6, 14.0, 15.0],
        "rock_spike3" => [10.3, 11.4, 11.4],
        "rock_spike4" => [23.3, 18.3, 19.8],
        "rock_apart1" => [12.8, 8.1, 13.7],
        "rock_apart2" => [9.5, 4.9, 8.2],
        "rock_lava_boulder1" => [20.0, 9.0, 33.0],
        "rock_lava_boulder2" => [11.5, 7.4, 18.3],
        "rock_lava_boulder3" => [11.6, 9.2, 12.5],
        "rock_lava_boulder4" => [11.0, 6.0, 9.9],
        _ => [12.0, 10.0, 12.0],
    }
}

/// Rocks on the steep slopes, oriented along the contour and embedded according to their size.
pub fn cliff_objects(w: &mut World, g: &CliffGen, area: Option<&PolygonIndex>, bounds: [f32; 4], job: &Job) -> Result<Vec<Obj>> {
    let picker = Picker::new(w, &g.objects)?;
    let mut rng = StdRng::seed_from_u64(g.seed);
    let mut spacing = Spacing::new(g.min_distance);
    let cell = w.height.cell;
    let per_cell = g.density * cell * cell / 10_000.0;
    let (i0, j0) = ((bounds[0] / cell).floor().max(0.0) as usize, (bounds[1] / cell).floor().max(0.0) as usize);
    let (i1, j1) = (((bounds[2] / cell).ceil() as usize).min(w.height.cols - 1), ((bounds[3] / cell).ceil() as usize).min(w.height.rows - 1));
    let mut out = Vec::new();
    for j in j0..=j1 {
        if j % 64 == 0 {
            job.check()?;
            job.set_progress((j - j0) as f32 / (j1 - j0 + 1) as f32);
        }
        for i in i0..=i1 {
            let (x, z) = ((i as f32 + rng.gen::<f32>()) * cell, (j as f32 + rng.gen::<f32>()) * cell);
            let slope = w.height.slope(x, z);
            if slope < g.min_slope || rng.gen::<f32>() > per_cell * (1.0 + (slope - g.min_slope) / 20.0) || !in_area(area, x, z) || !spacing.claim(x, z) {
                continue;
            }
            let n = w.height.normal(x, z);
            let down = n[0].atan2(n[2]).to_degrees();
            let model = picker.model(&mut rng);
            let dims = w.objects.models.get(model as usize).map(|m| rock_dims(&m.path)).unwrap_or([12.0, 10.0, 12.0]);
            // Run elongated rock walls along the slope contour, matching Chernarus and Livonia:
            // models longer on Z turn sideways to the fall line; models longer on X face down/up.
            let yaw = if dims[2] > dims[0] * 1.3 {
                let side = if rng.gen_bool(0.5) { 90.0 } else { -90.0 };
                down + side + rng.gen_range(-20.0..20.0)
            } else if dims[0] > dims[2] * 1.3 {
                let face = if rng.gen_bool(0.5) { 0.0 } else { 180.0 };
                down + face + rng.gen_range(-20.0..20.0)
            } else {
                down + rng.gen_range(-25.0..25.0)
            };
            let mut o = picker.object(w, &mut rng, model, x, z, Some(yaw));
            // Tilt rocks naturally to follow the terrain normal in 3D, with gentle random variation
            // so neighbouring rocks do not share one identical angle. If the object set's legacy
            // `align` toggle is on, force full alignment.
            let effective_align = if g.objects.align { 1.0 } else { g.slope_align.clamp(0.0, 1.0) };
            let (sp, sr) = slope_angles(&w.height, x, z, o.yaw);
            let jt = g.random_tilt.max(0.0);
            o.pitch = (sp * effective_align + rng.gen_range(-jt..=jt)).clamp(-75.0, 75.0);
            o.roll = (sr * effective_align + rng.gen_range(-jt..=jt)).clamp(-75.0, 75.0);
            // In-game rock pivots sit at the mesh centre, so half_h is how far the rock reaches
            // below its origin. Embed proportionally to its height and slope, needing less extra
            // downhill embedding when the rock already tilts with the slope.
            let half_h = dims[1] * 0.5;
            let narrow_half = dims[0].min(dims[2]) * 0.5;
            let slope_tan = slope.to_radians().tan();
            let remaining_slope = (1.0 - effective_align * 0.7).clamp(0.3, 1.0);
            let slope_embed = narrow_half * slope_tan * 0.35 * remaining_slope;
            o.elevation = -(g.sink * 0.85 * half_h + slope_embed).clamp(0.0, half_h * 1.05) * o.scale;
            out.push(o);
        }
    }
    Ok(out)
}

/// The rock surface on the steep slopes.
pub fn cliff_mask(w: &World, g: &CliffGen, area: Option<&PolygonIndex>) -> Vec<u8> {
    let Some(rock) = find_layer(w, &g.surface, &["rock", "stone", "cliff"]) else { return w.mask.data.clone() };
    let noise = Perlin::new(g.seed ^ 0xc1);
    paint_mask(w, |x, z| (in_area(area, x, z) && w.height.slope(x, z) + ragged(&noise, x, z, 4.0) >= g.min_slope - 6.0).then_some(rock))
}

// ---------------------------------------------------------------- fields

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct FieldGen {
    /// Surfaces the strips are sown with, one chosen for each strip; empty takes layers named
    /// like fields.
    pub surfaces: Vec<String>,
    /// Surface of the narrow balks between strips; empty takes a layer named like grass.
    pub balk: String,
    /// Width of a strip in metres, from and to.
    pub min_width: f32,
    pub max_width: f32,
    pub balk_width: f32,
    /// Length of the fields a strip is cut into, from and to; 0 leaves the strips whole, as
    /// generators saved before 0.9.0 do.
    #[serde(default)]
    pub min_length: f32,
    #[serde(default)]
    pub max_length: f32,
    /// How many fields a polygon is cut into, about; the sizes above then only give their shape.
    /// 0 goes by the sizes.
    pub count: u32,
    /// Share of them that is made, 0 to 1; the rest of the ground stays as it is.
    pub amount: f32,
    /// Ground steeper than this is left out, in degrees; 0 takes any.
    pub max_slope: f32,
    /// Direction of the strips in degrees from north; `None` follows the longest side of each
    /// polygon, or its slope.
    pub angle: Option<f32>,
    /// Without a direction: the strips run across the slope, along its contours.
    pub contour: bool,
    /// How far the strips bend to one side (below 0 to the other), -1 to 1.
    pub bend: f32,
    /// How uneven the borders are, 0 to 1; straight in generators saved before 0.9.0.
    #[serde(default)]
    pub uneven: f32,
    /// How far the ends of the fields lean, in degrees.
    pub slant: f32,
    /// Hay bales and the like, per hectare, laid along the strips.
    pub objects: ObjectSet,
    pub density: f32,
    /// Whether the surface mask is painted.
    pub mask: bool,
    /// Whether each field paints multiple surfaces following the satellite's row lines instead of
    /// one surface per field. Off in generators saved before this option.
    #[serde(default)]
    pub multi_surface: bool,
    /// How much of each field uses the extra surfaces along the satellite's row lines, 0 to 1.
    #[serde(default = "default_multi_surface_amount")]
    pub multi_surface_amount: f32,
    /// How jagged and speckled (spray-like) the edges of the multi-surface line bands are, 0 to 1.
    #[serde(default)]
    pub multi_surface_spray: f32,
    /// Whether the satellite image is painted, with the fields of Chernarus; not in generators
    /// saved before 0.9.0.
    #[serde(default)]
    pub satellite: bool,
    /// 1 is as dark as the satellite of Chernarus.
    pub brightness: f32,
    /// The rest is for the satellite alone, see [`crate::satgen::FieldPaint`].
    pub look: FieldLook,
    pub rows: f32,
    pub variety: f32,
    pub turned: f32,
    pub hedges: f32,
    pub tracks: f32,
    pub seed: u64,
    /// How the satellite of the fields fades into the image round them.
    pub edge: crate::satgen::SoftEdge,
}

fn default_multi_surface_amount() -> f32 {
    0.5
}

impl Default for FieldGen {
    fn default() -> Self {
        let bales = vec![("dz\\structures\\industrial\\misc\\misc_haybale.p3d".to_string(), 3.0), ("dz\\structures\\industrial\\misc\\misc_haybale_decayed.p3d".to_string(), 1.0)];
        Self { surfaces: Vec::new(), balk: String::new(), min_width: 60.0, max_width: 180.0, balk_width: 2.5, min_length: 150.0, max_length: 400.0, count: 0, amount: 1.0, max_slope: 0.0, angle: None, contour: false, bend: 0.0, uneven: 0.2, slant: 0.0, objects: ObjectSet { models: bales, scale_min: 0.95, scale_max: 1.05, random_yaw: false, align: true, ..Default::default() }, density: 1.5, mask: true, multi_surface: false, multi_surface_amount: default_multi_surface_amount(), multi_surface_spray: 0.0, satellite: true, brightness: 1.0, look: FieldLook::Surface, rows: 1.0, variety: 1.0, turned: 0.15, hedges: 0.2, tracks: 0.2, seed: 1, edge: crate::satgen::SoftEdge { width_m: 12.0, ragged_m: 10.0 } }
    }
}

/// Ready layouts of fields, by name.
pub const FIELD_STYLES: [&str; 5] = ["Chernarus", "Narrow strips", "Large fields", "Patchwork", "Terraces on a slope"];

impl FieldGen {
    /// Takes the layout of one of [`FIELD_STYLES`]; the surfaces, bales, number of fields and
    /// seed stay.
    pub fn set_style(&mut self, style: usize) {
        let usual = Self::default();
        let keep = std::mem::take(self);
        *self = Self { surfaces: keep.surfaces, balk: keep.balk, objects: keep.objects, density: keep.density, mask: keep.mask, multi_surface: keep.multi_surface, multi_surface_amount: keep.multi_surface_amount, multi_surface_spray: keep.multi_surface_spray, satellite: keep.satellite, brightness: keep.brightness, count: keep.count, amount: keep.amount, max_slope: keep.max_slope, seed: keep.seed, edge: keep.edge, ..usual };
        match style {
            1 => (self.min_width, self.max_width, self.min_length, self.max_length, self.balk_width, self.turned, self.hedges, self.tracks, self.bend, self.variety) = (12.0, 35.0, 0.0, 0.0, 1.5, 0.0, 0.05, 0.1, 0.2, 1.5),
            2 => (self.min_width, self.max_width, self.min_length, self.max_length, self.balk_width, self.hedges, self.tracks, self.uneven) = (200.0, 400.0, 400.0, 900.0, 4.0, 0.15, 0.35, 0.1),
            3 => (self.min_width, self.max_width, self.min_length, self.max_length, self.turned, self.hedges, self.uneven, self.slant, self.variety, self.look) = (50.0, 110.0, 60.0, 160.0, 0.45, 0.35, 0.6, 12.0, 1.6, FieldLook::Mixed),
            4 => (self.min_width, self.max_width, self.min_length, self.max_length, self.contour, self.balk_width, self.turned, self.hedges, self.uneven) = (15.0, 40.0, 120.0, 350.0, true, 4.0, 0.0, 0.5, 0.5),
            _ => {}
        }
    }
}

/// How each polygon is cut into strips and these into fields: its direction, where its strips
/// start, each strip's far edge, and the far end and surface of each field along it.
struct Strips {
    ring: Vec<[f32; 2]>,
    /// Unit vector along the strips, and across them.
    along: [f32; 2],
    across: [f32; 2],
    start: f32,
    edges: Vec<(f32, Vec<(f32, u8)>)>,
    /// Where the strips start and end along them, and a number of its own for what is random.
    reach: [f32; 2],
    id: u32,
    warp: Warp,
    /// Fields that are not made, as strip and place in it.
    off: HashSet<(usize, usize)>,
}

/// How the strips bend: what is added to the straight distances across and along them.
struct Warp {
    /// Middle of the polygon across and along the strips, and half its length along them.
    middle: [f32; 2],
    half: f32,
    bend: f32,
    slant: f32,
    /// Metres the borders wander, over waves of a length.
    uneven: f32,
    wave: f32,
    noise: Perlin,
}

impl Warp {
    fn none(&self) -> bool {
        self.bend == 0.0 && self.slant == 0.0 && self.uneven == 0.0
    }
    /// Distances across and along the strips, as they bend.
    fn at(&self, x: f32, z: f32, u: f32, t: f32) -> (f32, f32) {
        if self.none() {
            return (u, t);
        }
        let s = (t - self.middle[1]) / self.half;
        let (mut a, mut b) = (u - self.bend * self.half * 0.5 * s * s, t + self.slant * (u - self.middle[0]));
        if self.uneven > 0.0 {
            a += self.noise.fbm(x / self.wave, z / self.wave, 3, 0.45, 2.0) * self.uneven;
            b += self.noise.fbm(z / self.wave + 31.7, x / self.wave - 11.3, 3, 0.45, 2.0) * self.uneven;
        }
        (a, b)
    }
}

/// The direction (from north, in radians) across the slope of a polygon; `None` on flat ground.
fn contour_of(w: &World, ring: &[[f32; 2]]) -> Option<f32> {
    let b = bounds_of(ring);
    let (mut along, mut cross, mut n) = (0.0f32, 0.0f32, 0);
    for j in 0..24 {
        for i in 0..24 {
            let (x, z) = (b[0] + (i as f32 + 0.5) / 24.0 * (b[2] - b[0]), b[1] + (j as f32 + 0.5) / 24.0 * (b[3] - b[1]));
            if crate::shapes::point_in_polygon(ring, x, z) {
                let g = w.height.normal(x, z);
                along += g[2] * g[2] - g[0] * g[0];
                cross += 2.0 * g[0] * g[2];
                n += 1;
            }
        }
    }
    (n > 0 && along.hypot(cross) / n as f32 > 1e-4).then(|| cross.atan2(along) * 0.5 + std::f32::consts::FRAC_PI_2)
}

/// West, south, east and north end.
fn bounds_of(ring: &[[f32; 2]]) -> [f32; 4] {
    ring.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// Spreads the bits of a number.
fn mixed(v: u32) -> u32 {
    let v = (v ^ (v >> 15)).wrapping_mul(0x2C1B_3C6D);
    let v = (v ^ (v >> 12)).wrapping_mul(0x297A_2D39);
    v ^ (v >> 15)
}

impl Strips {
    fn new(w: &World, ring: &[[f32; 2]], g: &FieldGen, layers: &[u8], rng: &mut StdRng) -> Option<Self> {
        let mut made = if g.count == 0 { Self::cut(w, ring, g, layers, 1.0, rng)? } else {
            // The size is tried until the number fits.
            let (start, mut scale) = (rng.clone(), 1.0f32);
            let mut best: Option<(usize, Self, StdRng)> = None;
            for _ in 0..16 {
                let mut r = start.clone();
                let s = Self::cut(w, ring, g, layers, scale, &mut r)?;
                let n = s.inside().len().max(1);
                let miss = n.abs_diff(g.count as usize);
                if best.as_ref().is_none_or(|b| miss < b.0) { best = Some((miss, s, r)); }
                if miss == 0 { break; }
                let k = n as f32 / g.count as f32;
                scale = (scale * if g.max_length > 0.0 { k.sqrt() } else { k }).clamp(0.02, 200.0);
            }
            let (_, s, r) = best?;
            *rng = r;
            s
        };
        if g.amount < 1.0 || g.max_slope > 0.0 {
            let mut all = made.inside();
            if g.max_slope > 0.0 {
                all.retain(|(key, sum, n)| {
                    let steep = w.height.slope(sum[0] / *n as f32, sum[1] / *n as f32) > g.max_slope;
                    if steep { made.off.insert(*key); }
                    !steep
                });
            }
            all.sort_by_key(|(key, ..)| mixed(made.name(key.0, key.1) ^ g.seed as u32));
            let amount = g.amount.clamp(0.0, 1.0);
            let keep = ((all.len() as f32 * amount).round() as usize).max((amount > 0.0) as usize);
            made.off.extend(all.iter().skip(keep).map(|a| a.0));
        }
        Some(made)
    }

    /// The fields that lie in the polygon, without slivers: their strip and place in it, with
    /// the sum of the points looked at in them and how many these were.
    #[allow(clippy::type_complexity)]
    fn inside(&self) -> Vec<((usize, usize), [f32; 2], u32)> {
        let b = bounds_of(&self.ring);
        let step = ((b[2] - b[0]).max(b[3] - b[1]) / 220.0).max(0.5);
        let mut found: std::collections::BTreeMap<(usize, usize), ([f32; 2], u32)> = Default::default();
        let mut z = b[1] + step * 0.5;
        while z < b[3] {
            let mut x = b[0] + step * 0.5;
            while x < b[2] {
                if crate::shapes::point_in_polygon(&self.ring, x, z) {
                    let (_, _, k, j) = self.place(x, z);
                    let f = found.entry((k, j)).or_default();
                    f.0 = [f.0[0] + x, f.0[1] + z];
                    f.1 += 1;
                }
                x += step;
            }
            z += step;
        }
        let mean = found.values().map(|f| f.1).sum::<u32>() as f32 / found.len().max(1) as f32;
        found.into_iter().filter(|(_, f)| f.1 as f32 > mean * 0.12).map(|(k, f)| (k, f.0, f.1)).collect()
    }

    /// Cuts a polygon, with the sizes of the settings times `scale`.
    fn cut(w: &World, ring: &[[f32; 2]], g: &FieldGen, layers: &[u8], scale: f32, rng: &mut StdRng) -> Option<Self> {
        if ring.len() < 3 || layers.is_empty() {
            return None;
        }
        let angle = match (g.angle, g.contour.then(|| contour_of(w, ring)).flatten()) {
            (Some(a), _) => a.to_radians(),
            (None, Some(a)) => a,
            (None, None) => {
                // The longest side.
                let mut best = (0.0, 0.0);
                for k in 0..ring.len() {
                    let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                    let len = (b[0] - a[0]).hypot(b[1] - a[1]);
                    if len > best.0 {
                        best = (len, (b[0] - a[0]).atan2(b[1] - a[1]));
                    }
                }
                best.1
            }
        };
        let along = [angle.sin(), angle.cos()];
        let across = [along[1], -along[0]];
        let straight = |p: [f32; 2]| (p[0] * across[0] + p[1] * across[1], p[0] * along[0] + p[1] * along[1]);
        let span = |points: &mut dyn Iterator<Item = (f32, f32)>| points.fold([f32::MAX, f32::MIN, f32::MAX, f32::MIN], |a, v| [a[0].min(v.0), a[1].max(v.0), a[2].min(v.1), a[3].max(v.1)]);
        let raw = span(&mut ring.iter().map(|p| straight(*p)));
        let width = (g.min_width.max(1.0) + g.max_width.max(g.min_width.max(1.0))) * 0.5 * scale;
        let warp = Warp {
            middle: [(raw[0] + raw[1]) * 0.5, (raw[2] + raw[3]) * 0.5],
            half: ((raw[3] - raw[2]) * 0.5).max(1.0),
            bend: g.bend.clamp(-1.0, 1.0),
            slant: g.slant.clamp(-60.0, 60.0).to_radians().tan(),
            uneven: g.uneven.clamp(0.0, 1.0) * width * 0.6,
            wave: width * 3.0,
            noise: Perlin::new(g.seed ^ 0xf1e1d),
        };
        // Bent, the far points need not be corners any more.
        let [start, end, near, far] = if warp.none() { raw } else {
            span(&mut (0..ring.len()).flat_map(|k| {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                (0..32).map(move |i| { let s = i as f32 / 32.0; [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s] })
            }).map(|p| { let (u, t) = straight(p); warp.at(p[0], p[1], u, t) }))
        };
        let reach = [near, far];
        // From a row of its own, so that strips without cuts stay as they were made before.
        let id = (ring[0][0] * 7.3) as i32 as u32 ^ ((ring[0][1] * 5.1) as i32 as u32).rotate_left(16);
        let mut cuts = StdRng::seed_from_u64(g.seed ^ 0xc075 ^ id as u64);
        let mut edges = Vec::new();
        let mut u = start;
        while u < end {
            u += rng.gen_range(g.min_width.max(1.0)..=g.max_width.max(g.min_width.max(1.0) + 0.01)) * scale;
            let mut surface = layers[rng.gen_range(0..layers.len())];
            let mut fields = Vec::new();
            if g.max_length > 0.0 {
                let (lo, hi) = (g.min_length.max(10.0) * scale, g.max_length.max(g.min_length.max(10.0) + 0.01) * scale);
                // The first one is cut short, so that the ends do not line up.
                let mut t = reach[0] + cuts.gen_range(lo * 0.3..=hi);
                // No short rest is left at the far end.
                while t < reach[1] - lo * 0.4 {
                    fields.push((t, surface));
                    surface = layers[cuts.gen_range(0..layers.len())];
                    t += cuts.gen_range(lo..=hi);
                }
            }
            fields.push((f32::MAX, surface));
            edges.push((u, fields));
        }
        Some(Strips { ring: ring.to_vec(), along, across, start, edges, reach, id, warp, off: HashSet::new() })
    }
    /// The field at a point: its surface, and how far it is from the nearest border with
    /// another one.
    fn at(&self, x: f32, z: f32) -> (u8, f32) {
        let p = self.plot(x, z);
        (p.surface, p.border_m)
    }
    /// The same with what its picture needs; the edge of the polygon counts as a border only in
    /// `edge_m`, which is left for [`Self::plot_to_edge`].
    fn plot(&self, x: f32, z: f32) -> Plot {
        let (u, t, k, j) = self.place(x, z);
        let lo = if k == 0 { self.start } else { self.edges[k - 1].0 };
        let (far, fields) = (self.edges[k].0, &self.edges[k].1);
        let (t0, t1) = (if j == 0 { f32::MIN } else { fields[j - 1].0 }, fields[j].0);
        let name = |a: usize, b: usize| self.name(a, b);
        let (border_m, border) = [(u - lo, name(k, 0)), (far - u, name(k + 1, 0)), (t - t0, name(k, j + 0x400)), (t1 - t, name(k, j + 0x401))].into_iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
        let (mu, mt) = ((lo + far) * 0.5, (t0.max(self.reach[0]) + t1.min(self.reach[1])) * 0.5);
        Plot {
            surface: fields[j].1,
            id: name(k, j) ^ 0x5bd1,
            border,
            border_m,
            edge_m: f32::MAX,
            rows: [t - mt, u - mu],
        }
    }
    /// A number for a field or a border.
    fn name(&self, strip: usize, place: usize) -> u32 {
        self.id ^ ((strip as u32) << 12 | place as u32).wrapping_mul(0x9E37_79B1)
    }
    /// Where a point lies across and along the strips, and its strip and field.
    fn place(&self, x: f32, z: f32) -> (f32, f32, usize, usize) {
        let (u, t) = self.warp.at(x, z, x * self.across[0] + z * self.across[1], x * self.along[0] + z * self.along[1]);
        let k = self.edges.partition_point(|e| e.0 < u).min(self.edges.len() - 1);
        let fields = &self.edges[k].1;
        (u, t, k, fields.partition_point(|f| f.0 < t).min(fields.len() - 1))
    }
    /// Whether a field is made at a point of the polygon.
    fn made(&self, x: f32, z: f32) -> bool {
        self.off.is_empty() || { let (_, _, k, j) = self.place(x, z); !self.off.contains(&(k, j)) }
    }
    /// Direction of the strip at a point, in degrees from north.
    fn yaw(&self, x: f32, z: f32) -> f32 {
        let s = (x * self.along[0] + z * self.along[1] - self.warp.middle[1]) / self.warp.half;
        let k = self.warp.bend * s;
        (self.along[0] + self.across[0] * k).atan2(self.along[1] + self.across[1] * k).to_degrees()
    }
    /// The field at a point in the polygon, with the distance to the edge of the polygon.
    fn plot_to_edge(&self, x: f32, z: f32) -> Plot {
        let mut p = self.plot(x, z);
        let mut side = 0;
        for k in 0..self.ring.len() {
            let (a, b) = (self.ring[k], self.ring[(k + 1) % self.ring.len()]);
            let (ab, ap) = ([b[0] - a[0], b[1] - a[1]], [x - a[0], z - a[1]]);
            let t = ((ap[0] * ab[0] + ap[1] * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
            let d = (ap[0] - ab[0] * t).hypot(ap[1] - ab[1] * t);
            if d < p.edge_m { (p.edge_m, side) = (d, k); }
        }
        if p.edge_m < p.border_m { (p.border_m, p.border) = (p.edge_m, self.id ^ (side as u32 + 1).wrapping_mul(0x85EB_CA77)); }
        p
    }
}

/// The surfaces of the strips: those chosen, or those named like fields, or else like grass
/// and soil.
pub fn field_layers(w: &World, g: &FieldGen) -> Vec<u8> {
    let named = |keys: &[&str]| -> Vec<u8> {
        w.layers.iter().enumerate().filter(|(_, l)| {
            let n = l.name.to_ascii_lowercase();
            keys.iter().any(|k| n.contains(k))
        }).map(|(i, _)| i as u8).collect()
    };
    let mut layers: Vec<u8> = g.surfaces.iter().filter_map(|n| w.layer_index(n).map(|i| i as u8)).collect();
    if layers.is_empty() {
        layers = named(&["field", "stubble", "crop", "farm", "wheat"]);
    }
    if layers.is_empty() {
        layers = named(&["grass_tall", "grass", "dirt", "soil"]);
    }
    layers
}

/// The strips of every field, in the order of `fields`.
fn field_strips(w: &World, g: &FieldGen, fields: &[Vec<[f32; 2]>]) -> Vec<Strips> {
    let layers = field_layers(w, g);
    let mut rng = StdRng::seed_from_u64(g.seed);
    fields.iter().filter_map(|f| Strips::new(w, f, g, &layers, &mut rng)).collect()
}

/// Picks a surface for a pixel in a multi-surface field from `base` and the other chosen strip
/// `layers`, following the satellite's row band noise `n` (roughly `-1..1`).
fn multi_surface_at(base: u8, layers: &[u8], n: f32, amount: f32) -> u8 {
    let count = layers.iter().filter(|&&l| l != base).count();
    if count == 0 || amount <= 0.0 {
        return base;
    }
    let pick = |idx: usize| layers.iter().copied().filter(|&l| l != base).nth(idx).unwrap_or(base);
    // Typical fBm strip noise sits around -0.55..0.55; lower amount leaves more of `base`.
    let t = (1.0 - amount.clamp(0.0, 1.0)) * 0.45;
    if count == 1 {
        if n > t { pick(0) } else { base }
    } else if n < -t {
        let half = count / 2;
        let span = (0.55 - t).max(0.05);
        let f = ((-t - n) / span).clamp(0.0, 0.9999);
        pick((f * half as f32) as usize)
    } else if n > t {
        let half = count / 2;
        let rest = count - half;
        let span = (0.55 - t).max(0.05);
        let f = ((n - t) / span).clamp(0.0, 0.9999);
        pick(half + (f * rest as f32) as usize)
    } else {
        base
    }
}

/// The fields painted in strips with balks between them.
pub fn field_mask(w: &World, g: &FieldGen, fields: &[Vec<[f32; 2]>]) -> Vec<u8> {
    let layers = field_layers(w, g);
    let strips = field_strips(w, g, fields);
    let balk = find_layer(w, &g.balk, &["grass", "meadow"]);
    let multi = g.multi_surface && layers.len() > 1 && g.multi_surface_amount > 0.0;
    let noise = multi.then(|| crate::satgen::field_noise(g.seed as u32));
    let index = PolygonIndex::of_rings(strips.iter().map(|s| &s.ring));
    paint_mask(w, |x, z| {
        let s = index.first(x, z).map(|k| &strips[k]).filter(|s| s.made(x, z))?;
        let p = s.plot(x, z);
        if p.border_m < g.balk_width * 0.5 {
            balk
        } else if let Some(noise) = &noise {
            let mut n = crate::satgen::field_strip_noise(noise, &p, g.seed as u32, g.turned);
            if g.multi_surface_spray > 0.0 {
                // Medium clumps plus fine specks scatter the edges of each band like a spray.
                let clump = noise.fbm(x / 5.5 + 19.3, z / 5.5 - 7.1, 2, 0.55, 2.1);
                let speck = noise.get(x / 1.8 - 41.7, z / 1.8 + 13.9);
                n += (clump * 0.7 + speck * 0.35) * g.multi_surface_spray.clamp(0.0, 1.0) * 0.45;
            }
            Some(multi_surface_at(p.surface, &layers, n, g.multi_surface_amount))
        } else {
            Some(p.surface)
        }
    })
}

/// The same fields painted into a satellite image of `width` × `height` pixels, and how many
/// pieces of the satellite of Chernarus they are made of could not be read from `root`.
pub fn field_satellite(w: &World, root: &std::path::Path, g: &FieldGen, fields: &[Vec<[f32; 2]>], width: usize, height: usize, job: &crate::Job) -> (HashMap<crate::satmod::Key, crate::satmod::Tile>, usize) {
    let strips = field_strips(w, g, fields);
    let bounds: Vec<[f32; 4]> = strips.iter().map(|s| bounds_of(&s.ring)).collect();
    let index = PolygonIndex::of_rings(strips.iter().map(|s| &s.ring));
    let plot = |x: f32, z: f32| {
        let k = index.first(x, z)?;
        strips[k].made(x, z).then(|| strips[k].plot_to_edge(x, z))
    };
    let paint = crate::satgen::FieldPaint { brightness: g.brightness.max(0.0), look: g.look, rows: g.rows.max(0.0), variety: g.variety.max(0.0), turned: g.turned, hedges: g.hedges.clamp(0.0, 1.0), tracks: g.tracks.clamp(0.0, 1.0), balk_m: g.balk_width, seed: g.seed as u32 };
    let (mut tiles, missing) = crate::satgen::paint_fields(w, root, &paint, &bounds, plot, width, height, job);
    crate::satgen::soften_edges(&mut tiles, width, height, w.meta.size_m() / width as f32, g.edge, g.seed as u32);
    (tiles, missing)
}

/// Bales laid along the strips, away from the balks.
pub fn field_objects(w: &mut World, g: &FieldGen, fields: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    if g.density <= 0.0 {
        return Ok(Vec::new());
    }
    let strips = field_strips(w, g, fields);
    let picker = Picker::new(w, &g.objects)?;
    let mut rng = StdRng::seed_from_u64(g.seed ^ 0xba1e);
    let mut spacing = Spacing::new(4.0);
    let mut out = Vec::new();
    for s in &strips {
        let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for p in &s.ring {
            (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
        }
        let hectares = (x1 - x0) * (z1 - z0) / 10_000.0;
        let tries = (hectares * g.density * 3.0) as usize;
        let want = (hectares * g.density) as usize;
        let mut placed = 0;
        for _ in 0..tries {
            if placed >= want {
                break;
            }
            let (x, z) = (rng.gen_range(x0..x1.max(x0 + 0.01)), rng.gen_range(z0..z1.max(z0 + 0.01)));
            if !crate::shapes::point_in_polygon(&s.ring, x, z) || !s.made(x, z) || s.at(x, z).1 < g.balk_width + 2.0 || !spacing.claim(x, z) {
                continue;
            }
            let model = picker.model(&mut rng);
            let along = if g.objects.random_yaw { None } else { Some(s.yaw(x, z) + if rng.gen() { 0.0 } else { 180.0 }) };
            out.push(picker.object(w, &mut rng, model, x, z, along));
            placed += 1;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- road verges

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct RoadsideGen {
    /// Surface of the verge; empty paints none.
    pub verge: String,
    /// How far the middle of the verge is from the middle of the road, and how wide it is.
    pub offset: f32,
    pub verge_width: f32,
    /// Bushes and trees along the road: how many each 100 metres a side, and how wide a band
    /// beyond the verge they grow in.
    pub plants: ObjectSet,
    pub plant_density: f32,
    pub plant_band: f32,
    /// Signs and posts, one about every `sign_spacing` metres a side; 0 for none.
    pub signs: ObjectSet,
    pub sign_spacing: f32,
    pub both_sides: bool,
    /// Which roads it follows when it works on the whole map.
    pub follow: Follow,
    /// A row of posts on one side (telegraph poles, lamps): one every `post_spacing` metres
    /// (0 for none), `post_offset` from the middle, turned so their own x axis points at the
    /// line, and `post_turn` degrees more.
    pub posts: ObjectSet,
    pub post_spacing: f32,
    pub post_offset: f32,
    pub post_turn: f32,
    /// Stops (stations, bus stops): a building every `stop_spacing` metres (0 for none),
    /// `stop_offset` from the middle with its own +z side to the line (and `stop_turn` degrees
    /// more), and a platform of `platform` pieces laid along the line `platform_offset` from
    /// its middle, `platform_length` metres long.
    pub stops: ObjectSet,
    pub stop_spacing: f32,
    pub stop_offset: f32,
    pub stop_turn: f32,
    pub platform: Vec<(String, f32)>,
    pub platform_offset: f32,
    pub platform_length: f32,
    pub seed: u64,
}

/// The roads a generator on the whole map follows.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Follow {
    #[default]
    Roads,
    Rails,
    All,
}

impl Follow {
    /// Whether a road of `family` is followed.
    pub fn takes(self, family: &str) -> bool {
        let rail = dayz_road_tool::rails::is_track_family(family);
        match self {
            Follow::Roads => !rail,
            Follow::Rails => rail,
            Follow::All => true,
        }
    }
}

/// Which part of the roads a generator on the whole map follows, by the places they run through.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum RoadPlace {
    /// In small towns and cities.
    Towns,
    /// In villages and hamlets.
    Villages,
    /// Outside every place.
    Outside,
    #[default]
    #[serde(other)]
    All,
}

impl RoadPlace {
    pub const ALL: [RoadPlace; 4] = [RoadPlace::All, RoadPlace::Towns, RoadPlace::Villages, RoadPlace::Outside];

    pub fn name(self) -> &'static str {
        match self {
            RoadPlace::All => "Everywhere",
            RoadPlace::Towns => "In towns and cities",
            RoadPlace::Villages => "In villages",
            RoadPlace::Outside => "Outside settlements",
        }
    }

    pub fn is_all(&self) -> bool {
        *self == RoadPlace::All
    }

    /// The stretches of a line that lie there. A line that lies there whole stays as it is.
    pub fn cut(self, places: &[crate::places::Standing], line: Vec<[f32; 2]>) -> Vec<Vec<[f32; 2]>> {
        use crate::town::TownSize;
        if self.is_all() {
            return vec![line];
        }
        // A town counts before the village it reaches into.
        let at = |p: [f32; 2]| {
            let mut found = RoadPlace::Outside;
            for s in places.iter().filter(|s| (s.pos[0] - p[0]).hypot(s.pos[1] - p[1]) <= s.radius) {
                if matches!(s.size, TownSize::SmallTown | TownSize::City) {
                    return RoadPlace::Towns;
                }
                found = RoadPlace::Villages;
            }
            found
        };
        let mut out: Vec<Vec<[f32; 2]>> = Vec::new();
        let mut now: Vec<[f32; 2]> = Vec::new();
        let mut inside = line.first().is_some_and(|p| at(*p) == self);
        if inside {
            now.push(line[0]);
        }
        for s in line.windows(2) {
            let n = ((s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]) / 5.0).ceil().max(1.0) as usize;
            for k in 1..=n {
                let t = k as f32 / n as f32;
                let p = if k == n { s[1] } else { [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t] };
                let here = at(p) == self;
                if here != inside {
                    now.push(p);
                    if inside { out.push(std::mem::take(&mut now)); }
                    inside = here;
                } else if inside && k == n {
                    now.push(p);
                }
            }
        }
        out.push(now);
        out.retain(|l| l.len() > 1);
        out
    }
}

/// The roads a generator with [`BendLineGen`]'s settings follows on the whole map, with half
/// their width.
pub fn bend_roads(w: &World, g: &BendLineGen) -> Vec<(f32, Vec<[f32; 2]>)> {
    // The two roads of a motorway have barriers of their own.
    let own: std::collections::HashSet<u64> = if g.outdoors() { w.routes.iter().filter(|r| r.motorway.is_some()).map(|r| r.id).chain(w.road_net.edges.iter().filter(|e| e.motorway.is_some()).map(|e| e.id)).collect() } else { Default::default() };
    let made: std::collections::HashSet<u64> = if own.is_empty() { Default::default() } else { w.road_net.whole_roads().into_iter().filter(|r| r.edges.iter().any(|e| own.contains(e))).map(|r| r.id).collect() };
    let places = if g.place.is_all() { Vec::new() } else { crate::places::everywhere(w) };
    let mut out = Vec::new();
    for r in w.road_lines() {
        if !g.follow.takes(&r.family) || own.contains(&r.id) || made.contains(&r.id) || g.paved_only && !crate::dressing::is_paved(&r.family) {
            continue;
        }
        let half = crate::road_net::RoadStyle::builtin(&r.family).width * 0.5;
        out.extend(r.on_ground.into_iter().filter(|l| l.len() > 1).flat_map(|l| g.place.cut(&places, l)).map(|l| (half, l)));
    }
    out
}

impl Default for RoadsideGen {
    fn default() -> Self {
        let bushes = ["b_corylusavellana_1f", "b_prunusspinosa_1s", "b_rosacanina_1s", "b_sambucusnigra_1s", "b_crataeguslaevigata_1s"].iter().map(|s| (format!("dz\\plants\\bush\\{s}.p3d"), 1.0)).collect();
        let signs = ["sign_danger", "sign_deer", "sign_cow", "sign_attention", "sign_downhill"].iter().map(|s| (format!("dz\\structures\\signs\\traffic\\{s}.p3d"), 1.0)).collect();
        Self {
            verge: String::new(), offset: 6.0, verge_width: 3.0,
            plants: ObjectSet { models: bushes, scale_min: 0.8, scale_max: 1.2, ..Default::default() }, plant_density: 6.0, plant_band: 8.0,
            signs: ObjectSet { models: signs, scale_min: 1.0, scale_max: 1.0, random_yaw: false, ..Default::default() }, sign_spacing: 600.0,
            both_sides: true, follow: Follow::Roads,
            posts: ObjectSet { random_yaw: false, scale_min: 1.0, scale_max: 1.0, ..Default::default() }, post_spacing: 0.0, post_offset: 7.0, post_turn: 0.0,
            stops: ObjectSet { models: vec![("dz\\structures\\residential\\bus\\busstop_village.p3d".to_string(), 1.0)], random_yaw: false, scale_min: 1.0, scale_max: 1.0, ..Default::default() },
            stop_spacing: 0.0, stop_offset: 9.0, stop_turn: 0.0, platform: Vec::new(), platform_offset: 0.0, platform_length: 0.0,
            seed: 1,
        }
    }
}

impl RoadsideGen {
    /// The surroundings of a railway: a ballast verge, bushes, signals, a row of telegraph
    /// poles, and now and then a small station with its platform.
    pub fn railway() -> Self {
        let m = |name: &str| (format!("dz\\structures\\rail\\{name}.p3d"), 1.0);
        let fixed = |models: Vec<(String, f32)>| ObjectSet { models, random_yaw: false, scale_min: 1.0, scale_max: 1.0, ..Default::default() };
        Self {
            verge: String::new(), offset: 3.6, verge_width: 3.2, follow: Follow::Rails,
            plant_density: 3.0, plant_band: 10.0,
            signs: fixed(vec![m("misc\\rail_signals")]), sign_spacing: 900.0,
            posts: fixed(vec![m("misc\\rail_polet")]), post_spacing: 50.0, post_offset: 6.0, post_turn: 0.0,
            stops: fixed(vec![m("houses\\rail_station_small")]), stop_spacing: 4000.0, stop_offset: 13.0, stop_turn: 0.0,
            platform: vec![m("misc\\rail_platform_segment")], platform_offset: 3.8, platform_length: 60.0,
            ..Self::default()
        }
    }
    /// The surface of the verge: the one chosen, or for a railway one named like gravel.
    pub fn verge_layer(&self, w: &World) -> Option<u8> {
        let guesses: &[&str] = if self.follow == Follow::Rails { &["gravel", "ballast"] } else { &[] };
        find_layer(w, &self.verge, guesses)
    }
}

/// Points along a line every `step` metres, with the direction there.
fn walk(line: &[[f32; 2]], step: f32, mut f: impl FnMut([f32; 2], [f32; 2], f32)) {
    let mut carry = 0.0;
    let mut along = 0.0;
    for s in line.windows(2) {
        let (a, b) = (s[0], s[1]);
        let len = (b[0] - a[0]).hypot(b[1] - a[1]);
        if len <= 1e-3 {
            continue;
        }
        let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
        let mut t = carry;
        while t < len {
            f([a[0] + dir[0] * t, a[1] + dir[1] * t], dir, along + t);
            t += step;
        }
        carry = t - len;
        along += len;
    }
}

/// The verges of the lines painted.
pub fn roadside_mask(w: &World, g: &RoadsideGen, lines: &[Vec<[f32; 2]>]) -> Vec<u8> {
    let Some(verge) = g.verge_layer(w) else { return w.mask.data.clone() };
    let (mw, mh) = (w.mask.width, w.mask.height);
    let size = w.meta.size_m();
    let mut out = w.mask.data.clone();
    let (lo, hi) = (g.offset - g.verge_width * 0.5, g.offset + g.verge_width * 0.5);
    for line in lines {
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let len2 = (dx * dx + dz * dz).max(1e-6);
            let to_px = |x: f32, z: f32| ((x / size * mw as f32) as i64, ((1.0 - z / size) * mh as f32) as i64);
            let (ax, ay) = to_px(a[0].min(b[0]) - hi, a[1].max(b[1]) + hi);
            let (bx, by) = to_px(a[0].max(b[0]) + hi, a[1].min(b[1]) - hi);
            for py in ay.max(0)..=by.min(mh as i64 - 1) {
                for px in ax.max(0)..=bx.min(mw as i64 - 1) {
                    let (x, z) = ((px as f32 + 0.5) / mw as f32 * size, (1.0 - (py as f32 + 0.5) / mh as f32) * size);
                    let t = (((x - a[0]) * dx + (z - a[1]) * dz) / len2).clamp(0.0, 1.0);
                    let d = (x - a[0] - dx * t).hypot(z - a[1] - dz * t);
                    // Which side the point is on.
                    let left = dx * (z - a[1]) - dz * (x - a[0]) > 0.0;
                    if d >= lo && d <= hi && (g.both_sides || left) {
                        out[py as usize * mw + px as usize] = verge;
                    }
                }
            }
        }
    }
    out
}

/// Bushes and signs along the lines; nothing is put where another road runs closer than the
/// verge.
/// Uniform spatial grid indexing 2D polyline segments so proximity checks are O(1) instead of O(N).
pub(crate) struct SegmentGrid {
    inv_cell: f32,
    segs: Vec<([f32; 2], [f32; 2])>,
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
    bounds: Option<[f32; 4]>,
}

impl SegmentGrid {
    pub(crate) fn new(lines: &[Vec<[f32; 2]>], cell: f32) -> Self {
        let inv_cell = 1.0 / cell.max(1.0);
        let mut segs = Vec::new();
        let mut cells: std::collections::HashMap<(i32, i32), Vec<u32>> = std::collections::HashMap::new();
        let mut bounds: Option<[f32; 4]> = None;
        for line in lines {
            for s in line.windows(2) {
                let (a, b) = (s[0], s[1]);
                let idx = segs.len() as u32;
                segs.push((a, b));
                let (lo_x, hi_x) = (a[0].min(b[0]), a[0].max(b[0]));
                let (lo_z, hi_z) = (a[1].min(b[1]), a[1].max(b[1]));
                bounds = Some(match bounds {
                    Some([x0, z0, x1, z1]) => [x0.min(lo_x), z0.min(lo_z), x1.max(hi_x), z1.max(hi_z)],
                    None => [lo_x, lo_z, hi_x, hi_z],
                });
                let (cx0, cx1) = ((lo_x * inv_cell).floor() as i32, (hi_x * inv_cell).floor() as i32);
                let (cz0, cz1) = ((lo_z * inv_cell).floor() as i32, (hi_z * inv_cell).floor() as i32);
                for cz in cz0..=cz1 {
                    for cx in cx0..=cx1 {
                        cells.entry((cx, cz)).or_default().push(idx);
                    }
                }
            }
        }
        Self { inv_cell, segs, cells, bounds }
    }

    pub(crate) fn within(&self, x: f32, z: f32, dist: f32, inclusive: bool) -> bool {
        if self.segs.is_empty() || dist <= 0.0 {
            return false;
        }
        let d2 = dist * dist;
        let (cx0, cx1) = (((x - dist) * self.inv_cell).floor() as i32, ((x + dist) * self.inv_cell).floor() as i32);
        let (cz0, cz1) = (((z - dist) * self.inv_cell).floor() as i32, ((z + dist) * self.inv_cell).floor() as i32);
        for cz in cz0..=cz1 {
            for cx in cx0..=cx1 {
                let Some(list) = self.cells.get(&(cx, cz)) else { continue };
                for &idx in list {
                    let (a, b) = self.segs[idx as usize];
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
                    let (px, pz) = (x - a[0] - dx * t, z - a[1] - dz * t);
                    let sq = px * px + pz * pz;
                    if if inclusive { sq <= d2 } else { sq < d2 } {
                        return true;
                    }
                }
            }
        }
        false
    }
}

pub fn roadside_objects(w: &mut World, db: &crate::model_info::ModelDb, g: &RoadsideGen, lines: &[Vec<[f32; 2]>], roads: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    let mut rng = StdRng::seed_from_u64(g.seed);
    let mut out = Vec::new();
    let road_grid = SegmentGrid::new(roads, 32.0);
    let near_road = |x: f32, z: f32, clear: f32| road_grid.within(x, z, clear, false);
    let sides: &[f32] = if g.both_sides { &[1.0, -1.0] } else { &[1.0] };
    let size = w.meta.size_m();
    let inside = |x: f32, z: f32| x >= 0.0 && z >= 0.0 && x <= size && z <= size;
    if g.plant_density > 0.0 && (!g.plants.models.is_empty() || g.plants.preset.is_some()) {
        let picker = Picker::new(w, &g.plants)?;
        let mut spacing = Spacing::new(2.5);
        let step = 100.0 / g.plant_density;
        for line in lines {
            let mut points = Vec::new();
            walk(line, step, |p, dir, _| points.push((p, dir)));
            for (p, dir) in points {
                for side in sides {
                    let along = rng.gen_range(-0.5..0.5) * step;
                    let out_m = g.offset + g.verge_width * 0.5 + rng.gen_range(0.0..g.plant_band.max(0.1));
                    let (x, z) = (p[0] + dir[0] * along + dir[1] * out_m * side, p[1] + dir[1] * along - dir[0] * out_m * side);
                    if !inside(x, z) || near_road(x, z, g.offset + g.verge_width * 0.5) || !spacing.claim(x, z) {
                        continue;
                    }
                    let model = picker.model(&mut rng);
                    out.push(picker.object(w, &mut rng, model, x, z, None));
                }
            }
        }
    }
    if g.sign_spacing > 0.0 && (!g.signs.models.is_empty() || g.signs.preset.is_some()) {
        let picker = Picker::new(w, &g.signs)?;
        for line in lines {
            let mut points = Vec::new();
            walk(line, g.sign_spacing, |p, dir, along| points.push((p, dir, along)));
            for (k, (p, dir, along)) in points.into_iter().enumerate() {
                // Not right at the start, and not at the same place on both sides.
                if along < g.sign_spacing * 0.3 {
                    continue;
                }
                let side = sides[k % sides.len()];
                let shift = rng.gen_range(-0.3..0.3) * g.sign_spacing;
                let out_m = g.offset - g.verge_width * 0.25;
                let (x, z) = (p[0] + dir[0] * shift + dir[1] * out_m * side, p[1] + dir[1] * shift - dir[0] * out_m * side);
                if !inside(x, z) || near_road(x, z, out_m - 0.5) {
                    continue;
                }
                // Facing the traffic that comes towards it on its side.
                let yaw = dir[0].atan2(dir[1]).to_degrees() + if side > 0.0 { 180.0 } else { 0.0 };
                let model = picker.model(&mut rng);
                out.push(picker.object(w, &mut rng, model, x, z, Some(yaw)));
            }
        }
    }
    let heading = |dir: [f32; 2]| dir[0].atan2(dir[1]).to_degrees();
    if g.post_spacing > 0.0 && (!g.posts.models.is_empty() || g.posts.preset.is_some()) {
        let picker = Picker::new(w, &g.posts)?;
        for line in lines {
            let mut points = Vec::new();
            walk(line, g.post_spacing, |p, dir, _| points.push((p, dir)));
            for (p, dir) in points {
                // On the right of the line, their x axis towards it.
                let (x, z) = (p[0] + dir[1] * g.post_offset, p[1] - dir[0] * g.post_offset);
                if !inside(x, z) || near_road(x, z, g.post_offset - 0.5) {
                    continue;
                }
                let model = picker.model(&mut rng);
                out.push(picker.object(w, &mut rng, model, x, z, Some(heading(dir) + 180.0 + g.post_turn)));
            }
        }
    }
    if g.stop_spacing > 0.0 && (!g.stops.models.is_empty() || g.stops.preset.is_some()) {
        let picker = Picker::new(w, &g.stops)?;
        let platform = crate::library::FenceGen { resolved: g.platform.clone(), ..Default::default() };
        for line in lines {
            let mut points = Vec::new();
            walk(line, g.stop_spacing, |p, dir, along| points.push((p, dir, along)));
            for (k, (p, dir, along)) in points.into_iter().enumerate() {
                if along < g.stop_spacing * 0.5 {
                    continue;
                }
                let side = sides[k % sides.len()];
                let (nx, nz) = (dir[1] * side, -dir[0] * side);
                let (x, z) = (p[0] + nx * g.stop_offset, p[1] + nz * g.stop_offset);
                // On flat enough ground, away from other roads.
                if !inside(x, z) || w.height.slope(x, z) > 12.0 || near_road(x, z, g.stop_offset - 1.0) {
                    continue;
                }
                // Its x axis along the line, its +z side towards it.
                let yaw = (-dir[1]).atan2(dir[0]).to_degrees() + if side > 0.0 { 0.0 } else { 180.0 } + g.stop_turn;
                let model = picker.model(&mut rng);
                out.push(picker.object(w, &mut rng, model, x, z, Some(yaw)));
                if !g.platform.is_empty() && g.platform_length > 0.0 {
                    let half = g.platform_length * 0.5;
                    let at = |t: f32| [p[0] + dir[0] * t + nx * g.platform_offset, p[1] + dir[1] * t + nz * g.platform_offset];
                    out.extend(crate::gen::fence_objects(w, db, &[at(-half), at(half)], &platform));
                }
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- orchards and vineyards

/// Regular rows of fruit trees or vineyard trellises inside polygons, optionally painting a
/// ground surface underneath.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct OrchardGen {
    pub objects: ObjectSet,
    /// Metres between rows.
    pub row_spacing: f32,
    /// Metres between plants along a row.
    pub plant_spacing: f32,
    /// Direction of the rows in degrees from north; `None` follows the longest side of each polygon.
    pub angle: Option<f32>,
    /// Random offset from the exact grid point, in metres.
    pub jitter: f32,
    /// Share of grid spots left empty (0..1) so an orchard looks natural or aged.
    pub missing: f32,
    /// Margin kept inside the polygon edge, in metres.
    pub margin: f32,
    /// Turn each piece along the row direction instead of random/zero yaw (for vineyard rows).
    pub align_to_row: bool,
    /// Extra yaw in degrees added when `align_to_row` is on.
    pub yaw_offset: f32,
    /// Optional ground surface painted inside the orchard polygon; empty leaves the mask alone.
    pub surface: String,
    pub seed: u64,
}

impl Default for OrchardGen {
    fn default() -> Self {
        let trees = [
            ("dz\\plants\\tree\\t_malusDomestica_2s.p3d", 3.0),
            ("dz\\plants\\tree\\t_malusDomestica_3s.p3d", 2.5),
            ("dz\\plants\\tree\\t_malusDomestica_1s.p3d", 1.5),
            ("dz\\plants\\tree\\t_pyrusCommunis_2s.p3d", 2.0),
            ("dz\\plants\\tree\\t_pyrusCommunis_3s.p3d", 2.0),
            ("dz\\plants\\tree\\t_prunusDomestica_2s.p3d", 2.0),
        ]
        .iter()
        .map(|(m, w)| ((*m).to_string(), *w))
        .collect();
        Self {
            objects: ObjectSet { models: trees, scale_min: 0.9, scale_max: 1.12, random_yaw: true, align: false, ..Default::default() },
            row_spacing: 7.5,
            plant_spacing: 6.0,
            angle: None,
            jitter: 0.45,
            missing: 0.08,
            margin: 2.0,
            align_to_row: false,
            yaw_offset: 0.0,
            surface: String::new(),
            seed: 1,
        }
    }
}

impl OrchardGen {
    /// Vineyard preset: tighter rows of `Wall_FenVineyard.p3d` aligned along the row direction.
    pub fn vineyard() -> Self {
        Self {
            objects: ObjectSet {
                models: vec![("dz\\structures_bliss\\walls\\Wall_FenVineyard.p3d".to_string(), 1.0)],
                scale_min: 0.98,
                scale_max: 1.02,
                random_yaw: false,
                align: true,
                ..Default::default()
            },
            row_spacing: 3.5,
            plant_spacing: 4.0,
            angle: None,
            jitter: 0.05,
            missing: 0.03,
            margin: 1.5,
            align_to_row: true,
            yaw_offset: 0.0,
            surface: String::new(),
            seed: 1,
        }
    }
}

/// Optional ground surface painted inside the orchard/vineyard polygons.
pub fn orchard_mask(w: &World, g: &OrchardGen, polygons: &[Vec<[f32; 2]>]) -> Option<Vec<u8>> {
    if g.surface.is_empty() {
        return None;
    }
    let layer = w.layer_index(&g.surface).map(|i| i as u8)?;
    Some(polygons_mask(w, polygons, layer))
}

/// Fruit trees or vineyard rows placed on a regular grid inside each polygon.
pub fn orchard_objects(w: &mut World, g: &OrchardGen, polygons: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    use rand::Rng;
    if g.objects.models.is_empty() || g.row_spacing <= 0.2 || g.plant_spacing <= 0.2 {
        return Ok(Vec::new());
    }
    let picker = Picker::new(w, &g.objects)?;
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x0c4a5d);
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let mut out = Vec::new();
    for ring in polygons {
        if ring.len() < 3 {
            continue;
        }
        // Row direction: explicit angle from north, or the longest side of the polygon.
        let along = match g.angle {
            Some(deg) => {
                let r = deg.to_radians();
                [r.sin(), r.cos()]
            }
            None => {
                let mut best = [0.0f32, 1.0];
                let mut max_len = 0.0f32;
                for k in 0..ring.len() {
                    let a = ring[k];
                    let b = ring[(k + 1) % ring.len()];
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let len = dx.hypot(dz);
                    if len > max_len {
                        max_len = len;
                        best = [dx / len, dz / len];
                    }
                }
                best
            }
        };
        let across = [along[1], -along[0]];
        let row_yaw = (along[0].atan2(along[1]).to_degrees() + g.yaw_offset).rem_euclid(360.0);
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in ring {
            let u = p[0] * across[0] + p[1] * across[1];
            let v = p[0] * along[0] + p[1] * along[1];
            u0 = u0.min(u); u1 = u1.max(u);
            v0 = v0.min(v); v1 = v1.max(v);
        }
        let mut u = u0 + g.margin.max(0.0);
        let u_end = u1 - g.margin.max(0.0);
        let v_start = v0 + g.margin.max(0.0);
        let v_end = v1 - g.margin.max(0.0);
        while u <= u_end {
            let mut v = v_start;
            while v <= v_end {
                if rng.gen::<f32>() >= g.missing {
                    let ju = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
                    let jv = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
                    let x = (u + ju) * across[0] + (v + jv) * along[0];
                    let z = (u + ju) * across[1] + (v + jv) * along[1];
                    if x >= 0.0 && z >= 0.0 && x <= size && z <= size
                        && crate::shapes::point_in_polygon(ring, x, z)
                        && w.height.sample(x, z) >= sea
                    {
                        let model = picker.model(&mut rng);
                        let yaw = g.align_to_row.then_some(row_yaw);
                        out.push(picker.object(w, &mut rng, model, x, z, yaw));
                    }
                }
                v += g.plant_spacing;
            }
            u += g.row_spacing;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- tree alleys along roads

/// Which side(s) of a road or line a tree alley is planted on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AlleySide {
    Both,
    Left,
    Right,
}

impl Default for AlleySide {
    fn default() -> Self {
        Self::Both
    }
}

/// Trees planted in regular rows along one or both sides of a road or polyline.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TreeAlleyGen {
    pub objects: ObjectSet,
    pub sides: AlleySide,
    /// Metres from the centre of the road/line to the tree row.
    pub offset: f32,
    /// Metres between consecutive trees along the line.
    pub spacing: f32,
    /// When planting on both sides, offset the right side by half the spacing.
    pub stagger: bool,
    /// Small random position variation in metres.
    pub jitter: f32,
    /// Share of spots skipped at random (0..1) so the alley looks aged.
    pub missing: f32,
    /// Which routes to follow when dropped on the whole map.
    pub follow: Follow,
    pub seed: u64,
}

impl Default for TreeAlleyGen {
    fn default() -> Self {
        let trees = [
            ("dz\\plants\\tree\\t_BetulaPendula_2f.p3d", 3.0),
            ("dz\\plants\\tree\\t_BetulaPendula_3f.p3d", 2.0),
            ("dz\\plants\\tree\\t_FagusSylvatica_2f.p3d", 2.0),
            ("dz\\plants\\tree\\t_quercusRobur_2f.p3d", 2.0),
        ]
        .iter()
        .map(|(m, w)| ((*m).to_string(), *w))
        .collect();
        Self {
            objects: ObjectSet { models: trees, scale_min: 0.9, scale_max: 1.15, random_yaw: true, align: false, ..Default::default() },
            sides: AlleySide::Both,
            offset: 6.5,
            spacing: 12.0,
            stagger: false,
            jitter: 0.6,
            missing: 0.08,
            follow: Follow::Roads,
            seed: 1,
        }
    }
}

/// Trees along one or both sides of `lines`, keeping clear of any road in `roads`.
pub fn tree_alley_objects(w: &mut World, g: &TreeAlleyGen, lines: &[Vec<[f32; 2]>], roads: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    use rand::Rng;
    if g.objects.models.is_empty() || g.spacing <= 0.2 {
        return Ok(Vec::new());
    }
    let picker = Picker::new(w, &g.objects)?;
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0xa11e7);
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let clearance = (g.offset * 0.72).max(2.5);
    let road_grid = SegmentGrid::new(roads, 32.0);
    let on_road = |x: f32, z: f32| -> bool { road_grid.within(x, z, clearance, false) };
    let mut spacing = Spacing::new((g.spacing * 0.45).max(1.5));
    let mut out = Vec::new();
    let side_signs: &[f32] = match g.sides {
        AlleySide::Both => &[-1.0, 1.0],
        AlleySide::Left => &[-1.0],
        AlleySide::Right => &[1.0],
    };
    let mut place_at = |pos: [f32; 2], dir: [f32; 2], sign: f32, rng: &mut StdRng| {
        if rng.gen::<f32>() < g.missing {
            return;
        }
        // Left normal is [-dir[1], dir[0]] (sign -1), right normal is [dir[1], -dir[0]] (sign +1).
        let nx = sign * dir[1];
        let nz = -sign * dir[0];
        let jn = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
        let ja = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
        let x = pos[0] + nx * (g.offset + jn) + dir[0] * ja;
        let z = pos[1] + nz * (g.offset + jn) + dir[1] * ja;
        if x < 0.0 || z < 0.0 || x > size || z > size || w.height.sample(x, z) < sea || on_road(x, z) {
            return;
        }
        if !spacing.claim(x, z) {
            return;
        }
        let model = picker.model(rng);
        let yaw = (!g.objects.random_yaw).then(|| dir[0].atan2(dir[1]).to_degrees().rem_euclid(360.0));
        out.push(picker.object(w, rng, model, x, z, yaw));
    };
    for line in lines {
        if line.len() < 2 {
            continue;
        }
        if g.sides == AlleySide::Both && g.stagger {
            let half = g.spacing * 0.5;
            let mut step_idx = 0usize;
            walk(line, half, |pos, dir, _| {
                let sign = if step_idx % 2 == 0 { -1.0 } else { 1.0 };
                place_at(pos, dir, sign, &mut rng);
                step_idx += 1;
            });
        } else {
            walk(line, g.spacing, |pos, dir, _| {
                for &sign in side_signs {
                    place_at(pos, dir, sign, &mut rng);
                }
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- wetlands, marshes and reedbeds

/// Wetlands, marshes and reedbeds in wet hollows or inside polygons: paints mud/peat/moss,
/// plants clumped reedbeds, swamp willows and fallen logs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct WetlandGen {
    /// Mud, peat or moss surface; empty picks a layer named like mud/peat/moss/soil.
    pub surface: String,
    /// When true, restrict placement to places where terrain wetness & hollow meet the thresholds.
    pub use_wetness: bool,
    /// Minimum wetness (0..1) from terrain flow accumulation.
    pub min_wetness: f32,
    /// Minimum hollow depth in metres (0 = flat or lower than surroundings).
    pub min_hollow: f32,
    /// Maximum ground slope in degrees.
    pub max_slope: f32,
    /// Ragged boundary noise in metres.
    pub edge_noise: f32,
    /// Clumped reeds and marsh shrubs, per hectare.
    pub reeds: ObjectSet,
    pub reed_density: f32,
    /// Swamp willows and marsh trees, per hectare.
    pub trees: ObjectSet,
    pub tree_density: f32,
    /// Fallen logs and deadwood, per hectare.
    pub logs: ObjectSet,
    pub log_density: f32,
    pub seed: u64,
}

impl Default for WetlandGen {
    fn default() -> Self {
        let reeds = vec![
            ("dz\\plants\\clutter\\p_Phragmites.p3d".to_string(), 4.0),
            ("dz\\plants\\bush\\b_betulaHumilis_1s.p3d".to_string(), 1.5),
        ];
        let trees = vec![
            ("dz\\plants\\tree\\t_salixAlba_2sb_swamp.p3d".to_string(), 3.0),
            ("dz\\plants\\tree\\t_salixAlba_2s.p3d".to_string(), 2.0),
            ("dz\\plants\\tree\\t_salixAlba_2sb.p3d".to_string(), 1.5),
        ];
        let logs = vec![
            ("dz\\plants\\tree\\d_FagusSylvatica_fallen.p3d".to_string(), 1.0),
            ("dz\\plants\\tree\\d_piceaabies_fallen.p3d".to_string(), 1.0),
            ("dz\\plants\\tree\\d_quercusRobur_fallenb.p3d".to_string(), 1.0),
        ];
        Self {
            surface: String::new(),
            use_wetness: true,
            min_wetness: 0.25,
            min_hollow: 0.0,
            max_slope: 12.0,
            edge_noise: 12.0,
            reeds: ObjectSet { models: reeds, scale_min: 0.85, scale_max: 1.3, random_yaw: true, align: false, ..Default::default() },
            reed_density: 320.0,
            trees: ObjectSet { models: trees, scale_min: 0.85, scale_max: 1.15, random_yaw: true, align: false, ..Default::default() },
            tree_density: 45.0,
            logs: ObjectSet { models: logs, scale_min: 0.9, scale_max: 1.1, random_yaw: true, align: true, ..Default::default() },
            log_density: 18.0,
            seed: 1,
        }
    }
}

impl WetlandGen {
    pub fn ground_layer(&self, w: &World) -> Option<u8> {
        find_layer(w, &self.surface, &["mud", "peat", "swamp", "moss", "soil", "dirt"])
    }
}

fn is_wetland(w: &World, g: &WetlandGen, maps: &TerrainMaps, edge: &Perlin, x: f32, z: f32) -> bool {
    let h = w.height.sample(x, z);
    if h < w.meta.sea_level || w.height.slope(x, z) > g.max_slope {
        return false;
    }
    if !g.use_wetness {
        return true;
    }
    let (sx, sz) = if g.edge_noise > 0.0 {
        let s = (g.edge_noise * 3.0).max(1.0);
        (x + edge.fbm(x / s, z / s, 3, 0.5, 2.0) * g.edge_noise, z + edge.fbm(z / s + 11.3, x / s - 7.1, 3, 0.5, 2.0) * g.edge_noise)
    } else {
        (x, z)
    };
    let wet = maps.wetness_at(sx, sz);
    let hol = maps.hollow_at(sx, sz);
    wet >= g.min_wetness && hol >= g.min_hollow
}

/// Paints mud/peat/moss over wetland zones.
pub fn wetland_mask(w: &World, g: &WetlandGen, maps: &TerrainMaps, area: Option<&PolygonIndex>) -> Vec<u8> {
    let Some(layer) = g.ground_layer(w) else { return w.mask.data.clone() };
    let edge = Perlin::new(g.seed ^ 0x57a0);
    paint_mask(w, |x, z| (in_area(area, x, z) && is_wetland(w, g, maps, &edge, x, z)).then_some(layer))
}

/// Plants clumped reedbeds, swamp willows and fallen logs in wetland zones.
pub fn wetland_objects(w: &mut World, g: &WetlandGen, maps: &TerrainMaps, area: Option<&PolygonIndex>, bounds: [f32; 4], job: &Job) -> Result<Vec<Obj>> {
    use rand::Rng;
    let [x0, z0, x1, z1] = bounds;
    let ha = ((x1 - x0).max(0.0) * (z1 - z0).max(0.0)) / 10_000.0;
    if ha <= 0.0 {
        return Ok(Vec::new());
    }
    let edge = Perlin::new(g.seed ^ 0x57a0);
    let clump = Perlin::new(g.seed ^ 0x7eed);
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x57a0);
    let mut out = Vec::new();
    let mut scatter_set = |set: &ObjectSet, density: f32, min_dist: f32, clumped: bool| -> Result<()> {
        if density <= 0.0 || set.models.is_empty() {
            return Ok(());
        }
        let picker = Picker::new(w, set)?;
        let mut spacing = Spacing::new(min_dist);
        let target = (density * ha).round() as usize;
        let tries = (target * 8).clamp(64, 400_000);
        let mut placed = 0usize;
        for _ in 0..tries {
            if placed >= target || job.cancelled() {
                break;
            }
            let x = rng.gen_range(x0..x1);
            let z = rng.gen_range(z0..z1);
            if !in_area(area, x, z) || !is_wetland(w, g, maps, &edge, x, z) {
                continue;
            }
            if clumped && clump.fbm(x / 18.0, z / 18.0, 3, 0.55, 2.0) < -0.05 {
                continue;
            }
            if !spacing.claim(x, z) {
                continue;
            }
            let model = picker.model(&mut rng);
            out.push(picker.object(w, &mut rng, model, x, z, None));
            placed += 1;
        }
        Ok(())
    };
    scatter_set(&g.trees, g.tree_density, 5.0, false)?;
    scatter_set(&g.logs, g.log_density, 4.5, false)?;
    scatter_set(&g.reeds, g.reed_density, 1.4, true)?;
    Ok(out)
}

// ---------------------------------------------------------------- grid areas (cemetery, parking, containers)

/// Regular grid area with aisles and naturalization controls (jitter, yaw jitter, 180° flips,
/// clustered empty spots) for cemeteries, parking lots and container yards.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct GridAreaGen {
    pub objects: ObjectSet,
    /// Metres between rows.
    pub row_spacing: f32,
    /// Metres between items along a row.
    pub col_spacing: f32,
    /// Leave a wider aisle after every N rows (0 = no aisles).
    pub aisle_every: u32,
    /// Extra width of each aisle in metres.
    pub aisle_width: f32,
    /// Direction of rows in degrees from north; `None` follows the longest side of each polygon.
    pub angle: Option<f32>,
    /// Base yaw added to the row direction, in degrees.
    pub yaw_offset: f32,
    /// Random X/Z position offset in metres so the grid does not look rigid.
    pub jitter: f32,
    /// Random yaw deviation in degrees (±yaw_jitter).
    pub yaw_jitter: f32,
    /// Randomly turn half of the items by 180° (e.g. cars parked nose-in or backed-in).
    pub allow_flip: bool,
    /// Base share of empty slots (0..0.95).
    pub missing: f32,
    /// 0..1: uses smooth noise so empty spots group into natural open patches.
    pub cluster_noise: f32,
    /// Margin kept inside polygon edges, in metres.
    pub margin: f32,
    /// Optional ground surface painted inside the polygon.
    pub surface: String,
    /// Optional props placed along aisles (lamps, benches, barrels).
    pub aisle_objects: ObjectSet,
    /// Spacing of aisle props in metres (0 = none).
    pub aisle_spacing: f32,
    pub seed: u64,
}

impl Default for GridAreaGen {
    fn default() -> Self {
        Self::cemetery()
    }
}

impl GridAreaGen {
    pub fn cemetery() -> Self {
        let graves = [
            (r"dz\structures\specific\cemeteries\Cemetery_Tombstone1.p3d", 2.0),
            (r"dz\structures\specific\cemeteries\Cemetery_Tombstone2.p3d", 2.0),
            (r"dz\structures\specific\cemeteries\Cemetery_Tombstone3.p3d", 1.5),
            (r"dz\structures\specific\cemeteries\Cemetery_Tombstone4.p3d", 1.5),
            (r"dz\structures\specific\cemeteries\Cemetery_Grave1.p3d", 1.2),
            (r"dz\structures\specific\cemeteries\Cemetery_Grave2.p3d", 1.2),
            (r"dz\structures\specific\cemeteries\Cemetery_SmallCross.p3d", 1.5),
            (r"dz\structures\specific\cemeteries\Cemetery_SmallCross2.p3d", 1.0),
        ]
        .iter()
        .map(|(m, w)| ((*m).to_string(), *w))
        .collect();
        let benches = vec![(r"dz\structures\residential\misc\Misc_Bench1.p3d".to_string(), 1.0)];
        Self {
            objects: ObjectSet { models: graves, scale_min: 0.92, scale_max: 1.08, random_yaw: false, align: true, ..Default::default() },
            row_spacing: 3.4,
            col_spacing: 2.3,
            aisle_every: 3,
            aisle_width: 2.8,
            angle: None,
            yaw_offset: 0.0,
            jitter: 0.25,
            yaw_jitter: 7.0,
            allow_flip: false,
            missing: 0.22,
            cluster_noise: 0.45,
            margin: 2.0,
            surface: String::new(),
            aisle_objects: ObjectSet { models: benches, scale_min: 1.0, scale_max: 1.0, random_yaw: false, align: false, ..Default::default() },
            aisle_spacing: 24.0,
            seed: 1,
        }
    }

    pub fn parking() -> Self {
        let cars = [
            (r"dz\structures\wrecks\vehicles\wreck_sed01_aban1_black.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_sed01_aban2_white.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_sed02_aban1_grey.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_hb01_aban1_blue.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\wreck_hb02_aban1_red.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Lada_Red.p3d", 1.0),
            (r"dz\structures\wrecks\vehicles\Wreck_Volha_Grey.p3d", 1.0),
        ]
        .iter()
        .map(|(m, w)| ((*m).to_string(), *w))
        .collect();
        let lamps = vec![(r"dz\structures\residential\misc\Lamp_City1.p3d".to_string(), 1.0)];
        Self {
            objects: ObjectSet { models: cars, scale_min: 1.0, scale_max: 1.0, random_yaw: false, align: true, ..Default::default() },
            row_spacing: 5.5,
            col_spacing: 3.2,
            aisle_every: 2,
            aisle_width: 6.5,
            angle: None,
            yaw_offset: 90.0,
            jitter: 0.35,
            yaw_jitter: 9.0,
            allow_flip: true,
            missing: 0.55,
            cluster_noise: 0.55,
            margin: 3.0,
            surface: String::new(),
            aisle_objects: ObjectSet { models: lamps, scale_min: 1.0, scale_max: 1.0, random_yaw: false, align: false, ..Default::default() },
            aisle_spacing: 26.0,
            seed: 1,
        }
    }

    pub fn containers() -> Self {
        let boxes = [
            (r"dz\structures\industrial\containers\Container_1A.p3d", 1.5),
            (r"dz\structures\industrial\containers\Container_1B.p3d", 1.5),
            (r"dz\structures\industrial\containers\Container_1C.p3d", 1.2),
            (r"dz\structures\industrial\containers\Container_1D.p3d", 1.2),
            (r"dz\structures\industrial\containers\Container_2A.p3d", 1.0),
            (r"dz\structures\industrial\containers\Container_2B.p3d", 1.0),
        ]
        .iter()
        .map(|(m, w)| ((*m).to_string(), *w))
        .collect();
        let props = vec![
            (r"dz\structures\industrial\misc\misc_pallets1.p3d".to_string(), 1.0),
            (r"dz\structures\industrial\misc\misc_barrelempty.p3d".to_string(), 1.0),
        ];
        Self {
            objects: ObjectSet { models: boxes, scale_min: 1.0, scale_max: 1.0, random_yaw: false, align: true, ..Default::default() },
            row_spacing: 3.6,
            col_spacing: 7.4,
            aisle_every: 2,
            aisle_width: 7.0,
            angle: None,
            yaw_offset: 0.0,
            jitter: 0.18,
            yaw_jitter: 3.0,
            allow_flip: true,
            missing: 0.35,
            cluster_noise: 0.6,
            margin: 4.0,
            surface: String::new(),
            aisle_objects: ObjectSet { models: props, scale_min: 0.95, scale_max: 1.05, random_yaw: true, align: true, ..Default::default() },
            aisle_spacing: 18.0,
            seed: 1,
        }
    }
}

pub fn grid_area_mask(w: &World, g: &GridAreaGen, polygons: &[Vec<[f32; 2]>]) -> Option<Vec<u8>> {
    if g.surface.is_empty() {
        return None;
    }
    let layer = w.layer_index(&g.surface).map(|i| i as u8)?;
    Some(polygons_mask(w, polygons, layer))
}

pub fn grid_area_objects(w: &mut World, g: &GridAreaGen, polygons: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    use rand::Rng;
    if g.objects.models.is_empty() || g.row_spacing <= 0.3 || g.col_spacing <= 0.3 {
        return Ok(Vec::new());
    }
    let picker = Picker::new(w, &g.objects)?;
    let aisle_picker = if g.aisle_spacing > 0.5 && !g.aisle_objects.models.is_empty() {
        Some(Picker::new(w, &g.aisle_objects)?)
    } else {
        None
    };
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x91d4);
    let patch = Perlin::new(g.seed ^ 0x621d);
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let mut out = Vec::new();
    for ring in polygons {
        if ring.len() < 3 {
            continue;
        }
        let along = match g.angle {
            Some(deg) => {
                let r = deg.to_radians();
                [r.sin(), r.cos()]
            }
            None => {
                let mut best = [0.0f32, 1.0];
                let mut max_len = 0.0f32;
                for k in 0..ring.len() {
                    let a = ring[k];
                    let b = ring[(k + 1) % ring.len()];
                    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                    let len = dx.hypot(dz);
                    if len > max_len {
                        max_len = len;
                        best = [dx / len, dz / len];
                    }
                }
                best
            }
        };
        let across = [along[1], -along[0]];
        let base_yaw = along[0].atan2(along[1]).to_degrees() + g.yaw_offset;
        let (mut u0, mut u1, mut v0, mut v1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for p in ring {
            let u = p[0] * across[0] + p[1] * across[1];
            let v = p[0] * along[0] + p[1] * along[1];
            u0 = u0.min(u); u1 = u1.max(u);
            v0 = v0.min(v); v1 = v1.max(v);
        }
        let m = g.margin.max(0.0);
        let (mut u, u_end) = (u0 + m, u1 - m);
        let (v_start, v_end) = (v0 + m, v1 - m);
        let mut row_idx = 0u32;
        while u <= u_end {
            let mut v = v_start;
            while v <= v_end {
                let ju = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
                let jv = if g.jitter > 0.0 { rng.gen_range(-g.jitter..=g.jitter) } else { 0.0 };
                let x = (u + ju) * across[0] + (v + jv) * along[0];
                let z = (u + ju) * across[1] + (v + jv) * along[1];
                let clumped_miss = if g.cluster_noise > 0.0 {
                    let n = patch.fbm(x / 24.0, z / 24.0, 3, 0.55, 2.0) * 0.5 + 0.5;
                    (g.missing + (n - 0.5) * g.cluster_noise).clamp(0.0, 0.98)
                } else {
                    g.missing
                };
                if rng.gen::<f32>() >= clumped_miss
                    && x >= 0.0 && z >= 0.0 && x <= size && z <= size
                    && crate::shapes::point_in_polygon(ring, x, z)
                    && w.height.sample(x, z) >= sea
                {
                    let model = picker.model(&mut rng);
                    let flip = if g.allow_flip && rng.gen_bool(0.5) { 180.0 } else { 0.0 };
                    let dy = if g.yaw_jitter > 0.0 { rng.gen_range(-g.yaw_jitter..=g.yaw_jitter) } else { 0.0 };
                    let yaw = (base_yaw + flip + dy).rem_euclid(360.0);
                    out.push(picker.object(w, &mut rng, model, x, z, Some(yaw)));
                }
                v += g.col_spacing;
            }
            row_idx += 1;
            u += g.row_spacing;
            if g.aisle_every > 0 && row_idx % g.aisle_every == 0 && g.aisle_width > 0.0 {
                if let Some(ap) = &aisle_picker {
                    let aisle_u = u + g.aisle_width * 0.5 - g.row_spacing * 0.5;
                    let mut av = v_start + g.aisle_spacing * 0.5;
                    while av <= v_end {
                        let ax = aisle_u * across[0] + av * along[0];
                        let az = aisle_u * across[1] + av * along[1];
                        if ax >= 0.0 && az >= 0.0 && ax <= size && az <= size
                            && crate::shapes::point_in_polygon(ring, ax, az)
                            && w.height.sample(ax, az) >= sea
                        {
                            let model = ap.model(&mut rng);
                            let ayaw = (along[0].atan2(along[1]).to_degrees()).rem_euclid(360.0);
                            out.push(ap.object(w, &mut rng, model, ax, az, (!g.aisle_objects.random_yaw).then_some(ayaw)));
                        }
                        av += g.aisle_spacing;
                    }
                }
                u += g.aisle_width;
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- trenches and frontlines

/// Zigzag trench carved along a polyline with sandbags, timbers and barbed wire in front.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TrenchGen {
    pub width: f32,
    pub depth: f32,
    pub falloff: f32,
    /// Length of each zigzag segment along the line in metres (0 = straight).
    pub zigzag_length: f32,
    /// Lateral swing of the zigzag in metres (0 = straight).
    pub zigzag_amplitude: f32,
    pub parapet_sandbags: bool,
    pub add_wire: bool,
    pub wire_offset: f32,
    pub add_timbers: bool,
    /// Dirt/soil surface painted along the trench; empty auto-picks dirt/soil/mud.
    pub surface: String,
    pub seed: u64,
}

impl Default for TrenchGen {
    fn default() -> Self {
        Self {
            width: 2.2,
            depth: 1.6,
            falloff: 2.0,
            zigzag_length: 12.0,
            zigzag_amplitude: 2.2,
            parapet_sandbags: true,
            add_wire: true,
            wire_offset: 5.5,
            add_timbers: true,
            surface: String::new(),
            seed: 1,
        }
    }
}

/// Converts a polyline into a zigzag trench path.
pub fn trench_path(line: &[[f32; 2]], g: &TrenchGen) -> Vec<[f32; 2]> {
    if line.len() < 2 || g.zigzag_length <= 0.5 || g.zigzag_amplitude.abs() <= 0.05 {
        return line.to_vec();
    }
    let mut out = Vec::new();
    let mut side = 1.0f32;
    let step = g.zigzag_length.max(2.0);
    walk(line, step, |p, dir, _| {
        let nx = dir[1] * g.zigzag_amplitude * side;
        let nz = -dir[0] * g.zigzag_amplitude * side;
        out.push([p[0] + nx, p[1] + nz]);
        side = -side;
    });
    if out.len() < 2 { line.to_vec() } else { out }
}

/// Terrain modifier carving the zigzag trench into the ground.
pub fn trench_modifier(
    base: &crate::terrain::Heightmap,
    id: u64,
    name: &str,
    line: &[[f32; 2]],
    g: &TrenchGen,
) -> Option<crate::world::TerrainModifier> {
    let path = trench_path(line, g);
    if path.len() < 2 {
        return None;
    }
    let heights: Vec<f32> = path.iter().map(|p| base.sample(p[0], p[1])).collect();
    let n = path.len() as f32;
    let x = path.iter().map(|p| p[0]).sum::<f32>() / n;
    let z = path.iter().map(|p| p[1]).sum::<f32>() / n;
    Some(crate::world::TerrainModifier {
        id,
        name: name.to_string(),
        enabled: true,
        x,
        z,
        yaw: 0.0,
        shape: crate::world::ModShape::Line {
            points: path,
            heights,
            half_width: (g.width * 0.5).max(0.5),
            gaps: Vec::new(),
            bank: None,
            channel: None,
        },
        mode: crate::world::ModMode::Offset,
        target: None,
        amount: -g.depth.abs(),
        falloff: g.falloff.max(0.5),
        attached: None,
        follow: false,
    })
}

/// Paints dirt/soil along the zigzag trench.
pub fn trench_mask(w: &World, lines: &[Vec<[f32; 2]>], g: &TrenchGen) -> Vec<u8> {
    let Some(layer) = find_layer(w, &g.surface, &["dirt", "soil", "mud", "gravel"]) else {
        return w.mask.data.clone();
    };
    let paths: Vec<Vec<[f32; 2]>> = lines.iter().map(|l| trench_path(l, g)).collect();
    let reach = g.width * 0.5 + g.falloff * 0.8;
    paint_mask(w, |x, z| {
        let hit = paths.iter().any(|l| l.windows(2).any(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
            (x - a[0] - dx * t).hypot(z - a[1] - dz * t) <= reach
        }));
        hit.then_some(layer)
    })
}

/// Places sandbags along the parapet, timbers/crates, and barbed wire in front of the trench.
pub fn trench_objects(w: &mut World, lines: &[Vec<[f32; 2]>], g: &TrenchGen) -> Result<Vec<Obj>> {
    use rand::Rng;
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x72e4c4);
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let mut out = Vec::new();
    let mut place = |w: &mut World, x: f32, z: f32, yaw: f32, align: bool, model: &str| {
        if x < 0.0 || z < 0.0 || x > size || z > size || w.height.sample(x, z) < sea {
            return;
        }
        let y = yaw.rem_euclid(360.0);
        let (pitch, roll) = if align { slope_angles(&w.height, x, z, y) } else { (0.0, 0.0) };
        let m = w.objects.intern(model);
        out.push(Obj { x, z, elevation: 0.0, yaw: y, pitch, roll, scale: 1.0, model: m, flags: 0 });
    };
    for line in lines {
        let path = trench_path(line, g);
        if path.len() < 2 {
            continue;
        }
        if g.parapet_sandbags {
            let rim = g.width * 0.5 + 1.1;
            walk(&path, 4.3, |p, dir, _| {
                if rng.gen::<f32>() < 0.12 {
                    return;
                }
                let x = p[0] + dir[1] * rim;
                let z = p[1] - dir[0] * rim;
                let yaw = dir[0].atan2(dir[1]).to_degrees() + 90.0 + rng.gen_range(-4.0..4.0);
                place(w, x, z, yaw, true, r"dz\structures\military\misc\Misc_BagFence_3m.p3d");
            });
        }
        if g.add_wire {
            let off = g.width * 0.5 + g.wire_offset.max(1.5);
            walk(line, 6.5, |p, dir, _| {
                let x = p[0] + dir[1] * off + rng.gen_range(-0.5..0.5);
                let z = p[1] - dir[0] * off + rng.gen_range(-0.5..0.5);
                let yaw = dir[0].atan2(dir[1]).to_degrees() + 90.0 + rng.gen_range(-10.0..10.0);
                let m = if rng.gen_bool(0.6) { r"dz\structures\military\misc\Misc_RazorWire.p3d" } else { r"dz\structures\military\misc\Misc_BarbedWire.p3d" };
                place(w, x, z, yaw, true, m);
            });
        }
        if g.add_timbers {
            let back = -(g.width * 0.5 + 1.8);
            walk(&path, 14.0, |p, dir, _| {
                let x = p[0] + dir[1] * back + rng.gen_range(-0.6..0.6);
                let z = p[1] - dir[0] * back + rng.gen_range(-0.6..0.6);
                let yaw = dir[0].atan2(dir[1]).to_degrees() + rng.gen_range(-20.0..20.0);
                let m = match rng.gen_range(0..3) {
                    0 => r"dz\structures\industrial\misc\misc_boardspack1.p3d",
                    1 => r"dz\structures\military\misc\Misc_SupplyBox1.p3d",
                    _ => r"dz\structures\industrial\misc\misc_barrelempty.p3d",
                };
                place(w, x, z, yaw, true, m);
            });
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------- tourist trails and forest footpaths

/// Trail blaze colour matching vanilla Chernarus/Livonia wooden trail poles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrailColor {
    Red,
    Blue,
    Green,
    Yellow,
}

impl Default for TrailColor {
    fn default() -> Self {
        Self::Red
    }
}

impl TrailColor {
    pub fn pole_model(self) -> &'static str {
        match self {
            Self::Red => r"dz\structures\signs\tourist\Trail_WoodenPole_R.p3d",
            Self::Blue => r"dz\structures\signs\tourist\Trail_WoodenPole_B.p3d",
            Self::Green => r"dz\structures\signs\tourist\Trail_WoodenPole_G.p3d",
            Self::Yellow => r"dz\structures\signs\tourist\Trail_WoodenPole_Y.p3d",
        }
    }
}

/// Tourist trail or forest footpath along a polyline/road: paints a narrow surface path, clears
/// trees/bushes from the corridor, and places trail marker poles, trail maps and resting benches.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TrailGen {
    pub line: crate::library::LineOptions,
    /// Width of the painted footpath in metres.
    pub width: f32,
    /// Ragged edge noise in metres.
    pub edge_noise: f32,
    /// Path surface; empty auto-picks dirt/soil/gravel.
    pub surface: String,
    /// Clear trees and bushes inside the trail corridor (restored if the generator is removed).
    pub clear_corridor: bool,
    /// Half-width of the vegetation clearing corridor in metres.
    pub clear_width: f32,
    pub marker_color: TrailColor,
    /// Metres between trail marker poles (0 = none).
    pub marker_spacing: f32,
    /// Metres between roadside resting benches (0 = none).
    pub bench_spacing: f32,
    /// Place a tourist map board at the start of the trail.
    pub add_map_board: bool,
    pub seed: u64,
}

impl Default for TrailGen {
    fn default() -> Self {
        Self {
            line: crate::library::LineOptions { mode: crate::library::LineMode::Bezier, offset: 0.0 },
            width: 2.2,
            edge_noise: 0.5,
            surface: String::new(),
            clear_corridor: true,
            clear_width: 2.4,
            marker_color: TrailColor::Red,
            marker_spacing: 120.0,
            bench_spacing: 350.0,
            add_map_board: true,
            seed: 1,
        }
    }
}

/// Paints the narrow footpath surface along each trail line.
pub fn trail_mask(w: &World, lines: &[Vec<[f32; 2]>], g: &TrailGen) -> Vec<u8> {
    let Some(layer) = find_layer(w, &g.surface, &["dirt", "soil", "gravel"]) else {
        return w.mask.data.clone();
    };
    let smooth: Vec<Vec<[f32; 2]>> = lines.iter().map(|l| crate::gen::prepare_line(l, &g.line)).collect();
    let half = (g.width * 0.5).max(0.4);
    let noise = Perlin::new(g.seed ^ 0x74a11);
    paint_mask(w, |x, z| {
        let r = half + ragged(&noise, x, z, g.edge_noise);
        let hit = smooth.iter().any(|l| l.windows(2).any(|s| {
            let (a, b) = (s[0], s[1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let t = (((x - a[0]) * dx + (z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
            (x - a[0] - dx * t).hypot(z - a[1] - dz * t) <= r
        }));
        hit.then_some(layer)
    })
}

/// Places trail marker poles, resting benches and start map board along each trail.
pub fn trail_objects(w: &mut World, lines: &[Vec<[f32; 2]>], g: &TrailGen) -> Result<Vec<Obj>> {
    use rand::Rng;
    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0x74a11);
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let mut out = Vec::new();
    let mut place = |w: &mut World, x: f32, z: f32, yaw: f32, model: &str| {
        if x < 0.0 || z < 0.0 || x > size || z > size || w.height.sample(x, z) < sea {
            return;
        }
        let m = w.objects.intern(model);
        out.push(Obj { x, z, elevation: 0.0, yaw: yaw.rem_euclid(360.0), pitch: 0.0, roll: 0.0, scale: 1.0, model: m, flags: 0 });
    };
    let side_off = (g.width * 0.5 + 1.1).max(1.6);
    for raw in lines {
        let line = crate::gen::prepare_line(raw, &g.line);
        if line.len() < 2 {
            continue;
        }
        if g.add_map_board {
            let (a, b) = (line[0], line[1]);
            let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-3);
            let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
            let x = a[0] + dir[1] * (side_off + 0.6);
            let z = a[1] - dir[0] * (side_off + 0.6);
            let yaw = dir[0].atan2(dir[1]).to_degrees() - 90.0;
            place(w, x, z, yaw, r"dz\structures\signs\tourist\TrailMap_NoArrow.p3d");
        }
        if g.marker_spacing > 1.0 {
            let pole = g.marker_color.pole_model();
            let mut idx = 0usize;
            walk(&line, g.marker_spacing, |p, dir, along| {
                if along < 8.0 {
                    return;
                }
                let sign = if idx % 2 == 0 { 1.0 } else { -1.0 };
                let x = p[0] + dir[1] * side_off * sign;
                let z = p[1] - dir[0] * side_off * sign;
                let yaw = dir[0].atan2(dir[1]).to_degrees() + rng.gen_range(-20.0..20.0);
                place(w, x, z, yaw, pole);
                idx += 1;
            });
        }
        if g.bench_spacing > 5.0 {
            walk(&line, g.bench_spacing, |p, dir, along| {
                if along < 20.0 {
                    return;
                }
                let sign = if rng.gen_bool(0.5) { 1.0 } else { -1.0 };
                let x = p[0] + dir[1] * (side_off + 0.8) * sign;
                let z = p[1] - dir[0] * (side_off + 0.8) * sign;
                let yaw = dir[0].atan2(dir[1]).to_degrees() + if sign > 0.0 { 270.0 } else { 90.0 };
                place(w, x, z, yaw, r"dz\structures\residential\misc\Misc_Bench1.p3d");
            });
        }
    }
    Ok(out)
}

/// Finds vegetation objects (trees/bushes) inside the cleared trail corridor so they can be
/// removed and restored cleanly when the generator re-runs or is deleted.
pub fn trail_clear_ids(w: &World, lines: &[Vec<[f32; 2]>], g: &TrailGen, skip_ids: &[u32]) -> Vec<u32> {
    if !g.clear_corridor || g.clear_width <= 0.1 {
        return Vec::new();
    }
    let smooth: Vec<Vec<[f32; 2]>> = lines.iter().map(|l| crate::gen::prepare_line(l, &g.line)).collect();
    let r = g.clear_width;
    let trail_grid = SegmentGrid::new(&smooth, 32.0);
    let Some([x0, z0, x1, z1]) = trail_grid.bounds else {
        return Vec::new();
    };
    let skip: std::collections::HashSet<u32> = skip_ids.iter().copied().collect();
    let mut out = Vec::new();
    w.objects.for_each_in(x0 - r, z0 - r, x1 + r, z1 + r, |id, o| {
        if skip.contains(&id) {
            return;
        }
        let p = w.objects.model_path(o).to_ascii_lowercase();
        if !(p.contains("\\plants") || p.contains("plants_")) {
            return;
        }
        if trail_grid.within(o.x, o.z, r, true) {
            out.push(id);
        }
    });
    out.sort_unstable();
    out
}

// ---------------------------------------------------------------- bend line (guardrails on curves)

/// Which side of a road bend objects are placed on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BendSide {
    /// Outside of the curve (e.g. highway guardrails).
    #[default]
    Outer,
    /// Inside of the curve.
    Inner,
    /// Both outside and inside of the curve.
    Both,
}

/// Places objects along a line or road, only on curved stretches tighter than `max_radius`
/// (e.g. metal guardrails along the outer edge of road bends, or curve chevron signs).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct BendLineGen {
    /// Main model placed end-to-end or spaced along each curved stretch.
    pub model: String,
    /// Optional object preset used instead of `model`.
    pub preset: Option<u64>,
    #[serde(skip)]
    pub resolved: Vec<(String, f32)>,
    /// Optional piece placed at the start of each curved run (e.g. sloped guardrail end).
    pub start_model: String,
    /// Optional piece placed at the end of each curved run.
    pub end_model: String,
    /// Side of the bend that receives objects.
    pub side: BendSide,
    /// Metres from the centre of the road/line to the object row.
    pub offset: f32,
    /// Bends tighter than this turning radius (m) receive objects.
    pub max_radius: f32,
    /// Minimum total turn angle of a bend (°); gentler wiggles are skipped.
    pub min_angle: f32,
    /// Minimum length of a curved stretch (m) to place objects on.
    pub min_length: f32,
    /// Metres added before the curve starts and after it straightens out.
    pub extend: f32,
    /// Join two bends turning the same way when the straight gap between them is shorter than this (m).
    pub merge_gap: f32,
    /// Gap between pieces in metres (0 = pieces touch end-to-end; positive spaces them out).
    pub spacing: f32,
    /// Extra turn of every piece in degrees (e.g. 180° to flip front and back).
    pub yaw_offset: f32,
    /// Mirror traversal on opposite sides of the road so objects always face the road.
    pub face_road: bool,
    /// Align pitch and roll to the terrain slope.
    pub follow_slope: bool,
    /// Vertical offset in metres (negative sinks slightly into the verge).
    pub sink: f32,
    /// Which routes to follow when dropped on the whole map.
    pub follow: Follow,
    /// The part of them, by the places they run through.
    #[serde(skip_serializing_if = "RoadPlace::is_all")]
    pub place: RoadPlace,
    /// On the whole map: metres from the edge of each road, wide or narrow, instead of `offset`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_edge: Option<f32>,
    /// On the whole map only roads with a hard surface.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub paved_only: bool,
    pub seed: u64,
}

impl BendLineGen {
    /// Crash barriers on the bends of the roads between the places of the map.
    pub fn crash_barriers() -> Self {
        let model = |n: &str| format!(r"dz\structures_takistan\roads\misc\misc_crashbarrier_01_{n}_lc.p3d");
        Self {
            model: model("4m"), start_model: model("end_r"), end_model: model("end_l"), spacing: -0.1, follow_slope: false,
            place: RoadPlace::Outside, from_edge: Some(0.5), paved_only: true, ..Self::default()
        }
    }

    /// The same of the older barrier, which needs no other part of the game than the first map.
    pub fn plain_barriers() -> Self {
        Self { model: r"dz\structures\residential\misc\misc_crashbarrier.p3d".into(), start_model: String::new(), end_model: String::new(), follow_slope: true, ..Self::crash_barriers() }
    }

    fn outdoors(&self) -> bool {
        self.place == RoadPlace::Outside
    }
}

impl Default for BendLineGen {
    fn default() -> Self {
        Self {
            model: r"dz\structures\walls\Wall_Railing_1.p3d".into(),
            preset: None,
            resolved: Vec::new(),
            start_model: r"dz\structures\walls\Wall_Railing_1_EndL.p3d".into(),
            end_model: r"dz\structures\walls\Wall_Railing_1_EndR.p3d".into(),
            side: BendSide::Outer,
            offset: 5.0,
            max_radius: 120.0,
            min_angle: 15.0,
            min_length: 6.0,
            extend: 4.0,
            merge_gap: 10.0,
            spacing: 0.0,
            yaw_offset: 0.0,
            face_road: true,
            follow_slope: true,
            sink: 0.0,
            follow: Follow::Roads,
            place: RoadPlace::All,
            from_edge: None,
            paved_only: false,
            seed: 1,
        }
    }
}

/// [`bend_line_objects`] along the roads of the map (see [`bend_roads`]), off what stands there.
/// `w` has the objects of the map but those the generator made before.
pub fn bend_road_objects(w: &mut World, db: &crate::model_info::ModelDb, g: &BendLineGen, lines: &[(f32, Vec<[f32; 2]>)], roads: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    let mut out = Vec::new();
    let mut halves: Vec<f32> = lines.iter().map(|l| l.0).collect();
    halves.sort_by(f32::total_cmp);
    halves.dedup();
    if g.from_edge.is_none() {
        let all: Vec<_> = lines.iter().map(|l| l.1.clone()).collect();
        out = bend_line_objects(w, db, g, &all, roads)?;
    }
    for h in halves.into_iter().filter(|_| g.from_edge.is_some()) {
        let mine: Vec<_> = lines.iter().filter(|l| l.0 == h).map(|l| l.1.clone()).collect();
        out.extend(bend_line_objects(w, db, &BendLineGen { offset: h + g.from_edge.unwrap_or(0.0), ..g.clone() }, &mine, roads)?);
    }
    let taken = crate::footprint::Taken::of(w, db, true, |_| false);
    out.retain(|o| taken.free(w, db, o, 0.05));
    Ok(out)
}

/// Resamples a polyline at roughly uniform step `ds` and returns `(points, arc_lengths)`.
fn resample_line(line: &[[f32; 2]], ds: f32) -> (Vec<[f32; 2]>, Vec<f32>) {
    let mut pts = Vec::new();
    let mut dist = Vec::new();
    if line.len() < 2 {
        return (pts, dist);
    }
    pts.push(line[0]);
    dist.push(0.0);
    let mut acc = 0.0f32;
    for seg in line.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        let d = (b[0] - a[0]).hypot(b[1] - a[1]);
        if d < 1e-4 {
            continue;
        }
        let steps = (d / ds).ceil().max(1.0) as usize;
        for k in 1..=steps {
            let t = k as f32 / steps as f32;
            pts.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            dist.push(acc + d * t);
        }
        acc += d;
    }
    (pts, dist)
}

/// Interpolates `(position, unit_tangent)` at arc length `s` along `(pts, dist)`.
fn sample_at(pts: &[[f32; 2]], dist: &[f32], s: f32) -> ([f32; 2], [f32; 2]) {
    let total = *dist.last().unwrap_or(&0.0);
    let s = s.clamp(0.0, total);
    let i = dist.partition_point(|&d| d < s).clamp(1, pts.len() - 1);
    let (a, b) = (pts[i - 1], pts[i]);
    let seg = (dist[i] - dist[i - 1]).max(1e-6);
    let t = ((s - dist[i - 1]) / seg).clamp(0.0, 1.0);
    let dx = b[0] - a[0];
    let dz = b[1] - a[1];
    let l = dx.hypot(dz).max(1e-6);
    ([a[0] + dx * t, a[1] + dz * t], [dx / l, dz / l])
}

/// Finds curved stretches `(s_start, s_end, turn_dir)` along `(pts, dist)` where `turn_dir` is
/// `+1` for a left turn (`x` east, `z` north) and `-1` for a right turn.
pub fn find_bends(pts: &[[f32; 2]], dist: &[f32], max_radius: f32, min_angle_deg: f32, min_length: f32, extend: f32, merge_gap: f32) -> Vec<(f32, f32, i8)> {
    let n = pts.len();
    let total = *dist.last().unwrap_or(&0.0);
    if n < 3 || total < 1.0 {
        return Vec::new();
    }
    let avg_ds = (total / (n - 1) as f32).max(0.25);
    let hw = (max_radius * 0.08).clamp(4.0, 12.0);
    let k = (hw / avg_ds).round().max(1.0) as usize;
    let unit_vec = |a: [f32; 2], b: [f32; 2]| -> [f32; 2] {
        let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
        let l = dx.hypot(dz).max(1e-6);
        [dx / l, dz / l]
    };
    let mut kappa = vec![0.0f32; n];
    for i in 0..n {
        let i0 = i.saturating_sub(k);
        let i1 = (i + k).min(n - 1);
        if i0 == i || i1 == i {
            continue;
        }
        let tin = unit_vec(pts[i0], pts[i]);
        let tout = unit_vec(pts[i], pts[i1]);
        let cross = tin[0] * tout[1] - tin[1] * tout[0];
        let dot = (tin[0] * tout[0] + tin[1] * tout[1]).clamp(-1.0, 1.0);
        let dtheta = cross.atan2(dot);
        let span = 0.5 * (dist[i1] - dist[i0]);
        if span > 0.25 {
            kappa[i] = dtheta / span;
        }
    }
    // Fill endpoint curvatures from their neighbours so bends starting right at an end are caught.
    if n >= 3 {
        kappa[0] = kappa[1];
        kappa[n - 1] = kappa[n - 2];
    }
    let min_kappa = 1.0 / max_radius.max(1.0);
    let mut out = Vec::new();
    for dir in [1i8, -1i8] {
        let sign = dir as f32;
        let mut raw: Vec<(usize, usize)> = Vec::new();
        let mut i = 0;
        while i < n {
            if kappa[i] * sign >= min_kappa {
                let start = i;
                while i + 1 < n && kappa[i + 1] * sign >= min_kappa {
                    i += 1;
                }
                raw.push((start, i));
            }
            i += 1;
        }
        // Merge runs turning the same way across short straight gaps.
        let mut merged: Vec<(usize, usize)> = Vec::new();
        for (a, b) in raw {
            if let Some(last) = merged.last_mut() {
                if dist[a] - dist[last.1] <= merge_gap.max(0.0) {
                    last.1 = b;
                    continue;
                }
            }
            merged.push((a, b));
        }
        for (a, b) in merged {
            let run_len = dist[b] - dist[a];
            if run_len < min_length.max(0.0) {
                continue;
            }
            // Integrate turning angle across the run (radians -> degrees).
            let mut turn_rad = 0.0f32;
            for j in a..b {
                let ds = (dist[j + 1] - dist[j]).max(0.0);
                turn_rad += 0.5 * (kappa[j] + kappa[j + 1]) * sign * ds;
            }
            if turn_rad.to_degrees() < min_angle_deg.max(0.0) {
                continue;
            }
            let s0 = (dist[a] - extend.max(0.0)).max(0.0);
            let s1 = (dist[b] + extend.max(0.0)).min(total);
            if s1 - s0 > 0.5 {
                out.push((s0, s1, dir));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out
}

/// Places objects along the curved sections of `lines` (for example guardrails on the outer
/// edge of road bends), keeping clear of crossing roads in `roads`.
pub fn bend_line_objects(w: &mut World, db: &crate::model_info::ModelDb, g: &BendLineGen, lines: &[Vec<[f32; 2]>], roads: &[Vec<[f32; 2]>]) -> Result<Vec<Obj>> {
    struct Piece {
        model: u32,
        length: f32,
        along_x: bool,
        shift: f32,
        weight: f32,
    }
    let piece_of = |w: &mut World, path: &str, weight: f32| -> Piece {
        let key = crate::objects::ObjectStore::normalize_path(path);
        let info = db.get(&key);
        let (lx, lz) = if info.known { (info.max[0] - info.min[0], info.max[2] - info.min[2]) } else { (4.0, 0.5) };
        let along_x = lx > lz;
        let (cx, cz) = if info.known { ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5) } else { (0.0, 0.0) };
        Piece {
            model: w.objects.intern(path),
            length: lx.max(lz).max(0.5),
            along_x,
            shift: if along_x { -cx } else { cz },
            weight,
        }
    };
    let list: Vec<(String, f32)> = if g.resolved.is_empty() { vec![(g.model.clone(), 1.0)] } else { g.resolved.clone() };
    let pieces: Vec<Piece> = list.iter().filter(|m| !m.0.trim().is_empty() && m.1 > 0.0).map(|(m, k)| piece_of(w, m.trim(), *k)).collect();
    if pieces.is_empty() {
        return Ok(Vec::new());
    }
    let total_w: f32 = pieces.iter().map(|p| p.weight).sum();
    let start_piece = (!g.start_model.trim().is_empty()).then(|| piece_of(w, g.start_model.trim(), 1.0));
    let end_piece = (!g.end_model.trim().is_empty()).then(|| piece_of(w, g.end_model.trim(), 1.0));

    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let clearance = if g.offset.abs() > 0.6 { (g.offset.abs() * 0.72).max(2.0) } else { 0.0 };
    let road_grid = if clearance > 0.0 { Some(SegmentGrid::new(roads, 32.0)) } else { None };
    let on_other_road = |x: f32, z: f32| -> bool {
        road_grid.as_ref().is_some_and(|grid| grid.within(x, z, clearance, false))
    };

    let mut rng = StdRng::seed_from_u64(g.seed.wrapping_mul(0x9e3779b97f4a7c15) ^ 0xbe4d114e);
    let mut out = Vec::new();
    let pick_piece = |rng: &mut StdRng| -> usize {
        if pieces.len() == 1 {
            return 0;
        }
        let mut r = rng.gen::<f32>() * total_w;
        for (i, p) in pieces.iter().enumerate() {
            r -= p.weight;
            if r <= 0.0 {
                return i;
            }
        }
        pieces.len() - 1
    };

    for line in lines {
        if line.len() < 2 {
            continue;
        }
        let (pts, dist) = resample_line(line, 2.0);
        let bends = find_bends(&pts, &dist, g.max_radius, g.min_angle, g.min_length, g.extend, g.merge_gap);
        for (s0, s1, dir) in bends {
            // Left turn (`dir = +1`) -> outer is Right (`+1.0`), inner is Left (`-1.0`).
            // Right turn (`dir = -1`) -> outer is Left (`-1.0`), inner is Right (`+1.0`).
            let outer_sign = dir as f32;
            let inner_sign = -(dir as f32);
            let sides: Vec<f32> = match g.side {
                BendSide::Outer => vec![outer_sign],
                BendSide::Inner => vec![inner_sign],
                BendSide::Both => vec![outer_sign, inner_sign],
            };
            for side_sign in sides {
                // Build offset curve along [s0, s1].
                let steps = ((s1 - s0) / 2.0).ceil().max(2.0) as usize;
                let mut offset_pts: Vec<[f32; 2]> = Vec::with_capacity(steps + 1);
                for k in 0..=steps {
                    let s = s0 + (s1 - s0) * (k as f32 / steps as f32);
                    let (p, t) = sample_at(&pts, &dist, s);
                    // Right normal is [t[1], -t[0]] (side_sign +1), left normal is [-t[1], t[0]] (side_sign -1).
                    let nx = side_sign * t[1];
                    let nz = -side_sign * t[0];
                    offset_pts.push([p[0] + nx * g.offset, p[1] + nz * g.offset]);
                }
                // Reversing traversal on the left side keeps the road on the exact same side of
                // every placed piece, so guardrails and sloped ends always face the road.
                if g.face_road && side_sign < 0.0 {
                    offset_pts.reverse();
                }
                let (opts, odist) = resample_line(&offset_pts, 1.0);
                let run_len = *odist.last().unwrap_or(&0.0);
                if run_len < 0.5 {
                    continue;
                }
                let mut place_segment = |piece: &Piece, a_dist: f32, b_dist: f32| {
                    let (p0, _) = sample_at(&opts, &odist, a_dist);
                    let (p1, _) = sample_at(&opts, &odist, b_dist);
                    let dx = p1[0] - p0[0];
                    let dz = p1[1] - p0[1];
                    let chord = dx.hypot(dz);
                    if chord < 1e-3 {
                        return;
                    }
                    let (ux, uz) = (dx / chord, dz / chord);
                    let mid_x = (p0[0] + p1[0]) * 0.5 + ux * piece.shift;
                    let mid_z = (p0[1] + p1[1]) * 0.5 + uz * piece.shift;
                    if mid_x < 0.0 || mid_z < 0.0 || mid_x > size || mid_z > size || w.height.sample(mid_x, mid_z) < sea || on_other_road(mid_x, mid_z) {
                        return;
                    }
                    let base = dx.atan2(dz).to_degrees() + if piece.along_x { 90.0 } else { 0.0 };
                    let yaw = (base + g.yaw_offset).rem_euclid(360.0);
                    let (pitch, roll) = if g.follow_slope { slope_angles(&w.height, mid_x, mid_z, yaw) } else { (0.0, 0.0) };
                    out.push(Obj { x: mid_x, z: mid_z, elevation: g.sink, yaw, pitch, roll, scale: 1.0, model: piece.model, flags: 0 });
                };

                let mut at = 0.0f32;
                let end_reserve = end_piece.as_ref().map_or(0.0, |p| p.length.min(run_len * 0.4));
                if let Some(sp) = &start_piece {
                    let len = sp.length.min(run_len * 0.4);
                    if len > 0.2 {
                        place_segment(sp, 0.0, len);
                        at = (len + g.spacing).max(0.25);
                    }
                }
                let mid_end = (run_len - end_reserve).max(at);
                while at + 0.2 < mid_end {
                    let p = &pieces[pick_piece(&mut rng)];
                    let seg_end = (at + p.length).min(mid_end);
                    if seg_end - at < p.length * 0.45 && at > 0.0 {
                        break;
                    }
                    place_segment(p, at, at + p.length);
                    at += (p.length + g.spacing).max(0.25);
                }
                if let Some(ep) = &end_piece {
                    let e_start = at.min((run_len - ep.length).max(0.0));
                    if run_len - e_start > 0.2 {
                        place_segment(ep, e_start, (e_start + ep.length).min(run_len));
                    }
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{SurfaceLayer, WorldMeta};

    /// Painting polygon by polygon gives the same pixels as looking at the whole mask.
    #[test]
    fn polygon_tiles_match_the_mask_of_the_polygons() {
        use crate::maskmod::{NONE, TILE};
        let mut w = World::new(WorldMeta::new("Tiles", 64, 8.0), 0.0);
        w.mask = crate::terrain::MaskMap::new(300, 300, 9);
        let square = |x: f32, z: f32, r: f32| vec![[x - r, z - r * 0.6], [x + r, z - r], [x + r * 0.7, z + r], [x - r * 0.9, z + r * 0.8]];
        let first = vec![square(100.0, 120.0, 60.0), square(5.0, 505.0, 40.0), square(300.0, 260.0, 90.0)];
        let second = vec![square(320.0, 250.0, 50.0)];
        let tiles = polygon_tiles(&w, &[(3, &first), (4, &second)]);
        let (a, b) = (polygons_mask(&w, &first, 3), polygons_mask(&w, &second, 4));
        for y in 0..300 {
            for x in 0..300 {
                let k = y * 300 + x;
                let want = if b[k] == 4 { 4 } else if a[k] == 3 { 3 } else { NONE };
                let got = tiles.get(&((x / TILE) as u16, (y / TILE) as u16)).map_or(NONE, |t| t[(y % TILE) * TILE + x % TILE]);
                assert_eq!(got, want, "pixel {x}, {y}");
            }
        }
        assert!(tiles.len() < 9, "only the tiles painted are made");
    }

    /// Sea in the west, land rising to the east; a steep wall at x 150..170.
    fn world() -> World {
        let mut w = World::new(WorldMeta::new("T", 64, 4.0), 0.0);
        for j in 0..64 {
            for i in 0..64 {
                let x = i as f32 * 4.0;
                let h = if x < 40.0 { -3.0 } else if x < 150.0 { (x - 40.0) * 0.05 } else if x < 170.0 { 5.5 + (x - 150.0) * 1.5 } else { 35.5 };
                w.base.set(i, j, h);
            }
        }
        w.recompose(None);
        w.mask = crate::terrain::MaskMap::new(64, 64, 0);
        w.layers = ["grass", "sand", "rock", "stubble", "field"].iter().map(|n| SurfaceLayer { name: n.to_string(), texture: String::new(), material: String::new(), color: [0, 0, 0] }).collect();
        w
    }

    fn mask_at(w: &World, m: &[u8], x: f32, z: f32) -> u8 {
        let size = w.meta.size_m();
        let (px, py) = ((x / size * 64.0) as usize, ((1.0 - z / size) * 64.0) as usize);
        m[py * 64 + px]
    }

    #[test]
    fn the_coast_has_a_beach_by_the_water_and_rock_on_the_wall() {
        let w = world();
        let g = CoastGen { edge_noise: 0.0, ..Default::default() };
        let maps = TerrainMaps::sea(&w.height, 0.0);
        let m = coast_mask(&w, &g, &maps, None);
        assert_eq!(mask_at(&w, &m, 50.0, 128.0), 1, "sand by the water");
        assert_eq!(mask_at(&w, &m, 130.0, 128.0), 0, "grass further inland");
        assert_eq!(mask_at(&w, &m, 20.0, 128.0), 1, "sand under shallow water");
    }

    #[test]
    fn beaches_are_laid_to_a_gentle_slope() {
        let mut w = world();
        // A bump on the beach.
        w.base.set(13, 32, 2.5);
        let mut h = w.base.clone();
        coast_heights(&mut h, 0.0, &CoastGen::default());
        assert!(h.at(13, 32) < 2.0, "{}", h.at(13, 32));
    }

    #[test]
    fn cliffs_get_rocks_and_rock_surface() {
        let mut w = world();
        let g = CliffGen { density: 400.0, min_distance: 3.0, ..Default::default() };
        let objects = cliff_objects(&mut w, &g, None, [0.0, 0.0, 256.0, 256.0], &Job::default()).unwrap();
        assert!(!objects.is_empty());
        assert!(objects.iter().all(|o| o.x > 140.0 && o.x < 180.0), "only on the wall");
        let m = cliff_mask(&w, &g, None);
        assert_eq!(mask_at(&w, &m, 160.0, 128.0), 2);
        assert_eq!(mask_at(&w, &m, 100.0, 128.0), 0);
    }

    #[test]
    fn cliff_rocks_embed_by_size_and_run_along_the_slope() {
        let mut w = world();
        let make = |name: &str| CliffGen {
            objects: ObjectSet { models: vec![(format!("dz\\rocks\\{name}.p3d"), 1.0)], scale_min: 1.0, scale_max: 1.0, align: false, ..Default::default() },
            density: 400.0,
            min_distance: 6.0,
            ..Default::default()
        };
        let wall1 = cliff_objects(&mut w, &make("rock_wallh1"), None, [0.0, 0.0, 256.0, 256.0], &Job::default()).unwrap();
        let apart2 = cliff_objects(&mut w, &make("rock_apart2"), None, [0.0, 0.0, 256.0, 256.0], &Job::default()).unwrap();
        assert!(!wall1.is_empty() && !apart2.is_empty());
        // Larger wallh1 (28 m tall) must be embedded deeper than apart2 (5 m tall).
        let avg_elev = |v: &[Obj]| v.iter().map(|o| o.elevation).sum::<f32>() / v.len() as f32;
        assert!(avg_elev(&wall1) < avg_elev(&apart2) - 4.0, "wall1={} apart2={}", avg_elev(&wall1), avg_elev(&apart2));
        // On the east-west facing wall, rock_wallh1 (long along Z) turns roughly north-south.
        for o in &wall1 {
            let n = w.height.normal(o.x, o.z);
            let down = n[0].atan2(n[2]).to_degrees();
            let mut d = (o.yaw - down) % 360.0;
            if d > 180.0 { d -= 360.0; }
            if d < -180.0 { d += 360.0; }
            assert!((d.abs() - 90.0).abs() <= 25.0, "yaw={} down={} diff={d}", o.yaw, down);
            // Rocks should visibly tilt with the steep slope in 3D instead of staying upright.
            let tilt = o.pitch.hypot(o.roll);
            assert!(tilt > 10.0, "expected rock to tilt with the wall, got pitch={} roll={}", o.pitch, o.roll);
        }
    }

    #[test]
    fn fields_are_strips_with_balks() {
        let w = world();
        let field = vec![[60.0, 20.0], [140.0, 20.0], [140.0, 240.0], [60.0, 240.0]];
        let g = FieldGen { min_width: 20.0, max_width: 20.0, balk_width: 6.0, ..Default::default() };
        let m = field_mask(&w, &g, std::slice::from_ref(&field));
        let inside: Vec<u8> = (0..20).map(|k| mask_at(&w, &m, 62.0 + k as f32 * 4.0, 128.0)).collect();
        assert!(inside.iter().all(|l| [0, 3, 4].contains(l)), "{inside:?}");
        assert!(inside.contains(&0), "a balk between strips: {inside:?}");
        assert_eq!(mask_at(&w, &m, 200.0, 128.0), 0, "nothing outside the field");
    }

    #[test]
    fn strips_are_cut_into_fields_of_the_length_asked_for() {
        let mut w = world();
        let field = vec![[10.0, 10.0], [250.0, 10.0], [250.0, 250.0], [10.0, 250.0]];
        let whole = FieldGen { min_width: 30.0, max_width: 30.0, min_length: 0.0, max_length: 0.0, angle: Some(0.0), uneven: 0.0, ..Default::default() };
        let cut = FieldGen { min_length: 50.0, max_length: 60.0, ..whole.clone() };
        let of = |g: &FieldGen| field_strips(&w, g, std::slice::from_ref(&field)).remove(0);
        assert!(of(&whole).edges.iter().all(|e| e.1.len() == 1));
        let s = of(&cut);
        assert!(s.edges.iter().all(|e| (4..=6).contains(&e.1.len())), "{:?}", s.edges);
        // The cuts leave the strips where they were.
        assert_eq!(of(&whole).edges.iter().map(|e| e.0).collect::<Vec<_>>(), s.edges.iter().map(|e| e.0).collect::<Vec<_>>());
        // A bale never lies on a balk.
        let g = FieldGen { balk_width: 4.0, density: 20.0, ..cut };
        let bales = field_objects(&mut w, &g, std::slice::from_ref(&field)).unwrap();
        assert!(!bales.is_empty() && bales.iter().all(|o| s.at(o.x, o.z).1 >= 6.0));
    }

    #[test]
    fn fields_come_in_the_number_and_share_asked_for() {
        let w = world();
        let field = vec![[10.0, 10.0], [250.0, 10.0], [250.0, 250.0], [10.0, 250.0]];
        let of = |g: &FieldGen| field_strips(&w, g, std::slice::from_ref(&field)).remove(0);
        for count in [4, 12, 40] {
            let n = of(&FieldGen { count, ..Default::default() }).inside().len();
            assert!(n.abs_diff(count as usize) <= 1 + count as usize / 8, "{n} of {count}");
        }
        let s = of(&FieldGen { count: 20, amount: 0.5, ..Default::default() });
        let n = s.inside().len();
        assert_eq!(s.off.len(), n - (n as f32 * 0.5).round() as usize);
        assert!(of(&FieldGen { amount: 0.0, ..Default::default() }).inside().iter().all(|f| of(&FieldGen { amount: 0.0, ..Default::default() }).off.contains(&f.0)));
        // What is left out stays in the mask as it was.
        assert_eq!(field_mask(&w, &FieldGen { amount: 0.0, ..Default::default() }, std::slice::from_ref(&field)), w.mask.data);
    }

    #[test]
    fn strips_bend_and_follow_the_slope() {
        let mut w = world();
        let field = vec![[10.0, 10.0], [250.0, 10.0], [250.0, 250.0], [10.0, 250.0]];
        let straight = FieldGen { min_width: 30.0, max_width: 30.0, max_length: 0.0, uneven: 0.0, angle: Some(0.0), ..Default::default() };
        let of = |w: &World, g: &FieldGen| field_strips(w, g, std::slice::from_ref(&field)).remove(0);
        let (s, b) = (of(&w, &straight), of(&w, &FieldGen { bend: 0.5, ..straight.clone() }));
        assert_eq!(s.place(130.0, 20.0).0, s.place(130.0, 130.0).0);
        // Half the length is 120 m, so the ends lie 30 m from where the middle is.
        assert!((b.place(130.0, 130.0).0 - b.place(130.0, 10.0).0 - 30.0).abs() < 0.1);
        assert!((b.yaw(130.0, 130.0)).abs() < 0.1 && b.yaw(130.0, 240.0).abs() > 20.0);
        // Ground that rises to the east has its contours from south to north.
        let cols = w.height.cols;
        for (i, h) in w.height.data.iter_mut().enumerate() { *h = (i % cols) as f32 * 0.5; }
        let a = of(&w, &FieldGen { angle: None, contour: true, ..straight }).along;
        assert!(a[0].abs() < 0.05 && a[1].abs() > 0.99, "{a:?}");
        // Too steep ground is left out.
        assert!(of(&w, &FieldGen { max_slope: 1.0, ..Default::default() }).inside().iter().all(|f| f.2 > 0));
        assert_eq!(field_mask(&w, &FieldGen { max_slope: 1.0, ..Default::default() }, std::slice::from_ref(&field)), w.mask.data);
    }

    #[test]
    fn fields_are_painted_into_the_satellite_inside_the_polygon_only() {
        let w = world();
        let size = w.meta.size_m();
        let field = vec![[60.0, 20.0], [140.0, 20.0], [140.0, 240.0], [60.0, 240.0]];
        let n = size as usize;
        let make = |g: &FieldGen| field_satellite(&w, std::path::Path::new("no such drive"), g, std::slice::from_ref(&field), n, n, &crate::Job::default()).0;
        let g = FieldGen::default();
        let tiles = make(&g);
        let at = |tiles: &HashMap<crate::satmod::Key, crate::satmod::Tile>, x: usize, z: usize| -> [u8; 4] {
            let (y, t) = (n - 1 - z, crate::satmod::TILE);
            tiles.get(&((x / t) as u16, (y / t) as u16)).map_or([0; 4], |d| { let p = (y % t * t + x % t) * 4; [d[p], d[p + 1], d[p + 2], d[p + 3]] })
        };
        assert_eq!(at(&tiles, 100, 130)[3], 255);
        assert!(at(&tiles, 100, 130)[1] > 20);
        for (x, z) in [(50, 130), (150, 130), (100, 10), (100, 248)] { assert_eq!(at(&tiles, x, z)[3], 0, "{x} {z}"); }
        assert_eq!(tiles, make(&g));
        let light = make(&FieldGen { brightness: 2.0, ..g });
        assert!(at(&light, 100, 130)[1] > at(&tiles, 100, 130)[1]);
    }

    #[test]
    fn a_field_generator_of_an_older_version_makes_what_it_made() {
        let old = r#"{"surfaces":["sand"],"balk":"","min_width":18.0,"max_width":55.0,"balk_width":2.5,"angle":null,"density":1.5,"seed":4}"#;
        let g: FieldGen = serde_json::from_str(old).unwrap();
        assert!(!g.satellite && g.mask && !g.multi_surface && (g.multi_surface_amount - 0.5).abs() < 1e-6 && g.multi_surface_spray == 0.0 && g.max_length == 0.0 && g.uneven == 0.0 && g.amount == 1.0 && g.count == 0 && g.bend == 0.0);
        assert_eq!(serde_json::from_str::<FieldGen>(&serde_json::to_string(&g).unwrap()).unwrap(), g);
    }

    #[test]
    fn multi_surface_follows_satellite_lines_and_keeps_balks() {
        let w = world();
        let field = vec![[20.0, 20.0], [220.0, 20.0], [220.0, 220.0], [20.0, 220.0]];
        let single = FieldGen { min_width: 240.0, max_width: 240.0, min_length: 0.0, max_length: 0.0, balk_width: 6.0, angle: Some(0.0), uneven: 0.0, seed: 7, ..Default::default() };
        let multi = FieldGen { multi_surface: true, multi_surface_amount: 0.75, ..single.clone() };
        let ms = field_mask(&w, &single, std::slice::from_ref(&field));
        let mm = field_mask(&w, &multi, std::slice::from_ref(&field));
        let (w_ref, ms_ref, mm_ref) = (&w, &ms, &mm);
        let single_inner: std::collections::HashSet<u8> = (40..200).step_by(4).flat_map(|z| (40..200).step_by(4).map(move |x| mask_at(w_ref, ms_ref, x as f32, z as f32))).collect();
        let multi_inner: std::collections::HashSet<u8> = (40..200).step_by(4).flat_map(|z| (40..200).step_by(4).map(move |x| mask_at(w_ref, mm_ref, x as f32, z as f32))).collect();
        assert_eq!(single_inner.len(), 1, "single-surface mode paints one layer inside one field: {single_inner:?}");
        assert!(multi_inner.len() > 1, "multi-surface mode paints multiple layers along the lines: {multi_inner:?}");
        assert!(multi_inner.iter().all(|l| [3, 4].contains(l)), "{multi_inner:?}");
        // Balks stay on the balk surface and outside the field stays untouched.
        assert_eq!(mask_at(&w, &mm, 21.0, 120.0), 0);
        assert_eq!(mask_at(&w, &mm, 10.0, 120.0), 0);
        // Spray edges break up the bands while keeping balks and outside-field pixels untouched.
        let sprayed = FieldGen { multi_surface_spray: 0.8, ..multi.clone() };
        let msp = field_mask(&w, &sprayed, std::slice::from_ref(&field));
        assert_ne!(msp, mm, "spray edges change the band borders");
        assert_eq!(mask_at(&w, &msp, 21.0, 120.0), 0);
        assert_eq!(mask_at(&w, &msp, 10.0, 120.0), 0);
        // Zero amount behaves like single-surface mode.
        let zero = FieldGen { multi_surface_amount: 0.0, ..multi };
        assert_eq!(field_mask(&w, &zero, std::slice::from_ref(&field)), ms);
    }

    #[test]
    fn a_railway_gets_poles_in_a_row_and_a_station() {
        let mut w = world();
        let track = vec![[100.0, 0.0], [100.0, 256.0]];
        let db = crate::model_info::ModelDb::new(std::env::temp_dir());
        let g = RoadsideGen { plant_density: 0.0, sign_spacing: 0.0, stop_spacing: 120.0, ..RoadsideGen::railway() };
        let objects = roadside_objects(&mut w, &db, &g, std::slice::from_ref(&track), &[]).unwrap();
        let pole = w.objects.intern("dz\\structures\\rail\\misc\\rail_polet.p3d");
        let poles: Vec<_> = objects.iter().filter(|o| o.model == pole).collect();
        assert!(poles.len() >= 4, "{}", poles.len());
        // All on one side, in a row.
        assert!(poles.iter().all(|o| (o.x - 106.0).abs() < 0.01), "{:?}", poles.iter().map(|o| o.x).collect::<Vec<_>>());
        let station = w.objects.intern("dz\\structures\\rail\\houses\\rail_station_small.p3d");
        assert!(objects.iter().any(|o| o.model == station && (o.x - 100.0).abs() > 12.0));
        assert!(Follow::Rails.takes("rail") || !Follow::Rails.takes("asf1"));
    }

    #[test]
    fn verges_and_bushes_follow_the_road() {
        let mut w = world();
        let road = vec![[50.0, 10.0], [50.0, 240.0]];
        let g = RoadsideGen { verge: "sand".into(), verge_width: 6.0, sign_spacing: 0.0, ..Default::default() };
        let m = roadside_mask(&w, &g, std::slice::from_ref(&road));
        assert_eq!(mask_at(&w, &m, 56.0, 128.0), 1);
        assert_eq!(mask_at(&w, &m, 44.0, 128.0), 1);
        assert_eq!(mask_at(&w, &m, 50.0, 128.0), 0);
        let db = crate::model_info::ModelDb::new(std::env::temp_dir());
        let objects = roadside_objects(&mut w, &db, &g, std::slice::from_ref(&road), std::slice::from_ref(&road)).unwrap();
        assert!(objects.len() > 10);
        assert!(objects.iter().all(|o| (o.x - 50.0).abs() >= 8.9 && (o.x - 50.0).abs() <= 17.1), "beyond the verge");
    }

    #[test]
    fn orchard_places_regular_rows_inside_polygon() {
        let mut w = world();
        let poly = vec![[60.0, 60.0], [120.0, 60.0], [120.0, 120.0], [60.0, 120.0]];
        let g = OrchardGen { row_spacing: 10.0, plant_spacing: 10.0, jitter: 0.0, missing: 0.0, margin: 5.0, ..Default::default() };
        let objects = orchard_objects(&mut w, &g, std::slice::from_ref(&poly)).unwrap();
        assert_eq!(objects.len(), 36, "6x6 grid inside 60x60 with 5m margin");
        assert!(objects.iter().all(|o| o.x >= 65.0 - 1e-3 && o.x <= 115.0 + 1e-3));
        // Vineyard aligns pieces along the row direction.
        let v = OrchardGen { angle: Some(90.0), jitter: 0.0, missing: 0.0, ..OrchardGen::vineyard() };
        let vines = orchard_objects(&mut w, &v, std::slice::from_ref(&poly)).unwrap();
        assert!(!vines.is_empty());
        assert!(vines.iter().all(|o| (o.yaw - 90.0).abs() < 1e-3));
    }

    #[test]
    fn tree_alley_respects_both_left_and_right_sides() {
        let mut w = world();
        // Road going north (+z) along x = 100.
        let road = vec![[100.0, 40.0], [100.0, 200.0]];
        let base = TreeAlleyGen { offset: 8.0, spacing: 20.0, jitter: 0.0, missing: 0.0, ..Default::default() };
        let both = tree_alley_objects(&mut w, &base, std::slice::from_ref(&road), std::slice::from_ref(&road)).unwrap();
        assert!(both.iter().any(|o| (o.x - 92.0).abs() < 0.01), "left side");
        assert!(both.iter().any(|o| (o.x - 108.0).abs() < 0.01), "right side");

        let left = tree_alley_objects(&mut w, &TreeAlleyGen { sides: AlleySide::Left, ..base.clone() }, std::slice::from_ref(&road), std::slice::from_ref(&road)).unwrap();
        assert!(!left.is_empty() && left.iter().all(|o| (o.x - 92.0).abs() < 0.01), "only left side");

        let right = tree_alley_objects(&mut w, &TreeAlleyGen { sides: AlleySide::Right, ..base }, std::slice::from_ref(&road), std::slice::from_ref(&road)).unwrap();
        assert!(!right.is_empty() && right.iter().all(|o| (o.x - 108.0).abs() < 0.01), "only right side");
    }

    #[test]
    fn wetland_paints_ground_and_plants_reeds_willows_and_logs() {
        let mut w = world();
        w.layers.push(SurfaceLayer { name: "mud".into(), texture: String::new(), material: String::new(), color: [0, 0, 0] });
        let poly = vec![[60.0, 60.0], [130.0, 60.0], [130.0, 130.0], [60.0, 130.0]];
        let area = PolygonIndex::new(&crate::shapes::ShapeLayer {
            name: "swamp".into(),
            visible: true,
            shapes: vec![crate::shapes::MapShape { kind: crate::shapes::ShapeKind::Polygon, points: poly, holes: Vec::new(), heights: Vec::new(), spline: None, attributes: Default::default() }],
        });
        let g = WetlandGen { use_wetness: false, ..Default::default() };
        let maps = TerrainMaps::default();
        let m = wetland_mask(&w, &g, &maps, Some(&area));
        assert_eq!(mask_at(&w, &m, 95.0, 95.0), 5, "swamp interior auto-picks mud");
        assert_eq!(mask_at(&w, &m, 200.0, 200.0), 0, "outside stays grass");
        let objs = wetland_objects(&mut w, &g, &maps, Some(&area), [60.0, 60.0, 130.0, 130.0], &Job::default()).unwrap();
        assert!(objs.len() > 20, "reeds, willows and logs placed: {}", objs.len());
        assert!(objs.iter().all(|o| o.x >= 60.0 && o.x <= 130.0 && o.z >= 60.0 && o.z <= 130.0));
    }

    #[test]
    fn grid_area_trench_and_trail_work_end_to_end() {
        let mut w = world();
        w.layers.push(SurfaceLayer { name: "dirt".into(), texture: String::new(), material: String::new(), color: [0, 0, 0] });
        // 1. Grid area (cemetery & parking) with aisles and naturalization.
        let poly = vec![[60.0, 60.0], [140.0, 60.0], [140.0, 140.0], [60.0, 140.0]];
        let cem = grid_area_objects(&mut w, &GridAreaGen::cemetery(), std::slice::from_ref(&poly)).unwrap();
        assert!(cem.len() > 20, "cemetery graves: {}", cem.len());
        let park = grid_area_objects(&mut w, &GridAreaGen::parking(), std::slice::from_ref(&poly)).unwrap();
        assert!(!park.is_empty(), "parking cars");

        // 2. Zigzag trench modifier + sandbags + wire.
        let line = vec![[60.0, 100.0], [140.0, 100.0]];
        let tg = TrenchGen::default();
        let tm = trench_modifier(&w.base, 1, "Trench", &line, &tg).unwrap();
        assert!(tm.amount < 0.0);
        let tobjs = trench_objects(&mut w, std::slice::from_ref(&line), &tg).unwrap();
        assert!(tobjs.len() > 10, "trench props: {}", tobjs.len());

        // 3. Trail mask + markers + vegetation clearing.
        let tr = TrailGen { width: 5.0, marker_spacing: 30.0, ..Default::default() };
        let tmask = trail_mask(&w, std::slice::from_ref(&line), &tr);
        assert_eq!(mask_at(&w, &tmask, 100.0, 100.0), 5, "trail paints dirt");
        let tr_objs = trail_objects(&mut w, std::slice::from_ref(&line), &tr).unwrap();
        assert!(tr_objs.len() >= 3, "map board + poles: {}", tr_objs.len());
        let tree_m = w.objects.intern(r"dz\plants\tree\t_PiceaAbies_2f.p3d");
        let on_trail = w.objects.insert(Obj { x: 100.0, z: 100.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree_m, flags: 0 });
        let far_off = w.objects.insert(Obj { x: 100.0, z: 150.0, elevation: 0.0, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model: tree_m, flags: 0 });
        let cleared = trail_clear_ids(&w, std::slice::from_ref(&line), &tr, &[]);
        assert!(cleared.contains(&on_trail) && !cleared.contains(&far_off));
    }

    #[test]
    fn bend_line_places_only_on_curves_and_respects_outer_inner_side() {
        let mut w = world();
        let db = crate::model_info::ModelDb::new(std::path::PathBuf::from("nonexistent"));
        // Straight north for 40 m -> 90° left curve of radius 30 m around centre (70, 100) -> straight west for 40 m.
        let mut line = Vec::new();
        for k in 0..=20 {
            line.push([100.0, 60.0 + k as f32 * 2.0]);
        }
        // Centre at (70, 100), angle from 0 (east = (100, 100)) to PI/2 (north = (70, 130)).
        let r = 30.0f32;
        for k in 1..=24 {
            let a = std::f32::consts::FRAC_PI_2 * (k as f32 / 24.0);
            line.push([70.0 + r * a.cos(), 100.0 + r * a.sin()]);
        }
        for k in 1..=20 {
            line.push([70.0 - k as f32 * 2.0, 130.0]);
        }

        // Completely straight line must produce zero objects.
        let straight = vec![[100.0, 60.0], [100.0, 180.0]];
        let g_outer = BendLineGen { offset: 5.0, max_radius: 80.0, min_angle: 20.0, min_length: 6.0, extend: 0.0, ..Default::default() };
        assert!(bend_line_objects(&mut w, &db, &g_outer, std::slice::from_ref(&straight), &[]).unwrap().is_empty());

        // Outer side of the left curve: distance from arc centre (70, 100) must be ~ r + offset = 35 m.
        let outer = bend_line_objects(&mut w, &db, &g_outer, std::slice::from_ref(&line), &[]).unwrap();
        assert!(outer.len() >= 5, "expected guardrail pieces on bend, got {}", outer.len());
        for o in &outer {
            let d = (o.x - 70.0).hypot(o.z - 100.0);
            assert!(d > r + 2.0, "outer guardrail should lie outside radius {r}, got d={d:.1} at ({:.1}, {:.1})", o.x, o.z);
        }

        // Inner side of the left curve: distance from arc centre (70, 100) must be ~ r - offset = 25 m.
        let g_inner = BendLineGen { side: BendSide::Inner, ..g_outer.clone() };
        let inner = bend_line_objects(&mut w, &db, &g_inner, std::slice::from_ref(&line), &[]).unwrap();
        assert!(inner.len() >= 4, "expected inner pieces, got {}", inner.len());
        for o in &inner {
            let d = (o.x - 70.0).hypot(o.z - 100.0);
            assert!(d < r - 2.0, "inner piece should lie inside radius {r}, got d={d:.1} at ({:.1}, {:.1})", o.x, o.z);
        }

        // Both sides combines outer + inner.
        let g_both = BendLineGen { side: BendSide::Both, ..g_outer };
        let both = bend_line_objects(&mut w, &db, &g_both, std::slice::from_ref(&line), &[]).unwrap();
        assert_eq!(both.len(), outer.len() + inner.len());
    }

    #[test]
    fn roads_are_cut_where_they_come_into_a_place() {
        use crate::town::TownSize;
        let place = |x: f32, radius: f32, size| crate::places::Standing { name: String::new(), pos: [x, 0.0], radius, size };
        let places = [place(300.0, 100.0, TownSize::Village), place(1000.0, 200.0, TownSize::City)];
        let line = vec![[0.0, 0.0], [250.0, 0.0], [260.0, 0.0], [2000.0, 0.0]];
        let ends = |p: RoadPlace| p.cut(&places, line.clone()).iter().map(|l| (l[0][0].round() as i32, l.last().unwrap()[0].round() as i32)).collect::<Vec<_>>();
        let near = |a: &[(i32, i32)], b: &[(i32, i32)]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a.0 - b.0).abs() <= 6 && (a.1 - b.1).abs() <= 6);
        assert_eq!(ends(RoadPlace::All), [(0, 2000)]);
        assert!(near(&ends(RoadPlace::Villages), &[(200, 400)]), "{:?}", ends(RoadPlace::Villages));
        assert!(near(&ends(RoadPlace::Towns), &[(800, 1200)]), "{:?}", ends(RoadPlace::Towns));
        assert!(near(&ends(RoadPlace::Outside), &[(0, 200), (400, 800), (1200, 2000)]), "{:?}", ends(RoadPlace::Outside));
        // Settings of older versions follow all of it, and theirs do not see the choice.
        let old: BendLineGen = serde_json::from_str("{}").unwrap();
        assert!(old.place.is_all() && old.from_edge.is_none());
        assert!(!serde_json::to_string(&old).unwrap().contains("place"));
    }
}
