//! Checks the signs with the names of places (`dz_core::town_signs`).
//! `town_signs check [MAP.wrp...]`: takes the signs away from maps of the game, makes them anew
//! and says how close they come to where the game has them.
//! `town_signs list PROJECT`: where the signs of a project would go; writes nothing.
//! `town_signs pack PROJECT`: writes the signs of a project to the folder of its map on the work
//! drive and packs them into `@<map id>`; the project itself is not changed.
use dz_core::model_info::ModelDb;
use dz_core::town_signs::{self, SignSettings};
use dz_core::*;
use std::path::{Path, PathBuf};

fn check(file: &Path, db: &ModelDb) -> anyhow::Result<()> {
    let game = game_map::GameWorld { world: file.parent().and_then(Path::parent).and_then(|p| p.file_name()).unwrap_or_default().to_string_lossy().to_lowercase(), wrp: file.into() };
    let mut w = game_map::open(&game, Path::new("P:\\"), db, &Job::default())?;
    let sign = |o: &objects::Obj| {
        let m = w.objects.model_path(o).to_ascii_lowercase();
        m.contains("\\signs\\settlements\\").then(|| m.trim_end_matches(".p3d").ends_with("_end"))
    };
    let real: Vec<(u32, bool, objects::Obj)> = w.objects.iter().filter_map(|(id, o)| Some((id, sign(o)?, *o))).collect();
    w.objects.remove_many(&real.iter().map(|r| r.0).collect::<Vec<_>>());
    let catalog = gen::vanilla_road_catalog(Path::new("P:\\"));
    let started = std::time::Instant::now();
    let plan = town_signs::plan(&w, db, &catalog, &SignSettings::default(), None);
    println!("== {}: {} signs in {:.2} s, the game has {}; no road out of {:?}", game.world, plan.spots.len(), started.elapsed().as_secs_f32(), real.len(), plan.without_roads.iter().map(|k| &w.keypoints[*k].name).collect::<Vec<_>>());
    let named = |k: &keypoints::KeyPoint| keypoints::ascii_name(k);
    for leaving in [false, true] {
        let mine: Vec<_> = plan.spots.iter().filter(|s| s.leaving == leaving).collect();
        let theirs: Vec<_> = real.iter().filter(|r| r.1 == leaving).collect();
        let d = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
        let within = |r: f32| theirs.iter().filter(|t| mine.iter().any(|m| d([m.x, m.z], [t.2.x, t.2.z]) < r)).count();
        let extra: Vec<String> = mine.iter().filter(|m| !theirs.iter().any(|t| d([m.x, m.z], [t.2.x, t.2.z]) < 150.0)).map(|m| format!("{} {:.0} {:.0}", named(&w.keypoints[m.place]), m.x, m.z)).collect();
        let lost: Vec<String> = theirs.iter().filter(|t| !mine.iter().any(|m| d([m.x, m.z], [t.2.x, t.2.z]) < 150.0)).map(|t| format!("{} {:.0} {:.0}", w.objects.model_path(&t.2).rsplit('\\').next().unwrap_or(""), t.2.x, t.2.z)).collect();
        let turn = theirs.iter().filter_map(|t| mine.iter().map(|m| (d([m.x, m.z], [t.2.x, t.2.z]), (m.yaw - t.2.yaw + 180.0).rem_euclid(360.0) - 180.0)).min_by(|a, b| a.0.total_cmp(&b.0))).filter(|x| x.0 < 60.0).map(|x| x.1.abs()).collect::<Vec<_>>();
        println!("{}: {} made, {} in the game; of those {} have one within 30 m, {} within 80 m, {} within 150 m; turned like them (30 degrees) {} of {}", if leaving { "leaving" } else { "coming in" }, mine.len(), theirs.len(), within(30.0), within(80.0), within(150.0), turn.iter().filter(|t| **t < 30.0).count(), turn.len());
        if !leaving {
            println!("  not in the game ({}): {}\n  only in the game ({}): {}", extra.len(), extra.join(", "), lost.len(), lost.join(", "));
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let db = ModelDb::new("P:\\");
    match args.first().map(String::as_str) {
        Some("check") => {
            let mut maps: Vec<PathBuf> = args[1..].iter().map(PathBuf::from).collect();
            if maps.is_empty() {
                maps = vec![r"P:\DZ\worlds\chernarusplus\world\ChernarusPlus.wrp".into(), r"P:\DZ\worlds\enoch\world\enoch.wrp".into()];
            }
            for m in &maps {
                check(m, &db)?;
            }
        }
        Some("list") if args.len() == 2 => {
            let w = project::load(Path::new(&args[1]))?;
            let plan = town_signs::plan(&w, &db, &gen::vanilla_road_catalog(Path::new("P:\\")), &SignSettings::default(), None);
            for p in &plan.spots {
                println!("{} {} {:.0} {:.0} {:.0}", town_signs::text_of(&w.keypoints[p.place]), if p.leaving { "end" } else { "start" }, p.x, p.z, p.yaw);
            }
            println!("no road out of {:?}", plan.without_roads.iter().map(|k| &w.keypoints[*k].name).collect::<Vec<_>>());
        }
        Some("pack") if args.len() == 2 => {
            let (mut w, s, drive, job) = (project::load(Path::new(&args[1]))?, SignSettings::default(), Path::new("P:\\"), Job::default());
            let plan = town_signs::plan(&w, &db, &gen::vanilla_road_catalog(drive), &s, None);
            town_signs::write_models(&w, drive, &s, &plan)?;
            town_signs::place(&mut w, &s, &plan, None);
            town_signs::sync_folder(&w, drive)?;
            let r = build::build_game_map_mod(&build::detect(), &w.meta.map_id, &[], &job);
            for l in job.take_log() {
                println!("{l}");
            }
            println!("{:?}", r?);
        }
        _ => anyhow::bail!("town_signs check [MAP.wrp...] | list PROJECT | pack PROJECT"),
    }
    Ok(())
}
