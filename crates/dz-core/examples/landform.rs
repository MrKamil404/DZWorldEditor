//! Runs the Realistic terrain generator on a flat map without the editor and saves a shaded
//! picture of the result, with the streams the Biomes generator would find drawn in red.
//!
//! cargo run --release -p dz-core --example landform -- <out.png> [preset] [vertices] [cell m] [seed] [grid side] [steps to leave out, by name, comma separated]
use dz_core::landform::{self, Guides, Inputs, LandformGen};
use dz_core::terrain::Heightmap;
use dz_core::Job;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let out = a.get(1).cloned().unwrap_or_else(|| "landform.png".into());
    let preset = a.get(2).cloned().unwrap_or_else(|| landform::PRESETS[0].into());
    let vertices: usize = a.get(3).and_then(|s| s.parse().ok()).unwrap_or(2048);
    let cell: f32 = a.get(4).and_then(|s| s.parse().ok()).unwrap_or(7.5);
    let seed: u64 = a.get(5).and_then(|s| s.parse().ok()).unwrap_or(1);
    let side: u32 = a.get(6).and_then(|s| s.parse().ok()).unwrap_or(1024);
    let mut g = landform::preset(&preset).ok_or_else(|| anyhow::anyhow!("no preset {preset}: {:?}", landform::PRESETS))?;
    g = LandformGen { seed, sim_side: side, ..g };
    // LF_RIVERS="uplift=0,time=300,strength=0.8" changes the river erosion step.
    if let Ok(set) = std::env::var("LF_RIVERS") {
        for s in &mut g.steps {
            if let landform::StepKind::Rivers(r) = &mut s.kind {
                for kv in set.split(',') {
                    let Some((k, v)) = kv.split_once('=') else { continue };
                    let v: f32 = v.parse()?;
                    match k {
                        "uplift" => r.uplift = v,
                        "time" => r.time = v as u32,
                        "strength" => r.strength = v,
                        "slopes" => r.slopes = v,
                        "rock" => r.rock = v,
                        _ => anyhow::bail!("unknown {k}"),
                    }
                }
            }
        }
    }
    if let Some(skip) = a.get(7) {
        g.steps.retain(|s| !skip.split(',').any(|n| n.eq_ignore_ascii_case(s.kind.name())));
    }
    // Flat land 20 m above the sea, falling into it along the south edge.
    let mut h = Heightmap::new(vertices, vertices, cell, 20.0);
    for j in 0..vertices / 16 {
        for i in 0..vertices {
            h.set(i, j, -10.0 + j as f32 / (vertices / 16) as f32 * 30.0);
        }
    }
    let guides = Guides::default();
    let climate = dz_core::climate::Climate { rain_shadow: 0.6, ..Default::default() };
    let inp = Inputs { sea: 0.0, area: None, guides: &guides, climate: &climate, relief: None };
    let job = Job::default();
    let t = std::time::Instant::now();
    let sim = landform::simulate(&h, &g, &inp, side as usize, &job)?;
    println!("valleys on {} cells a side: {:.1} s", sim.after.cols, t.elapsed().as_secs_f32());
    let t = std::time::Instant::now();
    let result = landform::finish(&h, &sim, &g, &inp, &job)?;
    println!("laid over {vertices} vertices with the detail: {:.1} s", t.elapsed().as_secs_f32());
    let (lo, hi) = result.min_max();
    println!("heights {lo:.0} to {hi:.0} m");
    let t = std::time::Instant::now();
    let found = dz_core::rivers::find_where(&result, 0.0, &Default::default(), |_| true);
    println!("{} streams found in {:.1} s", found.lines.len(), t.elapsed().as_secs_f32());
    let size = 1024usize;
    let mut px = landform::picture(&result, 0.0, size);
    let world = vertices as f32 * cell;
    for l in &found.lines {
        for w in l.windows(2) {
            let steps = ((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]) / world * size as f32 * 2.0).ceil().max(1.0) as usize;
            for s in 0..=steps {
                let t = s as f32 / steps as f32;
                let (x, z) = (w[0][0] + (w[1][0] - w[0][0]) * t, w[0][1] + (w[1][1] - w[0][1]) * t);
                let (i, j) = ((x / world * size as f32) as usize, size - 1 - ((z / world * size as f32) as usize).min(size - 1));
                if i < size {
                    px[(j * size + i) * 4..(j * size + i) * 4 + 3].copy_from_slice(&[220, 30, 30]);
                }
            }
        }
    }
    image::RgbaImage::from_raw(size as u32, size as u32, px).unwrap().save(&out)?;
    println!("saved {out}");
    Ok(())
}
