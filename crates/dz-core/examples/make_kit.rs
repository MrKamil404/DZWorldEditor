//! Makes a bridge or tunnel kit from FBX, OBJ, glTF or P3D (MLOD) files and puts it into a library folder;
//! with `--lay <out root>` it also lays it over a test valley (or through a test hill) and
//! writes the models there as a build would (`<out root>\kittest\generated_roads`), to binarise
//! or look at. A kit with a tube is a tunnel kit.
//!
//! cargo run --release -p dz-core --example make_kit -- <name> <library dir> span=<file> [end=<file>] [pier=<file>] [tower=<file>] [--lay <out root>]
//! cargo run --release -p dz-core --example make_kit -- <name> <library dir> tube=<file> [portal=<file>] [--lay <out root>]
//!
//! `--scale <times>` makes the parts that many times bigger than in their files.

use dz_core::road_net::{self, kit, structure::Ground, RoadNet};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lay = args.iter().position(|a| a == "--lay").and_then(|k| args.get(k + 1)).cloned();
    let scale: f32 = args.iter().position(|a| a == "--scale").and_then(|k| args.get(k + 1)).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let settings = kit::Settings { scale, ..Default::default() };
    let [name, library, parts @ ..] = &args[..] else {
        anyhow::bail!("usage: make_kit <name> <library dir> span=<file> [end=<file>] [pier=<file>] [tower=<file>] | tube=<file> [portal=<file>] [--lay <out root>]");
    };
    let sources: Vec<(&str, &Path)> = parts.iter().filter_map(|p| p.split_once('=')).map(|(r, f)| (r, Path::new(f))).collect();
    let tunnel = sources.iter().any(|s| s.0 == "tube");
    let made = kit::Kit::make(name, if tunnel { "tunnel" } else { "bridge" }, &sources, &settings, Some(Path::new("P:\\")).filter(|p| p.is_dir()))?;
    println!("{}: road {} m high, {} m wide", made.manifest.name, made.manifest.level, made.manifest.half * 2.0);
    for (role, m) in &made.parts {
        let (lo, hi) = m.bounds().unwrap_or_default();
        println!("  {role}: {} LODs, box {lo:?} .. {hi:?}", m.lods.len());
    }
    for w in &made.manifest.warnings {
        println!("note: {w}");
    }
    let file = kit::save_to_library(&made, Path::new(library))?;
    println!("Saved {file} in {library}");

    let Some(root) = lay else { return Ok(()) };
    // A road over a valley 15 m deep and 80 m across, or through a hill as high.
    let mut h = dz_core::terrain::Heightmap::new(128, 64, 4.0, 50.0);
    let way = if tunnel { 1.0 } else { -1.0 };
    for j in 0..64 {
        for i in 0..128 {
            let x = i as f32 * 4.0;
            h.set(i, j, 50.0 + way * (1.0 - ((x - 250.0) / 40.0).powi(2)).max(0.0) * 15.0);
        }
    }
    let mut net = RoadNet::default();
    let a = net.add_node([150.0, 100.0]);
    let b = net.add_node([250.0, 130.0]);
    let c = net.add_node([350.0, 100.0]);
    net.connect(a, b, "asf2");
    net.connect(b, c, "asf2");
    let mut files = dz_core::pictures::Pictures::new();
    let kind = kit::take_from_library(&mut files, Path::new(library), &file)?;
    for e in &mut net.edges {
        if tunnel {
            let mut t = road_net::tunnel::Tunnel::new("vault");
            t.take_kit(kit::name_in(&kind).unwrap_or_default(), &made.manifest);
            e.tunnel = Some(t);
        } else {
            e.bridge = Some(road_net::bridge::Bridge { kind: kind.clone(), ..road_net::bridge::Bridge::new("beams") });
        }
    }
    let styles = road_net::styles(None, &net);
    let ground = Ground::around(&net, &road_net::layout(&net, &styles), &h);
    let placed = road_net::packing::write_models(&net, &styles, Path::new(&root), "kittest", &files, &ground)?;
    println!("Wrote {} models under {root}\\kittest", placed.len());
    Ok(())
}
