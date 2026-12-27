//! Lays out the places and roads of a map without the editor and draws them from above on
//! shaded land.
//!
//! cargo run --release -p dz-core --example network_plan -- OUT.png [option...]
//! Options: `land=FILE` keeps the land made by the Realistic terrain generator in a file and reads
//! it from there the next time, `preset=NAME`, `side=N` vertices and `cell=M` metres for that land,
//! `seed=N` for the network, `livonia`, `sakhal` or `mixed` for the region, `counts=C,T,V,H` for
//! the number of cities, small towns, villages and hamlets, `px=N` for the size of the picture,
//! `plan` to stop at the layout of the roads, `game` for roads of the game's parts, `vanilla` for its bridges as well, `stream` for
//! a made up river across the map, `project=DIR` to save the result as a project, `at=X,Z,R` to draw only the square round a point.
use dz_core::landform::{self, Guides, Inputs, LandformGen};
use dz_core::library::{GenTarget, GeneratorInstance, GeneratorKind};
use dz_core::model_info::ModelDb;
use dz_core::places::{self, PlacesGen, Survey};
use dz_core::road_plan::{self, Plan, RoadClass, RoadsGen};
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

    if has("stream") {
        let size = w.meta.size_m();
        let points: Vec<[f32; 2]> = (0..=200).map(|k| { let t = k as f32 / 200.0; [size * (0.3 + 0.1 * (t * 9.0).sin()), size * t] }).collect();
        let level = points.iter().map(|p| w.height.sample(p[0], p[1])).collect();
        let mut river = GeneratorInstance::new(3, "River".into(), GeneratorKind::Biomes(Box::default()), GenTarget::Map);
        river.courses = vec![dz_core::rivers::Course { half: vec![6.0; points.len()], level, points, ..Default::default() }];
        w.generators.push(river);
    }
    let mut r = RoadsGen::default();
    if has("game") || has("vanilla") {
        RoadClass::ALL.iter().for_each(|c| r.kind_mut(*c).game_parts = true);
    }
    r.motorway.on = has("motorway");
    if has("vanilla") {
        r.game_bridges = true;
        r.main.tunnel = 0.0;
    }
    let db = ModelDb::new("P:/");
    let survey = road_plan::Survey::of(&w, &db, None);
    let t = Instant::now();
    let plan = road_plan::plan(&survey, &r, &job)?;
    let km = |c: RoadClass| plan.roads.iter().filter(|r| r.class == c).map(|r| r.length()).sum::<f32>() / 1000.0;
    println!("motorway {:.1} km, {} ways over it, {} of them interchanges", km(RoadClass::Motorway), plan.crossings.len(), plan.crossings.iter().filter(|c| c.interchange).count());
    println!("{} roads laid out in {:.2} s: main {:.1} km, local {:.1} km, tracks {:.1} km; {} places cut off", plan.roads.len(), t.elapsed().as_secs_f32(), km(RoadClass::Main), km(RoadClass::Local), km(RoadClass::Field), plan.cut_off.len());
    if !has("plan") {
        let t = Instant::now();
        let catalog = if has("game") || has("vanilla") { dz_core::gen::vanilla_road_catalog(std::path::Path::new("P:/")) } else { Vec::new() };
        let made = road_plan::build::build(w.lite_land(), &survey, &plan, &r, &db, &catalog, &job)?;
        println!("found in {:.1} s: {:.1?} km, {} without a way {:?}", t.elapsed().as_secs_f32(), made.metres.map(|m| m / 1000.0), made.missing.len(), made.missing);
        w.generators.push(GeneratorInstance::new(2, "Road network".into(), GeneratorKind::Roads(Box::new(r.clone())), GenTarget::Map));
        let t = Instant::now();
        road_plan::store::put(&mut w, 2, &r, made);
        println!("laid in {:.1} s: {} nodes, {} generated roads, {} of game parts", t.elapsed().as_secs_f32(), w.road_net.nodes.len(), w.road_net.edges.len(), w.routes.len());
        // How much of the roads of game parts the ground comes through.
        let (mut all, mut through, mut worst) = (0, 0, 0.0f32);
        for r in &w.routes {
            let half = dz_core::road_net::RoadStyle::builtin(&r.family).width * 0.5 - 0.3;
            for s in r.profile.windows(2) {
                let long = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]).max(0.01);
                let side = [(s[1][1] - s[0][1]) / long, (s[0][0] - s[1][0]) / long];
                for off in [-half, -half * 0.5, 0.0, half * 0.5, half] {
                    let high = w.height.sample(s[0][0] + side[0] * off, s[0][1] + side[1] * off) - s[0][2];
                    all += 1;
                    through += (high > 0.05) as usize;
                    worst = worst.max(high);
                    if high > 0.3 && off == 0.0 {
                        let near = |t: bool| w.road_net.edges.iter().filter(|e| if t { e.tunnel.is_some() } else { e.bridge.is_some() }).flat_map(|e| [e.a, e.b]).filter_map(|n| w.road_net.node(n)).map(|n| (n.pos[0] - s[0][0]).hypot(n.pos[1] - s[0][1])).fold(f32::MAX, f32::min);
                        let (other, name) = w.routes.iter().filter(|o| o.id != r.id).filter_map(|o| Some((dz_core::gen::nearest_along(&o.centerline, [s[0][0], s[0][1]])?.0, &o.name))).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                        let net = w.road_net.edges.iter().filter_map(|e| Some((e, w.road_net.node(e.a)?.pos, w.road_net.node(e.b)?.pos))).filter_map(|(e, a, b)| Some((dz_core::gen::nearest_along(&[a, b], [s[0][0], s[0][1]])?.0, &e.family))).min_by(|a, b| a.0.total_cmp(&b.0));
                        println!("  high {high:.2} at {:.0} {:.0}: tunnel {:.0} m, bridge {:.0} m, {}, {name} {other:.0} m, {net:.0?}, planned {:.1}", s[0][0], s[0][1], near(true), near(false), r.name, s[0][2]);
                    }
                }
            }
        }
        if all > 0 { println!("ground over the road at {:.1} % of its surface, {worst:.2} m at most", through as f32 / all as f32 * 100.0); }
        let over = |t: bool| w.road_net.edges.iter().filter(|e| if t { e.tunnel.is_some() } else { e.bridge.is_some() }).filter_map(|e| { let (a, b) = (w.road_net.node(e.a)?.pos, w.road_net.node(e.b)?.pos); Some((a[0] - b[0]).hypot(a[1] - b[1]).round() as u32) }).collect::<Vec<_>>();
        println!("generated bridges {:?} m, tunnels {:?} m, bridges of the game {}", over(false), over(true), w.routes.iter().map(|r| r.decks.len()).sum::<usize>());
    }
    if let Some(dir) = text("project=") {
        if has("plan") {
            w.generators.push(GeneratorInstance::new(2, "Road network".into(), GeneratorKind::Roads(Box::new(r.clone())), GenTarget::Map));
        }
        for (name, color) in [("cp_grass", [90, 130, 60]), ("cp_dirt", [120, 90, 60]), ("cp_gravel", [150, 145, 135]), ("cp_concrete1", [170, 170, 165])] {
            let path = format!(r"dz\surfaces\data\terrain\{name}");
            w.layers.push(dz_core::world::SurfaceLayer { name: name.into(), texture: format!("{path}_ca.paa"), material: format!("{path}.rvmat"), color });
        }
        dz_core::project::save(&w, std::path::Path::new(&dir), dz_core::project::SaveParts::ALL)?;
    }
    let view = text("at=").map(|v| v.split(',').filter_map(|v| v.parse().ok()).collect::<Vec<f32>>()).filter(|v| v.len() == 3).map_or([0.0, 0.0, w.meta.size_m()], |v| [v[0] - v[2], v[1] - v[2], v[2] * 2.0]);
    draw(&w, &plan, has("plan"), view, px, &out)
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

fn draw(w: &World, plan: &Plan, coarse: bool, [x0, z0, size]: [f32; 3], px: usize, out: &str) -> anyhow::Result<()> {
    // The land of the square alone.
    let side = ((size / w.height.cell) as usize).clamp(64, 2048);
    let mut land = Heightmap::new(side, side, size / side as f32, 0.0);
    for k in 0..side * side {
        land.data[k] = w.height.sample(x0 + ((k % side) as f32 + 0.5) * land.cell, z0 + ((k / side) as f32 + 0.5) * land.cell);
    }
    let mut img = image::RgbaImage::from_raw(px as u32, px as u32, landform::picture(&land, w.meta.sea_level, px)).ok_or_else(|| anyhow::anyhow!("no picture"))?;
    let mut line = |a: [f32; 2], b: [f32; 2], wide: f32, c: [u8; 3]| {
        let to = |p: [f32; 2]| [(p[0] - x0) / size * px as f32, (1.0 - (p[1] - z0) / size) * px as f32];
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
    for c in w.generators.iter().flat_map(|g| &g.courses) {
        c.points.windows(2).for_each(|s| line(s[0], s[1], (12.0 / size * px as f32).max(2.0), [60, 110, 200]));
    }
    let look = |c: RoadClass| match c { RoadClass::Motorway => ([250, 90, 60], 5.0), RoadClass::Main => ([255, 255, 255], 3.2), RoadClass::Local => ([250, 220, 170], 2.2), RoadClass::Field => ([150, 90, 50], 1.8) };
    if coarse {
        for r in &plan.roads {
            let (c, wide) = look(r.class);
            r.line.windows(2).for_each(|s| line(s[0], s[1], wide, c));
            for t in &r.tunnels {
                line(dz_core::gen::point_along(&r.line, t[0]), dz_core::gen::point_along(&r.line, t[1]), 6.0, [0, 240, 240]);
            }
        }
    } else {
        let scale = px as f32 / size;
        for r in w.road_lines() {
            let class = match r.family.as_str() { "asf1" => RoadClass::Motorway, "asf2" => RoadClass::Main, "asf3" => RoadClass::Local, _ => RoadClass::Field };
            let (c, wide) = look(class);
            r.line.windows(2).for_each(|s| line(s[0], s[1], wide.max(7.0 * scale), c));
        }
        for e in w.road_net.edges.iter().filter(|e| e.bridge.is_some()) {
            if let (Some(a), Some(b)) = (w.road_net.node(e.a), w.road_net.node(e.b)) { line(a.pos, b.pos, 5.0, [230, 40, 200]); }
        }
        for e in w.road_net.edges.iter().filter(|e| e.tunnel.is_some()) {
            if let (Some(a), Some(b)) = (w.road_net.node(e.a), w.road_net.node(e.b)) { line(a.pos, b.pos, 6.0, [0, 240, 240]); }
        }
        if scale > 0.3 {
            for n in w.road_net.nodes.iter() { line(n.pos, n.pos, 5.0, [30, 30, 30]); }
        }
    }
    for g in &w.generators {
        let (GeneratorKind::Town(t), GenTarget::Point(p)) = (&g.kind, &g.target) else { continue };
        let color = match t.size { TownSize::City => [235, 40, 30], TownSize::SmallTown => [240, 130, 30], TownSize::Village => [250, 215, 60], TownSize::Hamlet => [170, 230, 90] };
        let ring: Vec<[f32; 2]> = (0..=48).map(|k| { let (s, c) = (k as f32 / 48.0 * std::f32::consts::TAU).sin_cos(); [p[0] + s * t.radius, p[1] + c * t.radius] }).collect();
        ring.windows(2).for_each(|s| line(s[0], s[1], 2.4, color));
    }
    img.save(out)?;
    Ok(())
}
