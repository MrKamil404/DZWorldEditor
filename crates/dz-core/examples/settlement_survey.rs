//! How the vanilla maps build their villages and towns: which side of each building faces the
//! road and how far it stands from it, which roads run between them and what stands round them.
//! `settlement_survey MODE [MAP.wrp...]`; without maps it reads Chernarus and Livonia on `P:\`.
//! The folder of a project of the editor will do too.
//! Modes: `kinds` (how many of each model), `front` (the side of each building to its road),
//! `roads` (the road types in towns and villages), `beside` (what stands round a model, see
//! [`beside`]), `yards` (what the things in yards lean on), `services` (what stands round shops,
//! pubs, stations and the like, and on which side), `parking` (the painted lines of car parks:
//! how far apart they lie, how long a row is and which wrecks stand between them), `blocks`
//! (terraced houses that touch: how many stand in one row and on how many sides of a block),
//! `sides` (which side of a fence looks to the road, and which of a goal to the other goal),
//! `wires` (where wires end at the poles of a map, in the axes of the pole), `town_signs`
//! (where the signs with the names of places stand: how far from the road, on which side for
//! the driver who comes in, which way they face and how far from the first houses).
use dayz_road_tool::roads::{self, PlacedPart};
use dz_core::model_info::ModelDb;
use dz_core::*;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub struct Thing {
    pub model: usize,
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
}

/// A stretch of road: its two ends, half its width and its family.
pub struct Seg {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub family: usize,
}

pub struct Map {
    pub name: String,
    pub models: Vec<String>,
    pub things: Vec<Thing>,
    pub segs: Vec<Seg>,
    pub families: Vec<String>,
    pub grid: HashMap<(i32, i32), Vec<u32>>,
    pub places: Vec<keypoints::KeyPoint>,
}

const CELL: f32 = 50.0;

fn key(x: f32, z: f32) -> (i32, i32) {
    ((x / CELL).floor() as i32, (z / CELL).floor() as i32)
}

impl Map {
    pub fn read(path: &Path, catalog: &[roads::CatalogPart]) -> anyhow::Result<Map> {
        if path.is_dir() {
            return Self::project(path, catalog);
        }
        let wrp = wrp::Wrp::parse(&std::fs::read(path)?)?;
        let mut index: HashMap<String, usize> = HashMap::new();
        let mut models: Vec<String> = Vec::new();
        let mut things = Vec::with_capacity(wrp.objects.len());
        for o in &wrp.objects {
            let model = match index.get(&o.model) {
                Some(k) => *k,
                None => {
                    models.push(objects::ObjectStore::normalize_path(&o.model));
                    index.insert(o.model.clone(), models.len() - 1);
                    models.len() - 1
                }
            };
            let m = &o.matrix;
            let (yaw, _, _, _) = objects::angles(&[[m[0], m[1], m[2]], [m[3], m[4], m[5]], [m[6], m[7], m[8]]]);
            things.push(Thing { model, x: m[9], z: m[11], yaw });
        }
        Self::from_things(path, models, things, catalog)
    }

    /// The objects of a project of the editor. Nothing is written to its folder.
    fn project(path: &Path, catalog: &[roads::CatalogPart]) -> anyhow::Result<Map> {
        let w = project::load_with(path, false)?;
        let models = w.objects.models.iter().map(|m| objects::ObjectStore::normalize_path(&m.path)).collect();
        let mut things: Vec<Thing> = w.objects.iter().map(|(_, o)| Thing { model: o.model as usize, x: o.x, z: o.z, yaw: o.yaw }).collect();
        things.retain(|t| t.x.is_finite() && t.z.is_finite());
        Self::from_things(path, models, things, catalog)
    }

    fn from_things(path: &Path, models: Vec<String>, things: Vec<Thing>, catalog: &[roads::CatalogPart]) -> anyhow::Result<Map> {
        let file = |p: &str| p.rsplit('\\').next().unwrap_or(p).to_ascii_lowercase();
        let by_file: HashMap<String, usize> = catalog.iter().enumerate().map(|(k, c)| (file(&c.path), k)).collect();
        let part_of: Vec<Option<usize>> = models.iter().map(|m| m.contains("\\roads\\").then(|| by_file.get(&file(m)).copied()).flatten()).collect();
        let (mut segs, mut families) = (Vec::new(), Vec::<String>::new());
        for t in &things {
            let Some(c) = part_of[t.model].map(|k| &catalog[k]) else { continue };
            let family = families.iter().position(|f| *f == c.family).unwrap_or_else(|| { families.push(c.family.clone()); families.len() - 1 });
            let part = PlacedPart { model: c.path.clone(), reverse: false, position: [t.x as f64, t.z as f64], rotation: t.yaw as f64 };
            let line = roads::centerline(&[part], std::slice::from_ref(c));
            segs.extend(line.windows(2).map(|s| Seg { a: s[0].map(|v| v as f32), b: s[1].map(|v| v as f32), family }));
        }
        let mut grid: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (k, s) in segs.iter().enumerate() {
            let (a, b) = (key(s.a[0].min(s.b[0]), s.a[1].min(s.b[1])), key(s.a[0].max(s.b[0]), s.a[1].max(s.b[1])));
            for i in a.0..=b.0 { for j in a.1..=b.1 { grid.entry((i, j)).or_default().push(k as u32); } }
        }
        let config = path.with_file_name("config.cpp");
        let text = std::fs::read(&config).map(|t| String::from_utf8_lossy(&t).into_owned()).unwrap_or_default();
        // The places are the classes inside `Names`.
        let names = text.find("class Names").and_then(|k| text[k..].find('{').map(|b| &text[k + b + 1..])).unwrap_or("");
        let places: Vec<_> = keypoints::parse_hpp(names).into_iter().filter(|p| !p.kind.is_empty()).collect();
        let name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Map { name, models, things, segs, families, grid, places })
    }

    /// The nearest road to a point: its distance, the point on it and its family.
    pub fn road_near(&self, p: [f32; 2], reach: i32) -> Option<(f32, [f32; 2], usize)> {
        let (i, j) = key(p[0], p[1]);
        let mut best: Option<(f32, [f32; 2], usize)> = None;
        for di in -reach..=reach {
            for dj in -reach..=reach {
                for k in self.grid.get(&(i + di, j + dj)).into_iter().flatten() {
                    let s = &self.segs[*k as usize];
                    let (dx, dz) = (s.b[0] - s.a[0], s.b[1] - s.a[1]);
                    let t = (((p[0] - s.a[0]) * dx + (p[1] - s.a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
                    let q = [s.a[0] + dx * t, s.a[1] + dz * t];
                    let d = (q[0] - p[0]).hypot(q[1] - p[1]);
                    if best.is_none_or(|b| d < b.0) { best = Some((d, q, s.family)); }
                }
            }
        }
        best
    }
}

fn median(v: &mut [f32]) -> f32 {
    if v.is_empty() { return 0.0; }
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

fn is_home(p: &str) -> bool {
    ["\\residential\\houses\\", "\\residential\\houseblocks\\", "\\residential\\tenements\\tenement_"].iter().any(|k| p.contains(k)) && !p.contains("entry") && !p.contains("ruin")
}

/// The things of a map by the square they stand in.
fn squares(m: &Map, keep: impl Fn(&str) -> bool) -> HashMap<(i32, i32), Vec<u32>> {
    let kept: Vec<bool> = m.models.iter().map(|p| keep(p)).collect();
    let mut out: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
    for (k, t) in m.things.iter().enumerate() {
        if kept[t.model] { out.entry(key(t.x, t.z)).or_default().push(k as u32); }
    }
    out
}

fn near<'a>(g: &'a HashMap<(i32, i32), Vec<u32>>, x: f32, z: f32) -> impl Iterator<Item = u32> + 'a {
    let (i, j) = key(x, z);
    (-1..=1).flat_map(move |a| (-1..=1).map(move |b| (i + a, j + b))).filter_map(move |c| g.get(&c)).flatten().copied()
}

type Attached = (String, f32, [f32; 3], f32);

/// Models that stand at the same place of a building again and again, in the building's own axes.
fn attached(maps: &[Map], db: &ModelDb) -> BTreeMap<String, Vec<Attached>> {
    // (building, thing, place in quarter metres, turn in 10 degrees) -> (count, sum of offsets)
    let mut seen: HashMap<(String, String, i32, i32, i32), (usize, [f32; 3])> = HashMap::new();
    let mut count: HashMap<String, usize> = HashMap::new();
    for m in maps {
        let g = squares(m, |p| p.contains("structures") && !p.contains("\\walls\\") && !p.contains("\\roads\\") && !p.contains("garbage"));
        for t in &m.things {
            let path = &m.models[t.model];
            if !(is_home(path) || ["\\residential\\stores", "\\residential\\schools", "\\residential\\offices", "\\residential\\medical\\", "\\residential\\police", "\\residential\\firedep"].iter().any(|k| path.contains(k))) { continue; }
            *count.entry(path.clone()).or_default() += 1;
            let info = db.get(path);
            let (hx, hz) = info.footprint();
            let (s, c) = t.yaw.to_radians().sin_cos();
            for k in near(&g, t.x, t.z) {
                let o = &m.things[k as usize];
                let (dx, dz) = (o.x - t.x, o.z - t.z);
                if (dx == 0.0 && dz == 0.0) || dx.hypot(dz) > hx.max(hz) * 1.5 + 3.0 { continue; }
                let l = [dx * c - dz * s, dx * s + dz * c];
                let turn = (o.yaw - t.yaw).rem_euclid(360.0);
                let e = seen.entry((path.clone(), m.models[o.model].clone(), (l[0] * 2.0).round() as i32, (l[1] * 2.0).round() as i32, (turn / 15.0).round() as i32 % 24)).or_default();
                e.0 += 1;
                e.1 = [e.1[0] + l[0], e.1[1] + l[1], 0.0];
            }
        }
    }
    let mut out: BTreeMap<String, Vec<Attached>> = BTreeMap::new();
    for ((b, m, _, _, r), (n, s)) in seen {
        let all = count[&b];
        if n < 4 || (n as f32) < all as f32 * 0.12 { continue; }
        out.entry(b).or_default().push((m, n as f32 / all as f32, [s[0] / n as f32, s[1] / n as f32, 0.0], r as f32 * 15.0));
    }
    for v in out.values_mut() { v.sort_by(|a, b| b.1.total_cmp(&a.1)); }
    out
}

/// What belongs to a home: per model how many homes have one, how far behind the front of the
/// house and to its side it stands, and how it is turned against the house.
fn around(maps: &[Map], db: &ModelDb) {
    #[derive(Default)]
    struct Stat { n: usize, homes: usize, deep: Vec<f32>, side: Vec<f32>, square: usize, back: usize }
    let mut stats: BTreeMap<(usize, String), Stat> = BTreeMap::new();
    let mut homes = [0usize; 2];
    for (mi, m) in maps.iter().enumerate() {
        let g = squares(m, is_home);
        let house: Vec<bool> = m.models.iter().map(|p| p.contains("\\residential\\houses\\")).collect();
        homes[mi.min(1)] += m.things.iter().filter(|t| house[t.model]).count();
        let mut last: HashMap<(u32, usize), ()> = HashMap::new();
        for t in &m.things {
            let path = &m.models[t.model];
            let plant = path.contains("\\plants");
            if is_home(path) || path.contains("\\roads\\") || !(path.contains("structures") || plant) { continue; }
            let best = near(&g, t.x, t.z).map(|k| { let h = &m.things[k as usize]; ((h.x - t.x).hypot(h.z - t.z), k) }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((d, k)) = best else { continue };
            let h = &m.things[k as usize];
            if d > 28.0 || !house[h.model] { continue; }
            let Some((rd, q, _)) = m.road_near([h.x, h.z], 1) else { continue };
            if rd > 35.0 { continue; }
            // Towards the road, and along it.
            let (ux, uz) = ((q[0] - h.x) / rd.max(0.1), (q[1] - h.z) / rd.max(0.1));
            let (dx, dz) = (t.x - h.x, t.z - h.z);
            let (front, side) = (dx * ux + dz * uz, dx * uz - dz * ux);
            let name = path.trim_start_matches("dz\\").to_string();
            let e = stats.entry((mi.min(1), name)).or_default();
            e.n += 1;
            if last.insert((k, t.model), ()).is_none() { e.homes += 1; }
            e.deep.push(-front);
            e.side.push(side.abs());
            let turn = (t.yaw - h.yaw).rem_euclid(90.0);
            if !(8.0..=82.0).contains(&turn) { e.square += 1; }
            if -front > db.get(&m.models[h.model]).footprint().1.min(4.0) { e.back += 1; }
        }
    }
    println!("homes: {} and {}", homes[0], homes[1]);
    println!("map {:<62} {:>6} {:>6} {:>6} {:>6} {:>6} {:>6}", "model", "n", "homes%", "deep", "side", "square%", "behind%");
    for ((mi, p), s) in &mut stats {
        if s.homes * 100 < homes[*mi] { continue; }
        println!("{mi}   {p:<62} {:>6} {:>6.1} {:>6.1} {:>6.1} {:>6} {:>6}", s.n, s.homes as f32 * 100.0 / homes[*mi] as f32, median(&mut s.deep), median(&mut s.side), s.square * 100 / s.n, s.back * 100 / s.n);
    }
}

/// How streets are lined: the room between neighbouring homes along one side of a road, how
/// square they stand to it, and how far fences and lamps stand from the middle of the road.
fn streets(maps: &[Map], db: &ModelDb) {
    for m in maps {
        println!("== {}", m.name);
        let g = squares(m, is_home);
        // By the kind of the place: gap between the homes, turn against the road, homes there.
        let (mut gaps, mut turns): (BTreeMap<String, Vec<f32>>, BTreeMap<String, Vec<f32>>) = Default::default();
        let mut per_place: BTreeMap<String, (String, usize, Vec<[f32; 2]>)> = BTreeMap::new();
        for t in &m.things {
            if !is_home(&m.models[t.model]) { continue; }
            let place = m.places.iter().filter(|p| keypoints::is_town(&p.kind)).map(|p| ((p.x - t.x).hypot(p.z - t.z), p)).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((far, place)) = place else { continue };
            if far > 900.0 { continue; }
            let kind = place.kind.clone();
            let e = per_place.entry(place.name.clone()).or_insert_with(|| (kind.clone(), 0, Vec::new()));
            e.1 += 1;
            e.2.push([t.x, t.z]);
            let Some((d, q, _)) = m.road_near([t.x, t.z], 1) else { continue };
            if d > 30.0 { continue; }
            let (ux, uz) = ((q[0] - t.x) / d.max(0.1), (q[1] - t.z) / d.max(0.1));
            let a = (ux.atan2(uz).to_degrees() - t.yaw).rem_euclid(90.0);
            turns.entry(kind.clone()).or_default().push(a.min(90.0 - a));
            let half = |k: u32| { let o = &m.things[k as usize]; let (hx, hz) = db.get(&m.models[o.model]).footprint(); let a = (ux.atan2(uz) - o.yaw.to_radians()).sin().abs(); hx * (1.0 - a) + hz * a };
            let own = { let (hx, hz) = db.get(&m.models[t.model]).footprint(); let a = (ux.atan2(uz) - t.yaw.to_radians()).sin().abs(); hx * (1.0 - a) + hz * a };
            // The next home to the right on the same side of the road.
            let next = near(&g, t.x, t.z).filter_map(|k| {
                let o = &m.things[k as usize];
                let (dx, dz) = (o.x - t.x, o.z - t.z);
                let (front, side) = (dx * ux + dz * uz, dx * uz - dz * ux);
                (side > 1.0 && front.abs() < 12.0).then(|| side - own - half(k))
            }).min_by(f32::total_cmp);
            if let Some(n) = next { gaps.entry(kind).or_default().push(n); }
        }
        let quart = |v: &mut Vec<f32>| { v.sort_by(f32::total_cmp); let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize]; format!("{:.1} {:.1} {:.1} {:.1} {:.1} (n {})", q(0.1), q(0.25), q(0.5), q(0.75), q(0.9), v.len()) };
        for (k, v) in &mut gaps { println!("gap between homes  {k:<12} {}", quart(v)); }
        for (k, v) in &mut turns { println!("turn off the road  {k:<12} {}", quart(v)); }
        let mut by_kind: BTreeMap<String, (Vec<f32>, Vec<f32>)> = BTreeMap::new();
        for (kind, n, pts) in per_place.values() {
            let c = [pts.iter().map(|p| p[0]).sum::<f32>() / pts.len() as f32, pts.iter().map(|p| p[1]).sum::<f32>() / pts.len() as f32];
            let mut r: Vec<f32> = pts.iter().map(|p| (p[0] - c[0]).hypot(p[1] - c[1])).collect();
            r.sort_by(f32::total_cmp);
            let e = by_kind.entry(kind.clone()).or_default();
            e.0.push(*n as f32);
            e.1.push(r[(r.len() - 1) * 9 / 10]);
        }
        for (k, (n, r)) in &mut by_kind { println!("homes in a place   {k:<12} {}", quart(n)); println!("radius (90%)       {k:<12} {}", quart(r)); }
        // Long things and lamps: distance of their middle from the road, near homes only.
        for what in ["\\walls\\wall_wood", "\\walls\\wall_vil", "\\walls\\wall_fen", "\\walls\\wall_c", "\\walls\\wall_stone", "lamp_city", "power_pole_wood1", "power_pole_wood5", "power_pole_wood6", "power_pole_conc", "misc_postbox", "garbage_bin", "garbage_container", "misc_bench", "pavement"] {
            let mut v: Vec<f32> = m.things.iter().filter(|t| m.models[t.model].contains(what) && near(&g, t.x, t.z).any(|k| { let h = &m.things[k as usize]; (h.x - t.x).hypot(h.z - t.z) < 25.0 })).filter_map(|t| m.road_near([t.x, t.z], 0).map(|r| r.0)).filter(|d| *d < 20.0).collect();
            if v.len() > 20 { println!("from the road      {what:<26} {}", quart(&mut v)); }
        }
    }
}

/// Which side of small things faces the nearest home, and the room between them and its box:
/// sheds in the yard, and what stands against the walls.
fn facing(maps: &[Map], db: &ModelDb) {
    let mut by: BTreeMap<String, (Vec<[f32; 2]>, Vec<f32>)> = BTreeMap::new();
    for m in maps {
        let g = squares(m, is_home);
        for t in &m.things {
            let path = &m.models[t.model];
            if !path.contains("structures") || is_home(path) || path.contains("\\roads\\") || path.contains("\\walls\\") || path.contains("wreck") { continue; }
            // The nearest side of a home's box, measured in the home's own axes.
            let best = near(&g, t.x, t.z).filter_map(|k| {
                let h = &m.things[k as usize];
                let i = db.get(&m.models[h.model]);
                let (s, c) = h.yaw.to_radians().sin_cos();
                let (dx, dz) = (t.x - h.x, t.z - h.z);
                let l = [dx * c - dz * s, dx * s + dz * c];
                let q = [l[0].clamp(i.min[0], i.max[0]), l[1].clamp(i.min[2], i.max[2])];
                let d = (l[0] - q[0]).hypot(l[1] - q[1]);
                // Back to the map: the way from the thing to that wall.
                let v = [q[0] - l[0], q[1] - l[1]];
                (d > 0.05 && d < 14.0).then(|| (d, [v[0] * c + v[1] * s, -v[0] * s + v[1] * c]))
            }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((d, v)) = best else { continue };
            let (s, c) = t.yaw.to_radians().sin_cos();
            let l = [(v[0] * c - v[1] * s) / d, (v[0] * s + v[1] * c) / d];
            let (hx, hz) = db.get(path).footprint();
            let e = by.entry(path.clone()).or_default();
            e.0.push(l);
            e.1.push(d - if l[1].abs() > l[0].abs() { hz } else { hx });
        }
    }
    println!("{:<70} {:>5} {:>5} {:>5} {:>5} {:>5}  room: 10% 50% 90%   size", "model", "n", "+z%", "+x%", "-z%", "-x%");
    for (p, (dirs, room)) in &mut by {
        if dirs.len() < 15 { continue; }
        let mut n = [0usize; 4];
        for d in dirs.iter() { n[if d[1].abs() >= d[0].abs() { if d[1] > 0.0 { 0 } else { 2 } } else if d[0] > 0.0 { 1 } else { 3 }] += 1; }
        room.sort_by(f32::total_cmp);
        let q = |f: f32| room[((room.len() - 1) as f32 * f) as usize];
        let pct = |k: usize| n[k] * 100 / dirs.len();
        let (hx, hz) = db.get(p).footprint();
        println!("{p:<70} {:>5} {:>5} {:>5} {:>5} {:>5}  {:>5.1} {:>5.1} {:>5.1}  {:.1}x{:.1}", dirs.len(), pct(0), pct(1), pct(2), pct(3), q(0.1), q(0.5), q(0.9), hx * 2.0, hz * 2.0);
    }
}

/// Houses built wall to wall: where the next one stands, in the axes of the first.
fn rows(maps: &[Map]) {
    let row = |p: &str| p.contains("houseblocks\\houseblock") && !p.contains("ruin");
    let mut by: BTreeMap<(String, String, i32), Vec<[f32; 2]>> = BTreeMap::new();
    for m in maps {
        let g = squares(m, row);
        for (i, t) in m.things.iter().enumerate() {
            if !row(&m.models[t.model]) { continue; }
            let (s, c) = t.yaw.to_radians().sin_cos();
            for k in near(&g, t.x, t.z) {
                if k as usize == i { continue; }
                let o = &m.things[k as usize];
                let (dx, dz) = (o.x - t.x, o.z - t.z);
                let l = [dx * c - dz * s, dx * s + dz * c];
                let turn = (o.yaw - t.yaw).rem_euclid(360.0);
                let quarter = ((turn / 90.0).round() as i32) % 4;
                if (turn - quarter as f32 * 90.0).abs() > 2.0 && turn < 358.0 { continue; }
                if l[0] < 5.0 || l[0] > 24.0 || l[1].abs() > 12.0 { continue; }
                let name = |k: usize| m.models[k].rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d").trim_start_matches("houseblock_").to_string();
                by.entry((name(t.model), name(o.model), quarter * 90)).or_default().push(l);
            }
        }
    }
    for ((a, b, turn), v) in &by {
        let mut x: Vec<f32> = v.iter().map(|l| l[0]).collect();
        let mut z: Vec<f32> = v.iter().map(|l| l[1]).collect();
        println!("{a} {b} {turn} {} {:.2} {:.2}", v.len(), median(&mut x), median(&mut z));
    }
}

/// Fences: how near their nearest home they run, and which kinds stand on the side to the road.
/// Terraced houses that share their walls: how many there are, how long the row is and how many
/// directions their fronts look in.
fn blocks(maps: &[Map], db: &ModelDb) {
    use footprint::Footprint;
    for m in maps {
        let mut houses: Vec<(Footprint, bool)> = Vec::new();
        for t in m.things.iter().filter(|t| m.models[t.model].contains("houseblock_") && !m.models[t.model].contains("ruin")) {
            let path = &m.models[t.model];
            let i = db.visual_box(path).unwrap_or_else(|| { let i = db.get(path); (i.min, i.max) });
            let (s, c) = t.yaw.to_radians().sin_cos();
            let (cx, cz) = ((i.0[0] + i.1[0]) * 0.5, (i.0[2] + i.1[2]) * 0.5);
            houses.push((Footprint::new([t.x + cx * c + cz * s, t.z - cx * s + cz * c], t.yaw, [(i.1[0] - i.0[0]) * 0.5, (i.1[2] - i.0[2]) * 0.5]), path.contains("corner")));
        }
        let mut of: Vec<usize> = (0..houses.len()).collect();
        for a in 0..houses.len() {
            for b in 0..a {
                if (houses[a].0.centre[0] - houses[b].0.centre[0]).abs() < 45.0 && houses[a].0.gap(&houses[b].0) < 0.4 {
                    let (x, y) = (of[a], of[b]);
                    of.iter_mut().filter(|o| **o == x).for_each(|o| *o = y);
                }
            }
        }
        let mut rows: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (k, o) in of.iter().enumerate() { rows.entry(*o).or_default().push(k); }
        println!("== {}: {} houses in {} rows", m.name, houses.len(), rows.len());
        let mut rows: Vec<(usize, usize, f32, usize, [f32; 2])> = rows.values().map(|r| {
            let long: f32 = r.iter().map(|k| houses[*k].0.half[0] * 2.0).sum();
            let mut ways: Vec<(f32, usize)> = Vec::new();
            for k in r.iter().filter(|k| !houses[**k].1) {
                let a = houses[*k].0.axes[1];
                let yaw = a[0].atan2(a[1]).to_degrees();
                match ways.iter_mut().find(|w| ((w.0 - yaw + 540.0).rem_euclid(360.0) - 180.0).abs() < 40.0) { Some(w) => w.1 += 1, None => ways.push((yaw, 1)) }
            }
            (r.len(), r.iter().filter(|k| houses[**k].1).count(), long, ways.len(), houses[r[0]].0.centre)
        }).collect();
        // The room between a house and the next one in the same line that it does not touch.
        let mut gaps = [0usize; 9];
        for (k, (a, _)) in houses.iter().enumerate() {
            for way in [1.0f32, -1.0] {
                let next = houses.iter().enumerate().filter(|(i, _)| *i != k).filter_map(|(_, (b, _))| {
                    let l = a.local(b.centre);
                    (l[1].abs() < 6.0 && l[0] * way > 0.0 && l[0].abs() < 80.0).then(|| a.gap(b))
                }).fold(f32::MAX, f32::min);
                let at = [0.4, 1.0, 2.0, 3.5, 6.0, 10.0, 20.0, 40.0].iter().position(|g| next < *g).unwrap_or(8);
                gaps[at] += 1;
            }
        }
        println!("gaps to the next: <0.4 {}, <1 {}, <2 {}, <3.5 {}, <6 {}, <10 {}, <20 {}, <40 {}, none {}", gaps[0], gaps[1], gaps[2], gaps[3], gaps[4], gaps[5], gaps[6], gaps[7], gaps[8]);
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        for r in &rows { println!("{:>3} houses, {} on corners, {:>4.0} m, {} sides, at {:.0} {:.0}", r.0, r.1, r.2, r.3, r.4[0], r.4[1]); }
    }
}

fn fences(maps: &[Map], db: &ModelDb) {
    for m in maps {
        let g = squares(m, is_home);
        // Family of the fence -> (front of the house, side and back, distance from the road, length)
        let mut by: BTreeMap<String, (usize, usize, Vec<f32>, f32)> = BTreeMap::new();
        for t in &m.things {
            let path = &m.models[t.model];
            if !path.contains("\\walls\\") || path.contains("pole") { continue; }
            let best = near(&g, t.x, t.z).map(|k| { let h = &m.things[k as usize]; ((h.x - t.x).hypot(h.z - t.z), k) }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((d, k)) = best else { continue };
            if d > 30.0 { continue; }
            let h = &m.things[k as usize];
            let Some((rd, q, _)) = m.road_near([h.x, h.z], 1) else { continue };
            let (ux, uz) = ((q[0] - h.x) / rd.max(0.1), (q[1] - h.z) / rd.max(0.1));
            let (hx, hz) = db.get(path).footprint();
            let len = hx.max(hz) * 2.0;
            // The way the fence runs, against the way to the road.
            let (s, c) = t.yaw.to_radians().sin_cos();
            let run = if hx > hz { [c, -s] } else { [s, c] };
            let across = (run[0] * ux + run[1] * uz).abs() < 0.5;
            let front = (t.x - h.x) * ux + (t.z - h.z) * uz;
            let stem = path.rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d");
            let family = stem.split('_').take(2).collect::<Vec<_>>().join("_");
            let e = by.entry(family).or_default();
            if across && front > 2.0 { e.0 += 1; if let Some(r) = m.road_near([t.x, t.z], 0) { e.2.push(r.0); } } else { e.1 += 1; }
            e.3 += len;
        }
        println!("== {}", m.name);
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by(|a, b| b.1.3.total_cmp(&a.1.3));
        for (f, mut e) in v.into_iter().take(45) { println!("{f:<24} front {:>5} else {:>5}  from road {:>5.1}  {:.1} km", e.0, e.1, median(&mut e.2), e.3 / 1000.0); }
    }
}

/// Which side of the fences in a town looks to the road, and which way the goals of football
/// pitches stand: per model how often its +z side faces the road, or the other goal.
fn sides(maps: &[Map], db: &ModelDb) {
    // Model -> (+z to the road, -z to the road), then (+z away from the nearest home, -z).
    let mut by: BTreeMap<String, [usize; 4]> = BTreeMap::new();
    let mut goals: BTreeMap<String, [usize; 4]> = BTreeMap::new();
    for m in maps {
        let g = squares(m, is_home);
        let gates = squares(m, |p| p.contains("football_gate") || p.contains("basket"));
        for (n, t) in m.things.iter().enumerate() {
            let path = &m.models[t.model];
            let (s, c) = t.yaw.to_radians().sin_cos();
            let local = |v: [f32; 2]| [v[0] * c - v[1] * s, v[0] * s + v[1] * c];
            if path.contains("football_gate") || path.contains("basket") {
                let other = near(&gates, t.x, t.z).filter(|k| *k as usize != n).map(|k| { let o = &m.things[k as usize]; let v = [o.x - t.x, o.z - t.z]; (v[0].hypot(v[1]), v) }).filter(|o| o.0 > 8.0).min_by(|a, b| a.0.total_cmp(&b.0));
                if let Some((_, v)) = other {
                    let l = local(v);
                    let e = goals.entry(path.clone()).or_default();
                    e[if l[1].abs() >= l[0].abs() { if l[1] > 0.0 { 0 } else { 2 } } else if l[0] > 0.0 { 1 } else { 3 }] += 1;
                }
                continue;
            }
            if !path.contains("\\walls\\") || path.contains("pole") { continue; }
            let i = db.get(path);
            let mid = [(i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5];
            let at = [t.x + mid[0] * c + mid[1] * s, t.z - mid[0] * s + mid[1] * c];
            // Only those along a road, with a home on their other side.
            let Some((d, q, _)) = m.road_near(at, 1) else { continue };
            if d > 14.0 { continue; }
            let road = local([q[0] - at[0], q[1] - at[1]]);
            if road[1].abs() < d * 0.9 { continue; }
            let home = near(&g, t.x, t.z).map(|k| { let h = &m.things[k as usize]; local([h.x - at[0], h.z - at[1]]) }).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
            let Some(h) = home.filter(|h| h[0].hypot(h[1]) < 30.0) else { continue };
            let e = by.entry(path.clone()).or_default();
            e[if road[1] > 0.0 { 0 } else { 1 }] += 1;
            if h[1] * road[1] < 0.0 { e[if road[1] > 0.0 { 2 } else { 3 }] += 1; }
        }
    }
    println!("{:<70} {:>6} {:>6}   with the home behind it {:>6} {:>6}", "fence", "+z", "-z", "+z", "-z");
    for (p, e) in by.iter().filter(|(_, e)| e[0] + e[1] >= 8) { println!("{p:<70} {:>6} {:>6} {:>30} {:>6}", e[0], e[1], e[2], e[3]); }
    println!("goals: the side to the other goal, +z +x -z -x");
    for (p, e) in &goals { println!("{p:<70} {e:?}"); }
}

/// Where wires end near the poles of a map, in the axes of the pole: right, up and to its front.
fn wires(files: &[PathBuf], db: &ModelDb) -> anyhow::Result<()> {
    for file in files.iter().filter(|f| f.is_file()) {
        let map = wrp::Wrp::parse(&std::fs::read(file)?)?;
        // From the place of the mesh a file stores to a point measured from the ground origin.
        let point = |o: &wrp::WrpObject, p: [f32; 3], c: [f32; 3]| [0, 1, 2].map(|k| o.matrix[9 + k] + (0..3).map(|a| o.matrix[a * 3 + k] * (p[a] - c[a])).sum::<f32>());
        let mut ends: HashMap<(i32, i32), Vec<([f32; 3], usize)>> = HashMap::new();
        let mut names: Vec<String> = Vec::new();
        for o in map.objects.iter().filter(|o| o.model.to_ascii_lowercase().contains("power_wire")) {
            let path = objects::ObjectStore::normalize_path(&o.model);
            let i = db.get(&path);
            let stem = path.rsplit('\\').next().unwrap_or("").to_string();
            let name = names.iter().position(|n| *n == stem).unwrap_or_else(|| { names.push(stem); names.len() - 1 });
            let (y, along_x) = (i.max[1], i.max[0] - i.min[0] > i.max[2] - i.min[2]);
            for e in [0, 1] {
                let p = if along_x { [[i.min[0], i.max[0]][e], y, 0.0] } else { [0.0, y, [i.min[2], i.max[2]][e]] };
                let p = point(o, p, i.center);
                ends.entry(key(p[0], p[2])).or_default().push((p, name));
            }
        }
        // Pole -> (count, those with wires, place in 0.1 m and wire -> count).
        type Seen = (usize, usize, HashMap<([i32; 3], usize), usize>);
        let mut by: BTreeMap<String, Seen> = BTreeMap::new();
        for o in map.objects.iter().filter(|o| o.model.to_ascii_lowercase().contains("power_pole")) {
            let path = objects::ObjectStore::normalize_path(&o.model);
            let i = db.get(&path);
            let at = point(o, [0.0; 3], i.center);
            let e = by.entry(path).or_default();
            e.0 += 1;
            let (a, b) = key(at[0], at[2]);
            let mut any = false;
            for (p, name) in (-1..=1).flat_map(|i| (-1..=1).map(move |j| (a + i, b + j))).filter_map(|k| ends.get(&k)).flatten() {
                let d = [p[0] - at[0], p[1] - at[1], p[2] - at[2]];
                if d[0].hypot(d[2]) > 2.2 || !(3.0..20.0).contains(&d[1]) { continue; }
                any = true;
                let l = [0, 1, 2].map(|a| ((0..3).map(|k| o.matrix[a * 3 + k] * d[k]).sum::<f32>() * 10.0).round() as i32);
                *e.2.entry((l, *name)).or_default() += 1;
            }
            e.1 += usize::from(any);
        }
        println!("== {}", file.display());
        for (p, (n, with, at)) in &by {
            println!("{p}  {n}, {with} with wires");
            let mut v: Vec<_> = at.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            for ((l, name), c) in v.into_iter().take(9) { println!("    {c:>5}  {:?}  {}", l.map(|v| v as f32 / 10.0), names[*name]); }
        }
    }
    Ok(())
}

/// How far apart street lamps and poles stand along the roads of towns.
fn poles(maps: &[Map]) {
    for m in maps {
        println!("== {}", m.name);
        for what in ["lamp_city1", "lamp_city2", "lamp_city3", "power_pole_wood1", "power_pole_wood5", "power_pole_wood6", "power_pole_conc1", "power_pole_conc4"] {
            let g = squares(m, |p| p.contains(what));
            let pts: Vec<u32> = g.values().flatten().copied().collect();
            let mut v: Vec<f32> = pts.iter().filter_map(|k| {
                let t = &m.things[*k as usize];
                near(&g, t.x, t.z).filter(|o| o != k).map(|o| { let o = &m.things[o as usize]; (o.x - t.x).hypot(o.z - t.z) }).filter(|d| *d > 1.0).min_by(f32::total_cmp)
            }).collect();
            v.sort_by(f32::total_cmp);
            if v.len() > 10 { println!("{what:<20} n {:>5}  next one {:.0} {:.0} {:.0} m", v.len(), v[v.len() / 10], v[v.len() / 2], v[v.len() * 9 / 10]); }
        }
    }
}

/// How roads meet: how near the end pieces of roads come to the middle of the road they join.
fn junctions(maps: &[Map]) {
    for m in maps {
        println!("== {}", m.name);
        let mut by: BTreeMap<(String, String), Vec<f32>> = BTreeMap::new();
        let mut lone = 0;
        for t in &m.things {
            let path = &m.models[t.model];
            if !path.contains("konec") { continue; }
            let own = path.rsplit('\\').next().unwrap_or("").split('_').next().unwrap_or("").to_string();
            // The nearest stretch that does not run on from this piece.
            let (i, j) = key(t.x, t.z);
            let mut best: Option<(f32, usize)> = None;
            let (s, c) = t.yaw.to_radians().sin_cos();
            for k in (-1..=1).flat_map(|a| (-1..=1).map(move |b| (i + a, j + b))).filter_map(|c| m.grid.get(&c)).flatten() {
                let g = &m.segs[*k as usize];
                let (dx, dz) = (g.b[0] - g.a[0], g.b[1] - g.a[1]);
                let len = dx.hypot(dz).max(0.01);
                // Roads running the same way are the road itself.
                if ((dx * s + dz * c) / len).abs() > 0.85 { continue; }
                let u = (((t.x - g.a[0]) * dx + (t.z - g.a[1]) * dz) / (len * len)).clamp(0.0, 1.0);
                let d = (g.a[0] + dx * u - t.x).hypot(g.a[1] + dz * u - t.z);
                if best.is_none_or(|b| d < b.0) { best = Some((d, g.family)); }
            }
            match best { Some((d, f)) if d < 9.0 => by.entry((m.families[f].clone(), own)).or_default().push(d), _ => lone += 1 }
        }
        println!("ends that join no road: {lone}");
        for ((main, side), v) in &mut by { v.sort_by(f32::total_cmp); if v.len() >= 5 { println!("{main:<14} <- {side:<14} n {:>5}  end from the middle: {:.1} {:.1} {:.1}", v.len(), v[v.len() / 10], v[v.len() / 2], v[v.len() * 9 / 10]); } }
        let kr: usize = m.things.iter().filter(|t| m.models[t.model].contains("\\kr_")).count();
        println!("crossroad pieces: {kr}");
    }
}

/// Where things of the models `b` stand round those of model `a`, in the axes of `a`: the places
/// met again and again. `BESIDE="a,reach,b,b..."`, parts of model names.
fn beside(maps: &[Map], db: &ModelDb) {
    let want = std::env::var("BESIDE").unwrap_or_default();
    let want: Vec<&str> = want.split(',').collect();
    let reach: f32 = want.get(1).and_then(|v| v.parse().ok()).unwrap_or(6.0);
    let file = |p: &str| p.rsplit('\\').next().unwrap_or(p).trim_end_matches(".p3d").to_string();
    for m in maps {
        let g = squares(m, |p| { let f = file(p); want.len() < 3 || want[2..].iter().any(|w| f.contains(w)) });
        let mut seen: HashMap<(String, i32, i32, i32), (usize, [f32; 2])> = HashMap::new();
        let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
        let (mut n, mut from_road, mut turns) = (0, Vec::new(), [0usize; 4]);
        for (i, t) in m.things.iter().enumerate() {
            if file(&m.models[t.model]) != want[0] { continue; }
            n += 1;
            let (s, c) = t.yaw.to_radians().sin_cos();
            if let Some((d, q, _)) = m.road_near([t.x, t.z], 0).filter(|r| r.0 < 15.0) {
                from_road.push(d);
                let (dx, dz) = (q[0] - t.x, q[1] - t.z);
                let l = [dx * c - dz * s, dx * s + dz * c];
                turns[if l[1].abs() > l[0].abs() { if l[1] > 0.0 { 0 } else { 2 } } else if l[0] > 0.0 { 1 } else { 3 }] += 1;
            }
            let mut near_by = std::collections::HashSet::new();
            for k in near(&g, t.x, t.z) {
                if k as usize == i { continue; }
                let o = &m.things[k as usize];
                let (dx, dz) = (o.x - t.x, o.z - t.z);
                if dx.hypot(dz) > reach { continue; }
                let l = [dx * c - dz * s, dx * s + dz * c];
                let turn = ((o.yaw - t.yaw).rem_euclid(360.0) / 15.0).round() as i32 % 24;
                let name = file(&m.models[o.model]);
                near_by.insert(name.clone());
                let e = seen.entry((name, (l[0] * 2.0).round() as i32, (l[1] * 2.0).round() as i32, turn)).or_default();
                e.0 += 1;
                e.1 = [e.1[0] + l[0], e.1[1] + l[1]];
            }
            for k in near_by { *kinds.entry(k).or_default() += 1; }
        }
        if n == 0 { continue; }
        let size = db.get(&m.models[m.models.iter().position(|p| file(p) == want[0]).unwrap()]);
        from_road.sort_by(f32::total_cmp);
        let q = |k: usize| from_road.get(from_road.len() * k / 10).copied().unwrap_or(0.0);
        println!("== {} {} n {n} box {:.2?} {:.2?} | road {} away {:.1} {:.1} {:.1}, on side +z {} +x {} -z {} -x {}", m.name, want[0], size.min, size.max, from_road.len(), q(1), q(5), q(9), turns[0], turns[1], turns[2], turns[3]);
        let mut v: Vec<_> = kinds.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1));
        println!("   near: {}", v.iter().take(14).map(|(k, c)| format!("{k} {}%", c * 100 / n)).collect::<Vec<_>>().join(", "));
        let mut v: Vec<_> = seen.into_iter().collect();
        v.sort_by(|a, b| b.1.0.cmp(&a.1.0));
        for ((k, _, _, r), (c, at)) in v.into_iter().take(9) { println!("   {c:>5} {k:<32} at {:.2} {:.2} turned {}", at[0] / c as f32, at[1] / c as f32, r * 15); }
    }
}

/// The signs with the names of places at their roads. The way out of a place is told from its
/// homes: the end of the road with fewer of them round it lies outside.
fn town_signs(maps: &[Map]) {
    for m in maps {
        println!("== {}", m.name);
        let homes: Vec<[f32; 2]> = m.things.iter().filter(|t| is_home(&m.models[t.model])).map(|t| [t.x, t.z]).collect();
        let round = |p: [f32; 2], r: f32| homes.iter().filter(|h| (h[0] - p[0]).hypot(h[1] - p[1]) < r).count();
        let signs: Vec<(&Thing, String)> = m.things.iter().filter(|t| m.models[t.model].contains("\\signs\\settlements\\")).map(|t| (t, m.models[t.model].rsplit('\\').next().unwrap_or("").replace(".p3d", ""))).collect();
        let mut per: BTreeMap<String, [usize; 2]> = BTreeMap::new();
        let mut roads: BTreeMap<(String, bool), usize> = BTreeMap::new();
        let mut sum: BTreeMap<&str, Vec<f32>> = BTreeMap::new();
        println!("{:<32} {:>8} {:>8} {:>6} {:<12} right-of-leaving faces-out first-home pair(along,across)", "sign", "x", "z", "road", "family");
        for (t, name) in &signs {
            let end = name.ends_with("_end");
            let place = name.trim_end_matches("_end").trim_end().trim_end_matches("_start").to_string();
            per.entry(place.clone()).or_default()[end as usize] += 1;
            let Some((d, q, fam)) = m.road_near([t.x, t.z], 1) else { println!("{name:<32} {:>8.0} {:>8.0} no road", t.x, t.z); continue };
            // The road runs across the way from the sign to it.
            let away = [(t.x - q[0]) / d.max(0.01), (t.z - q[1]) / d.max(0.01)];
            let mut u = [-away[1], away[0]];
            if round([t.x + u[0] * 120.0, t.z + u[1] * 120.0], 150.0) > round([t.x - u[0] * 120.0, t.z - u[1] * 120.0], 150.0) { u = [-u[0], -u[1]]; }
            let right = away[0] * u[1] - away[1] * u[0] > 0.0;
            // Which way local -Z looks, against the way out.
            let (s, c) = t.yaw.to_radians().sin_cos();
            let out = -s * u[0] - c * u[1];
            let toward_road = -s * -away[0] - c * -away[1];
            let first = homes.iter().map(|h| (h[0] - t.x).hypot(h[1] - t.z)).fold(f32::MAX, f32::min);
            let pair = signs.iter().filter(|(_, n)| n != name && n.starts_with(&place) && n.ends_with("_end") != end).map(|(o, _)| [o.x - t.x, o.z - t.z]).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1])));
            let pair = pair.map(|p| [p[0] * u[0] + p[1] * u[1], p[0] * away[0] + p[1] * away[1]]).filter(|p| p[0].hypot(p[1]) < 200.0);
            println!("{name:<32} {:>8.0} {:>8.0} {d:>6.1} {:<12} {} {out:>5.2} {toward_road:>5.2} {first:>6.0} {:?}", t.x, t.z, m.families[fam], if right { "R" } else { "L" }, pair.map(|p| p.map(|v| v.round())));
            *roads.entry((m.families[fam].clone(), end)).or_default() += 1;
            sum.entry(if end { "end off" } else { "start off" }).or_default().push(d);
            sum.entry(if end { "end right" } else { "start right" }).or_default().push(right as u8 as f32);
            sum.entry(if end { "end out" } else { "start out" }).or_default().push(out);
            sum.entry(if end { "end home" } else { "start home" }).or_default().push(first);
            if let Some(p) = pair { sum.entry(if end { "end pair along" } else { "start pair along" }).or_default().push(p[0]); }
        }
        println!("{per:?}\n{roads:?}");
        for (k, v) in &mut sum {
            v.sort_by(f32::total_cmp);
            let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize];
            println!("{k:<18} n {} | 10% {:.2} 25% {:.2} 50% {:.2} 75% {:.2} 90% {:.2} mean {:.2}", v.len(), q(0.1), q(0.25), q(0.5), q(0.75), q(0.9), v.iter().sum::<f32>() / v.len() as f32);
        }
    }
}

/// What the things in yards lean on: the gap from each to the nearest wall of a house, to the
/// nearest shed and to the nearest fence, and how often it stands square to the nearest of them.
fn yards(maps: &[Map], db: &ModelDb) {
    use footprint::Footprint;
    let print = |m: &Map, t: &Thing| {
        let i = db.get(&m.models[t.model]);
        let (cx, cz) = ((i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5);
        let (s, c) = t.yaw.to_radians().sin_cos();
        Footprint::new([t.x + cx * c + cz * s, t.z - cx * s + cz * c], t.yaw, [(i.max[0] - i.min[0]) * 0.5, (i.max[2] - i.min[2]) * 0.5])
    };
    let gap = |a: &Footprint, b: &Footprint| a.gap(b).clamp(0.0, 10.0);
    let shed = |p: &str| p.contains("\\sheds\\") || p.contains("\\garages\\") || p.contains("greenhouse");
    println!("{:<34} {:>5} | house {:>4} {:>4} {:>4} | shed {:>4} {:>4} | fence {:>4} {:>4} {:>4} | against something, square to it", "model", "n", "25%", "50%", "75%", "25%", "50%", "25%", "50%", "75%");
    let mut by: BTreeMap<String, Vec<([f32; 3], f32, usize)>> = BTreeMap::new();
    for m in maps.iter().take(1) {
        let houses = squares(m, is_home);
        let sheds = squares(m, shed);
        let walls = squares(m, |p| p.contains("\\walls\\"));
        for (i, t) in m.things.iter().enumerate() {
            let path = &m.models[t.model];
            if !["\\residential\\misc\\", "\\sheds\\", "greenhouse", "\\furniture\\", "timbers_log", "misc_"].iter().any(|k| path.contains(k)) || path.contains("tree_pavement") { continue; }
            if near(&houses, t.x, t.z).all(|k| { let h = &m.things[k as usize]; (h.x - t.x).hypot(h.z - t.z) > 26.0 }) { continue; }
            let f = print(m, t);
            let mut gaps = [10.0f32; 3];
            let mut turn = (10.0f32, 0.0f32);
            // Which of its own sides looks at the nearest wall or fence.
            let mut side = 4;
            for (k, g) in [&houses, &sheds, &walls].into_iter().enumerate() {
                for o in near(g, t.x, t.z) {
                    let o = &m.things[o as usize];
                    if std::ptr::eq(o, &m.things[i]) || (o.x - t.x).hypot(o.z - t.z) > 26.0 { continue; }
                    let d = gap(&f, &print(m, o));
                    gaps[k] = gaps[k].min(d);
                    if d < turn.0 {
                        turn = (d, (o.yaw - t.yaw).rem_euclid(90.0));
                        let other = print(m, o);
                        side = (0..4).min_by(|a, b| {
                            let at = |k: usize| { let (s, c) = (t.yaw + k as f32 * 90.0).to_radians().sin_cos(); let h = f.half[(k + 1) % 2]; Footprint::new([f.centre[0] + s * h, f.centre[1] + c * h], 0.0, [0.02, 0.02]).gap(&other) };
                            at(*a).total_cmp(&at(*b))
                        }).unwrap_or(4);
                    }
                }
            }
            by.entry(path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d").to_string()).or_default().push((gaps, turn.1, side));
        }
    }
    for (name, v) in &by {
        if v.len() < 25 { continue; }
        let q = |k: usize, at: usize| { let mut g: Vec<f32> = v.iter().map(|x| x.0[k]).collect(); g.sort_by(f32::total_cmp); g[g.len() * at / 4] };
        let close: Vec<_> = v.iter().filter(|x| x.0.iter().cloned().fold(10.0, f32::min) < 1.3).collect();
        let square = close.iter().filter(|x| x.1 < 8.0 || x.1 > 82.0).count();
        println!("{name:<34} {:>5} | house {:>4.1} {:>4.1} {:>4.1} | shed {:>4.1} {:>4.1} | fence {:>4.1} {:>4.1} {:>4.1} | {:>3}% {:>3}% sides {:?}", v.len(), q(0, 1), q(0, 2), q(0, 3), q(1, 1), q(1, 2), q(2, 1), q(2, 2), q(2, 3), close.len() * 100 / v.len(), square * 100 / close.len().max(1), [0, 1, 2, 3].map(|k| close.iter().filter(|x| x.2 == k).count() * 100 / close.len().max(1)));
    }
}

/// Car parks: rows of the lines of a football pitch laid side by side.
fn parking(maps: &[Map], db: &ModelDb) {
    let l = db.get("dz\\structures\\residential\\misc\\misc_football_line.p3d");
    println!("line {:?} {:?}", l.min, l.max);
    for m in maps {
        let lines = squares(m, |p| p.ends_with("misc_football_line.p3d"));
        let cars = squares(m, |p| p.contains("\\wrecks\\vehicles\\") && !p.contains("decal"));
        let solid = squares(m, |p| p.contains("\\residential\\") && !p.contains("\\misc\\") || p.contains("\\specific\\"));
        let mut steps: BTreeMap<i32, usize> = BTreeMap::new();
        let mut shift: BTreeMap<i32, usize> = BTreeMap::new();
        let mut seen = vec![false; m.things.len()];
        let mut rows = Vec::new();
        for v in lines.values().flatten() {
            let t = &m.things[*v as usize];
            let mut best: Option<(f32, f32)> = None;
            for o in near(&lines, t.x, t.z) {
                let o2 = &m.things[o as usize];
                let turn = (o2.yaw - t.yaw).rem_euclid(180.0);
                if o == *v || (3.0..177.0).contains(&turn) { continue; }
                let (s, c) = t.yaw.to_radians().sin_cos();
                let (dx, dz) = (o2.x - t.x, o2.z - t.z);
                let (x, z) = ((dx * c - dz * s).abs(), (dx * s + dz * c).abs());
                let (across, along) = if l.max[0] - l.min[0] > l.max[2] - l.min[2] { (z, x) } else { (x, z) };
                if across > 1.0 && along < 1.5 && best.is_none_or(|b| across < b.0) { best = Some((across, along)); }
            }
            if let Some((a, b)) = best.filter(|b| b.0 < 8.0) { *steps.entry((a * 4.0).round() as i32).or_default() += 1; *shift.entry((b * 4.0).round() as i32).or_default() += 1; }
            if seen[*v as usize] { continue; }
            // All lines within 6 m of each other are one car park.
            let mut group = vec![*v];
            seen[*v as usize] = true;
            let mut k = 0;
            while k < group.len() {
                let a = &m.things[group[k] as usize];
                for o in near(&lines, a.x, a.z).collect::<Vec<_>>() {
                    let b = &m.things[o as usize];
                    if !seen[o as usize] && (b.x - a.x).hypot(b.z - a.z) < 6.0 { seen[o as usize] = true; group.push(o); }
                }
                k += 1;
            }
            let inside: Vec<&str> = near(&cars, t.x, t.z).filter(|c| { let c = &m.things[*c as usize]; group.iter().any(|g| { let g = &m.things[*g as usize]; (g.x - c.x).hypot(g.z - c.z) < 4.0 }) }).map(|c| m.models[m.things[c as usize].model].rsplit('\\').next().unwrap_or("")).collect();
            let house = near(&solid, t.x, t.z).map(|h| { let h = &m.things[h as usize]; ((h.x - t.x).hypot(h.z - t.z), m.models[h.model].rsplit('\\').next().unwrap_or("")) }).min_by(|a, b| a.0.total_cmp(&b.0));
            rows.push((group.len(), inside, house, t.x, t.z));
        }
        println!("{}: across (quarter metres) {steps:?}\n along {shift:?}", m.name);
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        println!("{} car parks, sizes {:?}", rows.len(), rows.iter().map(|r| r.0).collect::<Vec<_>>());
        for r in rows.iter().filter(|r| r.0 >= 4).take(24) { println!("  {} lines at {:.0} {:.0}, cars {:?}, by {:?}", r.0, r.3, r.4, r.1, r.2); }
    }
    let _ = db;
}

/// What stands within 22 m of the buildings of each kind: how many per building, how many times
/// more often than round houses, how far from the building, and on which of its sides (to the
/// road, left of it, behind, right of it).
fn services(maps: &[Map], db: &ModelDb) {
    use footprint::Footprint;
    use town::*;
    let mut roles: HashMap<String, TownRole> = HashMap::new();
    for r in TownRegion::ALL {
        for s in TownSize::ALL {
            for b in TownGen::preset(r, s).buildings {
                roles.insert(objects::ObjectStore::normalize_path(&b.model), b.role);
            }
        }
    }
    let print = |m: &Map, t: &Thing| {
        let i = db.get(&m.models[t.model]);
        let (cx, cz) = ((i.min[0] + i.max[0]) * 0.5, (i.min[2] + i.max[2]) * 0.5);
        let (s, c) = t.yaw.to_radians().sin_cos();
        Footprint::new([t.x + cx * c + cz * s, t.z - cx * s + cz * c], t.yaw, [(i.max[0] - i.min[0]) * 0.5, (i.max[2] - i.min[2]) * 0.5])
    };
    let wanted = |p: &str| !["\\plants", "\\rocks", "\\roads\\", "\\walls\\", "\\power\\", "\\sheds\\"].iter().any(|k| p.contains(k)) && !roles.contains_key(p);
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    let mut found: BTreeMap<&str, BTreeMap<String, Vec<(f32, usize, f32)>>> = BTreeMap::new();
    for m in maps {
        let all = squares(m, wanted);
        for t in &m.things {
            let Some(role) = roles.get(&m.models[t.model]) else { continue };
            let role = role.name();
            *count.entry(role).or_default() += 1;
            let f = print(m, t);
            // The road it looks at.
            let road = m.segs.iter().filter(|s| (s.a[0] - f.centre[0]).hypot(s.a[1] - f.centre[1]) < 70.0).map(|s| { let q = [(s.a[0] + s.b[0]) * 0.5, (s.a[1] + s.b[1]) * 0.5]; (f.gap(&Footprint::new(q, 0.0, [0.1, 0.1])), q) }).min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, q)) = road else { continue };
            // The side of the building the road lies on.
            let ahead = (0..4).map(|k| t.yaw + k as f32 * 90.0).max_by(|a, b| { let d = |y: f32| { let (s, c) = y.to_radians().sin_cos(); (q[0] - f.centre[0]) * s + (q[1] - f.centre[1]) * c }; d(*a).total_cmp(&d(*b)) }).unwrap();
            for o in near(&all, t.x, t.z) {
                let o = &m.things[o as usize];
                let g = print(m, o);
                let d = f.gap(&g);
                if d > 22.0 || (o.x - t.x).hypot(o.z - t.z) < 0.5 { continue; }
                let to = (o.x - f.centre[0]).atan2(o.z - f.centre[1]).to_degrees();
                let side = (((to - ahead).rem_euclid(360.0) + 45.0) / 90.0) as usize % 4;
                found.entry(role).or_default().entry(m.models[o.model].rsplit('\\').next().unwrap_or("").trim_end_matches(".p3d").to_string()).or_default().push((d, side, (o.yaw - ahead).rem_euclid(180.0)));
            }
        }
    }
    let homes = found.get("House").cloned().unwrap_or_default();
    let base = |n: &str| homes.get(n).map_or(0.0, |v| v.len() as f32) / count.get("House").copied().unwrap_or(1).max(1) as f32;
    for (role, models) in &found {
        if *role == "House" { continue; }
        let n = count[role] as f32;
        println!("== {role}: {n} buildings");
        let mut list: Vec<_> = models.iter().filter(|(k, v)| v.len() >= 4 && v.len() as f32 / n > 0.05 && v.len() as f32 / n > 2.5 * base(k)).collect();
        list.sort_by(|a, b| b.1.len().cmp(&a.1.len()));
        for (k, v) in list.into_iter().take(26) {
            let mut d: Vec<f32> = v.iter().map(|x| x.0).collect();
            d.sort_by(f32::total_cmp);
            let square = v.iter().filter(|x| { let r = x.2 % 90.0; !(8.0..=82.0).contains(&r) }).count();
            println!("  {k:<36} {:>5.2} each  x{:<5.1} {:>4.1} m  sides {:?}  square {}%", v.len() as f32 / n, v.len() as f32 / n / base(k).max(0.001), d[d.len() / 2], [0, 1, 2, 3].map(|s| v.iter().filter(|x| x.1 == s).count() * 100 / v.len()), square * 100 / v.len());
        }
    }
}

/// Which surface of the mask lies in front of, beside and behind homes, and beside the roads
/// that run past them.
fn ground(maps: &[Map], db: &ModelDb, files: &[PathBuf]) -> anyhow::Result<()> {
    for (m, file) in maps.iter().zip(files) {
        let w = import::import_wrp(file, None, db, &Job::default())?;
        let size = w.meta.size_m();
        let tex = |x: f32, z: f32| w.layers.get(w.mask.sample(x, z, size) as usize).map(|l| surfaces::layer_stem(&l.texture)).unwrap_or_default();
        let mut by: BTreeMap<(String, &'static str), HashMap<String, usize>> = BTreeMap::new();
        for t in &m.things {
            let path = &m.models[t.model];
            if !is_home(path) { continue; }
            let kind = if path.contains("houseblock") { "houseblock" } else if path.contains("tenement") { "tenement" } else { "house" };
            let info = db.get(path);
            let (hx, hz) = info.footprint();
            let Some((d, q, _)) = m.road_near([t.x, t.z], 1) else { continue };
            if d > 40.0 { continue; }
            let (ux, uz) = ((q[0] - t.x) / d.max(0.1), (q[1] - t.z) / d.max(0.1));
            let r = hx.max(hz);
            let mut put = |name: &'static str, x: f32, z: f32| *by.entry((kind.to_string(), name)).or_default().entry(tex(x, z)).or_default() += 1;
            put("0 road", q[0], q[1]);
            put("1 road edge", q[0] - ux * 5.0, q[1] - uz * 5.0);
            put("2 under", t.x, t.z);
            for s in [-1.0f32, 1.0] { put("3 beside", t.x + uz * s * (r + 3.0), t.z - ux * s * (r + 3.0)); }
            put("4 behind 4", t.x - ux * (r + 4.0), t.z - uz * (r + 4.0));
            put("5 behind 12", t.x - ux * (r + 12.0), t.z - uz * (r + 12.0));
            put("6 behind 25", t.x - ux * (r + 25.0), t.z - uz * (r + 25.0));
        }
        println!("== {}", m.name);
        for ((kind, place), counts) in by {
            let total: usize = counts.values().sum();
            let mut v: Vec<(String, usize)> = counts.into_iter().collect();
            v.sort_by(|a, b| b.1.cmp(&a.1));
            println!("{kind:<11} {place:<12} {total:>5}  {}", v.iter().take(5).map(|(t, n)| format!("{t} {:.0}%", *n as f32 * 100.0 / total as f32)).collect::<Vec<_>>().join(", "));
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let mode = args.next().unwrap_or_else(|| "kinds".into());
    let mut maps: Vec<PathBuf> = args.map(PathBuf::from).collect();
    if maps.is_empty() {
        maps = vec![r"P:\DZ\worlds\chernarusplus\world\ChernarusPlus.wrp".into(), r"P:\DZ\worlds\enoch\world\enoch.wrp".into()];
    }
    let catalog = gen::vanilla_road_catalog(Path::new("P:\\"));
    let db = ModelDb::new("P:\\");
    let files = maps;
    let maps: Vec<Map> = std::thread::scope(|s| {
        let runs: Vec<_> = files.iter().map(|p| { let c = &catalog; s.spawn(move || Map::read(p, c)) }).collect();
        runs.into_iter().map(|r| r.join().expect("a map was not read")).collect::<anyhow::Result<Vec<_>>>()
    })?;
    match mode.as_str() {
        "ground" => ground(&maps, &db, &files)?,
        "kinds" => {
            for m in &maps {
                println!("== {} {} objects, {} road stretches, {} places", m.name, m.things.len(), m.segs.len(), m.places.len());
                let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
                for t in &m.things { *counts.entry(&m.models[t.model]).or_default() += 1; }
                for (p, n) in counts.iter().filter(|(p, _)| p.contains("structures")) { println!("{n:>6} {p}"); }
            }
        }
        // Every object that is no plant or rock, with the size of what can be seen of it.
        "list" => {
            for m in &maps {
                for t in m.things.iter().filter(|t| !m.models[t.model].contains("\\plants") && !m.models[t.model].contains("\\rocks")) {
                    let p = &m.models[t.model];
                    let (a, b) = db.visual_box(p).unwrap_or_else(|| { let i = db.get(p); (i.min, i.max) });
                    println!("{p}\t{:.2}\t{:.2}\t{:.1}\t{:.2}\t{:.2}\t{:.2}\t{:.2}", t.x, t.z, t.yaw, a[0], a[2], b[0], b[2]);
                }
            }
        }
        "places" => {
            for m in &maps {
                println!("== {}", m.name);
                for p in &m.places { println!("{} | {} | {} | {:.0} {:.0}", p.name, p.kind, p.text, p.x, p.z); }
            }
        }
        "roads" => {
            for m in &maps {
                println!("== {}", m.name);
                let mut by: BTreeMap<(String, String), f32> = BTreeMap::new();
                for s in &m.segs {
                    let mid = [(s.a[0] + s.b[0]) * 0.5, (s.a[1] + s.b[1]) * 0.5];
                    let near = m.places.iter().filter(|p| keypoints::is_town(&p.kind)).map(|p| ((p.x - mid[0]).hypot(p.z - mid[1]), p)).min_by(|a, b| a.0.total_cmp(&b.0));
                    let kind = match near { Some((d, p)) if d < if p.kind.contains("Village") { 250.0 } else { 500.0 } => p.kind.clone(), _ => "country".into() };
                    *by.entry((kind, m.families[s.family].clone())).or_default() += (s.b[0] - s.a[0]).hypot(s.b[1] - s.a[1]);
                }
                for ((k, f), l) in by { println!("{k:<14} {f:<24} {:.1} km", l / 1000.0); }
            }
        }
        "front" => {
            // Per model: which local side faces the nearest road (0 +z, 1 +x, 2 -z, 3 -x), and
            // the room between that face and the middle of the road.
            let mut by: BTreeMap<String, (Vec<[f32; 2]>, Vec<f32>, usize)> = BTreeMap::new();
            for m in &maps {
                let keep: Vec<bool> = m.models.iter().map(|p| p.contains("structures") && !p.contains("\\roads\\") && !p.contains("\\walls\\") && !p.contains("furniture") && !p.contains("wrecks")).collect();
                for t in &m.things {
                    if !keep[t.model] { continue; }
                    let e = by.entry(m.models[t.model].clone()).or_default();
                    e.2 += 1;
                    let info = db.get(&m.models[t.model]);
                    let (hx, hz) = info.footprint();
                    let (cx, cz) = ((info.min[0] + info.max[0]) * 0.5, (info.min[2] + info.max[2]) * 0.5);
                    let (s, c) = t.yaw.to_radians().sin_cos();
                    let mid = [t.x + cx * c + cz * s, t.z - cx * s + cz * c];
                    let Some((d, q, _)) = m.road_near(mid, 1) else { continue };
                    if d > hx.max(hz) + 25.0 { continue; }
                    let (dx, dz) = (q[0] - mid[0], q[1] - mid[1]);
                    let local = [dx * c - dz * s, dx * s + dz * c];
                    e.0.push([local[0] / d.max(0.01), local[1] / d.max(0.01)]);
                    let side = if local[0].abs() / hx > local[1].abs() / hz { local[0].abs() - hx } else { local[1].abs() - hz };
                    e.1.push(side);
                }
            }
            println!("{:<78} {:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6} {:>13}", "model", "all", "road", "+z%", "+x%", "-z%", "-x%", "back", "size");
            for (p, (dirs, backs, all)) in &mut by {
                if *all < 3 { continue; }
                let mut n = [0usize; 4];
                for d in dirs.iter() { n[if d[1].abs() >= d[0].abs() { if d[1] > 0.0 { 0 } else { 2 } } else if d[0] > 0.0 { 1 } else { 3 }] += 1; }
                let pct = |k: usize| n[k] * 100 / dirs.len().max(1);
                let (hx, hz) = db.get(p).footprint();
                println!("{p:<78} {all:>5} {:>5} {:>5} {:>5} {:>5} {:>5} {:>6.1} {:>6.1}x{:<6.1}", dirs.len(), pct(0), pct(1), pct(2), pct(3), median(backs), hx * 2.0, hz * 2.0);
            }
        }
        "attached" => {
            // What stands at one fixed place of a building: entrances of flats, meters, lamps.
            for (p, v) in attached(&maps, &db) {
                for a in v { println!("{p} | {} | {:.0}% | {:.2} {:.2} {:.2} | {:.0}", a.0, a.1 * 100.0, a.2[0], a.2[1], a.2[2], a.3); }
            }
        }
        "around" => around(&maps, &db),
        "streets" => streets(&maps, &db),
        "junctions" => junctions(&maps),
        "facing" => facing(&maps, &db),
        "rows" => rows(&maps),
        "blocks" => blocks(&maps, &db),
        "fences" => fences(&maps, &db),
        "poles" => poles(&maps),
        "sides" => sides(&maps, &db),
        "wires" => wires(&files, &db)?,
        "beside" => beside(&maps, &db),
        "yards" => yards(&maps, &db),
        "services" => services(&maps, &db),
        "town_signs" => town_signs(&maps),
        "parking" => parking(&maps, &db),
        _ => anyhow::bail!("Unknown mode {mode}"),
    }
    Ok(())
}
