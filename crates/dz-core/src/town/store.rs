//! Putting a finished place on the map in place of the one its generator made before.
use super::Town;
use crate::edit::Change;
use crate::library::RemovedObject;
use crate::model_info::ModelDb;
use crate::objects::FLAG_ABSOLUTE;
use crate::terrain::Rect;
use crate::world::{RoadGrading, RoadRoute, World};
use std::collections::{HashMap, HashSet};

/// What the last run of a generator put on the map: its objects with the parts of its streets,
/// and the ids of the streets and of the generated bridges.
#[derive(Clone, Debug, Default)]
pub struct Own {
    pub objects: Vec<u32>,
    pub routes: Vec<u64>,
    pub net_roads: Vec<u64>,
}

pub fn own(w: &World, id: u64) -> Own {
    let Some(g) = w.generators.iter().find(|g| g.id == id) else { return Own::default() };
    let mut objects = g.objects.clone();
    objects.extend(w.routes.iter().filter(|r| g.routes.contains(&r.id)).flat_map(|r| r.objects.iter().copied()));
    Own { objects, routes: g.routes.clone(), net_roads: g.net_roads.clone() }
}

/// A light copy of the map for [`super::build`]: the land, surfaces, roads and the objects round
/// `area`, all without what generator `id` made before.
pub fn copy_for(w: &World, id: u64, area: &super::Area) -> World {
    let old = own(w, id);
    let mine: HashSet<u32> = old.objects.iter().copied().collect();
    let mut c = w.lite();
    let own_mods: Vec<u64> = w.modifiers.iter().filter(|m| m.attached.is_some_and(|a| mine.contains(&a)) || w.routes.iter().any(|r| old.routes.contains(&r.id) && r.modifier == Some(m.id))).map(|m| m.id).collect();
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

/// Takes the last run of generator `id` off the map: its objects, streets and levelled ground,
/// and puts back the plants it cleared. Gives the changed ground.
fn clear(w: &mut World, id: u64, change: &mut Vec<(u32, Option<crate::objects::Obj>, Option<crate::objects::Obj>)>) -> Option<Rect> {
    let old = own(w, id);
    let gone: HashSet<u32> = old.objects.iter().copied().collect();
    change.extend(w.objects.remove_many(&old.objects).into_iter().map(|(i, o)| (i, Some(o), None)));
    let mut drop: HashSet<u64> = w.routes.iter().filter(|r| old.routes.contains(&r.id)).filter_map(|r| r.modifier).collect();
    drop.extend(w.modifiers.iter().filter(|m| m.attached.is_some_and(|a| gone.contains(&a))).map(|m| m.id));
    let mut area: Option<Rect> = None;
    for m in w.modifiers.iter().filter(|m| drop.contains(&m.id)) {
        if let Some(r) = w.modifier_rect(m) {
            area = Some(area.map_or(r, |a| a.union(r)));
        }
    }
    w.modifiers.retain(|m| !drop.contains(&m.id));
    w.routes.retain(|r| !old.routes.contains(&r.id));
    let Some(g) = w.generators.iter_mut().find(|g| g.id == id) else { return area };
    g.objects.clear();
    g.routes.clear();
    std::mem::take(&mut g.net_roads).iter().for_each(|e| w.road_net.remove_edge(*e));
    let removed = std::mem::take(&mut g.removed);
    let back: Vec<crate::objects::Obj> = removed.iter().map(|r| { let m = w.objects.intern(&r.model); r.object(m) }).collect();
    let count = back.len();
    change.extend(w.objects.insert_many(back, count).into_iter().map(|(i, o)| (i, None, Some(o))));
    area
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
    let mut touched = |w: &World, m: &crate::world::TerrainModifier| {
        if let Some(r) = w.modifier_rect(m) {
            area = Some(area.map_or(r, |a| a.union(r)));
        }
    };
    // The level ground under buildings first: where it reaches a street, the street wins.
    for (k, f) in &town.plates {
        if let Some(mut m) = crate::gen::pad_modifier(w, ids[*k], f.half[0], f.half[1], 0.3, 5.0) {
            // It lies where the prefab does, not round the object that holds it.
            (m.x, m.z, m.yaw) = (f.centre[0], f.centre[1], f.axes[1][0].atan2(f.axes[1][1]).to_degrees());
            touched(w, &m);
            w.modifiers.push(m);
        }
    }
    for (k, [hx, hz]) in &town.pads {
        if let Some(m) = crate::gen::pad_modifier(w, ids[*k], *hx, *hz, 0.8, 5.0) {
            touched(w, &m);
            w.modifiers.push(m);
        }
    }
    let ground = town.roads.iter().any(|r| !r.profile.is_empty()).then(|| w.ground().into_owned());
    let mut routes = Vec::new();
    for r in town.roads {
        let count = r.road.objects.len();
        let parts: Vec<crate::objects::Obj> = r.road.objects.iter().map(|o| { let mut o = *o; o.model = map[o.model as usize]; o.set_layer(layer); o }).collect();
        let mut objects = Vec::with_capacity(count);
        for (i, o) in w.objects.insert_many(parts, count) {
            keep.insert(i);
            objects.push(i);
            change.push((i, None, Some(o)));
        }
        let grading = RoadGrading { shoulder: 1.2, max_bank: 14.0, ..Default::default() };
        let mut route = RoadRoute {
            name: r.name, family: r.family, points: r.points.clone(), centerline: r.road.centerline, objects, id: crate::library::new_id(), decks: r.road.decks, terrain_route: false,
            settings: r.settings, grade: !r.profile.is_empty(), grade_width: r.width + 1.0, grade_falloff: 8.0, grading, profile: r.profile, modifier: None, parts: r.road.parts, fitted: r.points, method: Default::default(),
        };
        if let Some(ground) = ground.as_ref().filter(|_| route.grade) {
            let mid = w.new_modifier_id();
            if let Some(m) = crate::gen::road_modifier(ground, mid, &route.name, &route.centerline, route.grade_width, route.grade_falloff, &route.decks, &route.grading, &route.profile) {
                touched(w, &m);
                w.modifiers.push(m);
                route.modifier = Some(mid);
            }
        }
        routes.push(route.id);
        w.routes.push(route);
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

/// Copies generated roads with their ends, for a copy of the generator that laid them. Gives the
/// copies.
pub fn copy_net_roads(w: &mut World, roads: &[u64]) -> Vec<u64> {
    roads.iter().filter_map(|id| {
        let e = w.road_net.edge(*id)?.clone();
        let [a, b] = [w.road_net.node(e.a)?.pos, w.road_net.node(e.b)?.pos];
        let (a, b) = (w.road_net.add_node(a), w.road_net.add_node(b));
        let new = w.road_net.connect(a, b, &e.family)?;
        let copy = w.road_net.edges.iter_mut().find(|x| x.id == new)?;
        *copy = crate::road_net::NetEdge { id: new, a, b, part_of: None, ..e };
        Some(new)
    }).collect()
}

/// Moves generated roads with what the generator that laid them made.
pub fn move_net_roads(w: &mut World, roads: &[u64], m: &crate::world::Motion) {
    let ends: HashSet<u64> = w.road_net.edges.iter().filter(|e| roads.contains(&e.id)).flat_map(|e| [e.a, e.b]).collect();
    for n in w.road_net.nodes.iter_mut().filter(|n| ends.contains(&n.id)) {
        n.pos = m.apply(n.pos);
    }
}
