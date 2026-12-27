//! Lays out the places of a map without the editor and draws them from above on shaded land.
//!
//! cargo run --release -p dz-core --example network_plan -- OUT.png [option...]
//! Options: `land=FILE` keeps the land made by the Realistic terrain generator in a file and reads
//! it from there the next time, `preset=NAME`, `side=N` vertices and `cell=M` metres for that land,
//! `seed=N` for the network, `livonia`, `sakhal` or `mixed` for the region, `counts=C,T,V,H` for
//! the number of cities, small towns, villages and hamlets, `px=N` for the size of the picture.
use dz_core::landform::{self, Guides, Inputs, LandformGen};
use dz_core::library::{GenTarget, GeneratorInstance, GeneratorKind};
use dz_core::places::{self, PlacesGen, Survey};
use dz_core::terrain::Heightmap;
use dz_core::town::{TownRegion, TownSize};
use dz_core::world::{World, WorldMeta};
use dz_core::Job;
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "network.png".into());
    let has = |w: &str| args.iter().any(|a| a == w);
    let text = |key: &str| args.iter().find_map(|a| a.strip_prefix(key).map(str::to_string));
    let number = |key: &str, usual: f32| text(key).and_then(|v| v.parse().ok()).unwrap_or(usual);
    let (side, cell, px) = (number("side=", 2048.0) as usize, number("cell=", 7.5), number("px=", 1400.0) as usize);
    let region = if has("livonia") { TownRegion::Livonia } else if has("sakhal") { TownRegion::Sakhal } else if has("mixed") { TownRegion::ChernarusSakhal } else { TownRegion::Chernarus };
    let job = Job::default();

    let mut w = World::new(WorldMeta::new("Network", side as u32, cell), 20.0);
    w.base = land(text("land="), text("preset="), side, cell, &job)?;
    w.recompose(None);

    let mut g = PlacesGen { seed: number("seed=", 1.0) as u64, ..PlacesGen::for_world(&w, region) };
    if let Some(c) = text("counts=") {
        let c: Vec<u32> = c.split(',').filter_map(|v| v.parse().ok()).collect();
        if let [a, b, c, d] = c[..] {
            (g.cities, g.towns, g.villages, g.hamlets) = (a, b, c, d);
        }
    }
    let t = Instant::now();
    let chosen = places::choose(&Survey::of(&w, None), &g, &job)?;
    println!("{} places in {:.2} s, {} found no room", chosen.places.len(), t.elapsed().as_secs_f32(), chosen.missing);
    for p in &chosen.places {
        let near = chosen.places.iter().filter(|q| q.id != p.id).map(|q| (q.pos[0] - p.pos[0]).hypot(q.pos[1] - p.pos[1])).fold(f32::MAX, f32::min);
        println!("  {:<10} {:<24} {:>6.0} {:>6.0}  {:>4.0} m up, next one {:.0} m away", p.size.name(), p.name, p.pos[0], p.pos[1], w.height.sample(p.pos[0], p.pos[1]), near);
    }
    w.generators.push(GeneratorInstance::new(1, "Settlement network".into(), GeneratorKind::Places(Box::new(g)), GenTarget::Map));
    let put = places::put(&mut w, 1, Some(chosen));
    println!("{} generators, {} key points", put.towns.len(), w.keypoints.len());
    draw(&w, px, &out)
}

/// The land: read from a file, or made by the Realistic terrain generator and kept there.
fn land(file: Option<String>, preset: Option<String>, side: usize, cell: f32, job: &Job) -> anyhow::Result<Heightmap> {
    let mut h = Heightmap::new(side, side, cell, 20.0);
    if let Some(b) = file.as_ref().and_then(|f| std::fs::read(f).ok()).filter(|b| b.len() == side * side * 4) {
        h.data = b.chunks_exact(4).map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
        return Ok(h);
    }
    // Flat land falling into the sea along the south edge.
    for j in 0..side / 16 {
        for i in 0..side {
            h.set(i, j, -10.0 + j as f32 / (side / 16) as f32 * 30.0);
        }
    }
    let name = preset.unwrap_or_else(|| landform::PRESETS[0].into());
    let g = landform::preset(&name).ok_or_else(|| anyhow::anyhow!("no preset {name}: {:?}", landform::PRESETS))?;
    let t = Instant::now();
    let h = landform::run(&h, &LandformGen { sim_side: 1024, ..g }, &Inputs { sea: 0.0, area: None, guides: &Guides::default(), climate: &Default::default(), relief: None }, job)?;
    println!("land made in {:.1} s", t.elapsed().as_secs_f32());
    if let Some(f) = file {
        std::fs::write(f, h.data.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>())?;
    }
    Ok(h)
}

fn draw(w: &World, px: usize, out: &str) -> anyhow::Result<()> {
    let size = w.meta.size_m();
    let mut img = image::RgbaImage::from_raw(px as u32, px as u32, landform::picture(&w.height, w.meta.sea_level, px)).ok_or_else(|| anyhow::anyhow!("no picture"))?;
    let mut line = |a: [f32; 2], b: [f32; 2], wide: f32, c: [u8; 3]| {
        let to = |p: [f32; 2]| [p[0] / size * px as f32, (1.0 - p[1] / size) * px as f32];
        let (a, b) = (to(a), to(b));
        let r = wide * 0.5 + 1.0;
        for y in (a[1].min(b[1]) - r).max(0.0) as usize..((a[1].max(b[1]) + r).max(0.0) as usize + 1).min(px) {
            for x in (a[0].min(b[0]) - r).max(0.0) as usize..((a[0].max(b[0]) + r).max(0.0) as usize + 1).min(px) {
                let d = dz_core::footprint::to_segment([x as f32 + 0.5, y as f32 + 0.5], a, b).0;
                let cover = (wide * 0.5 + 0.5 - d).clamp(0.0, 1.0);
                let p = img.get_pixel_mut(x as u32, y as u32);
                for k in 0..3 { p.0[k] = (p.0[k] as f32 * (1.0 - cover) + c[k] as f32 * cover) as u8; }
            }
        }
    };
    for g in &w.generators {
        let (GeneratorKind::Town(t), GenTarget::Point(p)) = (&g.kind, &g.target) else { continue };
        let color = match t.size { TownSize::City => [235, 40, 30], TownSize::SmallTown => [240, 130, 30], TownSize::Village => [250, 215, 60], TownSize::Hamlet => [170, 230, 90] };
        let ring: Vec<[f32; 2]> = (0..=48).map(|k| { let (s, c) = (k as f32 / 48.0 * std::f32::consts::TAU).sin_cos(); [p[0] + s * t.radius, p[1] + c * t.radius] }).collect();
        ring.windows(2).for_each(|s| line(s[0], s[1], 2.4, color));
    }
    img.save(out)?;
    Ok(())
}
