//! Makes a village, town or city on empty rolling land and draws it from above.
//! `town_plan OUT.png [hamlet|village|town|city] [chernarus|livonia|sakhal|mixed] [SEED] [option...]`
//! Options: `flat` for level land, `road` for a road already there, `grid`, `line`, `branch` for
//! the layout, `zoom=N` pixels to a metre, `at=X,Z,R` to draw only the part round a point,
//! `project=DIR` to save the land and the generator as a project before it is run, `find=NAME`
//! to list where the models with that in their name stand, `prefabs` to put in a plot, a town
//! hall and a playground laid out as prefabs, `homes=W0,W1,D0,D1`, `terraces=...` and
//! `services=...` for the width and depth of plots, `regular=R` and `exits=N` for the streets,
//! `kerb=M`, `kerb2=M` and `kerb3=M` from the middle of main streets, side streets and lanes to
//! the kerb, `river=W` for a river of that width, `off=M` metres from the middle, with `bridges=N`,
//! `longest=M` and `generated` or `nobridge` for the bridges over it,
//! `scattered=S` for the share of estates whose blocks stand freely, `slits` to list where city
//! houses stand next to one another without touching (at a slant they are further apart than it
//! says), and those that stand on their own.
//!
//! Every building is drawn with a red line along the side that faces the road.
use dz_core::model_info::ModelDb;
use dz_core::town::{self, Area, TownGen, TownLayout, TownRegion, TownSize};
use dz_core::world::{RoadRoute, World, WorldMeta};
use dz_core::{gen, Job};
use image::{Rgba, RgbaImage};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().cloned().unwrap_or_else(|| "town.png".into());
    let has = |w: &str| args.iter().any(|a| a.eq_ignore_ascii_case(w));
    let size = if has("hamlet") { TownSize::Hamlet } else if has("town") { TownSize::SmallTown } else if has("city") { TownSize::City } else { TownSize::Village };
    let region = if has("mixed") { TownRegion::ChernarusSakhal } else if has("livonia") { TownRegion::Livonia } else if has("sakhal") { TownRegion::Sakhal } else { TownRegion::Chernarus };
    let mut g = TownGen::preset(region, size);
    g.seed = args.iter().find_map(|a| a.parse().ok()).unwrap_or(1);
    if has("prefabs") {
        for p in sample_prefabs(&ModelDb::new("P:\\")) {
            let l = town::prefabs::Layout::read(&p, &ModelDb::new("P:\\")).unwrap();
            println!("{}: {:?} m, front {:?}, {} gates, fence {}", p.name, l.size(), l.front(), l.gates(), l.sides.is_some());
            if has("sides") { for s in l.sides.iter().flatten() { println!("  {} {:?}", s.fence, s.gates); } }
            g.add_prefab(&p);
        }
    }
    let size_of = |key: &str| args.iter().find_map(|a| { let v: Vec<f32> = a.strip_prefix(key)?.split(',').filter_map(|n| n.parse().ok()).collect(); (v.len() == 4).then(|| town::TownPlotSize { width: [v[0], v[1]], depth: [v[2], v[3]] }) });
    if let Some(s) = size_of("homes=") { (g.plots.width, g.plots.depth) = (s.width, s.depth); }
    if let Some(s) = size_of("terraces=") { g.plots.terraces = s; }
    if let Some(s) = size_of("services=") { g.plots.services = s; }
    if has("grid") { g.streets.layout = TownLayout::Grid }
    if has("line") { g.streets.layout = TownLayout::Linear }
    if has("branch") { g.streets.layout = TownLayout::Branching }
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("regular=")?.parse().ok()) { g.streets.regular = s; }
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("exits=")?.parse().ok()) { g.streets.exits = s; }
    if let Some(s) = args.iter().find_map(|a| a.strip_prefix("scattered=")?.parse().ok()) { g.estates.scattered = s; }
    let number = |key: &str| args.iter().find_map(|a| a.strip_prefix(key)?.parse::<f32>().ok());
    for (k, key) in ["kerb=", "kerb2=", "kerb3="].into_iter().enumerate() { if let Some(d) = number(key) { g.street_side.pavement_from_middle[k] = d; } }
    if let Some(n) = number("bridges=") { g.streets.bridges.most = n as u32; }
    if let Some(n) = number("longest=") { g.streets.bridges.longest = n; }
    if has("generated") { g.streets.bridges.roads.iter_mut().for_each(|b| b.kind = town::TownBridgeKind::Generated); }
    if has("nobridge") { g.streets.bridges.on = false; }
    let zoom: f32 = args.iter().find_map(|a| a.strip_prefix("zoom=")?.parse().ok()).unwrap_or(2.0);

    let root = Path::new("P:\\");
    let (db, catalog, job) = (ModelDb::new("P:\\"), gen::vanilla_road_catalog(root), Job::default());
    let mut w = World::new(WorldMeta::new("TownPlan", 512, 4.0), 60.0);
    if !has("flat") {
        for j in 0..w.base.rows {
            for i in 0..w.base.cols {
                let (x, z) = (i as f32 * w.base.cell, j as f32 * w.base.cell);
                let h = 60.0 + (x / 210.0).sin() * 9.0 + (z / 160.0 + x / 500.0).cos() * 7.0 + (x / 71.0 + z / 53.0).sin() * 1.2;
                let k = j * w.base.cols + i;
                w.base.data[k] = h;
            }
        }
    }
    let middle = w.meta.size_m() * 0.5;
    if let Some(wide) = number("river=") {
        let course = river(&mut w, middle + number("off=").unwrap_or(90.0), wide * 0.5);
        // Pieces of water of the game, to see it in the editor.
        let water = w.objects.intern(r"dz\water\streams\river_24_24.p3d");
        let top = db.get(r"dz\water\streams\river_24_24.p3d").max[1];
        let mut objects = vec![];
        for (s, l) in course.points.windows(2).zip(&course.level) {
            let yaw = (s[1][0] - s[0][0]).atan2(s[1][1] - s[0][1]).to_degrees();
            objects.push(w.objects.insert(dz_core::objects::Obj { x: s[0][0], z: s[0][1], elevation: l - top, yaw, pitch: 0.0, roll: 0.0, scale: wide / 24.0, model: water, flags: dz_core::objects::FLAG_ABSOLUTE }));
        }
        w.generators.push(dz_core::library::GeneratorInstance { id: 5, name: "River".into(), kind: dz_core::library::GeneratorKind::Pond(Default::default()), target: dz_core::library::GenTarget::Map, objects, modifier: None, removed: vec![], mask_modifier: None, sat_modifier: None, holes: vec![], courses: vec![course], river_modifier: None, ponds: vec![], net_roads: vec![], routes: vec![] });
    }
    w.recompose(None);
    if has("road") {
        let points: Vec<[f32; 2]> = (0..12).map(|k| { let x = 200.0 + k as f32 * 150.0; [x, middle + 40.0 + (x / 260.0).sin() * 60.0] }).collect();
        let settings = dayz_road_tool::document::RoutingSettings::default();
        let req = gen::RouteRequest { motorway: None, family: "asf2".into(), points: points.clone(), terrain_route: false, settings: settings.clone(), forbidden: vec![], roads: vec![], start: None, laid: vec![], decks: Vec::new(), ..Default::default() };
        let r = gen::build_route(&mut w, &db, &req, &catalog, &job)?;
        let objects = r.objects.iter().map(|o| w.objects.insert(*o)).collect();
        w.routes.push(RoadRoute { motorway: None, name: "Old road".into(), family: "asf2".into(), points: points.clone(), centerline: r.centerline, objects, id: 7, decks: vec![], terrain_route: false, settings, grade: false, grade_width: 9.0, grade_falloff: 12.0, grading: Default::default(), profile: vec![], modifier: None, parts: r.parts, fitted: points, method: Default::default() });
    }
    let area = Area::round([middle, middle], g.radius);
    let id = 77;
    w.generators.push(dz_core::library::GeneratorInstance { id, name: "Town".into(), kind: dz_core::library::GeneratorKind::Town(Box::new(g.clone())), target: dz_core::library::GenTarget::Point([middle, middle]), objects: vec![], modifier: None, removed: vec![], mask_modifier: None, sat_modifier: None, holes: vec![], courses: vec![], river_modifier: None, ponds: vec![], routes: vec![], net_roads: Vec::new() });

    if let Some(dir) = args.iter().find_map(|a| a.strip_prefix("project=")) {
        for (name, color) in [("cp_grass", [90, 130, 60]), ("cp_dirt", [120, 90, 60]), ("cp_gravel", [150, 145, 135]), ("cp_concrete1", [170, 170, 165])] {
            let path = format!(r"dz\surfaces\data\terrain\{name}");
            w.layers.push(dz_core::world::SurfaceLayer { name: name.into(), texture: format!("{path}_ca.paa"), material: format!("{path}.rvmat"), color });
        }
        dz_core::project::save(&w, Path::new(dir), dz_core::project::SaveParts::ALL)?;
    }
    let start = std::time::Instant::now();
    let made = town::build(&mut w, &db, &catalog, &area, &g, &job)?;
    println!("made in {:.2} s: {} homes, {} others, {} objects, {} streets with {} parts, {} pads, {} of {} corners with a corner house, {} bridges", start.elapsed().as_secs_f32(), made.homes, made.others, made.objects.len(), made.roads.len(), made.roads.iter().map(|r| r.road.objects.len()).sum::<usize>(), made.pads.len(), made.corners[1], made.corners[0], made.bridges);
    for r in &made.roads {
        let climb = r.profile.windows(2).map(|s| (s[1][2] - s[0][2]).abs() / (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]).max(0.1) * 100.0).fold(0.0, f32::max);
        println!("  {:<16} {:<10} {:>5.0} m, steepest {:.0} %", r.name, r.family, r.road.centerline.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>(), climb);
    }
    for d in made.roads.iter().flat_map(|r| &r.road.decks) {
        println!("  bridge of the game, {:.0} m at {:.0},{:.0}, deck at {:.1} m, ground {:.1} and {:.1}", (d.to[0] - d.from[0]).hypot(d.to[1] - d.from[1]), d.from[0], d.from[1], d.height, w.height.sample(d.from[0], d.from[1]), w.height.sample(d.to[0], d.to[1]));
    }
    for d in &made.spans {
        println!("  generated bridge {}, {:.0} m at {:.0},{:.0}", d.bridge.kind, (d.to[0] - d.from[0]).hypot(d.to[1] - d.from[1]), d.from[0], d.from[1]);
    }
    let paint: Vec<Vec<Vec<[f32; 2]>>> = made.paint.iter().map(|p| p.polygons.clone()).collect();
    let models: Vec<String> = w.objects.models.iter().map(|m| m.path.clone()).collect();
    let start = std::time::Instant::now();
    let put = town::put(&mut w, &db, id, made, &models);
    println!("put on the map in {:.2} s, {} changes, {} modifiers", start.elapsed().as_secs_f32(), put.changes.len(), w.modifiers.len());

    if let Some(part) = args.iter().find_map(|a| a.strip_prefix("find=")) {
        for (_, o) in w.objects.iter().filter(|(_, o)| w.objects.model_path(o).to_ascii_lowercase().contains(part)) {
            println!("  {} at {:.0} {:.0}, yaw {:.0}", w.objects.model_path(o), o.x, o.z, o.yaw);
        }
    }

    if has("slits") {
        let houses: Vec<_> = w.objects.iter().filter(|(_, o)| w.objects.model_path(o).contains("houseblock")).map(|(_, o)| {
            let path = w.objects.model_path(o);
            let mut info = db.get(path);
            if let Some((min, max)) = db.visual_box(path) { (info.min, info.max) = (min, max); }
            dz_core::footprint::Footprint::of(o, &info)
        }).collect();
        let mut slits: Vec<(f32, [f32; 2])> = Vec::new();
        for (i, a) in houses.iter().enumerate() {
            for b in houses.iter().enumerate().filter(|(k, _)| *k != i).map(|(_, b)| b) {
                let (l, wide, deep) = (a.local(b.centre), reach(b, a.axes[0]), reach(b, a.axes[1]));
                let gap = l[0].abs() - a.half[0] - wide;
                // Side by side, and not one behind the other.
                if (0.4..3.8).contains(&gap) && l[1].abs() < (a.half[1] + deep) * 0.8 {
                    let at = a.at(l[0].signum() * (a.half[0] + gap * 0.5), 0.0);
                    if houses.iter().any(|h| h.contains(at)) { continue; }
                    if !slits.iter().any(|(_, p)| (p[0] - at[0]).hypot(p[1] - at[1]) < 6.0) { slits.push((gap, at)); }
                }
            }
        }
        let alone: Vec<_> = houses.iter().enumerate().filter(|(i, a)| !houses.iter().enumerate().any(|(k, b)| k != *i && a.gap(b) < 0.4)).map(|(_, a)| a.centre).collect();
        println!("{} slits between {} city houses, {} houses on their own", slits.len(), houses.len(), alone.len());
        for p in &alone { println!("  alone at {:.0},{:.0}", p[0], p[1]); }
        for (gap, p) in &slits { println!("  {gap:.1} m at {:.0},{:.0}", p[0], p[1]); }
    }

    let view: Vec<f32> = args.iter().find_map(|a| a.strip_prefix("at=")).map(|v| v.split(',').filter_map(|n| n.parse().ok()).collect()).filter(|v: &Vec<f32>| v.len() == 3).unwrap_or_else(|| vec![middle, middle, g.radius + 60.0]);
    draw(&w, &db, &paint, &view, zoom, Path::new(&out))
}

/// Digs a winding river into the land, `half` metres from its middle to its edge, in a shallow
/// valley.
fn river(w: &mut World, z: f32, half: f32) -> dz_core::rivers::Course {
    let size = w.meta.size_m();
    let n = (size / 6.0) as usize;
    let points: Vec<[f32; 2]> = (0..=n).map(|k| { let x = k as f32 / n as f32 * size; [x, z + (x / 130.0).sin() * 34.0 + (x / 47.0).sin() * 7.0] }).collect();
    let level: Vec<f32> = points.iter().map(|p| 52.0 - p[0] * 0.002).collect();
    for j in 0..w.base.rows {
        for i in 0..w.base.cols {
            let p = [i as f32 * w.base.cell, j as f32 * w.base.cell];
            let (d, y) = points.windows(2).zip(&level).map(|(s, l)| (dz_core::footprint::to_segment(p, s[0], s[1]).0, *l)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
            let k = j * w.base.cols + i;
            let land = w.base.data[k];
            // The bed, the bank up to two metres over the water, and the valley up to the land.
            w.base.data[k] = if d < half { y - 1.6 } else if d < half + 7.0 { y - 1.6 + (d - half) / 7.0 * 3.6 } else { let t = ((d - half - 7.0) / 90.0).min(1.0); (y + 2.0) + (land - y - 2.0) * t * t * (3.0 - 2.0 * t) };
        }
    }
    dz_core::rivers::Course { half: vec![half; points.len()], points, level, ..Default::default() }
}

/// Half of what a footprint covers along a direction.
fn reach(f: &dz_core::footprint::Footprint, d: [f32; 2]) -> f32 {
    (0..2).map(|k| f.half[k] * (f.axes[k][0] * d[0] + f.axes[k][1] * d[1]).abs()).sum()
}

fn draw(w: &World, db: &ModelDb, paint: &[Vec<Vec<[f32; 2]>>], view: &[f32], zoom: f32, out: &Path) -> anyhow::Result<()> {
    let side = (view[2] * 2.0 * zoom) as u32;
    let mut img = RgbaImage::from_pixel(side, side, Rgba([106, 128, 74, 255]));
    let to = |p: [f32; 2]| [(p[0] - view[0] + view[2]) * zoom, (view[2] - (p[1] - view[1])) * zoom];
    let mut fill = |o: &[[f32; 2]], c: [u8; 3], a: f32| {
        let q: Vec<[f32; 2]> = o.iter().map(|p| to(*p)).collect();
        let b = q.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])]);
        for y in b[1].max(0.0) as u32..=(b[3].max(0.0) as u32).min(side - 1) {
            for x in b[0].max(0.0) as u32..=(b[2].max(0.0) as u32).min(side - 1) {
                if dz_core::shapes::point_in_polygon(&q, x as f32 + 0.5, y as f32 + 0.5) {
                    let p = img.get_pixel_mut(x, y);
                    for k in 0..3 { p.0[k] = (p.0[k] as f32 * (1.0 - a) + c[k] as f32 * a) as u8; }
                }
            }
        }
    };
    const GROUND: [[u8; 3]; 4] = [[134, 158, 88], [150, 128, 92], [150, 128, 92], [158, 156, 150]];
    for (k, p) in paint.iter().enumerate() {
        for o in p { fill(o, GROUND[if k > 3 { 2 } else { k }], 0.8); }
    }
    for c in w.generators.iter().flat_map(|g| &g.courses) {
        for (s, h) in c.points.windows(2).zip(&c.half) {
            let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
            let l = dx.hypot(dz) / h;
            fill(&[[s[0][0] + dz / l, s[0][1] - dx / l], [s[1][0] + dz / l, s[1][1] - dx / l], [s[1][0] - dz / l, s[1][1] + dx / l], [s[0][0] - dz / l, s[0][1] + dx / l]], [70, 110, 160], 1.0);
        }
    }
    for e in &w.road_net.edges {
        let (Some(a), Some(b)) = (w.road_net.node(e.a), w.road_net.node(e.b)) else { continue };
        let (dx, dz) = (b.pos[0] - a.pos[0], b.pos[1] - a.pos[1]);
        let l = dx.hypot(dz) / 4.0;
        fill(&[[a.pos[0] + dz / l, a.pos[1] - dx / l], [b.pos[0] + dz / l, b.pos[1] - dx / l], [b.pos[0] - dz / l, b.pos[1] + dx / l], [a.pos[0] - dz / l, a.pos[1] + dx / l]], [200, 60, 160], 1.0);
    }
    let mut late = Vec::new();
    for (_, o) in w.objects.iter() {
        let path = w.objects.model_path(o).to_ascii_lowercase();
        let mut info = db.get(&path);
        if info.max[0] - info.min[0] > 3.0 && !path.contains("\\roads\\") && !dz_core::check::is_plant(&path) {
            if let Some((min, max)) = db.visual_box(&path) { (info.min, info.max) = (min, max); }
        }
        let f = dz_core::footprint::Footprint::of(o, &info);
        let c = f.corners();
        if path.contains("sidewalk") {
            // Without the metre that slopes into the ground at its ends and its back.
            late.push((path, f.grown(-0.9), *o));
        } else if path.contains("\\roads\\") {
            let colour = if path.contains("mud") { [120, 96, 66] } else if path.contains("grav") { [142, 132, 112] } else { [84, 84, 86] };
            fill(&c, colour, 1.0);
        } else {
            late.push((path, f, *o));
        }
    }
    for pass in 0..3 {
        for (path, f, o) in &late {
            let plant = dz_core::check::is_plant(path);
            let tall = f.half[0].min(f.half[1]) > 2.6 && !plant;
            if (pass == 0) != (!tall && !plant) && (pass == 1) != tall && (pass == 2) != plant { continue; }
            if pass == 0 && !tall && !plant {
                let colour = if path.contains("sidewalk") { if path.contains("corner") { [235, 200, 170] } else { [205, 205, 200] } } else if path.contains("wall") { [70, 50, 34] } else if path.contains("pole") || path.contains("lamp") { [250, 230, 60] } else if path.contains("decal") { [70, 70, 72] } else if path.contains("football") { [245, 245, 245] } else if path.contains("wreck") { [60, 90, 190] } else if path.contains("shed") { [140, 80, 60] } else { [230, 160, 50] };
                fill(&f.grown(0.12).corners(), colour, 1.0);
            }
            if pass == 1 && tall {
                let colour = if path.contains("houseblock") { [176, 96, 80] } else if path.contains("tenement") { [150, 150, 170] } else if path.contains("shed") || path.contains("farm") || path.contains("barn") { [140, 80, 60] } else if path.contains("houses") { [196, 120, 92] } else { [120, 130, 200] };
                fill(&f.corners(), colour, 1.0);
                if let Some(front) = dz_core::town::data::fronts(path) {
                    // The front that looks most at a road.
                    let near = |p: [f32; 2]| w.routes.iter().flat_map(|r| r.centerline.windows(2)).map(|s| dz_core::footprint::to_segment(p, s[0], s[1]).0).fold(f32::MAX, f32::min);
                    let [hx, hz] = f.half;
                    let edge = |s: usize| match s { 0 => [f.at(-hx, hz), f.at(hx, hz)], 1 => [f.at(hx, -hz), f.at(hx, hz)], 2 => [f.at(-hx, -hz), f.at(hx, -hz)], _ => [f.at(-hx, -hz), f.at(-hx, hz)] };
                    let best = (0..4).filter(|s| front[*s] > 0).min_by(|a, b| { let m = |s: usize| { let e = edge(s); near([(e[0][0] + e[1][0]) * 0.5, (e[0][1] + e[1][1]) * 0.5]) }; m(*a).total_cmp(&m(*b)) });
                    if let Some(s) = best {
                        let e = edge(s);
                        let (dx, dz) = (f.centre[0] - (e[0][0] + e[1][0]) * 0.5, f.centre[1] - (e[0][1] + e[1][1]) * 0.5);
                        let l = dx.hypot(dz) / 1.2;
                        fill(&[e[0], e[1], [e[1][0] + dx / l, e[1][1] + dz / l], [e[0][0] + dx / l, e[0][1] + dz / l]], [220, 20, 20], 1.0);
                    }
                }
            }
            if pass == 2 && plant {
                let r = (f.half[0].min(f.half[1]) * 0.7).clamp(0.6, 4.0);
                let ring: Vec<[f32; 2]> = (0..10).map(|k| { let a = k as f32 * std::f32::consts::TAU / 10.0; [o.x + a.sin() * r, o.z + a.cos() * r] }).collect();
                fill(&ring, [46, 92, 40], 0.75);
            }
        }
    }
    img.save(out)?;
    Ok(())
}

/// Prefabs as someone would lay them out on a map, turned any way.
fn sample_prefabs(db: &ModelDb) -> Vec<dz_core::library::Prefab> {
    use dz_core::library::{FenceGen, FenceOpening, Prefab};
    use dz_core::objects::Obj;
    use dz_core::town::{data::path, TownRole};
    let path = |m: &str| if m.contains('\\') { format!("dz\\structures\\{m}.p3d") } else { path(m).to_string() };
    let make = |name: &str, role: TownRole, turn: f32, fence: Option<(&str, Vec<[f32; 2]>, Vec<(f32, &str)>)>, things: &[(&str, f32, f32, f32, f32)]| {
        let mut w = World::new(WorldMeta::new("Prefab", 64, 4.0), 20.0);
        let m = dz_core::world::Motion { pivot: [0.0; 2], yaw: turn, shift: [120.0, 110.0] };
        let mut objects: Vec<Obj> = Vec::new();
        if let Some((model, line, gates)) = fence {
            let line: Vec<[f32; 2]> = line.iter().map(|p| m.apply(*p)).collect();
            let openings = gates.iter().map(|(at, g)| FenceOpening { gate: true, at: *at, width: 0.0, model: path(g), ..Default::default() }).collect();
            objects.extend(gen::fence_objects(&mut w, db, &line, &FenceGen { model: path(model), join_corners: true, fill_with_shorter: true, openings, ..Default::default() }));
        }
        for (model, x, z, up, yaw) in things {
            let p = m.apply([*x, *z]);
            let model = w.objects.intern(&path(model));
            objects.push(Obj { x: p[0], z: p[1], elevation: *up, yaw: yaw + turn, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags: 0 });
        }
        let objects: Vec<(String, Obj)> = objects.into_iter().map(|o| (w.objects.model_path(&o).to_string(), o)).collect();
        let mut p = Prefab::from_objects(name.len() as u64 + 5000, name.into(), &objects, &w.height);
        p.place = Some(role);
        p
    };
    // From the corner on the left of the road round to it again, with the road in the south.
    let ring = |x: f32, z: f32| vec![[-x, -z], [x, -z], [x, z], [-x, z], [-x, -z]];
    vec![
        make("My farmhouse plot", TownRole::Home, 37.0, Some((r"walls\wall_fen1_5", ring(12.5, 17.5), vec![(4.5, r"walls\wall_gate_fenr_big"), (13.0, r"walls\wall_gate_fenr")])), &[
            (r"residential\houses\house_1w01", 1.0, -4.0, 0.0, 0.0), ("shed_w1", -9.0, 13.5, 0.0, 180.0), ("misc_toilet_dry", 11.0, 15.8, 0.0, 180.0), ("misc_greenhouse", 9.0, 5.0, 0.0, 90.0),
            ("misc_woodreserve", -11.6, 3.0, 0.0, 0.0), ("misc_woodpile1", -11.4, 7.0, 0.0, 0.0), ("misc_bench3", 1.0, 3.6, 0.0, 0.0), ("t_malusdomestica_2s", 0.0, 11.0, 0.0, 30.0), ("t_malusdomestica_3s", 4.0, 12.5, 0.0, 80.0),
        ]),
        make("Town hall on a promenade", TownRole::Office, 0.0, None, &[
            (r"residential\offices\office_municipal1", 0.0, 10.0, 0.0, 0.0), ("misc_bench2", -12.0, -10.0, 0.0, 90.0), ("misc_bench2", 12.0, -10.0, 0.0, -90.0), ("misc_bench2", -12.0, -5.0, 0.0, 90.0), ("misc_bench2", 12.0, -5.0, 0.0, -90.0),
            ("statue_general", 0.0, -11.0, 0.0, 180.0), ("misc_flagpole", -6.0, -4.0, 0.0, 0.0), ("misc_flagpole", 6.0, -4.0, 0.0, 0.0), ("t_betulapendula_2s", -15.0, -12.0, 0.0, 0.0), ("t_betulapendula_2s", 15.0, -12.0, 0.0, 0.0),
        ]),
        make("Fenced playground for all", TownRole::Other, 110.0, Some((r"walls\wall_feng_3", ring(8.0, 8.0), vec![(8.0, r"walls\wall_gate_feng")])), &[
            (r"residential\misc\misc_carousel", 0.0, 3.0, 0.0, 0.0), ("misc_bench2", -7.0, 0.0, 0.0, 90.0), ("misc_bench2", 7.0, 0.0, 0.0, -90.0),
        ]),
    ]
}
