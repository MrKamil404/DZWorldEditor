//! Measures the dams of the game, to build the Dam generator on: the three models
//! (`dz\structures\industrial\Dams`), and where the maps place them: how they are turned, the
//! ground in front of and behind them, and the water nearby.
//! Reads the worlds on the work drive and writes nothing:
//! `dams_survey [WORLD...]` (default `chernarusplus enoch sakhal`).
use dz_core::objects::{Obj, ObjectStore, FLAG_ABSOLUTE};
use dz_core::*;
use std::collections::BTreeMap;
use std::path::Path;

const MODELS: [&str; 3] = [
    r"dz\structures\industrial\dams\dam_concrete_20.p3d",
    r"dz\structures\industrial\dams\dam_concrete_20_floodgate.p3d",
    r"dz\structures\industrial\dams\dam_stone_40.p3d",
];

fn models(root: &Path) -> anyhow::Result<()> {
    println!("\n=== dam models");
    for m in MODELS {
        let b = std::fs::read(root.join(m))?;
        let lods = forest_core::odol::read(&b, |_, _| true)?;
        println!("\n{m}: {} LODs", lods.len());
        for l in &lods {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in &l.vertices {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            if l.vertices.is_empty() {
                (lo, hi) = ([0.0; 3], [0.0; 3]);
            }
            let sel: Vec<&str> = l.selections.iter().map(|s| s.0.as_str()).take(8).collect();
            println!("  LOD {:e}: {} vertices, {} faces, x {:.2}..{:.2} y {:.2}..{:.2} z {:.2}..{:.2}, textures {:?}, selections {:?}",
                l.resolution, l.vertices.len(), l.faces.len(), lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], l.textures.iter().take(4).collect::<Vec<_>>(), sel);
        }
    }
    Ok(())
}

fn survey(name: &str, root: &Path) -> anyhow::Result<()> {
    let Some(game) = game_map::find(root).into_iter().find(|g| g.world.eq_ignore_ascii_case(name)) else {
        println!("\n=== no world {name}");
        return Ok(());
    };
    let db = model_info::ModelDb::new(root.to_path_buf());
    let w = game_map::open(&game, root, &db, &Job::default())?;
    println!("\n=== {} ({} m, sea {} m, {} objects)", game.title(), w.meta.size_m(), w.meta.sea_level, w.objects.len());
    let path = |o: &Obj| w.objects.models[o.model as usize].path.to_ascii_lowercase();
    let all: Vec<&Obj> = w.objects.iter().map(|(_, o)| o).collect();
    let water: Vec<&Obj> = all.iter().copied().filter(|o| objects::is_water_model(&path(o))).collect();
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for o in all.iter().filter(|o| path(o).contains("\\dams\\dam_")) {
        let p = path(o);
        *counts.entry(p.clone()).or_default() += 1;
        let y = ObjectStore::origin_y(o, &w.height);
        // The model's own axes: z ahead, x to the right.
        let (s, c) = o.yaw.to_radians().sin_cos();
        let at = |ahead: f32, right: f32| [o.x + s * ahead + c * right, o.z + c * ahead - s * right];
        let ground = |q: [f32; 2]| w.height.sample(q[0], q[1]);
        let line = |ahead: f32| [-15.0f32, -5.0, 0.0, 5.0, 15.0].map(|r| ground(at(ahead, r)));
        let near = water.iter().map(|wo| ((wo.x - o.x).hypot(wo.z - o.z), *wo)).filter(|(d, _)| *d < 120.0).min_by(|a, b| a.0.total_cmp(&b.0));
        let near = near.map(|(d, wo)| format!("{} at {:.0} m, origin {:.2} (abs {})", path(wo).rsplit('\\').next().unwrap_or(""), d, ObjectStore::origin_y(wo, &w.height), wo.flags & FLAG_ABSOLUTE != 0));
        println!("{} at {:.0},{:.0} yaw {:.0} pitch {:.1} roll {:.1} origin y {:.2} (ground {:.2}, abs {})",
            p.rsplit('\\').next().unwrap_or(""), o.x, o.z, o.yaw, o.pitch, o.roll, y, ground([o.x, o.z]), o.flags & FLAG_ABSOLUTE != 0);
        for ahead in [-20.0f32, -8.0, 8.0, 20.0] {
            println!("    ground {ahead:+.0} m ahead, across -15..15: {:?}", line(ahead).map(|v| (v * 10.0).round() / 10.0));
        }
        println!("    water: {}", near.unwrap_or_else(|| "none within 120 m".into()));
    }
    println!("counts: {counts:?}");
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let root = build::detect().work_drive;
    let mut worlds: Vec<String> = std::env::args().skip(1).collect();
    if worlds.is_empty() {
        worlds = vec!["chernarusplus".into(), "enoch".into(), "sakhal".into()];
    }
    if let Err(e) = models(&root) {
        println!("models: {e:#}");
    }
    for name in &worlds {
        survey(name, &root)?;
    }
    Ok(())
}
