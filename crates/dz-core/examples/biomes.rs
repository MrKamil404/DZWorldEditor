//! Makes a test map with mountains and a coast, runs the biome generator on it without the
//! editor and saves both as a project: `biomes FOLDER [CELLS CELL_M MASK [BIOME|BIOME... [plateau]]]`.
//! With `plateau` the land is a low plateau cut by valleys, as a steppe is, instead of mountains.
//! It ends with how much of the land each surface and the trees and bushes take.
use dz_core::*;
use std::time::Instant;
fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(args.get(1).expect("a folder for the project"));
    let num = |i: usize, d: f32| args.get(i).and_then(|v| v.parse().ok()).unwrap_or(d);
    let (cells, cell, mask) = (num(2, 1024.0) as u32, num(3, 10.0), num(4, 4096.0) as usize);
    let root = build::detect().work_drive;
    let job = Job::default();
    let mut w = world::World::new(world::WorldMeta::new("DZWEBiomes", cells, cell), 60.0);
    let terrain = match args.get(6).map(String::as_str) {
        Some("plateau") => gen::TerrainParams { kind: gen::TerrainKind::Highlands, base: 60.0, amplitude: 90.0, feature: 2200.0, ..Default::default() },
        _ => gen::TerrainParams { kind: gen::TerrainKind::Coast, base: 60.0, amplitude: 420.0, feature: 3200.0, ..Default::default() },
    };
    gen::generate_terrain(&mut w.base, &terrain, &job);
    w.recompose(None);
    w.mask = terrain::MaskMap::new(mask, mask, 0);
    project::save(&w, &dir, project::SaveParts::ALL)?;
    let mut g = biomes::BiomeGen { satellite: false, ..Default::default() };
    if let Some(list) = args.get(5) {
        g.biomes = list.split('|').filter_map(|n| biomes::built_in_biomes().iter().find(|b| b.name == n)).map(|b| biomes::BiomeEntry { biome: b.clone(), ..Default::default() }).collect();
    }
    for (m, _) in g.missing_surfaces(&w.layers) {
        w.add_surface_layer(m.name, m.texture, m.material);
    }
    let t = Instant::now();
    let assets = assets::scan(&root, &["DZ".to_string()], &Default::default());
    println!("{} models in {:?}", assets.assets.len(), t.elapsed());
    let g = g.resolved(&library::built_in_objects());
    let size = w.meta.size_m();
    let input = biomes::run::Input { bounds: [0.0, 0.0, size, size], marks: analysis::Landmarks::of(&w), ..Default::default() };
    let t = Instant::now();
    let p = biomes::run::preview(&w, &g, &input, 1024, &job)?;
    println!("preview {:?}: shares {:?}, about {} plants", t.elapsed(), p.shares, p.plants);
    let t = Instant::now();
    let out = biomes::run::run(&mut w, &assets, &g, &input, &job)?;
    println!("run {:?}: {} plants, {} rocks, thinned {:?}, missing {:?}", t.elapsed(), out.plants, out.rocks, out.thinned, out.missing_models);
    job.take_log().iter().for_each(|l| println!("{l}"));
    w.objects.insert_many(out.objects, 0);
    if let Some(m) = out.mask {
        w.mask.data = m;
    }
    shares(&w);
    project::save(&w, &dir, project::SaveParts::ALL)?;
    Ok(())
}

/// Prints the part of the land above the sea each surface takes, and that of the 10 m squares with a tree
/// or a bush in them.
fn shares(w: &world::World) {
    const STEP: f32 = 10.0;
    let size = w.meta.size_m();
    let side = (size / STEP) as usize;
    let land = |i: usize, j: usize| w.height.sample((i as f32 + 0.5) * STEP, (j as f32 + 0.5) * STEP) > w.meta.sea_level;
    let mut of_layer = vec![0usize; w.layers.len()];
    let mut total = 0;
    for j in 0..side {
        for i in (0..side).filter(|i| land(*i, j)) {
            let (px, py) = ((i as f32 + 0.5) / side as f32 * w.mask.width as f32, (1.0 - (j as f32 + 0.5) / side as f32) * w.mask.height as f32);
            of_layer[w.mask.at(px as usize, py as usize) as usize] += 1;
            total += 1;
        }
    }
    let percent = |n: usize| n as f32 * 100.0 / total.max(1) as f32;
    for (l, n) in w.layers.iter().zip(&of_layer).filter(|(_, n)| **n > 0) {
        println!("surface {}: {:.1} %", l.name, percent(*n));
    }
    let km2 = total as f32 * STEP * STEP / 1e6;
    for (what, prefix) in [("trees", "t_"), ("bushes", "b_")] {
        let mut taken = vec![false; side * side];
        let mut count = 0;
        for o in w.objects.iter().map(|(_, o)| o).filter(|o| w.objects.model_path(o).rsplit(['\\', '/']).next().is_some_and(|n| n.to_ascii_lowercase().starts_with(prefix))) {
            count += 1;
            let (i, j) = ((o.x / STEP) as usize, (o.z / STEP) as usize);
            if i < side && j < side {
                taken[j * side + i] = true;
            }
        }
        println!("{what}: {:.0} per km2, on {:.1} % of the land", count as f32 / km2, percent(taken.iter().filter(|t| **t).count()));
    }
}
