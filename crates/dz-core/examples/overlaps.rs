//! Which objects of a project stand in one another, by the generators that placed them, and
//! which stand on roads. With SHOW=name also where those with that name are. `overlaps PROJECT [METRES]`: only those deeper in one another than so
//! many metres (0.5). Walls, pavements and other flat things are left out.
use dz_core::footprint::Footprint;
use dz_core::model_info::ModelDb;
use dz_core::*;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let deep: f32 = args.get(1).and_then(|a| a.parse().ok()).unwrap_or(0.5);
    let w = project::load_with(Path::new(&args[0]), false)?;
    let db = ModelDb::new(Path::new(r"P:\"));
    let mut owner: HashMap<u32, &str> = HashMap::new();
    for g in &w.generators { for o in &g.objects { owner.insert(*o, g.kind.type_name()); } }
    struct T { id: u32, f: Footprint, y: [f32; 2], name: String, plant: bool }
    let mut things = Vec::new();
    let mut boxes = HashMap::new();
    for (id, o) in w.objects.iter() {
        let path = w.objects.model_path(o).to_string();
        let name = path.rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d").to_string();
        let i = boxes.entry(o.model).or_insert_with(|| model_info::shown_box(&db, &path)).to_owned();
        if !i.known || !path.contains("crashbarrier") && ["\\roads\\", "decal", "sidewalk", "pavement", "garbage_ground", "\\water\\", "wire", "\\proxy", "clutter", "platform", "sidewalks", "rubble", "pole_sign", "trail"].iter().any(|k| path.contains(k)) { continue; }
        let plant = check::is_plant(&path);
        if i.max[1] - i.min[1] < 0.25 && !plant { continue; }
        // A trunk, not the crown.
        let f = if plant { if !name.starts_with("t_") { continue; } Footprint::new([o.x, o.z], 0.0, [0.3; 2]) } else if name.starts_with("power_pole") { Footprint::new([o.x, o.z], 0.0, [0.15; 2]) } else { Footprint::of(o, &i) };
        let y = objects::ObjectStore::origin_y(o, &w.height);
        things.push(T { id, f, y: [y + i.min[1] * o.scale, y + i.max[1] * o.scale], name, plant });
    }
    let fence = |n: &str| ["wall", "fence", "_fen", "gate", "sign", "cemetery_"].iter().any(|k| n.contains(k));
    const C: f32 = 30.0;
    let mut grid: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let cells = |f: &Footprint| { let r = f.reach(); let c = |v: f32| (v / C).floor() as i32; let (a, b) = (c(f.centre[0] - r), c(f.centre[0] + r)); let (d, e) = (c(f.centre[1] - r), c(f.centre[1] + r)); (a..=b).flat_map(move |x| (d..=e).map(move |z| (x, z))) };
    for (k, t) in things.iter().enumerate() { for c in cells(&t.f) { grid.entry(c).or_default().push(k); } }
    let mut pairs: BTreeMap<(String, String), BTreeMap<String, (usize, f32, [f32; 2])>> = BTreeMap::new();
    let mut seen = std::collections::HashSet::new();
    for list in grid.values() {
        for (n, &a) in list.iter().enumerate() {
            for &b in &list[n + 1..] {
                let (s, t) = (&things[a.min(b)], &things[a.max(b)]);
                if fence(&s.name) && fence(&t.name) || s.plant && t.plant || s.y[1].min(t.y[1]) - s.y[0].max(t.y[0]) < 0.3 { continue; }
                let gap = s.f.gap(&t.f);
                if -gap < deep || !seen.insert((s.id, t.id)) { continue; }
                let own = |t: &T| owner.get(&t.id).copied().unwrap_or("by hand").to_string();
                let (mut x, mut y) = ((own(s), &s.name), (own(t), &t.name));
                if x > y { std::mem::swap(&mut x, &mut y); }
                let e = pairs.entry((x.0, y.0)).or_default().entry(format!("{} + {}", x.1, y.1)).or_insert((0, 0.0, s.f.centre));
                e.0 += 1;
                if -gap > e.1 { (e.1, e.2) = (-gap, s.f.centre); }
            }
        }
    }
    println!("{} things", things.len());
    for ((a, b), list) in &pairs {
        println!("== {a} / {b}: {}", list.values().map(|v| v.0).sum::<usize>());
        let mut l: Vec<_> = list.iter().collect();
        l.sort_by_key(|x| std::cmp::Reverse(x.1.0));
        for (n, (count, d, at)) in l.into_iter().take(25) { println!("  {count:5} {n} up to {d:.1} m at {at:.0?}"); }
    }
    let lines: Vec<([f32; 2], [f32; 2], f32)> = w.road_lines().iter().flat_map(|r| r.on_ground.iter().flat_map(|l| l.windows(2).map(|s| (s[0], s[1], 2.0f32)).collect::<Vec<_>>())).collect();
    let mut by: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    for (k, l) in lines.iter().enumerate() { by.entry(((l.0[0] / C).floor() as i32, (l.0[1] / C).floor() as i32)).or_default().push(k); }
    let mut on: BTreeMap<(String, String), usize> = BTreeMap::new();
    for t in &things {
        let c = ((t.f.centre[0] / C).floor() as i32, (t.f.centre[1] / C).floor() as i32);
        let hit = (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))).filter_map(|d| by.get(&(c.0 + d.0, c.1 + d.1))).flatten().any(|k| t.f.distance_to(lines[*k].0, lines[*k].1) < 1.5);
        if std::env::var("SHOW").is_ok_and(|s| !s.is_empty() && t.name.contains(&s)) { println!("{} {} at {:.0?}", if hit { "ON" } else { "AT" }, t.name, t.f.centre); }
        if hit { *on.entry((owner.get(&t.id).copied().unwrap_or("by hand").to_string(), t.name.clone())).or_default() += 1; }
    }
    let mut on: Vec<_> = on.into_iter().collect();
    on.sort_by_key(|x| std::cmp::Reverse(x.1));
    println!("== on roads: {}", on.iter().map(|x| x.1).sum::<usize>());
    for ((g, n), c) in on.into_iter().take(25) { println!("  {c:5} {g}: {n}"); }
    Ok(())
}
