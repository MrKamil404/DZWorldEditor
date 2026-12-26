//! Which models of the game get icicles at their eaves, and how many.
//!
//! cargo run -p dz-core --example icicles_survey -- [<work drive>] [<part of a path>]
//!
//! Reads the buildings and props under `DZ` on the work drive (P:\ unless given) and writes a line
//! for each with a roof: icicles, triangles in the finest LOD, milliseconds, path.
use dz_core::model_info::ModelDb;
use dz_core::snow::{self, icicles, Group};
use rayon::prelude::*;
use std::path::{Path, PathBuf};

fn models(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            models(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("p3d")) {
            out.push(p);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let root = PathBuf::from(args.first().map_or("P:\\", |a| a.as_str()));
    let part = args.get(1).map(|a| a.to_ascii_lowercase()).unwrap_or_default();
    let mut files = Vec::new();
    for d in std::fs::read_dir(root.join("DZ")).into_iter().flatten().flatten().filter(|d| d.file_name().to_string_lossy().to_ascii_lowercase().starts_with("structures")) {
        models(&d.path(), &mut files);
    }
    let db = ModelDb::new(&root);
    let s = |path: &str| icicles::IcicleSettings { length: 0.5, amount: 0.5, max_slope: 50.0, seed: path.len() as u64 };
    let mut rows: Vec<(usize, u128, bool, String)> = files.par_iter().filter_map(|f| {
        let path = f.strip_prefix(&root).ok()?.to_string_lossy().to_ascii_lowercase();
        let info = db.get(&path);
        let group = snow::group_of(&path, &info)?;
        if !path.contains(&part) || !matches!(group, Group::Buildings | Group::Props) || !icicles::has_roof(&path) {
            return None;
        }
        let surfaces = snow::model_surfaces(&db, &path, &[])?;
        let t = std::time::Instant::now();
        let n = icicles::icicles(&surfaces, &[], &s(&path)).len();
        Some((n, t.elapsed().as_millis(), group == Group::Buildings, path))
    }).collect();
    rows.sort_by(|a, b| a.3.cmp(&b.3));
    for (n, ms, house, path) in rows.iter().filter(|r| r.0 > 0) {
        println!("{n:5} {ms:5} ms {} {path}", if *house { "house" } else { "prop " });
    }
    eprintln!("{} of {} models with icicles; slowest {} ms", rows.iter().filter(|r| r.0 > 0).count(), rows.len(), rows.iter().map(|r| r.1).max().unwrap_or(0));
    for r in rows.iter().filter(|r| r.0 == 0 && r.2) {
        println!("    0          house {}", r.3);
    }
}
