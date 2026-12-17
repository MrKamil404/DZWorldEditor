//! Measures the rivers and streams of the game's maps, to build the River generator on: the
//! water models and how they are joined, the bed under them, the surfaces and objects along
//! the banks, what stands where a river crosses a road, and how winding the courses are.
//! Reads the worlds on the work drive and writes nothing:
//! `rivers_survey [WORLD...]` (default `chernarusplus enoch`).
//!
//! The water of each model (its roadway LOD, which is the water surface) is drawn into a grid
//! of 1 m cells with its height, so the shore is where the water really ends, whatever the
//! pieces look like: the straight and bent pieces of Chernarus or the tiles of Livonia.
use dz_core::objects::{rotation, Obj, FLAG_ABSOLUTE};
use dz_core::world::World;
use dz_core::*;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::Path;

/// What kind of water a model is, or `None` for anything else.
fn family(path: &str) -> Option<&'static str> {
    let p = path.to_ascii_lowercase();
    if p.contains("\\water\\streams\\river_") {
        Some("chernarus river")
    } else if p.contains("\\water\\streams\\stream_") {
        Some("chernarus stream")
    } else if p.contains("\\water\\streambed\\streambed_") {
        Some("streambed")
    } else if p.contains("\\water_bliss\\river\\") {
        Some("livonia river")
    } else {
        None
    }
}

fn stem(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d").to_ascii_lowercase()
}

/// Model names with their numbers taken off, so the 800 river pieces of Livonia count as one.
fn kind(path: &str) -> String {
    stem(path).trim_end_matches(|c: char| c.is_ascii_digit() || c == '_').to_string()
}

fn quantiles(v: &mut [f32]) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(|a, b| a.total_cmp(b));
    let q = |f: f32| v[((v.len() - 1) as f32 * f) as usize];
    format!("p10 {:.1} median {:.1} p90 {:.1} (n {})", q(0.1), q(0.5), q(0.9), v.len())
}

fn layer_at(w: &World, x: f32, z: f32) -> Option<usize> {
    let size = w.meta.size_m();
    let (mw, mh) = (w.mask.width, w.mask.height);
    if x < 0.0 || z < 0.0 || x >= size || z >= size || mw == 0 {
        return None;
    }
    let px = ((x / size * mw as f32) as usize).min(mw - 1);
    let py = (((1.0 - z / size) * mh as f32) as usize).min(mh - 1);
    Some(w.mask.data[py * mw + px] as usize)
}

/// Triangles of the water surface of a model, in model coordinates.
fn water_triangles(root: &Path, model: &str, cache: &mut HashMap<String, Vec<[[f32; 3]; 3]>>) -> Vec<[[f32; 3]; 3]> {
    if let Some(t) = cache.get(model) {
        return t.clone();
    }
    let tris = std::fs::read(root.join(model)).ok().and_then(|b| forest_core::odol::read(&b, |_, r| r > 2.9e15 && r < 3.1e15).ok()).and_then(|l| l.into_iter().next()).map(|lod| {
        let mut out = Vec::new();
        for (f, face) in lod.faces.iter().enumerate() {
            // Only the water of a stream bed, not its stones.
            let tex = lod.face_textures.get(f).and_then(|t| lod.textures.get(*t as usize)).map(|t| t.to_ascii_lowercase()).unwrap_or_default();
            if !tex.is_empty() && !tex.contains("water") {
                continue;
            }
            let v = |i: usize| lod.vertices[face[i] as usize];
            for k in 1..face.len() - 1 {
                out.push([v(0), v(k), v(k + 1)]);
            }
        }
        out
    }).unwrap_or_default();
    cache.insert(model.to_string(), tris.clone());
    tris
}

type Cell = (i32, i32);

/// Water cells of 1 m with the height of the water, for one family.
fn draw(w: &World, root: &Path, objs: &[&Obj], cache: &mut HashMap<String, Vec<[[f32; 3]; 3]>>, info: &model_info::ModelDb) -> HashMap<Cell, f32> {
    let mut cells = HashMap::new();
    for o in objs {
        let path = &w.objects.models[o.model as usize].path;
        let c = info.get(path).center;
        let m = rotation(o.yaw, o.pitch, o.roll, o.scale);
        let base = if o.flags & FLAG_ABSOLUTE != 0 { o.elevation } else { w.height.sample(o.x, o.z) + o.elevation };
        let at = |v: [f32; 3]| {
            let v = [v[0] + c[0], v[1] + c[1], v[2] + c[2]];
            let k = |k: usize| m[0][k] * v[0] + m[1][k] * v[1] + m[2][k] * v[2];
            [o.x + k(0), base + k(1), o.z + k(2)]
        };
        for t in water_triangles(root, path, cache) {
            let [a, b, cc] = t.map(at);
            let (x0, x1) = (a[0].min(b[0]).min(cc[0]).floor() as i32, a[0].max(b[0]).max(cc[0]).ceil() as i32);
            let (z0, z1) = (a[2].min(b[2]).min(cc[2]).floor() as i32, a[2].max(b[2]).max(cc[2]).ceil() as i32);
            let d = (b[0] - a[0]) * (cc[2] - a[2]) - (cc[0] - a[0]) * (b[2] - a[2]);
            if d.abs() < 1e-6 {
                continue;
            }
            for x in x0..=x1 {
                for z in z0..=z1 {
                    let (px, pz) = (x as f32 + 0.5, z as f32 + 0.5);
                    let l1 = ((b[0] - px) * (cc[2] - pz) - (cc[0] - px) * (b[2] - pz)) / d;
                    let l2 = ((cc[0] - px) * (a[2] - pz) - (a[0] - px) * (cc[2] - pz)) / d;
                    let l3 = 1.0 - l1 - l2;
                    if l1 >= -1e-4 && l2 >= -1e-4 && l3 >= -1e-4 {
                        let y = l1 * a[1] + l2 * b[1] + l3 * cc[1];
                        let e = cells.entry((x, z)).or_insert(y);
                        *e = e.max(y);
                    }
                }
            }
        }
    }
    cells
}

const N8: [(i32, i32, f32); 8] = [(1, 0, 1.0), (-1, 0, 1.0), (0, 1, 1.0), (0, -1, 1.0), (1, 1, 1.414), (-1, 1, 1.414), (1, -1, 1.414), (-1, -1, 1.414)];

/// Distance from the shore, by a front over the cells: into the water within `water`, or
/// out over land up to `reach` metres. Land cells carry the height of the nearest water.
fn spread(water: &HashMap<Cell, f32>, inside: bool, reach: f32) -> HashMap<Cell, (f32, f32)> {
    let mut out: HashMap<Cell, (f32, f32)> = HashMap::new();
    let mut queue = VecDeque::new();
    for (&(x, z), &level) in water {
        let shore = N8[..4].iter().any(|(dx, dz, _)| !water.contains_key(&(x + dx, z + dz)));
        if shore {
            if inside {
                out.insert((x, z), (0.5, level));
                queue.push_back((x, z));
            } else {
                for (dx, dz, step) in N8 {
                    let n = (x + dx, z + dz);
                    if !water.contains_key(&n) && out.get(&n).is_none_or(|v| v.0 > step * 0.5) {
                        out.insert(n, (step * 0.5, level));
                        queue.push_back(n);
                    }
                }
            }
        }
    }
    while let Some(c) = queue.pop_front() {
        let (d, level) = out[&c];
        for (dx, dz, step) in N8 {
            let n = (c.0 + dx, c.1 + dz);
            let nd = d + step;
            if nd > reach || water.contains_key(&n) != inside {
                continue;
            }
            if out.get(&n).is_none_or(|v| v.0 > nd + 1e-3) {
                out.insert(n, (nd, level));
                queue.push_back(n);
            }
        }
    }
    out
}

const BANDS: [f32; 5] = [0.0, 2.0, 6.0, 15.0, 30.0];
fn band(d: f32) -> Option<usize> {
    (0..4).find(|b| d >= BANDS[*b] && d < BANDS[b + 1])
}

/// Courses of small pieces joined end to end: how winding and how steep.
fn courses(w: &World, objs: &[&Obj]) -> (Vec<f32>, Vec<f32>, Vec<[f32; 2]>) {
    let pts: Vec<([f32; 2], f32)> = objs.iter().map(|o| ([o.x, o.z], if o.flags & FLAG_ABSOLUTE != 0 { o.elevation } else { w.height.sample(o.x, o.z) + o.elevation })).collect();
    let mut seen = vec![false; pts.len()];
    let (mut winding, mut drop, mut starts) = (Vec::new(), Vec::new(), Vec::new());
    for s in 0..pts.len() {
        if seen[s] {
            continue;
        }
        let mut group = vec![s];
        seen[s] = true;
        let mut k = 0;
        while k < group.len() {
            let p = pts[group[k]].0;
            for j in 0..pts.len() {
                if !seen[j] && (pts[j].0[0] - p[0]).hypot(pts[j].0[1] - p[1]) < 30.0 {
                    seen[j] = true;
                    group.push(j);
                }
            }
            k += 1;
        }
        if group.len() < 12 {
            continue;
        }
        let far = |from: usize| *group.iter().max_by(|a, b| {
            let d = |i: &usize| (pts[*i].0[0] - pts[from].0[0]).hypot(pts[*i].0[1] - pts[from].0[1]);
            d(a).total_cmp(&d(b))
        }).unwrap();
        let (a, b) = (far(s), far(far(s)));
        let mut order = vec![a];
        let mut left: HashSet<usize> = group.iter().copied().filter(|i| *i != a).collect();
        let mut length = 0.0;
        while !left.is_empty() {
            let last = pts[*order.last().unwrap()].0;
            let next = *left.iter().min_by(|x, y| {
                let d = |i: &usize| (pts[*i].0[0] - last[0]).hypot(pts[*i].0[1] - last[1]);
                d(x).total_cmp(&d(y))
            }).unwrap();
            length += (pts[next].0[0] - last[0]).hypot(pts[next].0[1] - last[1]);
            left.remove(&next);
            order.push(next);
        }
        let chord = (pts[a].0[0] - pts[b].0[0]).hypot(pts[a].0[1] - pts[b].0[1]);
        if length > 300.0 && chord > 50.0 {
            winding.push(length / chord);
            drop.push((pts[a].1 - pts[b].1).abs() / length * 100.0);
            starts.push(if pts[a].1 > pts[b].1 { pts[a].0 } else { pts[b].0 });
        }
    }
    (winding, drop, starts)
}

fn survey(name: &str, root: &Path) -> anyhow::Result<()> {
    let game = game_map::find(root).into_iter().find(|g| g.world.eq_ignore_ascii_case(name)).ok_or_else(|| anyhow::anyhow!("no world {name}"))?;
    let db = model_info::ModelDb::new(root.to_path_buf());
    let job = Job::default();
    let t = std::time::Instant::now();
    let w = game_map::open(&game, root, &db, &job)?;
    let size = w.meta.size_m();
    println!("\n=== {} ({} m, height cell {} m, mask {} px, {} objects, read in {:?})", game.title(), size, w.height.cell, w.mask.width, w.objects.len(), t.elapsed());
    let path = |o: &Obj| w.objects.models[o.model as usize].path.clone();
    let all: Vec<&Obj> = w.objects.iter().map(|(_, o)| o).collect();
    let mut by_family: BTreeMap<&str, Vec<&Obj>> = BTreeMap::new();
    for o in &all {
        if let Some(f) = family(&path(o)) {
            by_family.entry(f).or_default().push(o);
        }
    }
    let wet = analysis::wetness(&w.height, w.meta.sea_level);
    let wet_at = |p: [f32; 2]| {
        let (i, j) = ((p[0] / w.height.cell) as usize, (p[1] / w.height.cell) as usize);
        wet.get(j.min(w.height.rows - 1) * w.height.cols + i.min(w.height.cols - 1)).copied().unwrap_or(0.0)
    };
    let is_road = |p: &str| { let p = p.to_ascii_lowercase(); p.contains("\\roads\\") || p.contains("\\roads_bliss\\") || p.contains("\\roads_sakhal\\") };
    let mut cache = HashMap::new();
    for (fam, objs) in &by_family {
        let mut models: BTreeMap<String, usize> = BTreeMap::new();
        for o in objs {
            *models.entry(kind(&path(o))).or_default() += 1;
        }
        let water = draw(&w, root, objs, &mut cache, &db);
        let inside = spread(&water, true, 200.0);
        let land = spread(&water, false, 30.0);
        // The middle of the water: cells no nearer the shore than any cell round them.
        let mut width = Vec::new();
        for (&(x, z), &(d, _)) in &inside {
            if N8.iter().all(|(dx, dz, _)| inside.get(&(x + dx, z + dz)).is_none_or(|v| v.0 <= d + 1e-3)) {
                width.push(d * 2.0);
            }
        }
        let length_km = width.len() as f32 / 1000.0;
        let mut depth: Vec<f32> = water.iter().map(|(&(x, z), &level)| level - w.height.sample(x as f32 + 0.5, z as f32 + 0.5)).collect();
        let (mut rise5, mut rise15) = (Vec::new(), Vec::new());
        let mut surfaces: BTreeMap<usize, BTreeMap<String, usize>> = BTreeMap::new();
        for (&(x, z), &(d, level)) in &land {
            let (px, pz) = (x as f32 + 0.5, z as f32 + 0.5);
            let rise = w.height.sample(px, pz) - level;
            if (4.5..5.5).contains(&d) {
                rise5.push(rise);
            }
            if (14.5..15.5).contains(&d) {
                rise15.push(rise);
            }
            if let (Some(b), Some(l)) = (band(d), layer_at(&w, px, pz)) {
                *surfaces.entry(b).or_default().entry(w.layers.get(l).map(|l| l.name.clone()).unwrap_or_default()).or_default() += 1;
            }
        }
        // What stands along the banks, and where a road crosses the water.
        let mut objects: BTreeMap<String, [usize; 4]> = BTreeMap::new();
        let mut crossing_cells: HashSet<Cell> = HashSet::new();
        for o in &all {
            let p = path(o);
            if family(&p).is_some() {
                continue;
            }
            let c = (o.x.floor() as i32, o.z.floor() as i32);
            let d = if water.contains_key(&c) { Some(0.0) } else { land.get(&c).map(|v| v.0) };
            let Some(d) = d else { continue };
            if let Some(b) = band(d) {
                objects.entry(kind(&p)).or_insert([0; 4])[b] += 1;
            }
            if is_road(&p) && d < 4.0 {
                crossing_cells.insert((c.0 / 40, c.1 / 40));
            }
        }
        let mut at_crossings: BTreeMap<String, usize> = BTreeMap::new();
        for o in &all {
            let p = path(o);
            let c = ((o.x / 40.0).floor() as i32, (o.z / 40.0).floor() as i32);
            if crossing_cells.contains(&c) && family(&p).is_none() && !dz_core::check::is_plant(&p) && !is_road(&p) {
                *at_crossings.entry(kind(&p)).or_default() += 1;
            }
        }
        println!("\n--- {fam}: {} models, {} m² of water, about {:.1} km of course", objs.len(), water.len(), length_km);
        let mut m: Vec<_> = models.iter().collect();
        m.sort_by(|a, b| b.1.cmp(a.1));
        println!("models: {}", m.iter().take(16).map(|(m, n)| format!("{m} {n}")).collect::<Vec<_>>().join(", "));
        if objs.len() >= 12 && !fam.starts_with("livonia") {
            let (mut winding, mut drop, starts) = courses(&w, objs);
            let mut start_wet: Vec<f32> = starts.iter().map(|p| wet_at(*p)).collect();
            println!("winding (length / chord, courses over 300 m): {}", quantiles(&mut winding));
            println!("drop m per 100 m: {}", quantiles(&mut drop));
            println!("wetness where they start: {}", quantiles(&mut start_wet));
        }
        println!("width of the water m: {}", quantiles(&mut width));
        println!("depth of the water over the ground m: {}", quantiles(&mut depth));
        println!("ground 5 m from the water, above it m: {}", quantiles(&mut rise5));
        println!("ground 15 m from the water, above it m: {}", quantiles(&mut rise15));
        for (b, list) in &surfaces {
            let total: usize = list.values().sum();
            let mut v: Vec<_> = list.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            println!("surfaces {}-{} m from the water: {}", BANDS[*b], BANDS[b + 1], v.iter().take(6).map(|(n, c)| format!("{n} {:.0}%", **c as f32 * 100.0 / total as f32)).collect::<Vec<_>>().join(", "));
        }
        let km = length_km.max(0.01);
        let mut objs: Vec<_> = objects.iter().collect();
        objs.sort_by_key(|(_, n)| std::cmp::Reverse(n.iter().sum::<usize>()));
        println!("objects per km of course, by band 0-2 / 2-6 / 6-15 / 15-30 m from the water:");
        for (m, n) in objs.iter().take(30) {
            println!("  {m:40} {:6.1} {:6.1} {:6.1} {:6.1}", n[0] as f32 / km, n[1] as f32 / km, n[2] as f32 / km, n[3] as f32 / km);
        }
        let mut at: Vec<_> = at_crossings.iter().collect();
        at.sort_by(|a, b| b.1.cmp(a.1));
        println!("crossings of roads (40 m cells): {}; what stands there: {}", crossing_cells.len(), at.iter().take(18).map(|(m, n)| format!("{m} {n}")).collect::<Vec<_>>().join(", "));
    }
    Ok(())
}

/// The water models themselves: LODs, size, textures and materials.
fn models(root: &Path) -> anyhow::Result<()> {
    println!("\n=== water models");
    for m in [r"dz\water\streams\river_24_24.p3d", r"dz\water\streams\stream_14_24.p3d", r"dz\water\streams\stream_14_24_L30.p3d", r"dz\water\streambed\streambed_moss_long_straight.p3d", r"dz\water_bliss\river\enoch_river_0.p3d", r"dz\water_bliss\river\enoch_river_100.p3d", r"dz\water_bliss\river\enoch_river_400.p3d"] {
        let b = std::fs::read(root.join(m))?;
        let lods = forest_core::odol::read(&b, |_, _| true)?;
        println!("\n{m}: {} LODs", lods.len());
        for l in &lods {
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            for v in &l.vertices {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
            if l.vertices.is_empty() {
                (lo, hi) = ([0.0; 3], [0.0; 3]);
            }
            let sel: Vec<&str> = l.selections.iter().map(|s| s.0.as_str()).take(6).collect();
            let mats: Vec<&str> = l.materials.iter().map(|m| m.name.as_str()).take(3).collect();
            println!("  LOD {:e}: {} vertices, {} faces, x {:.1}..{:.1} y {:.2}..{:.2} z {:.1}..{:.1}, uv {:?}, textures {:?}, materials {:?}, selections {:?}",
                l.resolution, l.vertices.len(), l.faces.len(), lo[0], hi[0], lo[1], hi[1], lo[2], hi[2], l.uvs.iter().take(4).collect::<Vec<_>>(), l.textures.iter().take(3).collect::<Vec<_>>(), mats, sel);
        }
    }
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let root = build::detect().work_drive;
    let mut worlds: Vec<String> = std::env::args().skip(1).collect();
    if worlds.is_empty() {
        worlds = vec!["chernarusplus".into(), "enoch".into()];
    }
    if let Err(e) = models(&root) {
        println!("models: {e:#}");
    }
    for name in &worlds {
        survey(name, &root)?;
    }
    Ok(())
}
