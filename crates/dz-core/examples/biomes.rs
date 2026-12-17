//! Makes a test map with mountains and a coast, runs the biome generator on it without the
//! editor and saves both as a project: `biomes FOLDER [CELLS CELL_M MASK [BIOME|BIOME...]]`.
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
    gen::generate_terrain(&mut w.base, &gen::TerrainParams { kind: gen::TerrainKind::Coast, base: 60.0, amplitude: 420.0, feature: 3200.0, ..Default::default() }, &job);
    w.recompose(None);
    w.mask = terrain::MaskMap::new(mask, mask, 0);
    project::save(&w, &dir, project::SaveParts::ALL)?;
    let mut g = biomes::BiomeGen { satellite: false, ..Default::default() };
    if let Some(list) = args.get(5) {
        g.biomes = list.split('|').filter_map(|n| biomes::built_in_biomes().iter().find(|b| b.name == n)).map(|b| biomes::BiomeEntry { biome: b.clone(), ..Default::default() }).collect();
    }
    for (m, _) in g.missing_surfaces(&w.layers) {
        w.layers.push(world::SurfaceLayer { color: satgen::ground_colour(&m.name), name: m.name, texture: m.texture, material: m.material });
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
    Ok(())
}
