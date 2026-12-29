//! What the map check can put right by itself.
use crate::check::{contains, is_house};
use crate::model_info::{shown_lift, ModelDb, ModelInfo};
use crate::objects::{Obj, ObjectStore, FLAG_UNDERGROUND};
use crate::world::World;
use std::collections::{BTreeMap, HashSet};

/// Height of what an object stands on.
fn bottom(o: &Obj, info: &ModelInfo, w: &World) -> f32 {
    ObjectStore::origin_y(o, &w.height) + shown_lift(o, info, &w.height) + info.bottom() * o.scale
}

/// Lets the objects `ids` down onto the ground, with what stands in and on them. Gives each
/// object that moves as it was and as it should be.
///
/// What the tools may not change stays, as do the pieces of roads, and objects over a building or
/// the sea, which would end up inside it.
pub fn drop_to_ground(w: &World, db: &ModelDb, ids: &[u32]) -> Vec<(u32, Obj, Obj)> {
    let dropped: HashSet<u32> = ids.iter().copied().collect();
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    let free = |id: u32, o: &Obj| w.object_interactive(o) && !roads.contains(&id);
    let mut moved: BTreeMap<u32, (Obj, f32)> = BTreeMap::new();
    for &id in ids {
        let Some(o) = w.objects.get(id).filter(|o| free(id, o)) else { continue };
        let info = db.get(w.objects.model_path(o));
        // The walls of a house and the roots of a tree reach under its origin, which is then what
        // belongs on the ground.
        let from = bottom(o, &info, w);
        let sunk = if info.contact_count > 0 { 0.0 } else { info.min[1].min(0.0) * o.scale };
        let down = from - sunk - w.height.sample(o.x, o.z);
        if !info.known || w.height.sample(o.x, o.z) < w.meta.sea_level || from <= w.height.sample(o.x, o.z) + 0.01 {
            continue;
        }
        let top = ObjectStore::origin_y(o, &w.height) + info.max[1] * o.scale;
        // Far enough for the widest halls below.
        let (hx, hz) = info.footprint();
        let reach = hx.hypot(hz) * o.scale + 60.0;
        let mut riders = Vec::new();
        let mut over_house = false;
        w.objects.for_each_in(o.x - reach, o.z - reach, o.x + reach, o.z + reach, |other, p| {
            if dropped.contains(&other) {
                return;
            }
            let path = w.objects.model_path(p);
            let i = db.get(path);
            if !i.known {
                return;
            }
            let foot = bottom(p, &i, w);
            if foot < from - 0.1 {
                over_house |= p.flags & FLAG_UNDERGROUND == 0 && is_house(path, &i) && contains(p, &i, [o.x, o.z], 0.0);
            } else if foot <= top + 0.3 && free(other, p) && contains(o, &info, [p.x, p.z], 0.1) && foot > w.height.sample(p.x, p.z) + 0.3 {
                riders.push((other, *p));
            }
        });
        if over_house {
            continue;
        }
        moved.insert(id, (*o, down));
        for (other, p) in riders {
            moved.entry(other).or_insert((p, down));
        }
    }
    moved.into_iter().map(|(id, (o, down))| (id, o, Obj { elevation: o.elevation - down, ..o })).collect()
}

/// Those of `ids` that may be deleted: not what the tools may not change, nor pieces of roads.
pub fn removable(w: &World, ids: &[u32]) -> Vec<u32> {
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    ids.iter().copied().filter(|id| !roads.contains(id) && w.objects.get(*id).is_some_and(|o| w.object_interactive(o))).collect()
}

/// Summary of object link health for a project (modifiers, classic roads, and generators).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkReport {
    pub modifiers_total: usize,
    pub modifiers_attached: usize,
    pub modifiers_owned: usize,
    pub modifiers_missing: usize,
    pub routes_total: usize,
    pub routes_with_objects: usize,
    pub routes_missing: usize,
    pub generators_total: usize,
    pub generators_with_objects: usize,
    pub generators_missing: usize,
}

impl LinkReport {
    pub fn has_broken_links(&self) -> bool {
        self.routes_missing > 0 || self.generators_missing > 0 || self.modifiers_missing > 0
    }

    pub fn is_healthy(&self) -> bool {
        !self.has_broken_links()
    }
}

/// Result of running [`repair_links`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LinkRepairResult {
    pub modifiers_linked: usize,
    pub routes_linked: usize,
    pub route_objects_linked: usize,
    pub road_parts_total: usize,
    pub generators_linked: usize,
    pub generator_objects_linked: usize,
}

/// Link health status of one project backup folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BackupLinkStatus {
    pub name: String,
    pub path: std::path::PathBuf,
    pub report: LinkReport,
}

/// Checks how many modifiers, classic roads, and generators still have linked objects.
pub fn inspect_links(w: &World) -> LinkReport {
    let mut gen_mods: HashSet<u64> = HashSet::new();
    for g in &w.generators {
        if let Some(m) = g.modifier { gen_mods.insert(m); }
        if let Some(m) = g.river_modifier { gen_mods.insert(m); }
    }
    let route_mods: HashSet<u64> = w.routes.iter().filter_map(|r| r.modifier).collect();
    let mut r = LinkReport {
        modifiers_total: w.modifiers.len(),
        routes_total: w.routes.len(),
        generators_total: w.generators.len(),
        ..Default::default()
    };
    for m in &w.modifiers {
        if m.attached.is_some() {
            r.modifiers_attached += 1;
        } else if gen_mods.contains(&m.id) || route_mods.contains(&m.id) {
            r.modifiers_owned += 1;
        } else {
            r.modifiers_missing += 1;
        }
    }
    for rt in &w.routes {
        if rt.objects.is_empty() {
            r.routes_missing += 1;
        } else {
            r.routes_with_objects += 1;
        }
    }
    for g in &w.generators {
        if g.objects.is_empty() {
            r.generators_missing += 1;
        } else {
            r.generators_with_objects += 1;
        }
    }
    r
}

fn is_road_part_path(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.contains("\\roads\\parts\\") || p.contains("/roads/parts/")
}

fn fam_matches_model(family: &str, path: &str) -> bool {
    let fam = family.trim().to_ascii_lowercase();
    if fam.is_empty() { return false; }
    let file = path.rsplit(['\\', '/']).next().unwrap_or(path).to_ascii_lowercase();
    file.starts_with(&format!("{fam}_")) || file.starts_with(&format!("{fam}-")) || file.contains(&fam)
}

fn pt_seg_dist(px: f32, pz: f32, ax: f32, az: f32, bx: f32, bz: f32) -> f32 {
    let (vx, vz) = (bx - ax, bz - az);
    let l2 = vx * vx + vz * vz;
    if l2 < 1e-6 {
        return (px - ax).hypot(pz - az);
    }
    let t = (((px - ax) * vx + (pz - az) * vz) / l2).clamp(0.0, 1.0);
    (px - (ax + t * vx)).hypot(pz - (az + t * vz))
}

/// Rebuilds lost `attached` links on terrain modifiers, `objects` lists on classic roads, and
/// `objects` lists on generators with a shape or route target from object positions and models.
pub fn repair_links(w: &mut World) -> LinkRepairResult {
    let mut out = LinkRepairResult::default();
    let mut gen_mods: HashSet<u64> = HashSet::new();
    for g in &w.generators {
        if let Some(m) = g.modifier { gen_mods.insert(m); }
        if let Some(m) = g.river_modifier { gen_mods.insert(m); }
    }
    let route_mods: HashSet<u64> = w.routes.iter().filter_map(|r| r.modifier).collect();

    // 1. Reattach unowned modifiers that sit directly on a single non-road object (<= 0.1 m).
    for m in &mut w.modifiers {
        if m.attached.is_some() || gen_mods.contains(&m.id) || route_mods.contains(&m.id) {
            continue;
        }
        let mut cands: Vec<(f32, u8, u32)> = Vec::new();
        w.objects.for_each_in(m.x - 0.15, m.z - 0.15, m.x + 0.15, m.z + 0.15, |id, o| {
            let path = w.objects.model_path(o);
            if is_road_part_path(path) {
                return;
            }
            let d = (o.x - m.x).hypot(o.z - m.z);
            if d <= 0.1 {
                let is_plant = if path.to_ascii_lowercase().contains("\\plants\\") { 1 } else { 0 };
                cands.push((d, is_plant, id));
            }
        });
        if cands.is_empty() {
            continue;
        }
        cands.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        if cands.len() > 1 && cands[0].1 == cands[1].1 && (cands[1].0 - cands[0].0).abs() < 0.02 {
            continue;
        }
        m.attached = Some(cands[0].2);
        out.modifiers_linked += 1;
    }

    // 2. Relink classic roads: exact `parts` first, then nearest `centerline` preferring family match.
    let mut used_road: HashSet<u32> = HashSet::new();
    for r in &w.routes {
        for &id in &r.objects {
            used_road.insert(id);
        }
    }
    let mut new_objs: Vec<Vec<u32>> = vec![Vec::new(); w.routes.len()];
    for (ri, r) in w.routes.iter().enumerate() {
        if !r.objects.is_empty() {
            continue;
        }
        for pt in &r.parts {
            let [px, pz] = [pt.position[0] as f32, pt.position[1] as f32];
            let model_lc = pt.model.to_ascii_lowercase();
            let mut best: Option<(f32, u32)> = None;
            w.objects.for_each_in(px - 0.3, pz - 0.3, px + 0.3, pz + 0.3, |id, o| {
                if used_road.contains(&id) {
                    return;
                }
                let path = w.objects.model_path(o);
                if !is_road_part_path(path) {
                    return;
                }
                if !model_lc.is_empty() && !path.eq_ignore_ascii_case(&model_lc) {
                    return;
                }
                let d = (o.x - px).hypot(o.z - pz);
                if d <= 0.25 && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, id));
                }
            });
            if let Some((_, id)) = best {
                used_road.insert(id);
                new_objs[ri].push(id);
            }
        }
    }

    let mut seg_grid: std::collections::HashMap<(i32, i32), Vec<(usize, f32, f32, f32, f32)>> = std::collections::HashMap::new();
    let skey = |x: f32, z: f32| ((x / 64.0).floor() as i32, (z / 64.0).floor() as i32);
    let families: Vec<String> = w.routes.iter().map(|r| r.family.clone()).collect();
    for (ri, r) in w.routes.iter().enumerate() {
        if !r.objects.is_empty() || r.centerline.len() < 2 {
            continue;
        }
        for seg in r.centerline.windows(2) {
            let (ax, az) = (seg[0][0], seg[0][1]);
            let (bx, bz) = (seg[1][0], seg[1][1]);
            let (x0, z0) = skey(ax.min(bx) - 10.0, az.min(bz) - 10.0);
            let (x1, z1) = skey(ax.max(bx) + 10.0, az.max(bz) + 10.0);
            for gz in z0..=z1 {
                for gx in x0..=x1 {
                    seg_grid.entry((gx, gz)).or_default().push((ri, ax, az, bx, bz));
                }
            }
        }
    }

    let mut road_ids: Vec<(u32, f32, f32, String)> = Vec::new();
    for (id, o) in w.objects.iter() {
        let path = w.objects.model_path(o);
        if is_road_part_path(path) {
            out.road_parts_total += 1;
            if !used_road.contains(&id) {
                road_ids.push((id, o.x, o.z, path.to_string()));
            }
        }
    }
    for (id, ox, oz, path) in road_ids {
        let key = skey(ox, oz);
        let Some(segs) = seg_grid.get(&key) else { continue };
        let mut best_fam: Option<(f32, usize)> = None;
        let mut best_any: Option<(f32, usize)> = None;
        for &(ri, ax, az, bx, bz) in segs {
            let d = pt_seg_dist(ox, oz, ax, az, bx, bz);
            if d <= 8.0 {
                if best_any.is_none_or(|(bd, _)| d < bd) {
                    best_any = Some((d, ri));
                }
                if fam_matches_model(&families[ri], &path) && best_fam.is_none_or(|(bd, _)| d < bd) {
                    best_fam = Some((d, ri));
                }
            }
        }
        let chosen = best_fam.or_else(|| best_any.filter(|(d, _)| *d <= 4.0));
        if let Some((_, ri)) = chosen {
            used_road.insert(id);
            new_objs[ri].push(id);
        }
    }

    for (ri, mut ids) in new_objs.into_iter().enumerate() {
        if w.routes[ri].objects.is_empty() && !ids.is_empty() {
            ids.sort_unstable();
            ids.dedup();
            out.routes_linked += 1;
            out.route_objects_linked += ids.len();
            w.routes[ri].objects = ids;
        }
    }

    // 3. Relink generators that have a concrete Shape or Route target using the models referenced by `kind`.
    let mut used_gen: HashSet<u32> = HashSet::new();
    for g in &w.generators {
        for &id in &g.objects {
            used_gen.insert(id);
        }
    }
    let gen_count = w.generators.len();
    for gi in 0..gen_count {
        if !w.generators[gi].objects.is_empty() {
            continue;
        }
        let is_forest = matches!(w.generators[gi].kind, crate::library::GeneratorKind::Forest(_));
        let is_fence = matches!(w.generators[gi].kind, crate::library::GeneratorKind::Fence(_));
        let mut model_set: HashSet<String> = HashSet::new();
        if let Ok(val) = serde_json::to_value(&w.generators[gi].kind) {
            collect_p3d_paths(&val, &mut model_set);
        }
        if model_set.is_empty() && !is_forest {
            continue;
        }
        let target = w.generators[gi].target.clone();
        let mut found: Vec<u32> = Vec::new();
        let matches_model = |path: &str| -> bool {
            if !model_set.is_empty() {
                model_set.contains(&ObjectStore::normalize_path(path))
            } else {
                is_forest && crate::check::is_plant(path)
            }
        };
        match target {
            crate::library::GenTarget::Shape { layer, index } => {
                let Some(sh) = w.shape_layers.iter().find(|l| l.name == layer).and_then(|l| l.shapes.get(index)) else { continue };
                let pts = &sh.points;
                if pts.is_empty() { continue; }
                let (mut min_x, mut max_x, mut min_z, mut max_z) = (f32::INFINITY, f32::NEG_INFINITY, f32::INFINITY, f32::NEG_INFINITY);
                for p in pts {
                    min_x = min_x.min(p[0]);
                    max_x = max_x.max(p[0]);
                    min_z = min_z.min(p[1]);
                    max_z = max_z.max(p[1]);
                }
                let is_poly = sh.kind == crate::shapes::ShapeKind::Polygon;
                let pad = if is_fence { 4.0 } else if is_poly { 2.0 } else { 6.0 };
                w.objects.for_each_in(min_x - pad, min_z - pad, max_x + pad, max_z + pad, |id, o| {
                    if used_gen.contains(&id) || used_road.contains(&id) {
                        return;
                    }
                    let path = w.objects.model_path(o);
                    if !matches_model(path) {
                        return;
                    }
                    let inside = if is_fence {
                        let n_edges = if is_poly { pts.len() } else { pts.len().saturating_sub(1) };
                        (0..n_edges).any(|i| {
                            let a = pts[i];
                            let b = pts[(i + 1) % pts.len()];
                            pt_seg_dist(o.x, o.z, a[0], a[1], b[0], b[1]) <= 4.0
                        })
                    } else if is_poly {
                        pt_in_polygon(o.x, o.z, pts)
                    } else {
                        pts.windows(2).any(|w2| pt_seg_dist(o.x, o.z, w2[0][0], w2[0][1], w2[1][0], w2[1][1]) <= 6.0)
                    };
                    if inside {
                        found.push(id);
                    }
                });
            }
            crate::library::GenTarget::Route(route_id) => {
                let Some(rt) = w.routes.iter().find(|r| r.id == route_id) else { continue };
                if rt.centerline.len() < 2 { continue; }
                let mut seen: HashSet<u32> = HashSet::new();
                for seg in rt.centerline.windows(2) {
                    let (ax, az) = (seg[0][0], seg[0][1]);
                    let (bx, bz) = (seg[1][0], seg[1][1]);
                    w.objects.for_each_in(ax.min(bx) - 14.0, az.min(bz) - 14.0, ax.max(bx) + 14.0, az.max(bz) + 14.0, |id, o| {
                        if seen.contains(&id) || used_gen.contains(&id) || used_road.contains(&id) {
                            return;
                        }
                        if !matches_model(w.objects.model_path(o)) {
                            return;
                        }
                        if pt_seg_dist(o.x, o.z, ax, az, bx, bz) <= 14.0 {
                            seen.insert(id);
                        }
                    });
                }
                found.extend(seen);
            }
            _ => {}
        }
        if !found.is_empty() {
            found.sort_unstable();
            found.dedup();
            for &id in &found {
                used_gen.insert(id);
            }
            out.generators_linked += 1;
            out.generator_objects_linked += found.len();
            w.generators[gi].objects = found;
        }
    }
    out
}

fn collect_p3d_paths(v: &serde_json::Value, out: &mut HashSet<String>) {
    match v {
        serde_json::Value::String(s) => {
            if s.to_ascii_lowercase().ends_with(".p3d") {
                out.insert(ObjectStore::normalize_path(s));
            }
        }
        serde_json::Value::Array(arr) => {
            for x in arr {
                collect_p3d_paths(x, out);
            }
        }
        serde_json::Value::Object(map) => {
            for val in map.values() {
                collect_p3d_paths(val, out);
            }
        }
        _ => {}
    }
}

fn pt_in_polygon(px: f32, pz: f32, pts: &[[f32; 2]]) -> bool {
    let mut inside = false;
    let mut j = pts.len() - 1;
    for i in 0..pts.len() {
        let (xi, zi) = (pts[i][0], pts[i][1]);
        let (xj, zj) = (pts[j][0], pts[j][1]);
        if ((zi > pz) != (zj > pz)) && (px < (xj - xi) * (pz - zi) / (zj - zi + 1e-12) + xi) {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Lightly inspects `project.dzwe` inside each backup folder in `backup_root` (newest first, up to 20).
pub fn scan_backup_links(backup_root: &std::path::Path) -> Vec<BackupLinkStatus> {
    let mut dirs = crate::project::backups_in(backup_root);
    dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    dirs.truncate(20);
    let mut out = Vec::new();
    for dir in dirs {
        let p = dir.join(crate::project::PROJECT_FILE);
        let Ok(bytes) = std::fs::read(&p) else { continue };
        let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes) else { continue };
        let report = inspect_links_json(&v);
        let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        out.push(BackupLinkStatus { name, path: dir, report });
    }
    out
}

fn unwrap_json_items<'a>(v: Option<&'a serde_json::Value>) -> Vec<&'a serde_json::Value> {
    let mut out = Vec::new();
    let Some(arr) = v.and_then(|x| x.as_array()) else { return out };
    for item in arr {
        if item.is_object() {
            out.push(item);
        } else if let Some(pair) = item.as_array().filter(|p| p.len() == 2 && p[1].is_object()) {
            out.push(&pair[1]);
        }
    }
    out
}

fn inspect_links_json(v: &serde_json::Value) -> LinkReport {
    let mut gens = unwrap_json_items(v.get("generators"));
    gens.extend(unwrap_json_items(v.get("extra_generators")));
    gens.extend(unwrap_json_items(v.get("newer_generators")));
    let routes = unwrap_json_items(v.get("routes"));
    let mut mods = unwrap_json_items(v.get("modifiers"));
    mods.extend(unwrap_json_items(v.get("terrain_stamps")));

    let mut gen_mods: HashSet<u64> = HashSet::new();
    for g in &gens {
        if let Some(m) = g.get("modifier").and_then(|x| x.as_u64()) { gen_mods.insert(m); }
        if let Some(m) = g.get("river_modifier").and_then(|x| x.as_u64()) { gen_mods.insert(m); }
    }
    let route_mods: HashSet<u64> = routes.iter().filter_map(|r| r.get("modifier").and_then(|x| x.as_u64())).collect();

    let mut r = LinkReport {
        modifiers_total: mods.len(),
        routes_total: routes.len(),
        generators_total: gens.len(),
        ..Default::default()
    };
    for m in mods {
        let attached = m.get("attached").is_some_and(|x| !x.is_null());
        let id = m.get("id").and_then(|x| x.as_u64()).unwrap_or(0);
        if attached {
            r.modifiers_attached += 1;
        } else if gen_mods.contains(&id) || route_mods.contains(&id) {
            r.modifiers_owned += 1;
        } else {
            r.modifiers_missing += 1;
        }
    }
    for rt in routes {
        let has = rt.get("objects").and_then(|x| x.as_array()).is_some_and(|a| !a.is_empty());
        if has { r.routes_with_objects += 1; } else { r.routes_missing += 1; }
    }
    for g in gens {
        let has = g.get("objects").and_then(|x| x.as_array()).is_some_and(|a| !a.is_empty());
        if has { r.generators_with_objects += 1; } else { r.generators_missing += 1; }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::FLAG_ABSOLUTE;
    use crate::world::WorldMeta;

    /// A model `half` metres to each side and `high`, standing on its origin.
    fn model(db: &ModelDb, path: &str, half: f32, high: f32) {
        db.put(path, ModelInfo { min: [-half, 0.0, -half], max: [half, high, half], known: true, ..Default::default() });
    }
    fn put(w: &mut World, path: &str, at: [f32; 2], elevation: f32, flags: u32) -> u32 {
        let model = w.objects.intern(path);
        w.objects.insert(Obj { x: at[0], z: at[1], elevation, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags })
    }

    #[test]
    fn hanging_objects_come_down_with_what_is_in_them() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let db = ModelDb::new("missing");
        let (house, chair) = (r"dz\structures\house.p3d", r"dz\gear\chair.p3d");
        model(&db, house, 5.0, 6.0);
        // Its walls go 1 m into the ground.
        db.put(house, ModelInfo { min: [-5.0, -1.0, -5.0], ..db.get(house) });
        model(&db, chair, 0.4, 1.0);
        let h = put(&mut w, house, [50.0, 50.0], 3.0, 0);
        let inside = put(&mut w, chair, [52.0, 50.0], 3.5, 0);
        let outside = put(&mut w, chair, [60.0, 50.0], 3.5, 0);
        // At a fixed height, over the ground at 10 m.
        let fixed = put(&mut w, chair, [100.0, 100.0], 14.0, FLAG_ABSOLUTE);
        // Over a house it would end up inside it.
        put(&mut w, house, [150.0, 150.0], 0.0, 0);
        let over = put(&mut w, chair, [150.0, 150.0], 20.0, 0);
        let moved = drop_to_ground(&w, &db, &[h, fixed, over]);
        let to: Vec<(u32, f32)> = moved.iter().map(|(id, _, o)| (*id, o.elevation)).collect();
        assert_eq!(to, vec![(h, 0.0), (inside, 0.5), (fixed, 10.0)]);
        assert!(!to.iter().any(|m| m.0 == outside));
    }

    #[test]
    fn locked_layers_are_left_alone() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let db = ModelDb::new("missing");
        model(&db, r"dz\a.p3d", 1.0, 1.0);
        let id = put(&mut w, r"dz\a.p3d", [50.0, 50.0], 3.0, 0);
        assert_eq!((drop_to_ground(&w, &db, &[id]).len(), removable(&w, &[id])), (1, vec![id]));
        w.object_layers[0].editable = false;
        assert!(drop_to_ground(&w, &db, &[id]).is_empty() && removable(&w, &[id]).is_empty());
    }

    #[test]
    fn repair_links_reattaches_modifiers_and_routes() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let house = put(&mut w, r"dz\structures\house.p3d", [50.0, 50.0], 0.0, 0);
        let road = put(&mut w, r"dz\structures\roads\parts\asf2_25.p3d", [100.0, 100.0], 0.0, 0);
        w.modifiers.push(crate::world::TerrainModifier {
            id: 1, name: "pad".into(), enabled: true, x: 50.0, z: 50.0, yaw: 0.0,
            shape: crate::world::ModShape::Circle { radius: 6.0 },
            mode: crate::world::ModMode::Flatten, target: None, amount: 0.0, falloff: 2.0,
            attached: None, follow: true,
        });
        w.routes.push(crate::world::RoadRoute {
            motorway: None, name: "Main".into(), family: "asf2".into(), points: vec![],
            centerline: vec![[90.0, 100.0], [110.0, 100.0]], objects: vec![], id: 2,
            grading: Default::default(), profile: vec![], decks: vec![], terrain_route: true,
            settings: Default::default(), grade: false, grade_width: 9.0, grade_falloff: 12.0,
            modifier: None, parts: vec![], fitted: vec![], method: Default::default(),
        });
        let before = inspect_links(&w);
        assert!(before.has_broken_links());
        assert_eq!((before.modifiers_missing, before.routes_missing), (1, 1));
        let res = repair_links(&mut w);
        assert_eq!(res.modifiers_linked, 1);
        assert_eq!(res.routes_linked, 1);
        assert_eq!(res.route_objects_linked, 1);
        assert_eq!(w.modifiers[0].attached, Some(house));
        assert_eq!(w.routes[0].objects, vec![road]);
        assert!(inspect_links(&w).is_healthy());
    }
}
