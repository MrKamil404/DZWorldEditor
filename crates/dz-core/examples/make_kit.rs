//! Makes a bridge, tunnel or track kit from FBX, OBJ, glTF or P3D (MLOD) files and puts it into a
//! library folder; with `--lay <out root>` it also lays it over a test valley (or through a test
//! hill, or as a railway over a low hill with a switch and a road crossing it) and writes the
//! models there as a build would (`<out root>\kittest\generated_roads`), to binarise or look at.
//! A kit with a tube is a tunnel kit, one with a track a track kit.
//!
//! cargo run --release -p dz-core --example make_kit -- <name> <library dir> span=<file> [end=<file>] [pier=<file>] [tower=<file>] [--lay <out root>]
//! cargo run --release -p dz-core --example make_kit -- <name> <library dir> tube=<file> [portal=<file>] [--lay <out root>]
//! cargo run --release -p dz-core --example make_kit -- <name> <library dir> track=<file> [buffer=<file>] [crossing=<file>] [deck=<file>] [--lay <out root>]
//!
//! `--scale <times>` makes the parts that many times bigger than in their files.

use dz_core::road_net::{self, kit, structure::Ground, RoadNet};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lay = args.iter().position(|a| a == "--lay").and_then(|k| args.get(k + 1)).cloned();
    let scale: f32 = args.iter().position(|a| a == "--scale").and_then(|k| args.get(k + 1)).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    let [name, library, parts @ ..] = &args[..] else {
        anyhow::bail!("usage: make_kit <name> <library dir> span=<file> [end=<file>] [pier=<file>] [tower=<file>] | tube=<file> [portal=<file>] | track=<file> [buffer=<file>] [crossing=<file>] [deck=<file>] [--lay <out root>]");
    };
    let sources: Vec<(&str, &Path)> = parts.iter().filter_map(|p| p.split_once('=')).map(|(r, f)| (r, Path::new(f))).collect();
    let tunnel = sources.iter().any(|s| s.0 == "tube");
    let track = sources.iter().any(|s| s.0 == "track");
    let kind = if tunnel { "tunnel" } else if track { "track" } else { "bridge" };
    let settings = if track { kit::Settings { scale, surface: "gravel_large_ext".into(), penetration: "granite".into(), ..Default::default() } } else { kit::Settings { scale, ..Default::default() } };
    let made = kit::Kit::make(name, kind, &sources, &settings, Some(Path::new("P:\\")).filter(|p| p.is_dir()))?;
    if track {
        println!("{}: rails {} m apart, their tops {} m over the ground", made.manifest.name, made.manifest.gauge, made.manifest.rails);
    }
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
    if track {
        return lay_track(&file, library, &root);
    }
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

/// Lays the track kit `file` as a railway over a low hill, with a track leaving it at a switch,
/// a road crossing both and buffer stops at the free ends, and writes its models under `root`.
fn lay_track(file: &str, library: &str, root: &str) -> anyhow::Result<()> {
    let mut h = dz_core::terrain::Heightmap::new(128, 64, 4.0, 50.0);
    for j in 0..64 {
        for i in 0..128 {
            let x = i as f32 * 4.0;
            h.set(i, j, 50.0 + (1.0 - ((x - 250.0) / 80.0).powi(2)).max(0.0) * 4.0);
        }
    }
    let mut net = RoadNet::default();
    let [a, s, b, c] = [[150.0, 100.0], [200.0, 100.0], [350.0, 100.0], [350.0, 130.0]].map(|p| net.add_node(p));
    for (from, to) in [(a, s), (s, b), (s, c)] {
        net.connect(from, to, "Rail_Track");
    }
    let [r0, r1] = [[280.0, 60.0], [280.0, 160.0]].map(|p| net.add_node(p));
    net.connect(r0, r1, "asf2");
    let mut files = dz_core::pictures::Pictures::new();
    let kind = kit::take_from_library(&mut files, Path::new(library), file)?;
    for e in net.edges.iter_mut().filter(|e| road_net::rail::is_rail(&e.family)) {
        e.rail = Some(road_net::rail::Rail { kit: kind.clone(), buffer_stop: true, ..road_net::rail::Rail::for_family("Rail_Track") });
    }
    let styles = road_net::styles(None, &net);
    let ground = Ground::around(&net, &road_net::layout(&net, &styles), &h);
    let placed = road_net::packing::write_models(&net, &styles, Path::new(root), "kittest", &files, &ground)?;
    println!("Wrote {} models under {root}\\kittest", placed.len());
    Ok(())
}
