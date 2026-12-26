//! Shapes the land by biome without the editor, measures the land of each biome and of the
//! borders between them, and saves a shaded picture.
//!
//! cargo run --release -p dz-core --example biome_land -- <out.png> <biome=share|biome=share...> [preset] [vertices] [cell m] [seed] [region m] [blend m]
//!
//! A biome is named by the start of its name, such as `Alp=50|Swamp=50`.
use dz_core::biomes::{self, map::BiomeMap, BiomeEntry, BiomeGen};
use dz_core::landform::{self, Guides, Inputs, LandformGen, ReliefSource};
use dz_core::library::{GeneratorInstance, GeneratorKind};
use dz_core::terrain::Heightmap;
use dz_core::world::{World, WorldMeta};
use dz_core::Job;
use rayon::prelude::*;

fn spread(v: &mut [f32]) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(f32::total_cmp);
    [0.05, 0.25, 0.5, 0.75, 0.95, 1.0].map(|p| format!("{:.1}", v[((v.len() - 1) as f32 * p) as usize])).join(" / ")
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let number = |k: usize, d: f32| a.get(k).and_then(|s| s.parse().ok()).unwrap_or(d);
    let out = a.get(1).cloned().unwrap_or_else(|| "biome_land.png".into());
    let list = a.get(2).cloned().unwrap_or_else(|| "Alp=50|Swamp=50".into());
    let preset = a.get(3).filter(|s| !s.is_empty()).cloned().unwrap_or_else(|| landform::LAND_OF_BIOMES.into());
    let (vertices, cell, seed) = (number(4, 1024.0) as usize, number(5, 8.0), number(6, 1.0) as u64);
    let mut b = BiomeGen { region_m: number(7, 1800.0), seed: seed as u32, biomes: Vec::new(), ..Default::default() };
    for part in list.split('|') {
        let (name, share) = part.split_once('=').unwrap_or((part, "1"));
        let biome = biomes::built_in_biomes().iter().find(|b| b.name.starts_with(name)).ok_or_else(|| anyhow::anyhow!("no biome {name}"))?;
        b.biomes.push(BiomeEntry { share: share.parse()?, biome: biome.clone(), ..Default::default() });
    }
    let mut w = World::new(WorldMeta::new("L", vertices as u32, cell), 20.0);
    // Flat land with a coast in the south, or without a sea at all when FLAT is set.
    for j in 0..if std::env::var("FLAT").is_ok() { 0 } else { vertices / 16 } {
        for i in 0..w.base.cols {
            w.base.set(i, j, -10.0 + j as f32 / (vertices / 16) as f32 * 30.0);
        }
    }
    w.recompose(None);
    w.generators.push(GeneratorInstance { id: 5, name: "Biomes".into(), kind: GeneratorKind::Biomes(Box::new(b.clone())), target: dz_core::library::GenTarget::Map, objects: Vec::new(), modifier: None, removed: Vec::new(), mask_modifier: None, sat_modifier: None, holes: Vec::new(), courses: Vec::new(), river_modifier: None, ponds: Vec::new(), routes: Vec::new(), net_roads: Vec::new() });
    let mut g = landform::preset(&preset).ok_or_else(|| anyhow::anyhow!("no preset {preset}"))?;
    g = LandformGen { seed, by_biome: std::env::var("OFF").is_err(), relief_blend_m: number(8, g.relief_blend_m), ..g };
    let job = Job::default();
    let start = w.base.clone();
    let t = std::time::Instant::now();
    let made = ReliefSource::of(&w, &g).map(|s| s.work_out(w.lite_land(), &start, &job)).transpose()?;
    let laid = t.elapsed().as_secs_f32();
    let (relief, regions) = made.map_or((None, None), |(r, m)| (Some(r), Some(m)));
    let climate = g.climate_in(&w);
    let guides = Guides::default();
    let inp = Inputs { sea: 0.0, area: None, guides: &guides, climate: &climate, relief: relief.as_ref() };
    let h: Heightmap = landform::run(&start, &g, &inp, &job)?;
    println!("{preset}: {:.1} s, {laid:.1} s of it laying out the biomes", t.elapsed().as_secs_f32());
    let marks = Default::default();
    let first = BiomeMap::build(&w, &b, &marks, None, &[], &job)?;
    w.base = h.clone();
    w.recompose(None);
    b.regions = regions;
    let map = BiomeMap::build(&w, &b, &marks, None, &[], &job)?;

    // What each place is: its biome, height, slope, and how far the border is.
    let size = vertices as f32 * cell;
    let step = 16.0f32;
    let side = (size / step) as usize;
    let place = |k: usize| (((k % side) as f32 + 0.5) * step, ((k / side) as f32 + 0.5) * step);
    let ids: Vec<usize> = (0..side * side).into_par_iter().map(|k| { let (x, z) = place(k); map.at(x, z).unwrap_or(99) }).collect();
    let slope: Vec<f32> = (0..side * side).into_par_iter().map(|k| { let (x, z) = place(k); h.slope(x, z) }).collect();
    let high: Vec<f32> = (0..side * side).map(|k| { let (x, z) = place(k); h.sample(x, z) }).collect();
    let edge: Vec<bool> = (0..side * side).map(|k| (k % side + 1 < side && ids[k + 1] != ids[k]) || (k + side < ids.len() && ids[k + side] != ids[k])).collect();
    let far = dz_core::analysis::distance_field(&edge, side, side, step);
    let land = |k: &usize| high[*k] > 1.0;
    let (mut same, mut all) = (0, 0);
    for k in (0..side * side).filter(land) {
        let (x, z) = place(k);
        all += 1;
        same += (first.at(x, z) == Some(ids[k])) as usize;
    }
    println!("same biome as the land was made for: {:.1} %", same as f32 * 100.0 / all as f32);
    let floor = dz_core::analysis::hollow(&dz_core::analysis::downsample(&h, side), 120.0);
    for (i, e) in b.biomes.iter().enumerate() {
        let pick = |v: &[f32], from: f32, to: f32| -> Vec<f32> { (0..side * side).filter(land).filter(|k| ids[*k] == i && far[*k] >= from && far[*k] < to).map(|k| v[k]).collect() };
        println!("== {} {:.0} %", e.biome.name, map.shares[i] * 100.0);
        println!("   height, inside       {}", spread(&mut pick(&high, 500.0, 1e9)));
        println!("   slope, inside        {}", spread(&mut pick(&slope, 500.0, 1e9)));
        println!("   slope, 0-150 m       {}", spread(&mut pick(&slope, 0.0, 150.0)));
        println!("   slope, 150-500 m     {}", spread(&mut pick(&slope, 150.0, 500.0)));
    }
    let found = dz_core::rivers::find_where(&h, 0.0, &Default::default(), |_| true);
    let (mut near, mut wide) = ((0, 0), (0, 0));
    for l in &found.lines {
        for p in l.windows(2).flat_map(|p| (0..4).map(move |t| [p[0][0] + (p[1][0] - p[0][0]) * t as f32 / 4.0, p[0][1] + (p[1][1] - p[0][1]) * t as f32 / 4.0])) {
            let k = ((p[1] / step) as usize).min(side - 1) * side + ((p[0] / step) as usize).min(side - 1);
            let c = if far[k] < 500.0 { &mut near } else { &mut wide };
            c.1 += 1;
            c.0 += (floor.get(k).copied().unwrap_or(0.0) > -0.3) as usize;
        }
    }
    println!("{} streams; in the valley floor {:.0} % near a border, {:.0} % elsewhere", found.lines.len(), near.0 as f32 * 100.0 / near.1.max(1) as f32, wide.0 as f32 * 100.0 / wide.1.max(1) as f32);

    // Lit from the north-west and tinted by biome.
    let px = 1024usize;
    let mut img = image::RgbaImage::new(px as u32, px as u32);
    for (i, j, p) in img.enumerate_pixels_mut() {
        let (x, z) = ((i as f32 + 0.5) / px as f32 * size, (1.0 - (j as f32 + 0.5) / px as f32) * size);
        let n = h.normal(x, z);
        let light = ((-n[0] * 0.55 + n[2] * 0.55 + n[1] * 0.62).max(0.0) * 1.25).min(1.4);
        let c = if h.sample(x, z) < 0.0 { [60.0, 100.0, 150.0] } else { map.at(x, z).map_or([180.0; 3], |b2| b.biomes[b2].biome.color.map(|v| v as f32 * 0.5 + 95.0)) };
        *p = image::Rgba([(c[0] * light).min(255.0) as u8, (c[1] * light).min(255.0) as u8, (c[2] * light).min(255.0) as u8, 255]);
    }
    img.save(&out)?;
    Ok(())
}
