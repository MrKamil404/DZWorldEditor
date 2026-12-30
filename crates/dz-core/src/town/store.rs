//! Putting a finished place on the map in place of the one its generator made before.
use super::{Town, DEFAULT_PAD_FALLOFF, DEFAULT_PAD_MARGIN};
use crate::edit::Change;
use crate::footprint::{Footprint, Solids};
use crate::library::RemovedObject;
use crate::model_info::ModelDb;
use crate::objects::FLAG_ABSOLUTE;
use crate::terrain::Rect;
use crate::owned::{clear, own, put_roads, widen, Bank};
use crate::world::{RoadGrading, World};
use std::collections::{HashMap, HashSet};

/// A light copy of the map for [`super::build`]: the land, surfaces, roads and the objects round
/// `area`, all without what generator `id` made before.
pub fn copy_for(w: &World, id: u64, area: &super::Area) -> World {
    let old = own(w, id);
    let mine: HashSet<u32> = old.objects.iter().copied().collect();
    let mut c = w.lite();
    let own_mods = crate::owned::own_modifiers(w, id);
    if !own_mods.is_empty() {
        c.height = w.height_without(&own_mods);
    }
    if let Some(m) = w.generators.iter().find(|g| g.id == id).and_then(|g| g.mask_modifier) {
        c.mask_mods = w.mask_mods.clone();
        c.mask_remove(m);
        c.mask_mods = Default::default();
    }
    c.routes = w.routes.iter().filter(|r| !old.routes.contains(&r.id)).cloned().collect();
    c.road_net = w.road_net.clone();
    old.net_roads.iter().for_each(|e| c.road_net.remove_edge(*e));
    c.road_cache = w.road_cache.clone();
    // Rivers and lakes are known better by their outlines than by their models.
    let waters = |g: &&crate::library::GeneratorInstance| !g.courses.is_empty() || !g.ponds.is_empty();
    let known: HashSet<u32> = w.generators.iter().filter(waters).flat_map(|g| g.objects.iter().copied()).filter(|i| w.objects.get(*i).is_some_and(|o| crate::objects::is_water_model(w.objects.model_path(o)))).collect();
    c.generators = w.generators.iter().filter(waters).map(|g| crate::library::GeneratorInstance { objects: Vec::new(), removed: Vec::new(), ..g.clone() }).collect();
    let r = area.radius + 80.0;
    let mut near = Vec::new();
    w.objects.for_each_in(area.centre[0] - r, area.centre[1] - r, area.centre[0] + r, area.centre[1] + r, |i, o| {
        if !mine.contains(&i) && !known.contains(&i) {
            near.push(*o);
        }
    });
    // `lite` keeps the models in the same order.
    let count = near.len();
    c.objects.insert_many(near, count);
    c
}

/// What [`put`] changed.
pub struct Put {
    /// In the order they undo.
    pub changes: Vec<Change>,
    /// The ground that changed its height.
    pub area: Option<Rect>,
}

/// Puts `town` on the map as what generator `id` made. `models` are the model paths its objects
/// count in.
pub fn put(w: &mut World, db: &ModelDb, id: u64, town: Town, models: &[String]) -> Put {
    let before = (w.generators.clone(), w.modifiers.clone(), w.routes.clone(), w.road_net.clone());
    let layer = own(w, id).objects.first().and_then(|i| w.objects.get(*i)).map(|o| o.layer()).unwrap_or_else(|| w.target_layer());
    let mut change = Vec::new();
    let mut area = clear(w, id, &mut change);
    let map: Vec<u32> = models.iter().map(|m| w.objects.intern(m)).collect();
    // Heights are counted from a model's origin; a model with a LandContact LOD rests on its
    // contact points, as it does when placed by hand.
    let mut rest: HashMap<u32, f32> = HashMap::new();
    let count = town.objects.len();
    let objects: Vec<crate::objects::Obj> = town.objects.into_iter().map(|mut o| {
        if o.flags & FLAG_ABSOLUTE == 0 {
            o.elevation -= *rest.entry(o.model).or_insert_with(|| { let i = db.get(&crate::objects::ObjectStore::normalize_path(&models[o.model as usize])); if i.contact_count > 0 { i.contact_y } else { 0.0 } }) * o.scale;
        }
        o.model = map[o.model as usize];
        o.set_layer(layer);
        o
    }).collect();
    let mut keep: HashSet<u32> = HashSet::new();
    let mut ids = Vec::with_capacity(count);
    for (i, o) in w.objects.insert_many(objects, count) {
        keep.insert(i);
        ids.push(i);
        change.push((i, None, Some(o)));
    }
    // The level ground under buildings first: where it reaches a street, the street wins.
    // Use minimal default margin/falloff and clamp each pad against neighbouring pads and roads so
    // slopes do not pull adjacent buildings or carriageways out of level.
    let base_margin = if town.pad_falloff > 0.0 { town.pad_margin } else { DEFAULT_PAD_MARGIN }.clamp(0.0, 2.0);
    let base_falloff = if town.pad_falloff > 0.0 { town.pad_falloff } else { DEFAULT_PAD_FALLOFF }.clamp(0.3, 6.0);
    let mut pad_solids = Solids::default();
    let plate_foots: Vec<Footprint> = town.plates.iter().map(|(_, f)| *f).collect();
    for f in &plate_foots {
        pad_solids.push(*f);
    }
    let pad_foots: Vec<Option<Footprint>> = town.pads.iter().map(|(k, [hx, hz])| {
        let o = w.objects.get(ids[*k])?;
        let f = Footprint::new([o.x, o.z], o.yaw, [*hx, *hz]);
        pad_solids.push(f);
        Some(f)
    }).collect();
    let road_lines: Vec<(&[[f32; 2]], f32)> = town.roads.iter()
        .map(|r| (r.road.centerline.as_slice(), r.width * 0.5))
        .chain(w.routes.iter().map(|r| (r.points.as_slice(), 4.0)))
        .collect();
    let clamp_pad = |foot: &Footprint, self_idx: usize, want_margin: f32, want_falloff: f32| -> (f32, f32) {
        let search = want_margin + want_falloff + 4.0;
        let mut clearance = f32::MAX;
        for (i, other) in pad_solids.near_numbered(foot, search) {
            if i == self_idx {
                continue;
            }
            let g = foot.gap(other);
            if g > -0.1 {
                clearance = clearance.min(g.max(0.0));
            }
        }
        for &(pts, half_w) in &road_lines {
            for seg in pts.windows(2) {
                let d = foot.distance_to(seg[0], seg[1]) - half_w;
                if d < clearance {
                    clearance = d.max(0.0);
                }
            }
        }
        if !clearance.is_finite() {
            return (want_margin, want_falloff);
        }
        let margin = want_margin.min((clearance * 0.2).max(0.0));
        let falloff = want_falloff.min((clearance * 0.45 - margin).max(0.3));
        (margin, falloff)
    };
    let mut solid_idx = 0usize;
    let plate_bounds: Vec<(f32, f32)> = plate_foots.iter().map(|foot| {
        let b = clamp_pad(foot, solid_idx, (base_margin * 0.75).min(0.3), (base_falloff * 0.85).max(0.3));
        solid_idx += 1;
        b
    }).collect();
    let pad_bounds: Vec<Option<(f32, f32)>> = pad_foots.iter().map(|foot| {
        let foot = foot.as_ref()?;
        let b = clamp_pad(foot, solid_idx, base_margin, base_falloff);
        solid_idx += 1;
        Some(b)
    }).collect();
    drop(road_lines);
    for ((k, f), &(margin, falloff)) in town.plates.iter().zip(&plate_bounds) {
        if let Some(mut m) = crate::gen::pad_modifier(w, ids[*k], f.half[0], f.half[1], margin, falloff) {
            // It lies where the prefab does, not round the object that holds it.
            (m.x, m.z, m.yaw) = (f.centre[0], f.centre[1], f.axes[1][0].atan2(f.axes[1][1]).to_degrees());
            widen(&mut area, w.modifier_rect(&m));
            w.modifiers.push(m);
        }
    }
    for ((k, [hx, hz]), bounds) in town.pads.iter().zip(&pad_bounds) {
        let Some((margin, falloff)) = *bounds else { continue };
        if let Some(m) = crate::gen::pad_modifier(w, ids[*k], *hx, *hz, margin, falloff) {
            widen(&mut area, w.modifier_rect(&m));
            w.modifiers.push(m);
        }
    }
    let laid = change.len();
    let bank = |_: f32| Bank { grading: RoadGrading { shoulder: 1.2, max_bank: 14.0, ..Default::default() }, falloff: 8.0 };
    let routes = put_roads(w, town.roads, &map, layer, bank, &mut change, &mut area);
    keep.extend(change[laid..].iter().map(|c| c.0));
    // Place railway crossing slabs where newly laid classic town streets cross existing tracks.
    let rail_tracks: Vec<Vec<[f32; 2]>> = w
        .road_lines()
        .into_iter()
        .filter(|r| dayz_road_tool::rails::is_track_family(&r.family) && r.line.len() > 1)
        .map(|r| r.line)
        .collect();
    if !rail_tracks.is_empty() {
        let block_path = r"dz\structures\rail\misc\rail_crossing_block_10.p3d";
        let info = db.get(block_path);
        let lx = if info.known { info.max[0] - info.min[0] } else { 10.0 };
        let lz = if info.known { info.max[2] - info.min[2] } else { 4.0 };
        let along_x = lx >= lz;
        let rest = if info.known && info.contact_count > 0 { info.contact_y } else { 0.0 };
        let new_street_lines: Vec<Vec<[f32; 2]>> = w
            .routes
            .iter()
            .filter(|r| routes.contains(&r.id) && !dayz_road_tool::rails::is_track_family(&r.family))
            .map(|r| r.centerline.clone())
            .collect();
        let mut crossing_objs = Vec::new();
        let mut seen: Vec<[f32; 2]> = Vec::new();
        for tr in &rail_tracks {
            for s_along in crate::gen::line_crossings(tr, &new_street_lines) {
                let hit = crate::gen::point_along(tr, s_along);
                if seen.iter().any(|p| (p[0] - hit[0]).hypot(p[1] - hit[1]) < 14.0) {
                    continue;
                }
                seen.push(hit);
                let a = crate::gen::point_along(tr, (s_along - 2.0).max(0.0));
                let b = crate::gen::point_along(tr, s_along + 2.0);
                let len = (b[0] - a[0]).hypot(b[1] - a[1]).max(1e-4);
                let dir = [(b[0] - a[0]) / len, (b[1] - a[1]) / len];
                let yaw = (-dir[1]).atan2(dir[0]).to_degrees() + if along_x { 0.0 } else { 90.0 };
                let mut o = crate::objects::Obj {
                    x: hit[0],
                    z: hit[1],
                    elevation: -rest + 0.05,
                    yaw: yaw.rem_euclid(360.0),
                    pitch: 0.0,
                    roll: 0.0,
                    scale: 1.0,
                    model: w.objects.intern(block_path),
                    flags: 0,
                };
                o.set_layer(layer);
                crossing_objs.push(o);
            }
        }
        let n_cross = crossing_objs.len();
        for (i, o) in w.objects.insert_many(crossing_objs, n_cross) {
            ids.push(i);
            keep.insert(i);
            change.push((i, None, Some(o)));
        }
    }
    let net_roads: Vec<u64> = town.spans.iter().filter_map(|s| {
        let (a, b) = (w.road_net.add_node(s.from), w.road_net.add_node(s.to));
        let edge = w.road_net.connect(a, b, &s.family)?;
        w.road_net.set_built(edge, Some(s.bridge.clone()), None);
        Some(edge)
    }).collect();
    // What generators and roads own is theirs to take away.
    keep.extend(w.generators.iter().flat_map(|g| g.objects.iter().copied()));
    keep.extend(w.routes.iter().flat_map(|r| r.objects.iter().copied()));
    let cleared = town.cleared.plants(w, &keep);
    let taken = w.objects.remove_many(&cleared);
    let removed: Vec<RemovedObject> = taken.iter().map(|(_, o)| RemovedObject::new(w.objects.model_path(o), o)).collect();
    // Back and away again in one run is no change at all.
    let mut fresh: HashSet<u32> = change.iter().filter(|c| c.1.is_none() && !keep.contains(&c.0)).map(|c| c.0).collect();
    let again: HashSet<u32> = taken.iter().map(|(i, _)| *i).filter(|i| fresh.remove(i)).collect();
    change.retain(|c| c.1.is_some() || !again.contains(&c.0));
    change.extend(taken.into_iter().filter(|(i, _)| !again.contains(i)).map(|(i, o)| (i, Some(o), None)));
    if let Some(r) = area {
        w.recompose(Some(r));
        // The ground under the poles is another one now, and that under the middle of a wire too.
        let mut hung: HashMap<u32, crate::objects::Obj> = HashMap::new();
        for wire in &town.wires {
            let [Some(a), Some(b), Some(old)] = [wire.ends[0].0, wire.ends[1].0, wire.object].map(|k| w.objects.get(ids[k]).copied()) else { continue };
            let mut o = wire.between(w, db, a, b);
            o.set_layer(old.layer());
            w.objects.update(ids[wire.object], o);
            hung.insert(ids[wire.object], o);
        }
        for (i, _, now) in &mut change {
            if let (Some(o), Some(n)) = (hung.get(i), now.as_mut()) {
                *n = *o;
            }
        }
    }
    if let Some(g) = w.generators.iter_mut().find(|g| g.id == id) {
        (g.objects, g.routes, g.removed, g.net_roads) = (ids, routes, removed, net_roads);
    }
    let mut changes = vec![Change::Objects(change), Change::Generators(before.0), Change::Routes(before.2)];
    if w.road_net != before.3 {
        changes.push(Change::RoadNet(before.3));
    }
    if area.is_some() {
        changes.push(Change::Modifiers(before.1));
    }
    Put { changes, area }
}
