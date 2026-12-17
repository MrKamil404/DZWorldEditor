//! What surface lies under each tree and bush of the vanilla maps: imports the WRP of each map
//! with its mask from the tiles and counts the texture of the mask under every plant.
//! `plant_ground_survey [MAP.wrp...]`; without maps it reads Chernarus and Livonia on `P:\`.
//! Prints, for each family of plants (the model without its size and shape), the share of
//! each surface under it, most first.
use dz_core::*;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let mut maps: Vec<PathBuf> = std::env::args().skip(1).map(PathBuf::from).collect();
    if maps.is_empty() {
        maps = vec![r"P:\DZ\worlds\chernarusplus\world\ChernarusPlus.wrp".into(), r"P:\DZ\worlds\enoch\world\enoch.wrp".into()];
    }
    let db = model_info::ModelDb::new("P:\\");
    let job = Job::default();
    for map in maps {
        let w = import::import_wrp(&map, None, &db, &job)?;
        let size = w.meta.size_m();
        // (family, texture) -> count
        let mut counts: BTreeMap<String, HashMap<String, usize>> = BTreeMap::new();
        for (_, o) in w.objects.iter() {
            let path = w.objects.model_path(o).to_ascii_lowercase();
            if !path.contains("\\plants") {
                continue;
            }
            let file = path.rsplit('\\').next().unwrap_or(&path).trim_end_matches(".p3d").to_string();
            let layer = w.mask.sample(o.x, o.z, size) as usize;
            let Some(l) = w.layers.get(layer) else { continue };
            let tex = surfaces::layer_stem(&l.texture);
            *counts.entry(file).or_default().entry(tex).or_default() += 1;
        }
        println!("== {} ({} layers)", map.display(), w.layers.len());
        for (family, by) in counts {
            let total: usize = by.values().sum();
            let mut v: Vec<(String, usize)> = by.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            let shares: Vec<String> = v.iter().take(4).map(|(t, n)| format!("{t} {:.0}%", *n as f32 * 100.0 / total as f32)).collect();
            println!("{family:<34} {total:>7}  {}", shares.join(", "));
        }
    }
    Ok(())
}
