//! Where each biome of a generator lies.
use super::{BiomeGen, Climate, SHAPE_ATTRIBUTE};
use crate::analysis::{self, Landmarks, Needs, TerrainMaps};
use crate::noise::Perlin;
use crate::shapes::{MapShape, PolygonIndex, ShapeKind};
use crate::terrain::Heightmap;
use crate::world::World;
use crate::Job;
use anyhow::{bail, Result};
use rayon::prelude::*;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// No biome: outside the shapes the generator is put on.
const NONE: u8 = u8::MAX;
/// Places the shares are worked out on.
const SAMPLES: usize = 40_000;

/// The polygons whose biome is chosen by hand, with the place of that biome in the list of the
/// generator: those with the attribute "Biome", and those of the shape layer of a biome. The
/// attribute goes before the layer. Biomes switched off are left out.
pub fn chosen_shapes(w: &World, g: &BiomeGen) -> Vec<(usize, MapShape)> {
    let mut out = Vec::new();
    for layer in &w.shape_layers {
        let of_layer = g.active().find(|(_, e)| !e.shape_layer.is_empty() && e.shape_layer == layer.name).map(|(i, _)| i);
        for s in layer.shapes.iter().filter(|s| s.kind == ShapeKind::Polygon && s.points.len() >= 3) {
            let named = shape_biome(s).map(|name| g.active().find(|(_, e)| e.biome.name.eq_ignore_ascii_case(name)).map(|(i, _)| i));
            // A shape that names a biome the generator does not have keeps out of the layer's too.
            if let Some(i) = named.unwrap_or(of_layer) {
                out.push((i, s.clone()));
            }
        }
    }
    out
}

/// The biome a polygon names.
pub fn shape_biome(s: &MapShape) -> Option<&str> {
    s.attributes.iter().find(|(k, _)| k.eq_ignore_ascii_case(SHAPE_ATTRIBUTE)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

/// Gives a polygon a biome, or takes it away.
pub fn set_shape_biome(s: &mut MapShape, name: Option<&str>) {
    s.attributes.retain(|(k, _)| !k.eq_ignore_ascii_case(SHAPE_ATTRIBUTE));
    if let Some(n) = name {
        s.attributes.push((SHAPE_ATTRIBUTE.to_string(), n.to_string()));
    }
}

/// The regions of the biomes as they were when the Realistic terrain generator shaped the land
/// for them.
///
/// Biomes are laid out by the climate, and the climate follows the heights. Without this the
/// new mountains would move the regions, and end up under another biome than the one they were
/// made for. The biomes are known by their names, as their places in the list can change.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RegionMap {
    /// What the regions depend on, see [`RegionMap::key_of`].
    pub key: u64,
    pub names: Vec<String>,
    #[serde(serialize_with = "ids_to_text", deserialize_with = "ids_from_text")]
    ids: (usize, Vec<u8>),
}

fn ids_to_text<S: Serializer>(v: &(usize, Vec<u8>), s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&crate::landform::paint::to_text(v.0, &v.1))
}

fn ids_from_text<'de, D: Deserializer<'de>>(d: D) -> Result<(usize, Vec<u8>), D::Error> {
    let s = String::deserialize(d)?;
    crate::landform::paint::from_text(&s).ok_or_else(|| serde::de::Error::custom("not a map of regions"))
}

impl RegionMap {
    /// Cells a side at most.
    const SIDE: usize = 512;

    /// A number that changes with all that the regions depend on besides the terrain: the
    /// biomes switched on with their shares and climates, the climate, the size and seed of the
    /// regions, and the size of the map. Polygons with a biome of their own always win, so they
    /// are not in it.
    pub fn key_of(g: &BiomeGen, size: f32) -> u64 {
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut add = |b: &[u8]| b.iter().for_each(|b| h = (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3));
        for (_, e) in g.active() {
            add(e.biome.name.as_bytes());
            for v in [e.share, e.biome.temperature[0], e.biome.temperature[1], e.biome.moisture[0], e.biome.moisture[1]] {
                add(&v.to_bits().to_le_bytes());
            }
        }
        let c = &g.climate;
        for v in [c.temperature, c.drop_per_100m, c.north_south, c.cold_side, c.moisture, c.water, c.valleys, c.wind_from, c.rain_shadow, g.region_m, g.min_region_ha, size] {
            add(&v.to_bits().to_le_bytes());
        }
        add(&g.seed.to_le_bytes());
        add(&[g.keep_shares as u8]);
        h
    }

    /// Whether it still fits the settings of `g` on a map of `size` metres.
    pub fn fits(&self, g: &BiomeGen, size: f32) -> bool {
        self.key == Self::key_of(g, size)
    }

    /// The regions on a grid of `side` cells, as places in the list of `g`; `None` when a biome
    /// of theirs is gone.
    fn on_grid(&self, g: &BiomeGen, side: usize) -> Option<Vec<u8>> {
        let place: Option<Vec<u8>> = self.names.iter().map(|n| g.active().find(|(_, e)| e.biome.name == *n).map(|(i, _)| i as u8)).collect();
        let place = place?;
        let (own, ids) = &self.ids;
        if ids.iter().any(|v| *v as usize >= place.len()) {
            return None;
        }
        Some((0..side * side).map(|i| place[ids[(i / side * own / side) * own + i % side * own / side] as usize]).collect())
    }
}

/// The biome of every place of a map: a number into the biomes of the generator.
pub struct BiomeMap {
    /// Cells a side of the grid over the whole map, row 0 on the south edge, and metres a cell.
    pub side: usize,
    pub cell: f32,
    ids: Vec<u8>,
    /// Cells so far from any border that nothing can wander into them.
    calm: Vec<bool>,
    area: Option<PolygonIndex>,
    noise: Perlin,
    border: f32,
    ragged: f32,
    patches: f32,
    /// Part of the land each biome of the generator got, 0 to 1.
    pub shares: Vec<f32>,
    /// Cells with a biome the user gave a shape.
    hand: Vec<bool>,
    /// The regions before the shapes with a biome of their own, to keep them.
    regions: Vec<u8>,
    /// Patches given to the biome round them ([`BiomeMap::give_away`]).
    given: Option<Given>,
}

/// A finer picture of patches of one biome that went to another: the biome they went to, or
/// [`NONE`] where nothing changed.
struct Given {
    side: usize,
    cell: f32,
    to: Vec<u8>,
}

struct Field {
    /// How badly a cell suits each active biome; the lowest wins.
    cost: Vec<Vec<f32>>,
}

/// Temperature and moisture on the grid.
fn climate(w: &World, g: &BiomeGen, marks: &Landmarks, side: usize, cell: f32) -> (Vec<f32>, Vec<f32>) {
    let c: &Climate = &g.climate;
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let maps = TerrainMaps::new(w, marks, Needs { wetness: c.valleys > 0.0, water: c.water > 0.0, ..Default::default() }, analysis::HOLLOW_RADIUS);
    let place = |i: usize| ((i % side) as f32 + 0.5) * cell;
    let up = |i: usize| ((i / side) as f32 + 0.5) * cell;
    let grid = |f: &(dyn Fn(f32, f32) -> f32 + Sync)| {
        let mut h = Heightmap::new(side, side, cell, 0.0);
        h.data.par_iter_mut().enumerate().for_each(|(i, v)| *v = f(place(i), up(i)));
        h
    };
    // Averages over part of a region, so that its border does not follow every gully.
    let spread = |h: Heightmap, radius: f32| -> Vec<f32> {
        if radius < cell * 1.5 {
            return h.data;
        }
        let below = analysis::hollow(&h, radius);
        h.data.iter().zip(below).map(|(v, d)| v + d).collect()
    };
    let round = (g.region_m * 0.08).clamp(0.0, 300.0);
    let ground = grid(&|x, z| w.height.sample(x, z));
    // Wet slopes facing the wind and dry land behind the ranges, when the climate shares out
    // the rain.
    let rain = crate::climate::relative_rain(&ground, sea, c).map(|r| spread(Heightmap { data: r, cols: side, rows: side, cell }, round));
    // On flat ground water has nowhere to gather: it would run straight to the four edges of the
    // map and the biomes would part along its diagonals. There valleys count for nothing,
    // nor on an even slope such as a straight coast: hills differ from the ground round them
    // both ways.
    let hilly: Vec<f32> = if c.valleys > 0.0 {
        let r = ((g.region_m * 0.15 / cell).round() as usize).max(1);
        let along = analysis::blur_rows(&ground.data, side, r);
        let across = analysis::transpose(&analysis::blur_rows(&analysis::transpose(&ground.data, side, side), side, r), side, side);
        let off: Vec<f32> = ground.data.iter().zip(along.iter().zip(&across)).map(|(h, (a, b))| (h - a).abs().min((h - b).abs())).collect();
        analysis::box_blur(&off, side, side, r).into_iter().map(|v| { let t = ((v - 0.2) / 1.8).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }).collect()
    } else {
        Vec::new()
    };
    let height = spread(ground, round);
    let wet = if c.valleys > 0.0 { spread(grid(&|x, z| maps.wetness_at(x, z)), round) } else { Vec::new() };
    let middle = if wet.is_empty() { 0.0 } else { wet.iter().zip(&hilly).map(|(v, h)| v * h).sum::<f32>() / hilly.iter().sum::<f32>().max(1e-3) };
    let noise = Perlin::new(g.seed as u64 ^ 0xb10e);
    let (s, co) = c.cold_side.to_radians().sin_cos();
    let region = g.region_m.max(100.0);
    (0..side * side).into_par_iter().map(|i| {
        let (x, z) = (place(i), up(i));
        // How far towards the cold side of the map, -0.5 to 0.5.
        let cold = ((x / size - 0.5) * s + (z / size - 0.5) * co) / (s.abs() + co.abs());
        let t = c.temperature - (height[i] - sea).max(0.0) / 100.0 * c.drop_per_100m - cold * c.north_south + noise.fbm(x / region, z / region, 4, 0.5, 2.0) * 4.0;
        let mut m = c.moisture + noise.fbm(x / region + 71.3, z / region - 19.7, 4, 0.5, 2.0) * 0.18;
        if c.water > 0.0 {
            m += c.water * 0.45 * (-maps.water_dist_at(x, z) / 260.0).exp();
        }
        if !wet.is_empty() {
            m += c.valleys * (wet[i] - middle) * hilly[i] * 1.6;
        }
        if let Some(rain) = &rain {
            m += (rain[i] - 1.0).clamp(-1.0, 1.5) * 0.35;
        }
        (t, m)
    }).unzip()
}

impl BiomeMap {
    /// Lays the biomes out over `area`, or the whole map without one. `chosen` are the polygons
    /// with a biome of their own.
    pub fn build(w: &World, g: &BiomeGen, marks: &Landmarks, area: Option<PolygonIndex>, chosen: &[(usize, MapShape)], job: &Job) -> Result<Self> {
        let active: Vec<usize> = g.active().map(|(i, _)| i).collect();
        if active.is_empty() {
            bail!("Switch at least one biome on");
        }
        job.stage("Laying out the biomes");
        let size = w.meta.size_m();
        let side = ((size / w.height.cell).ceil() as usize).clamp(2, analysis::MAX_SIDE);
        let cell = size / side as f32;
        let centre = |i: usize| (((i % side) as f32 + 0.5) * cell, ((i / side) as f32 + 0.5) * cell);
        let inside: Vec<bool> = (0..side * side).into_par_iter().map(|i| {
            let (x, z) = centre(i);
            area.as_ref().is_none_or(|a| a.contains(x, z))
        }).collect();

        // Shapes first: what they cover does not count towards the shares.
        let mut by_hand = vec![NONE; side * side];
        let mut order: Vec<&(usize, MapShape)> = chosen.iter().collect();
        // The smallest last, so it shows on top of those it lies in.
        order.sort_by(|a, b| ring_area(&b.1.points).total_cmp(&ring_area(&a.1.points)));
        for (biome, s) in order {
            let (mut x0, mut z0, mut x1, mut z1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for p in &s.points {
                (x0, z0, x1, z1) = (x0.min(p[0]), z0.min(p[1]), x1.max(p[0]), z1.max(p[1]));
            }
            let span = |a: f32, b: f32| ((a / cell).max(0.0) as usize, ((b / cell).max(0.0) as usize).min(side - 1));
            let ((i0, i1), (j0, j1)) = (span(x0, x1), span(z0, z1));
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let (x, z) = ((i as f32 + 0.5) * cell, (j as f32 + 0.5) * cell);
                    if s.contains(x, z) && !s.holes.iter().any(|h| crate::shapes::point_in_polygon(h, x, z)) {
                        by_hand[j * side + i] = *biome as u8;
                    }
                }
            }
        }

        // Those with a share, or all of them when none has.
        let mut auto: Vec<usize> = active.iter().copied().filter(|i| g.biomes[*i].share > 0.0).collect();
        if auto.is_empty() {
            auto = active.clone();
        }
        let kept = g.regions.as_ref().filter(|r| r.fits(g, size)).and_then(|r| r.on_grid(g, side));
        let mut regions = Vec::new();
        let mut ids = if auto.len() == 1 {
            vec![auto[0] as u8; side * side]
        } else if let Some(kept) = kept {
            regions = kept.clone();
            let mut ids = follow_the_land(w, g, kept, side, cell);
            drop_small(&mut ids, side, (g.min_region_ha * 10_000.0 / (cell * cell)) as usize);
            ids
        } else {
            let field = Self::field(w, g, marks, &auto, side, cell);
            job.check()?;
            let land: Vec<usize> = (0..side * side).filter(|i| inside[*i] && by_hand[*i] == NONE && { let (x, z) = centre(*i); w.height.sample(x, z) >= w.meta.sea_level }).collect();
            let weights = if g.keep_shares { field.weights(&land, &auto.iter().map(|i| g.biomes[*i].share.max(0.0)).collect::<Vec<_>>()) } else { vec![0.0; auto.len()] };
            let raw: Vec<u8> = (0..side * side).into_par_iter().map(|i| field.best(i, &weights) as u8).collect();
            let smooth = crate::satgen::smooth_classes(&raw, side, side, ((g.region_m * 0.02 / cell).round() as u32).clamp(1, 6));
            let mut ids: Vec<u8> = smooth.into_iter().map(|k| auto[k as usize] as u8).collect();
            drop_small(&mut ids, side, (g.min_region_ha * 10_000.0 / (cell * cell)) as usize);
            ids
        };
        if regions.is_empty() {
            regions = ids.clone();
        }
        for (id, hand) in ids.iter_mut().zip(&by_hand) {
            if *hand != NONE {
                *id = *hand;
            }
        }

        // What each biome got of the land.
        let mut count = vec![0usize; g.biomes.len()];
        let mut total = 0usize;
        for i in (0..side * side).filter(|i| inside[*i]) {
            let (x, z) = centre(i);
            if w.height.sample(x, z) >= w.meta.sea_level {
                count[ids[i] as usize] += 1;
                total += 1;
            }
        }
        let shares = count.iter().map(|c| *c as f32 / total.max(1) as f32).collect();

        let (border, ragged, patches) = (g.border_m.max(0.0), g.ragged_m.max(0.0), g.patches.clamp(0.0, 1.0));
        let key = |i: usize| if inside[i] { ids[i] } else { NONE };
        let edge: Vec<bool> = (0..side * side).into_par_iter().map(|i| {
            let (a, b) = (i % side, i / side);
            (a + 1 < side && key(i) != key(i + 1)) || (a > 0 && key(i) != key(i - 1)) || (b + 1 < side && key(i) != key(i + side)) || (b > 0 && key(i) != key(i - side))
        }).collect();
        // The noise moves a place by this much at most, and the corners of a cell lie this far off.
        let reach = border * 0.75 + ragged * 1.5 + cell * 3.0;
        let calm = if edge.iter().any(|e| *e) { analysis::distance_field(&edge, side, side, cell).into_iter().map(|d| d > reach).collect() } else { vec![true; side * side] };
        let hand = by_hand.iter().map(|b| *b != NONE).collect();
        Ok(Self { side, cell, ids, calm, area, noise: Perlin::new(g.seed as u64 ^ 0xb0d3), border, ragged, patches, shares, hand, regions, given: None })
    }

    /// The regions, to keep them in the generator once the land has been shaped for them.
    pub fn keep_regions(&self, g: &BiomeGen, size: f32) -> RegionMap {
        let names: Vec<String> = g.active().map(|(_, e)| e.biome.name.clone()).collect();
        let mut number = [0u8; 256];
        for (k, (i, _)) in g.active().enumerate() {
            number[i] = k as u8;
        }
        let own = self.side.min(RegionMap::SIDE).max(16);
        let ids = (0..own * own).map(|i| {
            let at = |v: usize| ((v * 2 + 1) * self.side / (own * 2)).min(self.side - 1);
            number[self.regions[at(i / own) * self.side + at(i % own)] as usize]
        }).collect();
        RegionMap { key: RegionMap::key_of(g, size), names, ids: (own, ids) }
    }

    fn field(w: &World, g: &BiomeGen, marks: &Landmarks, auto: &[usize], side: usize, cell: f32) -> Field {
        let (t, m) = climate(w, g, marks, side, cell);
        let region = g.region_m.max(100.0);
        let cost = auto.par_iter().map(|&k| {
            let b = &g.biomes[k].biome;
            let mid = |r: [f32; 2]| ((r[0] + r[1]) * 0.5, ((r[1] - r[0]).abs() * 0.5));
            let ((tc, tw), (mc, mw)) = (mid(b.temperature), mid(b.moisture));
            let (tw, mw) = (tw.max(3.0), mw.max(0.15));
            // Biomes of the same climate share its places out between them in patches.
            let own = Perlin::new(g.seed as u64 ^ (k as u64 + 1).wrapping_mul(0x9e37_79b9));
            (0..side * side).map(|i| {
                let (x, z) = (((i % side) as f32 + 0.5) * cell, ((i / side) as f32 + 0.5) * cell);
                ((t[i] - tc) / tw).hypot((m[i] - mc) / mw) + own.fbm(x / region, z / region, 3, 0.5, 2.0) * 0.5
            }).collect()
        }).collect();
        Field { cost }
    }

    /// Whether the place is inside the shapes of the generator.
    #[inline]
    fn covered(&self, x: f32, z: f32) -> bool {
        self.area.as_ref().is_none_or(|a| a.contains(x, z))
    }

    #[inline]
    fn index(&self, x: f32, z: f32) -> usize {
        let at = |v: f32| ((v / self.cell).max(0.0) as usize).min(self.side - 1);
        at(z) * self.side + at(x)
    }

    /// The biome at a place, with ragged borders and patches of each biome in the other; `None`
    /// outside the shapes of the generator.
    pub fn at(&self, x: f32, z: f32) -> Option<usize> {
        let b = self.laid_out(x, z)?;
        let Some(g) = &self.given else { return Some(b) };
        let at = |v: f32| ((v / g.cell).max(0.0) as usize).min(g.side - 1);
        match g.to[at(z) * g.side + at(x)] {
            NONE => Some(b),
            to => Some(to as usize),
        }
    }

    /// Whether the place lies in a shape the user gave a biome.
    pub fn by_hand(&self, x: f32, z: f32) -> bool {
        self.hand[self.index(x, z)]
    }

    /// Gives patches of a biome to another, in a picture of `side` cells of `cell` metres a
    /// side, row 0 on the south edge: the biome a cell goes to, or 255 where it stays.
    pub fn give_away(&mut self, side: usize, cell: f32, to: Vec<u8>) {
        if let Some(old) = self.given.take().filter(|g| g.side == side) {
            let to = to.into_iter().zip(old.to).map(|(new, old)| if new != NONE { new } else { old }).collect();
            self.given = Some(Given { side, cell, to });
        } else {
            self.given = Some(Given { side, cell, to });
        }
    }

    /// [`BiomeMap::at`] before patches were given away.
    fn laid_out(&self, x: f32, z: f32) -> Option<usize> {
        let i = self.index(x, z);
        if self.calm[i] {
            // Nothing near is different, the outline of the shapes included.
            return (self.area.is_none() || self.covered(x, z)).then(|| self.ids[i] as usize);
        }
        if !self.covered(x, z) {
            return None;
        }
        let (mut px, mut pz) = (x, z);
        if self.ragged > 0.0 {
            let s = (self.ragged * 4.0).max(20.0);
            px += self.noise.fbm(x / s, z / s, 3, 0.5, 2.0) * self.ragged * 1.5;
            pz += self.noise.fbm(z / s + 41.9, x / s - 7.7, 3, 0.5, 2.0) * self.ragged * 1.5;
        }
        if self.border > 0.0 && self.patches > 0.0 {
            // Fast noise folds the border over itself, which leaves islands on both sides.
            let s = (self.border * 0.22).max(3.0);
            let k = self.border * 0.75 * self.patches;
            px += self.noise.fbm(x / s - 13.1, z / s + 5.9, 2, 0.5, 2.3) * k * 1.4;
            pz += self.noise.fbm(z / s + 23.7, x / s + 91.3, 2, 0.5, 2.3) * k * 1.4;
        }
        if !self.covered(px, pz) && self.area.is_some() {
            // The outline of the shapes is as ragged as the borders between biomes.
            return None;
        }
        Some(self.nearest(px, pz) as usize)
    }

    /// The biome with the most weight among the four cells round a place, so that borders run
    /// aslant and not along the cells.
    fn nearest(&self, x: f32, z: f32) -> u8 {
        let max = self.side as f32 - 1.0;
        let (fx, fz) = ((x / self.cell - 0.5).clamp(0.0, max), (z / self.cell - 0.5).clamp(0.0, max));
        let (i, j) = (fx as usize, fz as usize);
        let (i1, j1) = ((i + 1).min(self.side - 1), (j + 1).min(self.side - 1));
        let (a, b) = (fx - i as f32, fz - j as f32);
        let four = [(self.ids[j * self.side + i], (1.0 - a) * (1.0 - b)), (self.ids[j * self.side + i1], a * (1.0 - b)), (self.ids[j1 * self.side + i], (1.0 - a) * b), (self.ids[j1 * self.side + i1], a * b)];
        let weight = |id: u8| four.iter().filter(|f| f.0 == id).map(|f| f.1).sum::<f32>();
        four.iter().map(|f| f.0).max_by(|p, q| weight(*p).total_cmp(&weight(*q))).unwrap_or(four[0].0)
    }

    /// The biomes as a picture of `width` × `height` pixels, row 0 on the south edge: the number
    /// of the biome, or 255 outside.
    pub fn picture(&self, width: usize, height: usize, size: f32) -> Vec<u8> {
        let mut out = vec![NONE; width * height];
        out.par_chunks_mut(width).enumerate().for_each(|(y, row)| {
            for (x, v) in row.iter_mut().enumerate() {
                *v = self.at((x as f32 + 0.5) / width as f32 * size, (y as f32 + 0.5) / height as f32 * size).map_or(NONE, |b| b as u8);
            }
        });
        out
    }
}

impl Field {
    #[inline]
    fn best(&self, i: usize, weights: &[f32]) -> usize {
        let mut best = (f32::MAX, 0);
        for (k, (c, w)) in self.cost.iter().zip(weights).enumerate() {
            let v = c[i] - w;
            if v < best.0 {
                best = (v, k);
            }
        }
        best.1
    }

    /// How much to favour each biome for it to get its share of `cells`. Every round the biomes
    /// with too little are favoured more and those with too much less, in ever smaller steps.
    fn weights(&self, cells: &[usize], shares: &[f32]) -> Vec<f32> {
        let n = self.cost.len();
        let total: f32 = shares.iter().sum();
        if cells.is_empty() || total <= 0.0 {
            return vec![0.0; n];
        }
        let cells: Vec<usize> = cells.iter().step_by((cells.len() / SAMPLES).max(1)).copied().collect();
        let mut weights = vec![0.0f32; n];
        let mut step = vec![1.0f32; n];
        let mut last = vec![0.0f32; n];
        let mut best = (f32::MAX, weights.clone());
        for _ in 0..160 {
            let mut got = vec![0usize; n];
            for &i in &cells {
                got[self.best(i, &weights)] += 1;
            }
            let off: Vec<f32> = (0..n).map(|k| shares[k] / total - got[k] as f32 / cells.len() as f32).collect();
            let worst = off.iter().fold(0.0f32, |a, v| a.max(v.abs()));
            if worst < best.0 {
                best = (worst, weights.clone());
            }
            if worst < 0.004 {
                break;
            }
            for k in 0..n {
                step[k] = if off[k] * last[k] < 0.0 { step[k] * 0.45 } else { (step[k] * 1.25).min(4000.0) };
                // A small miss takes a small step.
                weights[k] += step[k] * off[k].signum() * (off[k].abs() * 12.0).min(1.0);
                last[k] = off[k];
            }
        }
        best.1
    }
}

/// Moves the borders of kept regions a little so they follow the land that was made for them:
/// the biome of high ground reaches down the spurs and that of low ground up the valley floors,
/// as forests, bogs and meadows do. Far from a border nothing changes.
fn follow_the_land(w: &World, g: &BiomeGen, ids: Vec<u8>, side: usize, cell: f32) -> Vec<u8> {
    // Width of the strip a border can move in, on either side.
    let strip = (g.region_m * 0.15).clamp(60.0, 450.0);
    let blur = |v: &[f32], metres: f32| {
        let r = ((metres / cell).round() as usize).max(1);
        let once = analysis::box_blur(v, side, side, r);
        analysis::box_blur(&once, side, side, r)
    };
    let here: Vec<usize> = (0..g.biomes.len()).filter(|k| ids.contains(&(*k as u8))).collect();
    if here.len() < 2 {
        return ids;
    }
    // How much a place stands above or lies below the land round it, -1 to 1.
    let ground: Vec<f32> = (0..side * side).into_par_iter().map(|i| w.height.sample(((i % side) as f32 + 0.5) * cell, ((i / side) as f32 + 0.5) * cell)).collect();
    let mean = blur(&ground, strip);
    let off: Vec<f32> = ground.iter().zip(&mean).map(|(h, m)| (h - m).abs()).collect();
    let usual = blur(&off, strip * 2.0);
    let stands: Vec<f32> = (0..side * side).map(|i| ((ground[i] - mean[i]) / (usual[i] * 2.0).max(1.5)).clamp(-1.0, 1.0)).collect();
    // The higher the hills of a biome and the drier it is, the more it keeps to high ground.
    let high = |k: usize| {
        let b = &g.biomes[k].biome;
        b.relief().height.clamp(0.03, 5.0).ln() - (b.moisture[0] + b.moisture[1]) * 0.75
    };
    let (lo, hi) = here.iter().fold((f32::MAX, f32::MIN), |m, k| (m.0.min(high(*k)), m.1.max(high(*k))));
    // The regions run on over the sea, where nothing grows: they do not reach back to the land.
    let dry: Vec<f32> = ground.iter().map(|h| (*h >= w.meta.sea_level) as u8 as f32).collect();
    let near_dry = blur(&dry, strip * 0.8);
    let mut best: Vec<(f32, u8)> = ids.iter().map(|v| (f32::MIN, *v)).collect();
    for &k in &here {
        let own = Perlin::new(g.seed as u64 ^ (k as u64 + 7).wrapping_mul(0x51d7_348d));
        let near = blur(&ids.iter().zip(&dry).map(|(v, d)| if *v as usize == k { *d } else { 0.0 }).collect::<Vec<_>>(), strip * 0.8);
        let keeps = if hi - lo > 0.05 { ((high(k) - lo) / (hi - lo) * 2.0 - 1.0) * (hi - lo).min(1.0) } else { 0.0 };
        best.par_iter_mut().enumerate().for_each(|(i, b)| {
            let near = near[i] / near_dry[i].max(0.02);
            if near > 0.04 {
                let (x, z) = ((i % side) as f32 * cell / strip, (i / side) as f32 * cell / strip);
                // The land leads, and where it is even a little chance does.
                let v = near + 0.38 * keeps * stands[i] + 0.4 * own.fbm(x * 0.8, z * 0.8, 5, 0.55, 2.0);
                if v > b.0 {
                    *b = (v, k as u8);
                }
            }
        });
    }
    best.into_iter().map(|b| b.1).collect()
}

fn ring_area(ring: &[[f32; 2]]) -> f32 {
    (0..ring.len()).map(|i| {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        a[0] * b[1] - b[0] * a[1]
    }).sum::<f32>().abs() * 0.5
}

/// Regions of fewer than `least` cells go to the neighbour they share the most border with.
fn drop_small(ids: &mut [u8], side: usize, least: usize) {
    if least < 2 {
        return;
    }
    let mut seen = vec![false; ids.len()];
    let mut region = Vec::new();
    for start in 0..ids.len() {
        if seen[start] {
            continue;
        }
        let id = ids[start];
        region.clear();
        region.push(start);
        seen[start] = true;
        let mut border = [0usize; 256];
        let mut head = 0;
        while head < region.len() {
            let i = region[head];
            head += 1;
            let (a, b) = (i % side, i / side);
            let near = [(a > 0).then(|| i - 1), (a + 1 < side).then(|| i + 1), (b > 0).then(|| i - side), (b + 1 < side).then(|| i + side)];
            for n in near.into_iter().flatten() {
                if ids[n] != id {
                    border[ids[n] as usize] += 1;
                } else if !seen[n] {
                    seen[n] = true;
                    region.push(n);
                }
            }
        }
        if region.len() < least {
            if let Some(k) = (0..256).filter(|k| border[*k] > 0).max_by_key(|k| border[*k]) {
                for &i in &region {
                    ids[i] = k as u8;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{built_in_biomes, BiomeEntry};
    use super::*;
    use crate::world::WorldMeta;

    fn gen(list: &[(&str, f32)]) -> BiomeGen {
        BiomeGen {
            biomes: list.iter().map(|(n, share)| BiomeEntry { share: *share, biome: built_in_biomes().iter().find(|b| b.name == *n).unwrap().clone(), ..Default::default() }).collect(),
            region_m: 700.0,
            min_region_ha: 2.0,
            ..Default::default()
        }
    }

    /// 4 km with a ridge rising to the east.
    fn hills() -> World {
        let mut w = World::new(WorldMeta::new("b", 512, 8.0), 20.0);
        for j in 0..512 {
            for i in 0..512 {
                w.base.set(i, j, 10.0 + i as f32 * 0.6);
            }
        }
        w.recompose(None);
        w
    }

    fn build(w: &World, g: &BiomeGen, chosen: &[(usize, MapShape)]) -> BiomeMap {
        BiomeMap::build(w, g, &Landmarks::default(), None, chosen, &Job::default()).unwrap()
    }

    fn square(x: f32, z: f32, side: f32) -> MapShape {
        MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: ShapeKind::Polygon, points: vec![[x, z], [x + side, z], [x + side, z + side], [x, z + side]], attributes: Vec::new() }
    }

    #[test]
    fn every_biome_gets_about_its_share() {
        let w = hills();
        let g = gen(&[("Winter forest", 20.0), ("Central Europe (Chernarus)", 50.0), ("Dry steppe", 25.0), ("Swamp", 5.0)]);
        let m = build(&w, &g, &[]);
        for (got, want) in m.shares.iter().zip([0.20, 0.50, 0.25, 0.05]) {
            assert!((got - want).abs() < 0.05, "{:?}", m.shares);
        }
        // The same seed lays them out the same, another one does not.
        let again = build(&w, &g, &[]);
        assert_eq!(m.picture(64, 64, 4096.0), again.picture(64, 64, 4096.0));
        let other = build(&w, &BiomeGen { seed: 9, ..g }, &[]);
        assert_ne!(m.picture(64, 64, 4096.0), other.picture(64, 64, 4096.0));
    }

    #[test]
    fn the_cold_biome_takes_the_heights_and_the_north() {
        let mut w = hills();
        let mut g = gen(&[("Winter forest", 50.0), ("Desert and steppe (Takistan)", 50.0)]);
        g.climate = Climate { drop_per_100m: 6.0, north_south: 0.0, ..Default::default() };
        let mean = |m: &BiomeMap, axis: usize| {
            let p = m.picture(64, 64, 4096.0);
            let of = |id: u8| {
                let at: Vec<f32> = p.iter().enumerate().filter(|(_, v)| **v == id).map(|(i, _)| if axis == 0 { i % 64 } else { i / 64 } as f32).collect();
                at.iter().sum::<f32>() / at.len() as f32
            };
            (of(0), of(1))
        };
        let (cold, hot) = mean(&build(&w, &g, &[]), 0);
        assert!(cold > hot + 10.0, "east is high: {cold} {hot}");
        w = World::new(WorldMeta::new("b", 512, 8.0), 20.0);
        g.climate = Climate { north_south: 20.0, ..Default::default() };
        let (cold, hot) = mean(&build(&w, &g, &[]), 1);
        assert!(cold > hot + 10.0, "north is cold: {cold} {hot}");
    }

    #[test]
    fn the_land_behind_a_range_is_drier_with_a_rain_shadow() {
        // A ridge from north to south down the middle of a map of 4 km.
        let mut w = World::new(WorldMeta::new("b", 512, 8.0), 20.0);
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                w.base.set(i, j, 20.0 + (500.0 - (i as f32 - 256.0).abs() * 4.0).max(0.0));
            }
        }
        w.recompose(None);
        let mut g = gen(&[("Central Europe (Chernarus)", 50.0)]);
        g.climate = Climate { north_south: 0.0, water: 0.0, valleys: 0.0, ..Default::default() };
        let (side, cell) = (128, 4096.0 / 128.0);
        let moist = |g: &BiomeGen| climate(&w, g, &Landmarks::default(), side, cell).1;
        let (west, east) = (64 * side + 48, 64 * side + 80);
        let even = moist(&g);
        g.climate.rain_shadow = 1.0;
        let shared = moist(&g);
        // The wind from the west: wetter on the west slope, drier on the east one.
        assert!(shared[west] > even[west] + 0.05 && shared[east] < even[east] - 0.05, "{} {} {} {}", even[west], shared[west], even[east], shared[east]);
    }

    #[test]
    fn a_strict_climate_gives_a_biome_nothing_where_it_does_not_suit() {
        let w = World::new(WorldMeta::new("b", 256, 8.0), 20.0);
        let mut g = gen(&[("Central Europe (Chernarus)", 50.0), ("Desert and steppe (Takistan)", 50.0)]);
        g.keep_shares = false;
        g.climate.north_south = 0.0;
        let m = build(&w, &g, &[]);
        assert!(m.shares[1] < 0.02, "{:?}", m.shares);
    }

    #[test]
    fn shapes_win_over_the_climate_and_small_ones_over_large_ones() {
        let mut w = hills();
        let g = gen(&[("Central Europe (Chernarus)", 1.0), ("Winter forest", 0.0), ("Dry steppe", 0.0)]);
        let mut big = square(500.0, 500.0, 1500.0);
        set_shape_biome(&mut big, Some("Winter forest"));
        let mut small = square(1000.0, 1000.0, 400.0);
        set_shape_biome(&mut small, Some("dry steppe"));
        // The small one stands first in the list.
        w.shape_layers.push(crate::shapes::ShapeLayer { name: "areas".into(), visible: true, shapes: vec![small, big] });
        let chosen = chosen_shapes(&w, &g);
        assert_eq!(chosen.iter().map(|c| c.0).collect::<Vec<_>>(), [2, 1]);
        let m = build(&w, &g, &chosen);
        assert_eq!(m.at(1200.0, 1200.0), Some(2));
        assert_eq!(m.at(700.0, 1700.0), Some(1));
        assert_eq!(m.at(3000.0, 3000.0), Some(0));
    }

    #[test]
    fn a_layer_gives_its_biome_to_its_polygons_unless_they_name_another() {
        let mut w = hills();
        let mut g = gen(&[("Winter forest", 1.0), ("Dry steppe", 0.0), ("Swamp", 0.0)]);
        g.biomes[1].shape_layer = "dry".into();
        let mut own = square(2000.0, 100.0, 300.0);
        set_shape_biome(&mut own, Some("Swamp"));
        w.shape_layers.push(crate::shapes::ShapeLayer { name: "dry".into(), visible: true, shapes: vec![square(100.0, 100.0, 300.0), own] });
        assert_eq!(chosen_shapes(&w, &g).iter().map(|c| c.0).collect::<Vec<_>>(), [1, 2]);
        // A biome switched off takes no shapes.
        g.biomes[1].on = false;
        assert_eq!(chosen_shapes(&w, &g).iter().map(|c| c.0).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn nothing_lies_outside_the_shapes_of_the_generator() {
        let w = hills();
        let area = square(1000.0, 1000.0, 800.0);
        let index = PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes: vec![area.clone()] });
        let g = gen(&[("Winter forest", 1.0), ("Dry steppe", 1.0)]);
        let m = BiomeMap::build(&w, &g, &Landmarks::default(), Some(index), &[], &Job::default()).unwrap();
        let mut hits = 0;
        for k in 0..40_000 {
            let (x, z) = ((k % 200) as f32 * 20.0 + 3.0, (k / 200) as f32 * 20.0 + 3.0);
            if m.at(x, z).is_some() {
                assert!(area.contains(x, z), "{x} {z}");
                hits += 1;
            }
        }
        assert!(hits > 1200, "most of the 1600 places inside: {hits}");
        assert!((m.shares[0] - 0.5).abs() < 0.12, "{:?}", m.shares);
    }

    /// Both biomes show in the strip between them, with patches and without gaps.
    #[test]
    fn borders_are_mixed_but_far_from_them_each_biome_is_whole() {
        let w = World::new(WorldMeta::new("b", 512, 8.0), 20.0);
        let g = gen(&[("Winter forest", 1.0), ("Dry steppe", 0.0)]);
        let m = build(&w, &g, &[(1, square(1000.0, 1000.0, 2000.0))]);
        assert_eq!(m.at(2000.0, 2000.0), Some(1));
        let strip: Vec<_> = (0..400).filter_map(|k| m.at(1005.0 + (k % 5) as f32, 1400.0 + k as f32 * 3.0)).collect();
        assert!(strip.contains(&0) && strip.contains(&1));
        assert!((0..400).all(|k| m.at(1400.0, 1400.0 + k as f32 * 3.0) == Some(1)));
        assert!((0..400).all(|k| m.at(600.0, 1400.0 + k as f32 * 3.0) == Some(0)));
    }
}
