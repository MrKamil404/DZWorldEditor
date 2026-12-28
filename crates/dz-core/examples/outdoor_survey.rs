//! Where the vanilla maps have their deer stands and high voltage lines: how many trees stand
//! round a deer stand and on which side it is open, how far it is from roads and houses, how
//! far apart the towers of a line stand, how much they turn and what stands at its ends.
//! `outdoor_survey [MAP.wrp...]`; without maps it reads those of the game on `P:\`.
use dz_core::model_info::ModelDb;
use dz_core::*;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

struct Thing { model: usize, at: [f32; 2], y: f32, yaw: f32 }

fn middle(mut v: Vec<f32>) -> String {
    if v.is_empty() { return "-".into(); }
    v.sort_by(f32::total_cmp);
    let q = |k: f32| v[((v.len() - 1) as f32 * k) as usize];
    format!("n={} p5 {:.1} p25 {:.1} p50 {:.1} p75 {:.1} p95 {:.1}", v.len(), q(0.05), q(0.25), q(0.5), q(0.75), q(0.95))
}

fn main() -> anyhow::Result<()> {
    let root = Path::new(r"P:\");
    let db = ModelDb::new(root);
    let mut maps: Vec<String> = std::env::args().skip(1).collect();
    if maps.is_empty() {
        maps = [r"chernarusplus\world\ChernarusPlus.wrp", r"enoch\world\enoch.wrp", r"sakhal\world\sakhal.wrp"].iter().map(|m| format!(r"P:\DZ\worlds\{m}")).collect();
    }
    for map in &maps {
        let Ok(bytes) = std::fs::read(map) else { println!("{map}: not there"); continue };
        let wrp = wrp::Wrp::parse(&bytes)?;
        let (mut models, mut index) = (Vec::new(), HashMap::new());
        let things: Vec<Thing> = wrp.objects.iter().map(|o| {
            let model = *index.entry(o.model.clone()).or_insert_with(|| { models.push(objects::ObjectStore::normalize_path(&o.model)); models.len() - 1 });
            let m = &o.matrix;
            let (yaw, _, _, _) = objects::angles(&[[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]);
            Thing { model, at: [m[9], m[11]], y: m[10], yaw }
        }).collect();
        println!("== {map}: {} objects", things.len());
        #[derive(PartialEq, Clone, Copy)]
        enum K { Tree, Bush, Road, House, Other }
        let kinds: Vec<K> = models.iter().map(|m| {
            let l = m.to_ascii_lowercase();
            let name = l.rsplit('\\').next().unwrap_or("");
            if l.contains("\\roads\\parts\\") { K::Road } else if l.contains("\\plants") && name.starts_with("t_") { K::Tree } else if l.contains("\\plants") { K::Bush } else if check::is_house(m, &db.get(m)) { K::House } else { K::Other }
        }).collect();
        const C: f32 = 50.0;
        let cell = |p: [f32; 2]| ((p[0] / C) as i32, (p[1] / C) as i32);
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, t) in things.iter().enumerate() { grid.entry(cell(t.at)).or_default().push(k as u32); }
        let near = |p: [f32; 2], r: f32| -> Vec<(f32, &Thing)> {
            let (cx, cz) = cell(p);
            let n = (r / C).ceil() as i32;
            let mut v: Vec<(f32, &Thing)> = (cx - n..=cx + n).flat_map(|x| (cz - n..=cz + n).map(move |z| (x, z))).filter_map(|c| grid.get(&c)).flatten().map(|k| &things[*k as usize]).map(|t| ((t.at[0] - p[0]).hypot(t.at[1] - p[1]), t)).filter(|t| t.0 <= r).collect();
            v.sort_by(|a, b| a.0.total_cmp(&b.0));
            v
        };
        let named = |s: &str| -> Vec<&Thing> { things.iter().filter(|t| models[t.model].to_ascii_lowercase().contains(s)).collect() };
        for what in ["misc_deerstand1", "misc_deerstand2", "misc_feedshack"] {
            let list = named(what);
            println!("{what}: {}", list.len());
            if list.is_empty() { continue; }
            let to = |k: K, r: f32| middle(list.iter().map(|t| near(t.at, r).iter().find(|x| kinds[x.1.model] == k).map_or(r, |x| x.0)).collect());
            println!("  to a tree {}", to(K::Tree, 200.0));
            println!("  to a road {}", to(K::Road, 1000.0));
            println!("  to a house {}", to(K::House, 1000.0));
            println!("  trees within 30 m {}", middle(list.iter().map(|t| near(t.at, 30.0).iter().filter(|x| kinds[x.1.model] == K::Tree).count() as f32).collect()));
            // Trees to each side in the axes of the model, 5 to 60 m away.
            let mut sides = [0usize; 4];
            let mut open = [0usize; 4];
            for t in &list {
                let (s, c) = t.yaw.to_radians().sin_cos();
                let mut mine = [0usize; 4];
                for (d, x) in near(t.at, 60.0) {
                    if d < 5.0 || kinds[x.model] != K::Tree { continue; }
                    let (dx, dz) = (x.at[0] - t.at[0], x.at[1] - t.at[1]);
                    let (lx, lz) = (dx * c - dz * s, dx * s + dz * c);
                    mine[if lz.abs() > lx.abs() { usize::from(lz < 0.0) } else { 2 + usize::from(lx < 0.0) }] += 1;
                }
                for k in 0..4 { sides[k] += mine[k]; }
                if let Some(k) = (0..4).min_by_key(|k| mine[*k]) { open[k] += 1; }
            }
            println!("  trees at +z -z +x -x {sides:?}, the most open side {open:?}");
            println!("  to another {}", middle(list.iter().filter_map(|t| list.iter().filter(|o| !std::ptr::eq(**o, *t)).map(|o| (o.at[0] - t.at[0]).hypot(o.at[1] - t.at[1])).min_by(f32::total_cmp)).collect()));
        }
        let mut count: BTreeMap<&str, usize> = BTreeMap::new();
        for t in &things { let m = &models[t.model]; if m.contains("\\power\\") { *count.entry(m).or_default() += 1; } }
        for (m, n) in &count { if m.contains("hv") || m.contains("transf") { let i = db.get(m); println!("{n:6} {m} min {:.1?} max {:.1?}", i.min, i.max); } }
        let towers = [named("_hv_tower"), named("_hv2_tower"), named("_hv2_end"), named("_hv3_tower")].concat();
        println!("towers apart {}", middle(towers.iter().filter_map(|t| towers.iter().filter(|o| !std::ptr::eq(**o, *t)).map(|o| (o.at[0] - t.at[0]).hypot(o.at[1] - t.at[1])).min_by(f32::total_cmp)).collect()));
        // The links of towers no further than 160 m apart, as chains.
        let next = |t: &Thing| { let mut v: Vec<(f32, &&Thing)> = towers.iter().filter(|o| !std::ptr::eq(**o, t)).map(|o| ((o.at[0] - t.at[0]).hypot(o.at[1] - t.at[1]), o)).filter(|x| x.0 < 200.0).collect(); v.sort_by(|a, b| a.0.total_cmp(&b.0)); v.truncate(2); v };
        let mut turns = Vec::new();
        let mut spans = Vec::new();
        for t in &towers {
            let n = next(t);
            spans.extend(n.iter().map(|x| x.0));
            if let [a, b] = n[..] {
                let h = |p: &Thing| (p.at[0] - t.at[0]).atan2(p.at[1] - t.at[1]).to_degrees();
                turns.push((((h(a.1) - h(b.1)).rem_euclid(360.0)) - 180.0).abs());
            } else {
                let mut round: BTreeMap<&str, usize> = BTreeMap::new();
                for (_, x) in near(t.at, 60.0) { if !matches!(kinds[x.model], K::Tree | K::Bush | K::Road) { *round.entry(models[x.model].rsplit('\\').next().unwrap()).or_default() += 1; } }
                println!("end at {:.0?} y {:.0}: {round:?}", t.at, t.y);
            }
        }
        println!("towers {} spans {} turns {}", towers.len(), middle(spans), middle(turns));
        println!("trees within 15 m of a tower {}; to a house {}; to a road {}", middle(towers.iter().map(|t| near(t.at, 15.0).iter().filter(|x| kinds[x.1.model] == K::Tree).count() as f32).collect()), middle(towers.iter().map(|t| near(t.at, 500.0).iter().find(|x| kinds[x.1.model] == K::House).map_or(500.0, |x| x.0)).collect()), middle(towers.iter().map(|t| near(t.at, 500.0).iter().find(|x| kinds[x.1.model] == K::Road).map_or(500.0, |x| x.0)).collect()));
        // How the line models lie to the nearest tower, in its axes.
        let mut shown = 0;
        for l in named("_hv_line") {
            let Some(t) = towers.iter().min_by(|a, b| (a.at[0] - l.at[0]).hypot(a.at[1] - l.at[1]).total_cmp(&(b.at[0] - l.at[0]).hypot(b.at[1] - l.at[1]))) else { break };
            let (s, c) = t.yaw.to_radians().sin_cos();
            let (dx, dz) = (l.at[0] - t.at[0], l.at[1] - t.at[1]);
            if shown < 12 { println!("  {} from tower x {:.1} z {:.1} up {:.1} turned {:.0}", models[l.model].rsplit('\\').next().unwrap(), dx * c - dz * s, dx * s + dz * c, l.y - t.y, (l.yaw - t.yaw).rem_euclid(360.0)); }
            shown += 1;
        }
        for t in named("power_transformerstation_big").iter().chain(&named("power_transformer_build")).take(14) {
            let mut round: BTreeMap<&str, usize> = BTreeMap::new();
            for (_, x) in near(t.at, 45.0) { if !matches!(kinds[x.model], K::Tree | K::Bush | K::Road) { *round.entry(models[x.model].rsplit('\\').next().unwrap()).or_default() += 1; } }
            println!("station {} {:.0?} to a tower {:.0}: {round:?}", models[t.model].rsplit('\\').next().unwrap(), t.at, towers.iter().map(|o| (o.at[0] - t.at[0]).hypot(o.at[1] - t.at[1])).fold(f32::MAX, f32::min));
        }
    }
    Ok(())
}
