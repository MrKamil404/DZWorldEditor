//! Makes what a biome generator is asked for: the mask, the rocks, the forests and the satellite,
//! in that order, all from one [`BiomeMap`].
use super::map::BiomeMap;
use super::{build_rules_for, match_layer, Biome, BiomeGen, StonePlace};
use crate::satgen::SatGenStyle;
use crate::analysis::{distance_field, Conditions, Landmarks, TerrainMaps};
use crate::assets::AssetIndex;
use crate::gen::{self, KeepOut, RulePainter};
use crate::noise::{Even, Perlin};
use crate::objects::Obj;
use crate::shapes::{MapShape, PolygonIndex};
use crate::terrain::MaskMap;
use crate::world::{SurfaceLayer, World};
use crate::{satgen, satmod, Job};
use anyhow::Result;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::PathBuf;

/// Plants one run makes at most; the forest engine stops at 2 million.
pub const MAX_PLANTS: usize = 1_900_000;
/// Pixels a side of the picture of the forests.
const WOODS_SIDE: usize = 4096;
/// Half the width of a road, kept free along with the margin.
const ROAD_HALF: f32 = 4.0;

/// What the satellite image is made from.
#[derive(Clone)]
pub struct SatelliteInput {
    /// The work drive, with the surface textures.
    pub root: PathBuf,
    /// The colour of each surface layer.
    pub colours: Vec<[u8; 3]>,
    pub width: usize,
    pub height: usize,
}

/// What the generator works on besides the world it is given.
#[derive(Clone, Default)]
pub struct Input {
    /// The shapes it is put on and the box round them; the whole map without any.
    pub area: Option<PolygonIndex>,
    pub bounds: [f32; 4],
    /// See [`super::map::chosen_shapes`].
    pub chosen: Vec<(usize, MapShape)>,
    pub marks: Landmarks,
    /// Roads and buildings; the margins come from the generator.
    pub keep_out: KeepOut,
    /// Places of the objects that stay, which new ones keep away from.
    pub existing: Vec<[f32; 2]>,
    /// The ground cannot be painted, as on a map of the game: only objects are made.
    pub ground_locked: bool,
    pub satellite: Option<SatelliteInput>,
    /// The work drive, where the models of the ponds are written; `None` only names them.
    pub work_drive: Option<PathBuf>,
    /// The surfaces chosen for models in the library (`Library::model_surfaces`): a tree of such
    /// a model gets its own surface under it instead of the floor of its forest.
    pub model_surfaces: std::collections::BTreeMap<String, String>,
}

#[derive(Default)]
pub struct Output {
    /// Their models are those of the world given to [`run`].
    pub objects: Vec<Obj>,
    pub plants: usize,
    pub rocks: usize,
    /// Stones and reeds along the ponds.
    pub shore: usize,
    pub mask: Option<Vec<u8>>,
    pub satellite: Option<HashMap<satmod::Key, satmod::Tile>>,
    /// Surfaces whose texture could not be read for the satellite.
    pub missing_textures: usize,
    /// Part of the land each biome of the generator got.
    pub shares: Vec<f32>,
    /// The forests were made this much thinner to stay within [`MAX_PLANTS`].
    pub thinned: Option<f32>,
    /// Plants whose model is not on the work drive.
    pub missing_models: Vec<String>,
    /// The ponds and lakes, whose water models are among `objects`, and the terrain modifier
    /// that digs their basins.
    pub ponds: Vec<MapShape>,
    pub pond_modifier: Option<crate::world::TerrainModifier>,
    /// The streams and rivers, whose water models are among `objects`, and the bed under them.
    pub rivers: Vec<crate::rivers::Course>,
    pub river_modifier: Option<crate::world::TerrainModifier>,
    /// The generated roads with bridges and fords where the streams cross them, when changed.
    pub roads: Option<crate::road_net::RoadNet>,
    pub bridges: usize,
}

/// What grows in a class of [`Woods`]: a forest of a biome, or the bushes along its forests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Class {
    pub biome: usize,
    pub forest: Option<usize>,
}

/// Which forest grows where, as a picture with row 0 on the north edge: 0 for none, else the
/// number of a class and 1.
pub struct Woods {
    pub side: usize,
    pub data: Vec<u8>,
    pub classes: Vec<Class>,
}

impl Woods {
    pub fn build(w: &World, g: &BiomeGen, map: &BiomeMap, maps: &TerrainMaps, side: usize) -> Self {
        let size = w.meta.size_m();
        let sea = w.meta.sea_level;
        let mut classes = Vec::new();
        // For each biome of the generator: the classes of its forests, then of its edge.
        let mut of_biome: Vec<(Vec<u8>, u8)> = vec![Default::default(); g.biomes.len()];
        for (b, e) in g.active() {
            let mut add = |forest| {
                if classes.len() >= forest_core::scatter::MAX_ZONES {
                    return 0;
                }
                classes.push(Class { biome: b, forest });
                classes.len() as u8
            };
            let forests = e.biome.forests.iter().enumerate().map(|(k, f)| if f.plants.is_empty() || f.cover <= 0.0 { 0 } else { add(Some(k)) }).collect();
            let edge = if e.biome.edge.is_empty() || e.biome.edge_density <= 0.0 || g.forest_edge_m <= 0.0 { 0 } else { add(None) };
            of_biome[b] = (forests, edge);
        }
        let seed = g.seed as u64;
        let patch = g.forest_patch_m.max(20.0);
        let (place, kind, open, edge) = (Perlin::new(seed ^ 0xf0e57), Perlin::new(seed ^ 0xf0e58), Perlin::new(seed ^ 0xf0e59), Perlin::new(seed ^ 0xed6e));
        let layers = |n: &Perlin, x: f32, z: f32| n.fbm(x, z, 5, 0.55, 2.0);
        let (even_place, even_kind, even_open) = (Even::new(|x, z| layers(&place, x, z)), Even::new(|x, z| kind.fbm(x, z, 3, 0.5, 2.0)), Even::new(|x, z| layers(&open, x, z)));
        let mut data = vec![0u8; side * side];
        let mut biomes = vec![u8::MAX; side * side];
        let gap = g.road_gap + ROAD_HALF;
        data.par_chunks_mut(side).zip(biomes.par_chunks_mut(side)).enumerate().for_each(|(y, (row, ids))| {
            let z = (1.0 - (y as f32 + 0.5) / side as f32) * size;
            for (x, (v, id)) in row.iter_mut().zip(ids).enumerate() {
                let x = (x as f32 + 0.5) / side as f32 * size;
                let Some(b) = map.at(x, z) else { continue };
                if maps.road_dist_at(x, z) < gap {
                    continue;
                }
                let (h, s) = (w.height.sample(x, z) - sea, w.height.slope(x, z));
                if s <= 38.0 && h > 0.5 {
                    *id = b as u8;
                }
                let biome = &g.biomes[b].biome;
                // Closed forests first, scrub and groves between them.
                for closed in [true, false] {
                    let mut total = 0.0;
                    let mut fits = [(0u8, 0.0f32); 16];
                    let mut n = 0;
                    for (f, class) in biome.forests.iter().zip(&of_biome[b].0) {
                        if *class == 0 || f.edge != closed || h < f.min_height || h > f.max_height || s > f.max_slope || n == fits.len() || !f.conditions.test(&w.height, maps, &edge, x, z) {
                            continue;
                        }
                        total += f.cover * g.forest_cover;
                        fits[n] = (*class, total);
                        n += 1;
                    }
                    if n == 0 {
                        continue;
                    }
                    let (u, k) = if closed {
                        (even_place.of(layers(&place, x / patch, z / patch)), patch * 1.6)
                    } else {
                        (even_open.of(layers(&open, x / (patch * 0.35), z / (patch * 0.35))), patch * 0.8)
                    };
                    if u >= total.min(0.97) {
                        continue;
                    }
                    let pick = even_kind.of(kind.fbm(x / k + 13.7, z / k - 4.1, 3, 0.5, 2.0)) * total;
                    *v = fits[..n].iter().find(|f| pick < f.1).unwrap_or(&fits[n - 1]).0;
                    break;
                }
            }
        });
        if g.forest_edge_m > 0.0 && of_biome.iter().any(|b| b.1 != 0) {
            let closed: Vec<bool> = data.iter().map(|v| *v != 0 && { let c: Class = classes[*v as usize - 1]; c.forest.is_some_and(|f| g.biomes[c.biome].biome.forests[f].edge) }).collect();
            let far = distance_field(&closed, side, side, size / side as f32);
            data.par_iter_mut().enumerate().for_each(|(i, v)| {
                if !closed[i] && far[i] <= g.forest_edge_m && biomes[i] != u8::MAX {
                    let class = of_biome[biomes[i] as usize].1;
                    if class != 0 {
                        *v = class;
                    }
                }
            });
        }
        Self { side, data, classes }
    }

    /// The class at a place.
    #[inline]
    pub fn at(&self, x: f32, z: f32, size: f32) -> Option<Class> {
        let n = self.side as f32;
        let px = ((x / size * n).max(0.0) as usize).min(self.side - 1);
        let py = (((1.0 - z / size) * n).max(0.0) as usize).min(self.side - 1);
        match self.data[py * self.side + px] {
            0 => None,
            k => Some(self.classes[k as usize - 1]),
        }
    }

    /// Whether the place lies in a closed forest.
    fn forest_at(&self, g: &BiomeGen, x: f32, z: f32, size: f32) -> bool {
        self.at(x, z, size).is_some_and(|c| c.forest.is_some_and(|f| g.biomes[c.biome].biome.forests[f].edge))
    }

    fn density(g: &BiomeGen, c: Class) -> f32 {
        let b = &g.biomes[c.biome].biome;
        c.forest.map_or(b.edge_density, |f| b.forests[f].density) * g.forest_density
    }

    /// About how many plants they hold on a map of `size` metres.
    pub fn plants(&self, g: &BiomeGen, size: f32) -> usize {
        let mut count = vec![0usize; self.classes.len() + 1];
        for v in &self.data {
            count[*v as usize] += 1;
        }
        let hectares = (size / self.side as f32).powi(2) / 10_000.0;
        count[1..].iter().zip(&self.classes).map(|(n, c)| *n as f64 * hectares as f64 * Self::density(g, *c) as f64).sum::<f64>() as usize
    }
}

/// The maps of the terrain the rules and forests of the active biomes ask about, with the
/// distance to roads for the gap along them.
fn maps_of(w: &World, g: &BiomeGen, marks: &Landmarks, job: &Job) -> TerrainMaps {
    let roads = Conditions { road_dist: Some([0.0, 1.0]), ..Default::default() };
    let mut all: Vec<&Conditions> = if marks.roads.is_empty() { Vec::new() } else { vec![&roads] };
    for (_, e) in g.active() {
        all.extend(e.biome.surfaces.iter().map(|s| &s.conditions));
        all.extend(e.biome.forests.iter().map(|f| &f.conditions));
        all.extend(e.biome.stones.iter().map(|s| &s.rule.conditions));
    }
    gen::maps_for(w, marks, &all, job).unwrap_or_default()
}

/// Side of the picture of the forests for a map: a pixel covers at least 2.5 m.
fn woods_side(w: &World) -> usize {
    ((w.meta.size_m() / 2.5) as usize).clamp(256, WOODS_SIDE)
}

/// What a biome generator would lay out, for its panel and the picture over the map.
pub struct Preview {
    /// `side` pixels a side, row 0 on the south edge; 255 outside the generator.
    pub side: usize,
    pub biomes: Vec<u8>,
    pub shares: Vec<f32>,
    /// About how many plants its forests would hold, before they are thinned.
    pub plants: usize,
}

pub fn preview(w: &World, g: &BiomeGen, input: &Input, side: usize, job: &Job) -> Result<Preview> {
    let mut map = BiomeMap::build(w, g, &input.marks, input.area.clone(), &input.chosen, job)?;
    let size = w.meta.size_m();
    let paints = g.mask && !input.ground_locked;
    let maps = (g.forests || paints).then(|| maps_of(w, g, &input.marks, job));
    if let (true, Some(maps)) = (paints, &maps) {
        fit_tiles(w, g, &mut map, maps, job)?;
    }
    let plants = if let (true, Some(maps)) = (g.forests, &maps) {
        Woods::build(w, g, &map, maps, woods_side(w).min(1024)).plants(g, size)
    } else {
        0
    };
    Ok(Preview { side, biomes: map.picture(side, side, size), shares: map.shares.clone(), plants })
}

/// Runs the generator on a copy of the world without objects ([`World::lite`]) whose mask is
/// what lies under the generator's own earlier result.
pub fn run(w: &mut World, assets: &AssetIndex, g: &BiomeGen, input: &Input, job: &Job) -> Result<Output> {
    let mut out = Output::default();
    let mut map = BiomeMap::build(w, g, &input.marks, input.area.clone(), &input.chosen, job)?;
    out.shares = map.shares.clone();
    let maps = maps_of(w, g, &input.marks, job);
    job.check()?;
    if g.mask && !input.ground_locked {
        job.stage("Fitting the biomes to the texture tiles");
        fit_tiles(w, g, &mut map, &maps, job)?;
    }
    let woods = g.forests.then(|| {
        job.stage("Laying out the forests");
        Woods::build(w, g, &map, &maps, woods_side(w))
    });
    job.check()?;
    let ground = !input.ground_locked;
    // The ponds come first: nothing else may stand in them.
    let ponds = if g.water && ground {
        job.stage("Finding places for ponds");
        let keep_out = KeepOut { road_margin: g.road_gap.max(g.ponds.gap_m), building_margin: g.building_gap.max(g.ponds.gap_m), ..input.keep_out.clone() };
        let size = w.meta.size_m();
        let bounds = if input.area.is_some() { input.bounds } else { [0.0, 0.0, size, size] };
        super::ponds::place(w, g, &map, &keep_out, &input.existing, bounds)
    } else {
        Vec::new()
    };
    job.check()?;
    // Then the streams, round the ponds: nothing grows in them either.
    let rivers = if g.streams && ground {
        job.stage("Finding where water runs");
        let amount = |p: [f32; 2]| map.at(p[0], p[1]).map_or(0.0, |b| g.biomes[b].biome.streams.unwrap_or(1.0).max(0.0));
        let inside = |p: [f32; 2]| input.area.as_ref().is_none_or(|a| a.contains(p[0], p[1]));
        let found = crate::rivers::find_where(&w.base, w.meta.sea_level, &g.river.find, |p| inside(p) && amount(p) > 0.0 && !super::ponds::in_any(&ponds, p[0], p[1], 2.0));
        let style = |p: [f32; 2]| map.at(p[0], p[1]).map_or(g.river.style, |b| super::river_style(g, b));
        crate::rivers::courses_of(&w.base, &found.lines, &g.river, Some(&found), |p| amount(p).max(0.05), style)
    } else {
        Vec::new()
    };
    let in_river = crate::rivers::Footprint::new(&rivers, w.meta.size_m(), 1.5);
    job.check()?;
    let mut trees = None;
    if g.rocks || g.forests {
        let keep_out = KeepOut { road_margin: g.road_gap, building_margin: g.building_gap, ..input.keep_out.clone() };
        let (side, blocked) = keep_out.raster(w.meta.size_m());
        let ponds = &ponds;
        let blocked = &blocked;
        let open = move |x: f32, z: f32| {
            let at = |v: f32| ((v / 2.0).round().max(0.0) as usize).min(side - 1);
            !blocked[at(z) * side + at(x)]
        };
        let in_river = &in_river;
        let free = move |o: &Obj| open(o.x, o.z) && !super::ponds::in_any(ponds, o.x, o.z, 2.0) && !in_river.contains(o.x, o.z);
        let mut rocks = (Vec::new(), Vec::new());
        if g.rocks {
            job.stage("Placing rocks");
            rocks = place_rocks(w, g, &map, &maps, woods.as_ref(), input, job)?;
            for list in [&mut rocks.0, &mut rocks.1] {
                list.retain(&free);
                *list = gen::keep_apart(input.existing.iter().copied(), std::mem::take(list), g.object_gap);
            }
        }
        out.rocks = rocks.0.len() + rocks.1.len();
        if let Some(woods) = &woods {
            job.stage("Planting the forests");
            let mut plants = plant(w, assets, g, woods, &mut out, job)?;
            plants.retain(&free);
            let places = |l: &[Obj]| l.iter().map(|o| [o.x, o.z]).collect::<Vec<_>>();
            // Boulders take more room than stones.
            plants = gen::keep_apart(places(&rocks.0).into_iter(), plants, 4.0);
            plants = gen::keep_apart(places(&rocks.1).into_iter(), plants, 1.2);
            plants = gen::keep_apart(input.existing.iter().copied(), plants, g.object_gap);
            out.plants = plants.len();
            trees = Some(NearPlants::with_floors(w.meta.size_m(), &plants, CROWN_M, |p| tree_floor(w, input, p)));
            out.objects = plants;
        }
        out.objects.extend(rocks.0);
        out.objects.extend(rocks.1);
        if g.water && !ponds.is_empty() {
            job.stage("Stones and reeds along the ponds");
            let mut shore = crate::pond_shore::objects(w, &super::ponds::with_styles(&ponds), &g.ponds.shore, open)?;
            let near: Vec<[f32; 2]> = out.objects.iter().map(|o| [o.x, o.z]).collect();
            shore = gen::keep_apart(near.into_iter(), shore, 1.0);
            shore = gen::keep_apart(input.existing.iter().copied(), shore, g.object_gap);
            out.shore = shore.len();
            out.objects.extend(shore);
        }
        if !rivers.is_empty() {
            job.stage("Stones and reeds along the streams");
            let waters = river_waters(&rivers);
            let mut shore = crate::pond_shore::objects_of(w, &waters, &g.river.shore, open)?;
            let near: Vec<[f32; 2]> = out.objects.iter().map(|o| [o.x, o.z]).collect();
            shore = gen::keep_apart(near.into_iter(), shore, 1.0);
            shore = gen::keep_apart(input.existing.iter().copied(), shore, g.object_gap);
            out.shore += shore.len();
            out.objects.extend(shore);
        }
    }
    job.check()?;
    // After the planting: the floor of a forest goes only where its trees still stand, not
    // where roads, buildings, rocks or the forest engine left a gap.
    if g.mask && ground {
        job.stage("Painting the surfaces");
        let shores = (g.water && g.ponds.shore.paint).then(|| super::ponds::with_styles(&ponds)).unwrap_or_default();
        let streams = if g.river.shore.paint { rivers.as_slice() } else { &[] };
        let data = paint(w, g, &map, &maps, woods.as_ref().zip(trees.as_ref()), &shores, streams, input.area.is_some(), job);
        job.check()?;
        out.mask = Some(data);
    }
    if !ponds.is_empty() {
        job.stage("Making the water of the ponds");
        let mut styles: Vec<crate::ponds::PondStyle> = ponds.iter().map(|p| p.style).collect();
        styles.dedup();
        styles.sort_by_key(|s| *s as u8);
        styles.dedup();
        for style in styles {
            let shapes: Vec<MapShape> = ponds.iter().filter(|p| p.style == style).map(|p| p.shape.clone()).collect();
            out.objects.extend(gen::pond_objects(w, input.work_drive.as_deref(), &shapes, &super::ponds::pond_gen(&g.ponds, style))?);
        }
        out.ponds = ponds.iter().map(|p| p.shape.clone()).collect();
        if g.ponds.dig {
            out.pond_modifier = gen::pond_modifier(&w.base, 0, "", &out.ponds, &super::ponds::pond_gen(&g.ponds, Default::default()));
        }
    }
    if !rivers.is_empty() {
        job.stage("Making the water of the streams");
        out.objects.extend(crate::rivers::water_objects(w, input.work_drive.as_deref(), &rivers)?);
        (out.river_modifier, out.roads, out.bridges) = crate::rivers::bed_and_crossings(w, &rivers, &g.river);
        out.rivers = rivers;
    }
    if let (true, true, Some(s)) = (g.satellite, ground, &input.satellite) {
        if let Some(m) = &out.mask {
            w.mask.data.clone_from(m);
        }
        job.stage("Reading the surface textures");
        let styles = styles_of(g);
        let mpp = w.meta.size_m() / s.width as f32;
        if styles.len() < 2 {
            let sat = settings_in(g, styles.first().copied().unwrap_or(g.sat.style));
            let (looks, missing) = satgen::read_looks(&s.root, &w.layers, &s.colours, &sat, mpp);
            out.missing_textures = missing;
            job.stage("Painting the satellite");
            let cover = input.area.is_some().then(|| cover(&map, input.bounds, w.meta.size_m(), s.width, s.height, |_| true));
            out.satellite = Some(satgen::from_mask(w, &looks, &sat, s.width, s.height, cover.as_ref(), job));
        } else {
            // Each style paints the biomes that have it, and the tiles are put together.
            let size = w.meta.size_m();
            let bounds = if input.area.is_some() { input.bounds } else { [0.0, 0.0, size, size] };
            let mut tiles: HashMap<satmod::Key, Vec<u8>> = HashMap::new();
            for style in styles {
                job.stage("Painting the satellite");
                let sat = settings_in(g, style);
                let (looks, missing) = satgen::read_looks(&s.root, &w.layers, &s.colours, &sat, mpp);
                out.missing_textures = out.missing_textures.max(missing);
                let mine = cover(&map, bounds, size, s.width, s.height, |b| style_of(g, b) == style);
                for (key, tile) in satgen::from_mask(w, &looks, &sat, s.width, s.height, Some(&mine), job) {
                    let into = tiles.entry(key).or_insert_with(|| vec![0; satmod::TILE * satmod::TILE * 4]);
                    for (to, from) in into.chunks_exact_mut(4).zip(tile.chunks_exact(4)) {
                        if from[3] > 0 { to.copy_from_slice(from); }
                    }
                }
                job.check()?;
            }
            out.satellite = Some(tiles.into_iter().map(|(k, t)| (k, std::sync::Arc::new(t))).collect());
        }
        if let (Some(tiles), true) = (out.satellite.as_mut(), input.area.is_some()) {
            // On shapes it fades into the image round them as one biome into another: the
            // outline is already as ragged as a border, and half the mixed strip lies inside.
            let edge = satgen::SoftEdge { width_m: g.border_m * 0.5, ragged_m: 0.0 };
            satgen::soften_edges(tiles, s.width, s.height, mpp, edge, g.seed);
        }
        if let Some(tiles) = out.satellite.as_mut() {
            super::ponds::paint_water(tiles, &ponds, g, s.width, s.height, w.meta.size_m());
        }
        job.check()?;
    }
    Ok(out)
}

/// Patches of a biome that would put more surfaces on a texture tile than the game allows go
/// to the biome round them, whole, so the limit does not cut them off along the edge of the tile.
/// Patches larger than nine tiles or than the smallest region, and shapes the user gave a
/// biome, stay as they are.
fn fit_tiles(w: &World, g: &BiomeGen, map: &mut BiomeMap, maps: &TerrainMaps, job: &Job) -> Result<()> {
    const NO: u8 = u8::MAX;
    let limit = w.meta.max_tile_surfaces.max(1) as usize;
    let size = w.meta.size_m();
    let layout = crate::export::TileLayout::of(w);
    let tiles = layout.tiles as usize;
    let cell = (size / 4096.0).max(2.0);
    let side = (size / cell).ceil() as usize;
    let (sea, seed) = (w.meta.sea_level, g.seed as u64);
    let rules: Vec<Vec<gen::PaintRule>> = g.biomes.iter().map(|e| if e.on { build_rules_for(&w.layers, sea, &e.biome, g.forests).rules } else { Vec::new() }).collect();
    let painters: Vec<RulePainter> = rules.iter().enumerate().map(|(i, r)| RulePainter::exact(r, maps, seed.wrapping_add(i as u64 * 101))).collect();
    // The floors of the forests of each biome, which come under its trees.
    let floors: Vec<Vec<u8>> = g.biomes.iter().map(|e| if g.forests && e.on {
        e.biome.forests.iter().filter(|f| !f.floor.material.is_empty() || !f.floor.layer.is_empty()).filter_map(|f| match_layer(&w.layers, &f.floor, &[], false)).map(|l| l as u8).collect()
    } else { Vec::new() }).collect();
    // Never more than the smallest region a biome may have: what goes is a stray patch.
    let most = ((9.0 * layout.step * layout.step).min(g.min_region_ha.max(0.0) * 10_000.0) / (cell * cell)) as usize;
    let centre = |i: usize| (((i % side) as f32 + 0.5) * cell, ((i / side) as f32 + 0.5) * cell);
    let span = |a: f32, b: f32| (((a / cell).max(0.0) as usize).min(side - 1), ((b / cell).max(0.0) as usize).min(side - 1));
    // The cells a tile shows, its overlap included; rows of tiles count from the north.
    let rect = |t: usize| {
        let (col, row) = ((t % tiles) as f32, (t / tiles) as f32);
        (span(col * layout.step - layout.margin, (col + 1.0) * layout.step + layout.margin), span(size - (row + 1.0) * layout.step - layout.margin, size - row * layout.step + layout.margin))
    };
    for _ in 0..4 {
        job.check()?;
        // The biome and the surface of each cell.
        let cells: Vec<(u8, u8)> = (0..side * side).into_par_iter().map(|i| {
            let (x, z) = centre(i);
            match map.at(x, z) {
                Some(b) => (b as u8, painters[b].layer(w, x, z).unwrap_or(NO)),
                None => (NO, NO),
            }
        }).collect();
        let over: Vec<(usize, Vec<u32>)> = (0..tiles * tiles).into_par_iter().filter_map(|t| {
            let ((i0, i1), (j0, j1)) = rect(t);
            let (mut used, mut count) = ([false; 256], vec![0u32; g.biomes.len()]);
            for j in j0..=j1 {
                for &(b, l) in &cells[j * side + i0..=j * side + i1] {
                    if b == NO { continue; }
                    count[b as usize] += 1;
                    if l != NO { used[l as usize] = true; }
                }
            }
            for (b, _) in count.iter().enumerate().filter(|(_, c)| **c > 0) {
                floors[b].iter().for_each(|l| used[*l as usize] = true);
            }
            (used.iter().filter(|u| **u).count() > limit && count.iter().filter(|c| **c > 0).count() > 1).then_some((t, count))
        }).collect();
        if over.is_empty() {
            break;
        }
        // Patches: cells of one biome that touch.
        let mut label = vec![u32::MAX; side * side];
        let mut patches: Vec<(usize, bool)> = Vec::new();
        let mut stack = Vec::new();
        for start in 0..side * side {
            if label[start] != u32::MAX || cells[start].0 == NO { continue; }
            let (b, k) = (cells[start].0, patches.len() as u32);
            let (mut n, mut hand) = (0usize, false);
            label[start] = k;
            stack.push(start);
            while let Some(i) = stack.pop() {
                n += 1;
                hand |= { let (x, z) = centre(i); map.by_hand(x, z) };
                let (a, c) = (i % side, i / side);
                for m in [(a > 0).then(|| i - 1), (a + 1 < side).then(|| i + 1), (c > 0).then(|| i - side), (c + 1 < side).then(|| i + side)].into_iter().flatten() {
                    if label[m] == u32::MAX && cells[m].0 == b {
                        label[m] = k;
                        stack.push(m);
                    }
                }
            }
            patches.push((n, hand));
        }
        // On each tile with too many: the patches of the biome with the least of the tile, or
        // else of the next one, when they are small enough to go.
        let mut gone = vec![false; patches.len()];
        for (t, count) in &over {
            let ((i0, i1), (j0, j1)) = rect(*t);
            let mut order: Vec<usize> = (0..count.len()).filter(|b| count[*b] > 0).collect();
            order.sort_by_key(|b| count[*b]);
            for b in order {
                let mut here: Vec<u32> = (j0..=j1).flat_map(|j| (i0..=i1).map(move |i| j * side + i)).filter(|i| cells[*i].0 == b as u8).map(|i| label[i]).collect();
                here.sort();
                here.dedup();
                if here.iter().all(|k| patches[*k as usize].0 <= most && !patches[*k as usize].1) {
                    here.iter().for_each(|k| gone[*k as usize] = true);
                    break;
                }
            }
        }
        if !gone.iter().any(|g| *g) {
            break;
        }
        // Each goes to the biome it shares the most border with.
        let mut border: std::collections::HashMap<u32, [u32; 256]> = std::collections::HashMap::new();
        for i in 0..side * side {
            let k = label[i];
            if k == u32::MAX || !gone[k as usize] { continue; }
            let (a, c) = (i % side, i / side);
            for m in [(a > 0).then(|| i - 1), (a + 1 < side).then(|| i + 1), (c > 0).then(|| i - side), (c + 1 < side).then(|| i + side)].into_iter().flatten() {
                let l = label[m];
                if l != u32::MAX && !gone[l as usize] {
                    border.entry(k).or_insert([0; 256])[cells[m].0 as usize] += 1;
                }
            }
        }
        let goes_to = |k: u32| border.get(&k).and_then(|n| (0..256).filter(|b| n[*b] > 0).max_by_key(|b| n[*b])).map(|b| b as u8);
        let mut to = vec![NO; side * side];
        for i in 0..side * side {
            let k = label[i];
            if k != u32::MAX && gone[k as usize] {
                if let Some(b) = goes_to(k) { to[i] = b; }
            }
        }
        // One cell round them too, where the biome they went to lies: a patch reaches a little
        // past the middle of its cells.
        let grown: Vec<u8> = (0..side * side).into_par_iter().map(|i| {
            if to[i] != NO || cells[i].0 == NO { return to[i]; }
            let (a, c) = (i % side, i / side);
            [(a > 0).then(|| i - 1), (a + 1 < side).then(|| i + 1), (c > 0).then(|| i - side), (c + 1 < side).then(|| i + side)].into_iter().flatten()
                .map(|m| to[m]).find(|b| *b == cells[i].0).map_or(NO, |b| b)
        }).collect();
        map.give_away(side, cell, grown);
    }
    Ok(())
}

/// How far round a plant its forest floor reaches, in metres: about the crown.
const CROWN_M: f32 = 5.0;

/// The surface layer of the floor of each class of forest in `woods`, `None` for a forest
/// without one.
fn forest_floors(w: &World, g: &BiomeGen, woods: &Woods) -> Vec<Option<u8>> {
    woods.classes.iter().map(|c| {
        let floor = &g.biomes[c.biome].biome.forests[c.forest?].floor;
        if floor.material.is_empty() && floor.layer.is_empty() {
            return None;
        }
        match_layer(&w.layers, floor, &[], false).map(|l| l as u8)
    }).collect()
}

/// The floor under plant `p` when it has one of its own: the surface chosen for its model in the
/// library, as in the Forest generator. `None`: the floor of its forest. The floor of its kind of
/// tree is not used here: the forests of a biome have the floor of their climate (snowy forest,
/// the birch floor of Sakhal), which fits better than the floor of Chernarus or Livonia.
fn tree_floor(w: &World, input: &Input, p: &Obj) -> Option<u8> {
    let model = w.objects.model_path(p);
    input.model_surfaces.get(&crate::library::model_key(model)).and_then(|s| crate::world::find_surface(&w.layers, s)).and_then(|l| u8::try_from(l).ok())
}

/// Where plants stand, as a picture of the places within `reach` metres of one, with the floor
/// the plant asks for: 0 for no plant, [`FOREST_FLOOR`] for the floor of its forest, else the
/// layer of its own floor and 2.
struct NearPlants {
    side: usize,
    cell: f32,
    data: Vec<u8>,
    /// The layers of the plants' own floors, each once.
    own: Vec<u8>,
}

const FOREST_FLOOR: u8 = 1;

impl NearPlants {
    #[cfg(test)]
    fn new(size: f32, plants: &[Obj], reach: f32) -> Self {
        Self::with_floors(size, plants, reach, |_| None)
    }
    fn with_floors(size: f32, plants: &[Obj], reach: f32, floor: impl Fn(&Obj) -> Option<u8>) -> Self {
        let cell = (size / 6144.0).max(2.0);
        let side = (size / cell).ceil() as usize + 1;
        let mut data = vec![0u8; side * side];
        let r = (reach / cell).ceil() as i64;
        let r2 = (reach / cell) * (reach / cell);
        let mut own = Vec::new();
        for p in plants {
            let value = floor(p).filter(|l| *l < 254).map_or(FOREST_FLOOR, |l| l + 2);
            if value > FOREST_FLOOR && !own.contains(&(value - 2)) {
                own.push(value - 2);
            }
            let (cx, cz) = ((p.x / cell) as i64, (p.z / cell) as i64);
            for dz in -r..=r {
                for dx in -r..=r {
                    let (x, z) = (cx + dx, cz + dz);
                    if (dx * dx + dz * dz) as f32 <= r2 && x >= 0 && z >= 0 && (x as usize) < side && (z as usize) < side {
                        let v = &mut data[z as usize * side + x as usize];
                        // A floor of its own is not covered by the floor of the forest.
                        if *v <= FOREST_FLOOR || value > FOREST_FLOOR {
                            *v = value;
                        }
                    }
                }
            }
        }
        Self { side, cell, data, own }
    }
    fn value(&self, x: f32, z: f32) -> u8 {
        let at = |v: f32| ((v / self.cell).max(0.0) as usize).min(self.side - 1);
        self.data[at(z) * self.side + at(x)]
    }
    #[cfg(test)]
    fn at(&self, x: f32, z: f32) -> bool {
        self.value(x, z) != 0
    }
    /// The floor under `x`, `z`: `None` far from plants, `Some(None)` the floor of the forest,
    /// else the layer of the plant's own floor.
    fn floor(&self, x: f32, z: f32) -> Option<Option<u8>> {
        match self.value(x, z) {
            0 => None,
            FOREST_FLOOR => Some(None),
            v => Some(Some(v - 2)),
        }
    }
}

/// The mask with the surfaces of the biomes, and the floors of the forests under their trees.
/// The streams as waters with banks.
fn river_waters(rivers: &[crate::rivers::Course]) -> Vec<(crate::pond_shore::Water<'_>, crate::pond_shore::ShoreKind)> {
    rivers.iter().map(|c| (crate::pond_shore::Water::River(c), crate::pond_shore::ShoreKind::from(c.style))).collect()
}

#[allow(clippy::too_many_arguments)]
fn paint(w: &mut World, g: &BiomeGen, map: &BiomeMap, maps: &TerrainMaps, woods: Option<(&Woods, &NearPlants)>, shores: &[(&MapShape, crate::ponds::PondStyle)], rivers: &[crate::rivers::Course], shapes: bool, job: &Job) -> Vec<u8> {
    let sea = w.meta.sea_level;
    let size = w.meta.size_m();
    let seed = g.seed as u64;
    let rules: Vec<Vec<gen::PaintRule>> = g.biomes.iter().map(|e| if e.on { build_rules_for(&w.layers, sea, &e.biome, woods.is_some()).rules } else { Vec::new() }).collect();
    let painters: Vec<RulePainter> = rules.iter().enumerate().map(|(i, r)| RulePainter::exact(r, maps, seed.wrapping_add(i as u64 * 101))).collect();
    let floors: Vec<Option<u8>> = woods.map(|(t, _)| forest_floors(w, g, t)).unwrap_or_default();
    let wander = Perlin::new(seed ^ 0x3a5);
    let (mw, mh) = (w.mask.width, w.mask.height);
    let before = w.mask.data.clone();
    let mut data = std::mem::take(&mut w.mask.data);
    let done = std::sync::atomic::AtomicUsize::new(0);
    let world = &*w;
    data.par_chunks_mut(mw).enumerate().for_each(|(y, row)| {
        if job.cancelled() {
            return;
        }
        let z = (1.0 - (y as f32 + 0.5) / mh as f32) * size;
        for (x, v) in row.iter_mut().enumerate() {
            let x = (x as f32 + 0.5) / mw as f32 * size;
            let Some(b) = map.at(x, z) else { continue };
            if let Some((t, near)) = woods {
                // The picture of the forests is coarser than the mask: its steps are broken up.
                let s = size / t.side as f32;
                let (dx, dz) = (wander.get(x / 5.0, z / 5.0) * s, wander.get(z / 5.0 + 9.3, x / 5.0 - 3.1) * s);
                let n = t.side as f32;
                let px = (((x + dx) / size * n).max(0.0) as usize).min(t.side - 1);
                let py = (((1.0 - (z + dz) / size) * n).max(0.0) as usize).min(t.side - 1);
                let class = t.data[py * t.side + px];
                let floor = (class != 0).then(|| near.floor(x + dx, z + dz)).flatten().and_then(|own| own.or(floors[class as usize - 1]));
                if let Some(floor) = floor {
                    *v = floor;
                    continue;
                }
            }
            if let Some(l) = painters[b].layer(world, x, z) {
                *v = l;
            }
        }
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        job.set_progress(n as f32 / mh as f32);
    });
    crate::pond_shore::paint(w, &mut data, shores, &g.ponds.shore, |_, _| false);
    let waters = river_waters(rivers);
    crate::pond_shore::paint_waters(w, &mut data, &waters, &g.river.shore, |_, _| false);
    w.mask.data = data;
    // Where biomes meet, a tile can hold more surfaces than the game allows: the main surface of
    // each biome stays, the rarest of the others go.
    let mut protected: Vec<u8> = rules.iter().filter_map(|r| r.first()).map(|r| r.layer as u8).collect();
    // The floor under the trees too: without it the satellite draws no forest there.
    protected.extend(floors.iter().flatten());
    protected.extend(woods.iter().flat_map(|(_, near)| near.own.iter()));
    protected.sort();
    protected.dedup();
    // Before all: the bed and banks of the water. Grass under the water stands out of it.
    let mut first = crate::pond_shore::painted_layers(&w.layers, shores, &g.ponds.shore);
    first.extend(crate::pond_shore::painted_layers_of(&w.layers, waters.iter().map(|x| x.1), &g.river.shore));
    first.sort();
    first.dedup();
    let painted = w.mask.data.clone();
    if shapes {
        crate::mask_limit::enforce_changed_first(w, &before, &first, &protected);
    } else {
        crate::mask_limit::enforce_with(w, &crate::mask_limit::FixOptions { first, protected, ..Default::default() });
    }
    let bases: Vec<Option<u8>> = rules.iter().map(|r| r.first().map(|r| r.layer as u8)).collect();
    crate::mask_limit::soften(w, &painted, 130.0, seed, |x, y| {
        let i = y * mw + x;
        // Outside the shapes nothing changes.
        if shapes && painted[i] == before[i] { return None; }
        bases[map.at((x as f32 + 0.5) / mw as f32 * size, (1.0 - (y as f32 + 0.5) / mh as f32) * size)?]
    });
    std::mem::replace(&mut w.mask.data, before)
}

/// Boulders on the steep slopes, and loose stones.
fn place_rocks(w: &mut World, g: &BiomeGen, map: &BiomeMap, maps: &TerrainMaps, woods: Option<&Woods>, input: &Input, job: &Job) -> Result<(Vec<Obj>, Vec<Obj>)> {
    let (mut cliffs, mut stones) = (Vec::new(), Vec::new());
    let size = w.meta.size_m();
    let sea = w.meta.sea_level;
    let active: Vec<(usize, &Biome)> = g.active().filter(|(i, _)| map.shares[*i] > 0.0).map(|(i, e)| (i, &e.biome)).collect();
    for (b, biome) in active {
        let seed = (g.seed as u64).wrapping_add(b as u64 * 977);
        if let Some(c) = biome.cliffs.as_ref().filter(|c| !c.objects.models.is_empty()) {
            let mut c = c.clone();
            c.density *= g.rock_amount;
            c.seed = c.seed.wrapping_add(seed);
            let made = crate::landscape::cliff_objects(w, &c, input.area.as_ref(), input.bounds, job)?;
            cliffs.extend(made.into_iter().filter(|o| map.at(o.x, o.z) == Some(b) && w.height.sample(o.x, o.z) > sea - 1.0));
        }
        for s in biome.stones.iter().filter(|s| !s.rule.models.is_empty()) {
            let mut r = s.rule.clone();
            r.density *= g.rock_amount;
            r.seed = r.seed.wrapping_add(seed);
            (r.min_height, r.max_height) = (r.min_height + sea, r.max_height + sea);
            // A forest keeps its stones even when the forests themselves are not made.
            let made = gen::scatter_on(w, &r, input.area.as_ref(), input.bounds, maps, job)?;
            stones.extend(made.into_iter().filter(|o| {
                map.at(o.x, o.z) == Some(b) && match (s.place, woods) {
                    (StonePlace::Anywhere, _) | (_, None) => true,
                    (place, Some(t)) => t.forest_at(g, o.x, o.z, size) == (place == StonePlace::Forest),
                }
            }));
        }
    }
    Ok((cliffs, stones))
}

/// Plants the forests through the forest engine, which reads where each grows from a mask of
/// its own colours.
fn plant(w: &mut World, assets: &AssetIndex, g: &BiomeGen, woods: &Woods, out: &mut Output, job: &Job) -> Result<Vec<Obj>> {
    use forest_core::preset::ForestProject;
    use forest_core::species::{find_species_in, SpeciesDef};
    use forest_core::user_presets::UserPreset;
    if woods.data.iter().all(|v| *v == 0) {
        return Ok(Vec::new());
    }
    let expected = woods.plants(g, w.meta.size_m());
    let thin = (expected > MAX_PLANTS).then(|| MAX_PLANTS as f32 / expected as f32);
    out.thinned = thin;
    let mut project = ForestProject { clearing_strength: 0.0, min_altitude: None, max_altitude: None, max_slope_deg: None, edge_padding_m: 4.0, seed: g.seed as u64 ^ 0x7ee, ..Default::default() };
    project.edges.enabled = false;
    let mut present = vec![false; woods.classes.len() + 1];
    woods.data.iter().for_each(|v| present[*v as usize] = true);
    let (mut zones, mut presets) = (Vec::new(), Vec::new());
    let blank = SurfaceLayer { name: String::new(), texture: String::new(), material: String::new(), color: [0, 0, 0] };
    let mut layers = vec![blank.clone()];
    for (k, c) in woods.classes.iter().enumerate() {
        // Colours at least 16 apart, more than the engine takes for the same.
        let n = k as u8;
        layers.push(SurfaceLayer { color: [(n % 16) * 16 + 4, (n / 16) * 16 + 4, 200], ..blank.clone() });
        if !present[k + 1] {
            continue;
        }
        let b = &g.biomes[c.biome].biome;
        let plants = c.forest.map_or(&b.edge, |f| &b.forests[f].plants);
        for (m, _) in plants {
            // A plant the library does not know, of a mod say, still grows.
            if find_species_in(&project.species, m).is_none() {
                project.species.push(SpeciesDef::new(m, m, 0.9, 1.1));
            }
        }
        let name = format!("biome {k}");
        presets.push(UserPreset { group: String::new(), name: name.clone(), density_per_ha: Woods::density(g, *c) * thin.unwrap_or(1.0), weights: plants.iter().filter(|p| p.1 > 0.0).cloned().collect() });
        zones.push((k + 1, name));
    }
    let request = gen::ForestRequest {
        project, zones, areas: Vec::new(), area_density: None, satellite: None, color_filter: None, edge_presets: Vec::new(), rings: Vec::new(),
        conditions: Default::default(), marks: Default::default(), user_presets: presets, skip_surfaces: Vec::new(), keep_out: None,
    };
    let mask = std::mem::replace(&mut w.mask, MaskMap { width: woods.side, height: woods.side, data: woods.data.clone() });
    let surfaces = std::mem::replace(&mut w.layers, layers);
    let made = gen::generate_forest_found(w, assets, request, job);
    w.mask = mask;
    w.layers = surfaces;
    let (objects, notes, missing) = made?;
    notes.into_iter().for_each(|n| job.log(n));
    out.missing_models = missing;
    Ok(objects)
}

/// How much of each pixel of the satellite the biomes cover.
/// The look of the satellite of biome `b` of a generator.
fn style_of(g: &BiomeGen, b: usize) -> SatGenStyle {
    g.biomes.get(b).and_then(|e| e.biome.sat_style).unwrap_or(g.sat.style)
}

/// The looks the biomes that are on use, each once.
fn styles_of(g: &BiomeGen) -> Vec<SatGenStyle> {
    let mut all = Vec::new();
    for (b, _) in g.biomes.iter().enumerate().filter(|(_, e)| e.on) {
        let s = style_of(g, b);
        if !all.contains(&s) { all.push(s); }
    }
    all
}

/// The satellite settings of the generator, in another look.
fn settings_in(g: &BiomeGen, style: SatGenStyle) -> satgen::SatGenSettings {
    let mut s = g.sat.clone();
    s.set_style(style);
    s
}

/// The pixels of the satellite in the area of the generator whose biome `take` takes. Where two
/// biomes meet, each pixel asks a place a few metres away, so that two looks mix in a narrow
/// band instead of meeting on a line.
fn cover(map: &BiomeMap, bounds: [f32; 4], size: f32, width: usize, height: usize, take: impl Fn(usize) -> bool + Sync) -> HashMap<satmod::Key, Vec<u8>> {
    const T: usize = satmod::TILE;
    let tiles = |a: f32, b: f32, n: usize| ((a / size * n as f32).max(0.0) as usize / T, ((b / size * n as f32).max(0.0) as usize).min(n - 1) / T);
    let (x0, x1) = tiles(bounds[0], bounds[2], width);
    let (y0, y1) = tiles(size - bounds[3], size - bounds[1], height);
    let keys: Vec<(usize, usize)> = (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| (x, y))).collect();
    keys.into_par_iter().filter_map(|(tx, ty)| {
        let tile: Vec<u8> = (0..T * T).map(|i| {
            let (px, py) = (tx * T + i % T, ty * T + i / T);
            if px >= width || py >= height {
                return 0;
            }
            let h = (px as u32).wrapping_mul(0x9E37_79B1) ^ (py as u32).wrapping_mul(0x85EB_CA77);
            let h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
            let jitter = |v: u32| ((v & 0xff) as f32 / 255.0 - 0.5) * 8.0;
            let (x, z) = ((px as f32 + 0.5) / width as f32 * size, (1.0 - (py as f32 + 0.5) / height as f32) * size);
            match map.at(x, z) {
                None => 0,
                Some(b) => if take(map.at(x + jitter(h), z + jitter(h >> 8)).unwrap_or(b)) { 255 } else { 0 },
            }
        }).collect();
        tile.iter().any(|v| *v > 0).then_some(((tx as u16, ty as u16), tile))
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::super::{built_in_biomes, BiomeEntry, BiomeSurface, SurfaceRef};
    use super::*;
    use crate::world::WorldMeta;

    fn entry(name: &str, share: f32) -> BiomeEntry {
        BiomeEntry { share, biome: built_in_biomes().iter().find(|b| b.name == name).unwrap().clone(), ..Default::default() }
    }

    /// A world of 2 km with a steep step in the middle and layers for the biomes of `g`.
    fn world(g: &BiomeGen) -> World {
        let mut w = World::new(WorldMeta::new("b", 256, 8.0), 20.0);
        for j in 0..256 {
            for i in 0..256 {
                w.base.set(i, j, 20.0 + (i as f32 - 120.0).clamp(0.0, 8.0) * 9.0);
            }
        }
        w.recompose(None);
        w.mask = MaskMap::new(1024, 1024, 0);
        let missing = g.missing_surfaces(&w.layers);
        w.layers.extend(missing.into_iter().map(|(m, _)| SurfaceLayer { name: m.name, texture: m.texture, material: m.material, color: [9, 9, 9] }));
        w
    }

    fn assets(g: &BiomeGen) -> AssetIndex {
        let mut all: Vec<String> = g.active().flat_map(|(_, e)| e.biome.forests.iter().flat_map(|f| &f.plants).chain(&e.biome.edge)).map(|p| format!("dz\\plants\\tree\\{}.p3d", p.0.to_lowercase())).collect();
        all.sort();
        all.dedup();
        crate::assets::from_paths(all)
    }

    fn whole(w: &World) -> Input {
        let s = w.meta.size_m();
        Input { bounds: [0.0, 0.0, s, s], ..Default::default() }
    }

    fn two() -> BiomeGen {
        BiomeGen { biomes: vec![entry("Winter forest", 50.0), entry("Desert and steppe (Takistan)", 50.0)], region_m: 500.0, satellite: false, water: false, ..Default::default() }
    }

    #[test]
    fn plants_and_rocks_stand_in_their_own_biome() {
        let g = two();
        let mut w = world(&g);
        let input = whole(&w);
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        assert!(out.missing_models.is_empty(), "{:?}", out.missing_models);
        assert!(out.plants > 2000 && out.rocks > 20, "{} plants, {} rocks", out.plants, out.rocks);
        assert_eq!(out.objects.len(), out.plants + out.rocks);
        let map = BiomeMap::build(&w, &g, &Default::default(), None, &[], &Job::default()).unwrap();
        let (mut north, mut south, mut strangers) = (0, 0, 0);
        for o in &out.objects {
            let m = &w.objects.models[o.model as usize].path;
            let winter = m.contains("_winter") || m.contains("_frozen") || m.contains("_snow");
            if winter { north += 1 } else { south += 1 }
            // A pixel of the picture of the forests is 2.5 m wide, so a few stand just across.
            strangers += (map.at(o.x, o.z) != Some(if winter { 0 } else { 1 })) as usize;
        }
        assert!(north > 1000 && south > 100, "{north} {south}");
        assert!(strangers * 50 < out.objects.len(), "{strangers} of {}", out.objects.len());
        // The world given keeps its mask and layers, and the forest did not write its own there.
        assert!(w.mask.data.iter().all(|v| *v == 0));
        assert!(w.layers.len() > 8 && w.layers[0].name == "grass1");
    }

    #[test]
    fn the_mask_holds_the_surfaces_of_each_biome_and_the_floor_of_its_forests() {
        let g = two();
        let mut w = world(&g);
        let input = whole(&w);
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        let mask = out.mask.unwrap();
        let layer = |n: &str| w.layer_index(n).unwrap() as u8;
        let (snow, desert, floor) = (layer("sakhal_snow"), layer("nasdara_desert"), layer("sakhal_snow_forest"));
        let count = |l: u8| mask.iter().filter(|v| **v == l).count() as f32 / mask.len() as f32;
        assert!(count(snow) > 0.08 && count(desert) > 0.08, "{} {}", count(snow), count(desert));
        assert!(count(floor) > 0.06, "{}", count(floor));
        // Nothing of the old mask is left, and no tile has too many surfaces.
        assert_eq!(count(0), 0.0);
        w.mask.data = mask;
        assert_eq!(crate::mask_limit::count_over(&w, w.meta.max_tile_surfaces as usize), 0);
    }

    /// Stray patches of one biome in another that would leave a tile with more surfaces than
    /// the game allows go to the biome round them, while both biomes keep their land.
    #[test]
    fn stray_patches_that_overfill_a_tile_go_to_the_biome_round_them() {
        let g = BiomeGen { border_m: 120.0, patches: 1.0, ..two() };
        let mut w = world(&g);
        w.meta.max_tile_surfaces = 3;
        // Tiles of 64 m, as on a map with a finer grid.
        w.meta.cells_per_tile = 1;
        w.meta.tile_cells = 8;
        let input = whole(&w);
        let maps = maps_of(&w, &g, &input.marks, &Job::default());
        let mut map = BiomeMap::build(&w, &g, &input.marks, None, &[], &Job::default()).unwrap();
        let islands = |m: &BiomeMap| {
            let p = m.picture(256, 256, w.meta.size_m());
            let mut seen = vec![false; p.len()];
            let mut small = 0;
            for s in 0..p.len() {
                if seen[s] { continue; }
                let (mut stack, mut n) = (vec![s], 0);
                seen[s] = true;
                while let Some(i) = stack.pop() {
                    n += 1;
                    let (a, b) = (i % 256, i / 256);
                    for m in [(a > 0).then(|| i - 1), (a < 255).then(|| i + 1), (b > 0).then(|| i - 256), (b < 255).then(|| i + 256)].into_iter().flatten() {
                        if !seen[m] && p[m] == p[s] { seen[m] = true; stack.push(m); }
                    }
                }
                small += (n < 400) as usize;
            }
            let share = p.iter().filter(|v| **v == 0).count() as f32 / p.len() as f32;
            (small, share)
        };
        let before = islands(&map);
        fit_tiles(&w, &g, &mut map, &maps, &Job::default()).unwrap();
        let after = islands(&map);
        // Patches near a region of their own biome stay: they bring no surface the tile lacks.
        assert!(before.0 > 100 && after.0 * 10 < before.0 * 9, "small patches {} before, {} after", before.0, after.0);
        assert!(after.1 > 0.25 && after.1 < 0.75, "the winter biome has {} of the land", after.1);
    }

    /// A tree whose model has a surface chosen in the library gets that surface under it, as in
    /// the Forest generator, and the other trees keep the floor of their forest.
    #[test]
    fn a_tree_with_a_surface_of_its_own_stands_on_it() {
        let g = BiomeGen { rocks: false, ..BiomeGen::only(entry("Winter forest", 1.0).biome) };
        let mut w = world(&g);
        w.layers.push(SurfaceLayer { name: "my_moss".into(), texture: r"mine\my_moss_ca.paa".into(), material: r"mine\my_moss.rvmat".into(), color: [1, 2, 3] });
        let mine = w.layers.len() as u8 - 1;
        let first = &g.biomes[0].biome.forests[0].plants[0].0;
        let model = format!("dz\\plants\\tree\\{}.p3d", first.to_lowercase());
        let mut input = whole(&w);
        input.model_surfaces.insert(crate::library::model_key(&model), "my_moss".into());
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        let mask = out.mask.unwrap();
        let floor = w.layer_index("sakhal_snow_forest").unwrap() as u8;
        let (own, forest) = (mask.iter().filter(|v| **v == mine).count(), mask.iter().filter(|v| **v == floor).count());
        let with = out.objects.iter().filter(|o| w.objects.model_path(o).eq_ignore_ascii_case(&model)).count();
        assert!(with > 0, "no tree of {model}");
        assert!(own > 1000, "{own} pixels of the tree's own surface");
        assert!(forest > own / 10, "{forest} pixels of forest floor left beside {own}");
    }

    /// Where no tree stands, because something was there already say, the mask has no forest
    /// floor, so the satellite draws no forest there.
    #[test]
    fn the_forest_floor_lies_only_under_trees() {
        let g = BiomeGen { rocks: false, object_gap: 3.0, ..BiomeGen::only(entry("Winter forest", 1.0).biome) };
        let mut w = world(&g);
        // Objects that stay fill a square in the low half, so no tree grows there.
        let mut input = whole(&w);
        input.existing = (0..150).flat_map(|i| (0..150).map(move |j| [200.0 + i as f32 * 2.0, 300.0 + j as f32 * 2.0])).collect();
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        let mask = out.mask.unwrap();
        let floor = w.layer_index("sakhal_snow_forest").unwrap() as u8;
        let (mw, size) = (w.mask.width, w.meta.size_m());
        let near = NearPlants::new(size, &out.objects, 12.0);
        let (mut floors, mut bare, mut inside) = (0, 0, 0);
        for (i, v) in mask.iter().enumerate() {
            if *v != floor { continue; }
            let (x, z) = (((i % mw) as f32 + 0.5) / mw as f32 * size, (1.0 - ((i / mw) as f32 + 0.5) / mw as f32) * size);
            floors += 1;
            bare += !near.at(x, z) as usize;
            inside += ((215.0..485.0).contains(&x) && (315.0..585.0).contains(&z)) as usize;
        }
        assert!(floors > 10000, "{floors}");
        assert_eq!(inside, 0, "forest floor where no tree stands");
        assert!(bare * 1000 < floors, "{bare} of {floors} pixels of forest floor far from any tree");
    }

    #[test]
    fn what_is_switched_off_is_not_made() {
        let g = BiomeGen { mask: false, rocks: false, ..two() };
        let mut w = world(&two());
        let input = whole(&w);
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        assert!(out.mask.is_none() && out.satellite.is_none() && out.rocks == 0 && out.plants > 0);
        let out = run(&mut w, &assets(&g), &BiomeGen { forests: false, mask: true, ..g.clone() }, &input, &Job::default()).unwrap();
        assert!(out.mask.is_some() && out.objects.is_empty());
        // The ground of a map of the game stays as it is.
        let locked = Input { ground_locked: true, ..whole(&w) };
        let out = run(&mut w, &assets(&g), &two(), &locked, &Job::default()).unwrap();
        assert!(out.mask.is_none() && out.plants > 0 && out.rocks > 0);
    }

    /// On a polygon nothing is changed or placed outside it, though its tiles reach further.
    #[test]
    fn a_shape_changes_nothing_round_it() {
        let g = BiomeGen::only(entry("Winter forest", 1.0).biome);
        let mut w = world(&g);
        // The ground round the shape already has as many surfaces as a tile takes.
        w.meta.max_tile_surfaces = 4;
        for (i, v) in w.mask.data.iter_mut().enumerate() {
            *v = ((i / 7) % 4) as u8;
        }
        let shape = MapShape { holes: Vec::new(), heights: Vec::new(), spline: None, kind: crate::shapes::ShapeKind::Polygon, points: vec![[300.0, 300.0], [900.0, 300.0], [900.0, 900.0], [300.0, 900.0]], attributes: Vec::new() };
        let input = Input { area: Some(PolygonIndex::new(&crate::shapes::ShapeLayer { name: String::new(), visible: true, shapes: vec![shape.clone()] })), bounds: [300.0, 300.0, 900.0, 900.0], satellite: Some(SatelliteInput { root: PathBuf::from("nowhere"), colours: vec![[100; 3]; w.layers.len()], width: 512, height: 512 }), ..Default::default() };
        let g = BiomeGen { satellite: true, ..g };
        let before = w.mask.data.clone();
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        let mask = out.mask.unwrap();
        let size = w.meta.size_m();
        let mut changed = 0;
        for (i, (a, b)) in before.iter().zip(&mask).enumerate() {
            let (x, z) = (((i % 1024) as f32 + 0.5) / 1024.0 * size, (1.0 - ((i / 1024) as f32 + 0.5) / 1024.0) * size);
            if a != b {
                assert!(shape.contains(x, z), "{x} {z}");
                changed += 1;
            }
        }
        assert!(changed > 20_000, "{changed}");
        assert!(out.objects.iter().all(|o| o.x > 296.0 && o.x < 904.0 && o.z > 296.0 && o.z < 904.0));
        let sat = out.satellite.unwrap();
        assert!(!sat.is_empty() && sat.keys().all(|k| k.0 <= 1 && (2..=3).contains(&k.1)), "{:?}", sat.keys());
    }

    #[test]
    fn plants_keep_away_from_roads_and_other_objects_and_stay_within_the_limit() {
        let mut g = BiomeGen { mask: false, rocks: false, satellite: false, ..BiomeGen::only(entry("Taiga in late autumn", 1.0).biome) };
        let mut w = world(&g);
        let road = vec![[0.0, 400.0], [900.0, 400.0]];
        let existing: Vec<[f32; 2]> = (0..50).map(|k| [200.0 + k as f32 * 10.0, 700.0]).collect();
        let input = Input { marks: Landmarks { roads: vec![road.clone()], ..Default::default() }, keep_out: KeepOut { roads: vec![road], ..Default::default() }, existing: existing.clone(), ..whole(&w) };
        g.object_gap = 3.0;
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        assert!(out.plants > 5000);
        assert!(out.objects.iter().all(|o| o.x > 900.0 || (o.z - 400.0).abs() > 6.5));
        assert!(out.objects.iter().all(|o| existing.iter().all(|e| (e[0] - o.x).hypot(e[1] - o.z) >= 3.0)));
        // The estimate of the panel is near what comes out.
        let p = preview(&w, &g, &input, 64, &Job::default()).unwrap();
        assert!((p.plants as f32 / out.plants as f32 - 1.0).abs() < 0.3, "{} {}", p.plants, out.plants);
    }

    /// A biome with a satellite style of its own is painted in it, the others in that of the
    /// generator, and nothing is left out between them.
    #[test]
    fn each_biome_has_its_satellite_painted_in_its_own_style() {
        let g = BiomeGen { satellite: true, forests: false, rocks: false, sat: crate::satgen::SatGenSettings::default(), ..two() };
        assert_eq!(g.biomes[0].biome.sat_style, Some(SatGenStyle::Sakhal));
        assert_eq!(g.biomes[1].biome.sat_style, None);
        let one_style = { let mut g = g.clone(); g.biomes[0].biome.sat_style = None; g };
        let mut w = world(&g);
        let size = w.meta.size_m();
        let input = Input { satellite: Some(SatelliteInput { root: PathBuf::from("nowhere"), colours: vec![[100; 3]; w.layers.len()], width: 512, height: 512 }), ..whole(&w) };
        let mixed = run(&mut w.clone(), &assets(&g), &g, &input, &Job::default()).unwrap().satellite.unwrap();
        let plain = run(&mut w, &assets(&g), &one_style, &input, &Job::default()).unwrap().satellite.unwrap();
        assert_eq!(mixed.len(), plain.len());
        assert!(mixed.values().all(|t| t.chunks_exact(4).all(|p| p[3] == 255)), "a pixel without a style");
        let map = BiomeMap::build(&w, &g, &Default::default(), None, &[], &Job::default()).unwrap();
        let (mut same, mut other) = ([0, 0], [0, 0]);
        for (key, tile) in &mixed {
            for (t, p) in tile.chunks_exact(4).enumerate() {
                let (px, py) = (key.0 as usize * satmod::TILE + t % satmod::TILE, key.1 as usize * satmod::TILE + t / satmod::TILE);
                let (x, z) = ((px as f32 + 0.5) / 512.0 * size, (1.0 - (py as f32 + 0.5) / 512.0) * size);
                let b = map.at(x, z);
                // Away from the border, where the two looks mix; shade and tongues of surfaces
                // reach a little further.
                if [(-12.0, 0.0), (12.0, 0.0), (0.0, -12.0), (0.0, 12.0)].iter().any(|(dx, dz)| map.at(x + dx, z + dz) != b) { continue; }
                let Some(b) = b else { continue };
                let k = (p[..3] == plain[key][t * 4..t * 4 + 3]) as usize;
                same[b] += k;
                other[b] += 1 - k;
            }
        }
        assert!(other[1] * 100 < same[1] && same[1] > 1000, "the desert keeps the style of the generator: {same:?} {other:?}");
        assert!(other[0] > same[0] * 4, "the winter forest is painted as Sakhal: {same:?} {other:?}");
    }

    /// Ponds lie on flat land above the sea, off the steep step and away from a road, with a
    /// water model each, a basin dug under them and no plant in them.
    #[test]
    fn ponds_lie_on_flat_land_with_their_water_and_nothing_grows_in_them() {
        let mut g = BiomeGen { satellite: false, rocks: false, ..BiomeGen::only(entry("Swamp", 1.0).biome) };
        g.ponds.per_km2 = 8.0;
        let mut w = world(&g);
        let road = vec![[1100.0, 1500.0], [2048.0, 1500.0]];
        let input = Input { keep_out: KeepOut { roads: vec![road], ..Default::default() }, ..whole(&w) };
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        assert!(out.ponds.len() >= 5, "{} ponds", out.ponds.len());
        for p in &out.ponds {
            assert!(p.points.iter().all(|q| q[0] < 960.0 || q[0] > 1024.0), "on the step: {:?}", p.points[0]);
            // The distance to the road, which starts at x 1100.
            let road = |q: &[f32; 2]| (q[0] - q[0].max(1100.0)).hypot(q[1] - 1500.0);
            assert!(p.points.iter().all(|q| road(q) > g.ponds.gap_m - 2.0), "by the road");
            assert!(p.points.iter().map(|q| q[0]).fold(f32::MIN, f32::max) - p.points.iter().map(|q| q[0]).fold(f32::MAX, f32::min) <= g.ponds.max_m * 1.4);
        }
        let water = out.objects.iter().filter(|o| w.objects.models[o.model as usize].path.contains("generated_ponds")).count();
        assert_eq!(water, out.ponds.len());
        assert!(out.pond_modifier.is_some());
        let plants = &out.objects[..out.plants];
        assert!(plants.len() > 1000);
        for o in plants {
            assert!(!out.ponds.iter().any(|p| crate::shapes::point_in_polygon(&p.points, o.x, o.z)), "a plant in a pond at {} {}", o.x, o.z);
        }
        // Stones and reeds line the water, and the mask has a bed under it.
        let shore = &out.objects[out.plants + out.rocks..][..out.shore];
        assert!(shore.len() > 50, "{} along the shore", shore.len());
        let reach = g.ponds.shore.width_m + 1.0;
        let near = |o: &Obj| out.ponds.iter().any(|p| {
            let inside = crate::shapes::point_in_polygon(&p.points, o.x, o.z);
            let d = p.points.iter().zip(p.points.iter().cycle().skip(1)).map(|(a, b)| {
                let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
                let t = (((o.x - a[0]) * dx + (o.z - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
                (o.x - a[0] - dx * t).hypot(o.z - a[1] - dz * t)
            }).fold(f32::MAX, f32::min);
            if inside { d <= 1.3 } else { d <= reach }
        });
        assert!(shore.iter().all(near), "a stone or reed away from the water");
        let mask = out.mask.as_ref().unwrap();
        let bed = w.layer_index("cp_dirt").unwrap() as u8;
        let (mw, size) = (w.mask.width, w.meta.size_m());
        let beds = out.ponds.iter().filter(|p| {
            let c = p.points.iter().fold([0.0, 0.0], |c, q| [c[0] + q[0], c[1] + q[1]]).map(|v| v / p.points.len() as f32);
            mask[((1.0 - c[1] / size) * mw as f32) as usize * mw + (c[0] / size * mw as f32) as usize] == bed
        }).count();
        assert!(beds * 10 >= out.ponds.len() * 8, "{beds} of {} ponds have a bed", out.ponds.len());
        // A biome with no ponds gets none, and switched off there are none.
        let mut dry = g.clone();
        dry.biomes[0].biome.ponds = Some(0.0);
        assert!(run(&mut world(&dry), &assets(&dry), &dry, &whole(&w), &Job::default()).unwrap().ponds.is_empty());
        let off = BiomeGen { water: false, ..g };
        let out = run(&mut world(&off), &assets(&off), &off, &whole(&w), &Job::default()).unwrap();
        assert!(out.ponds.is_empty() && out.pond_modifier.is_none());
    }

    /// Streams run down the valley with a water model, a bed and banks, nothing grows in them,
    /// and a biome whose streams are 0 has none.
    #[test]
    fn streams_run_down_the_valley_and_nothing_grows_in_them() {
        let g = BiomeGen { satellite: false, rocks: false, water: false, streams: true, ..BiomeGen::only(entry("Central Europe (Chernarus)", 1.0).biome) };
        let valley = |g: &BiomeGen| {
            let mut w = world(g);
            for j in 0..256 {
                for i in 0..256 {
                    // It runs east into the sea, which is at 20 m.
                    w.base.set(i, j, 18.0 + (j as f32 - 128.0).abs() * 0.4 + (255 - i) as f32 * 0.15);
                }
            }
            w.meta.sea_level = 20.0;
            w.recompose(None);
            w
        };
        let mut w = valley(&g);
        let input = whole(&w);
        let out = run(&mut w, &assets(&g), &g, &input, &Job::default()).unwrap();
        assert!(!out.rivers.is_empty());
        let main = out.rivers.iter().max_by_key(|c| c.points.len()).unwrap();
        assert!(main.points.iter().all(|p| (p[1] - 1024.0).abs() < 60.0), "off the floor of the valley");
        assert!(main.level.windows(2).all(|l| l[1] <= l[0] + 1e-4));
        let water = out.objects.iter().filter(|o| w.objects.models[o.model as usize].path.contains("river_")).count();
        assert!(water > 0);
        assert!(out.river_modifier.is_some());
        let footprint = crate::rivers::Footprint::new(&out.rivers, w.meta.size_m(), 0.0);
        assert!(out.objects[..out.plants].iter().all(|o| !footprint.contains(o.x, o.z)), "a plant in a stream");
        let mask = out.mask.as_ref().unwrap();
        let bed = crate::pond_shore::layers_for(&w.layers, &g.river.shore, g.river.style)[0].unwrap();
        let mid = main.points[main.points.len() / 2];
        let (mw, size) = (w.mask.width, w.meta.size_m());
        assert_eq!(mask[((1.0 - mid[1] / size) * mw as f32) as usize * mw + (mid[0] / size * mw as f32) as usize], bed);
        let mut dry = g.clone();
        dry.biomes[0].biome.streams = Some(0.0);
        let out = run(&mut valley(&dry), &assets(&dry), &dry, &whole(&w), &Job::default()).unwrap();
        assert!(out.rivers.is_empty() && out.river_modifier.is_none());
    }

    /// A biome made by the user, with a surface chosen from the project and nothing else.
    #[test]
    fn a_biome_with_only_a_surface_paints_it() {
        let own = Biome { name: "Mine".into(), temperature: [0.0, 10.0], moisture: [0.0, 1.0], surfaces: vec![BiomeSurface { surface: SurfaceRef { layer: "soil".into(), ..Default::default() }, ..Default::default() }], ..Default::default() };
        let g = BiomeGen { satellite: false, water: false, ..BiomeGen::only(own) };
        let mut w = world(&g);
        let input = whole(&w);
        let out = run(&mut w, &AssetIndex::default(), &g, &input, &Job::default()).unwrap();
        let soil = w.layer_index("soil").unwrap() as u8;
        assert!(out.mask.unwrap().iter().all(|v| *v == soil) && out.objects.is_empty());
    }
}
