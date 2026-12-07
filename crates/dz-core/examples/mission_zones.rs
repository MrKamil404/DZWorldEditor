//! Works out the mission zones of a project (player spawns, animal territories) without the
//! editor and draws them over the layout of the map into a picture.
//!
//! `cargo run --release -p dz-core --example mission_zones -- <project folder> [picture.png] [events | infected]`
use dz_core::mission::auto::{self, Layout, Settings, Spot, KINDS};
use std::time::Instant;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let dir = std::path::PathBuf::from(args.get(1).expect("project folder"));
    let t = Instant::now();
    let w = dz_core::project::load_with(&dir, false)?;
    println!("loaded {} objects in {:?}", w.objects.len(), t.elapsed());
    let db = dz_core::model_info::ModelDb::new(dz_core::build::detect().work_drive);
    let t = Instant::now();
    let l = Layout::of(&w, Some(&db));
    let n = l.cols * l.rows;
    let share = |s: Spot| (0..n).filter(|&c| l.is(c, s)).count() as f32 / n as f32 * 100.0;
    println!(
        "layout {}x{} cells of {} m in {:?}: land {:.0} km², forest {:.0}%, edge {:.0}%, open {:.0}%, houses {:.1}%",
        l.cols,
        l.rows,
        l.cell,
        t.elapsed(),
        l.land_km2,
        share(Spot::Forest),
        share(Spot::ForestEdge),
        share(Spot::Open),
        share(Spot::Houses)
    );
    let t = Instant::now();
    let mut s = Settings::default();
    // Events and animals of the project's mission that are not the game's own.
    if let Some(m) = w.mission.as_deref() {
        s.sync(m);
        for e in &s.own_events {
            println!("  mission event {:28} {:?}, {} spawns{}", e.event, e.place, e.count, if s.events.contains(&e.event) { "" } else { " (not ticked)" });
        }
        for a in &s.own_animals {
            println!("  mission animal {:28} {} like {:?}, zones {}", a.file, a.label, a.like, a.zone);
        }
    }
    let p = auto::plan(&w, &l, &s);
    println!("plan in {:?}: {} spawn groups ({} on the coast: {}), {} zones, {} event spawns, {} road points", t.elapsed(), p.spawns.len(), p.spawn_count(), p.on_coast, p.zone_count(), p.event_count(), l.roads.len());
    for g in &p.spawns {
        println!("  {} {:?}", g.name, g.fresh.iter().map(|q| [q[0] as i32, q[1] as i32]).collect::<Vec<_>>());
    }
    for t in &p.territories {
        println!("  {:28} {:4} territories, {:4} zones (like {})", t.file, t.list.len(), t.list.iter().map(|z| z.len()).sum::<usize>(), KINDS[t.kind].label);
    }
    for e in &p.events {
        println!("  {:28} {:4} spawns, {} groups, first at {:?}", e.event, e.spawns.len(), e.spawns.iter().filter(|s| s.group.is_some()).count(), e.spawns.first().map(|s| [s.at[0] as i32, s.at[1] as i32]));
    }
    let mut infected: Vec<(&str, usize, f32)> = Vec::new();
    for z in &p.infected {
        match infected.iter_mut().find(|(n, _, _)| *n == z.name) {
            Some(e) => (e.1, e.2) = (e.1 + 1, e.2 + z.r),
            None => infected.push((z.name, 1, z.r)),
        }
    }
    for (n, c, r) in &infected {
        println!("  {n:28} {c:4} infected zones, radius {:.0} m on average", r / *c as f32);
    }
    if let Some(out) = args.get(2) {
        let side = l.cols as u32;
        let scale = 3u32;
        let mut img = image::RgbImage::new(side * scale, side * scale);
        for c in 0..n {
            let (i, j) = ((c % l.cols) as u32, (c / l.cols) as u32);
            let col = if l.wet[c] {
                [60, 90, 160]
            } else if l.is(c, Spot::Houses) {
                [150, 70, 60]
            } else if l.is(c, Spot::Forest) {
                [40, 90, 40]
            } else if l.is(c, Spot::Open) {
                [200, 200, 150]
            } else {
                [120, 140, 100]
            };
            for dy in 0..scale {
                for dx in 0..scale {
                    img.put_pixel(i * scale + dx, (side - 1 - j) * scale + dy, image::Rgb(col));
                }
            }
        }
        let px = |q: [f32; 2]| ((q[0] / l.cell * scale as f32) as i32, ((side as f32 - q[1] / l.cell) * scale as f32) as i32);
        let mut dot = |q: [f32; 2], r: f32, col: [u8; 3]| {
            let (x, y) = px(q);
            let rp = (r / l.cell * scale as f32).max(1.5) as i32;
            for dy in -rp..=rp {
                for dx in -rp..=rp {
                    let d = ((dx * dx + dy * dy) as f32).sqrt();
                    if (d - rp as f32).abs() < 0.8 || rp <= 2 && d <= rp as f32 {
                        let (a, b) = (x + dx, y + dy);
                        if a >= 0 && b >= 0 && (a as u32) < img.width() && (b as u32) < img.height() {
                            img.put_pixel(a as u32, b as u32, image::Rgb(col));
                        }
                    }
                }
            }
        };
        const COLS: [[u8; 3]; 11] = [[255, 140, 0], [255, 200, 0], [120, 60, 20], [80, 80, 80], [0, 0, 0], [255, 255, 255], [230, 230, 230], [255, 120, 200], [255, 60, 60], [180, 120, 255], [255, 90, 0]];
        // A third argument `events` draws the events alone.
        let only_events = args.get(3).is_some_and(|a| a == "events");
        for t in p.territories.iter().filter(|_| !only_events && args.get(3).is_none_or(|a| a != "infected")) {
            for z in t.list.iter().flatten() {
                dot(z.at, z.r, COLS[t.kind]);
            }
        }
        for e in p.events.iter().filter(|_| args.get(3).is_none_or(|a| a != "infected")) {
            let col = match e.place {
                auto::Place::Clearing => [255, 0, 255],
                auto::Place::Shore => [0, 200, 255],
                auto::Place::Convoy | auto::Place::Police => [255, 255, 0],
                _ => [0, 0, 255],
            };
            for s in &e.spawns {
                dot(s.at, if s.group.is_some() || e.place == auto::Place::Clearing { 90.0 } else { 25.0 }, col);
            }
        }
        for z in p.infected.iter().filter(|_| args.get(3).is_some_and(|a| a == "infected")) {
            dot(z.at, z.r, if z.name.contains("Army") { [255, 0, 0] } else if z.name.contains("City") { [255, 255, 0] } else if z.name.contains("Village") { [255, 140, 0] } else { [255, 0, 255] });
        }
        for g in &p.spawns {
            for q in g.fresh.iter() {
                dot(*q, 60.0, [0, 255, 0]);
            }
            for q in g.hop.iter() {
                dot(*q, 40.0, [0, 255, 255]);
            }
        }
        img.save(out)?;
        println!("picture {out}");
    }
    Ok(())
}
