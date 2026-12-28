//! What a generator that lays roads put on the map: its objects, the roads with the ground
//! levelled under them, its generated roads, and the plants it cleared. Places
//! ([`crate::town`]) and the road network ([`crate::road_plan`]) store theirs through this, so
//! running again, undoing, copying, moving and deleting work the same for both.
use crate::edit::Change;
use crate::gen::RoadResult;
use crate::objects::Obj;
use crate::terrain::Rect;
use crate::world::{Motion, RoadGrading, RoadRoute, World};
use std::collections::HashSet;

/// An object with how it was and how it is now, as [`Change::Objects`] keeps it.
pub type Moved = (u32, Option<Obj>, Option<Obj>);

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

/// The terrain modifiers under what generator `id` made: those that follow its objects, and
/// those of its roads.
pub fn own_modifiers(w: &World, id: u64) -> Vec<u64> {
    let old = own(w, id);
    let mine: HashSet<u32> = old.objects.iter().copied().collect();
    let roads: HashSet<u64> = w.routes.iter().filter(|r| old.routes.contains(&r.id)).filter_map(|r| r.modifier).collect();
    w.modifiers.iter().filter(|m| roads.contains(&m.id) || m.attached.is_some_and(|a| mine.contains(&a))).map(|m| m.id).collect()
}

/// Takes the last run of generator `id` off the map: its objects, streets and levelled ground,
/// and puts back the plants it cleared. Gives the changed ground.
pub fn clear(w: &mut World, id: u64, change: &mut Vec<Moved>) -> Option<Rect> {
    let old = own(w, id);
    let drop: HashSet<u64> = own_modifiers(w, id).into_iter().collect();
    change.extend(w.objects.remove_many(&old.objects).into_iter().map(|(i, o)| (i, Some(o), None)));
    let mut area: Option<Rect> = None;
    for m in w.modifiers.iter().filter(|m| drop.contains(&m.id)) {
        widen(&mut area, w.modifier_rect(m));
    }
    w.modifiers.retain(|m| !drop.contains(&m.id));
    w.routes.retain(|r| !old.routes.contains(&r.id));
    let Some(g) = w.generators.iter_mut().find(|g| g.id == id) else { return area };
    g.objects.clear();
    g.routes.clear();
    std::mem::take(&mut g.net_roads).iter().for_each(|e| w.road_net.remove_edge(*e));
    let removed = std::mem::take(&mut g.removed);
    let back: Vec<Obj> = removed.iter().map(|r| { let m = w.objects.intern(&r.model); r.object(m) }).collect();
    let count = back.len();
    change.extend(w.objects.insert_many(back, count).into_iter().map(|(i, o)| (i, None, Some(o))));
    area
}

/// A road of the game's parts that a generator laid, ready for the map.
pub struct LaidRoad {
    pub name: String,
    pub family: String,
    /// What the road is drawn through, for changing it later.
    pub points: Vec<[f32; 2]>,
    pub road: RoadResult,
    pub settings: dayz_road_tool::document::RoutingSettings,
    /// Heights of the levelled road bed along its line; empty when the ground is left alone.
    pub profile: Vec<[f32; 3]>,
    pub width: f32,
    /// It is a motorway; the width is that of both carriageways.
    pub motorway: Option<crate::road_net::motorway::Motorway>,
}

/// How the ground beside a road is levelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bank {
    pub grading: RoadGrading,
    /// Metres over which the levelled ground meets the land beside it.
    pub falloff: f32,
}

/// Adds the ground `r` to `area`.
pub fn widen(area: &mut Option<Rect>, r: Option<Rect>) {
    if let Some(r) = r {
        *area = Some(area.map_or(r, |a| a.union(r)));
    }
}

/// Puts `roads` on the map with the ground under them levelled. The models of their objects
/// count in `models`, which gives those of the map. Gives the ids of the roads; the ground is
/// not worked out anew yet, only noted in `area`.
pub fn put_roads(w: &mut World, roads: Vec<LaidRoad>, models: &[u32], layer: u16, bank: impl Fn(f32) -> Bank, change: &mut Vec<Moved>, area: &mut Option<Rect>) -> Vec<u64> {
    let ground = roads.iter().any(|r| !r.profile.is_empty()).then(|| w.ground().into_owned());
    let mut routes = Vec::with_capacity(roads.len());
    for r in roads {
        let bank = bank(r.width);
        let count = r.road.objects.len();
        let parts: Vec<Obj> = r.road.objects.iter().map(|o| { let mut o = *o; o.model = models[o.model as usize]; o.set_layer(layer); o }).collect();
        let mut objects = Vec::with_capacity(count);
        for (i, o) in w.objects.insert_many(parts, count) {
            objects.push(i);
            change.push((i, None, Some(o)));
        }
        let mut route = RoadRoute { motorway: r.motorway,
            name: r.name, family: r.family, points: r.points.clone(), centerline: r.road.centerline, objects, id: crate::library::new_id(), decks: r.road.decks, terrain_route: false,
            settings: r.settings, grade: !r.profile.is_empty(), grade_width: r.width + 1.0, grade_falloff: bank.falloff, grading: bank.grading, profile: r.profile, modifier: None, parts: r.road.parts, fitted: r.points, method: Default::default(),
        };
        if let Some(ground) = ground.as_ref().filter(|_| route.grade) {
            let mid = w.new_modifier_id();
            if let Some(m) = crate::gen::road_modifier(ground, mid, &route.name, &route.centerline, route.grade_width, route.grade_falloff, &route.decks, &route.grading, &route.profile) {
                widen(area, w.modifier_rect(&m));
                w.modifiers.push(m);
                route.modifier = Some(mid);
            }
        }
        routes.push(route.id);
        w.routes.push(route);
    }
    routes
}

/// What [`take_off`] changed.
#[derive(Default)]
pub struct Taken {
    /// In the order they undo.
    pub changes: Vec<Change>,
    /// The ground and the part of the mask that changed.
    pub height: Option<Rect>,
    pub mask: Option<Rect>,
}

/// Takes the generators `gone` off the map with all they made, for one that made them as part of
/// its own work, such as the places of a settlement network. Those in `emptied` stay, but lose
/// what they made.
pub fn take_off(w: &mut World, gone: &[u64], emptied: &[u64]) -> Taken {
    let mut out = Taken::default();
    let ids: Vec<u64> = w.generators.iter().map(|g| g.id).filter(|id| gone.contains(id) || emptied.contains(id)).collect();
    if ids.is_empty() {
        return out;
    }
    let before = (w.generators.clone(), w.modifiers.clone(), w.routes.clone(), w.road_net.clone());
    let mut change = Vec::new();
    for id in &ids {
        widen(&mut out.height, clear(w, *id, &mut change));
    }
    let masks: Vec<u32> = w.generators.iter_mut().filter(|g| ids.contains(&g.id)).filter_map(|g| g.mask_modifier.take()).filter(|m| w.mask_mods.position(*m).is_some()).collect();
    w.generators.retain(|g| !gone.contains(&g.id));
    if !change.is_empty() {
        out.changes.push(Change::Objects(change));
    }
    out.changes.extend([Change::Generators(before.0), Change::Routes(before.2)]);
    if w.road_net != before.3 {
        out.changes.push(Change::RoadNet(before.3));
    }
    if out.height.is_some() {
        out.changes.push(Change::Modifiers(before.1));
        w.recompose(out.height);
    }
    if !masks.is_empty() {
        out.changes.push(Change::MaskMods(w.mask_mods.modifiers.clone()));
        for m in masks {
            let r = w.mask_remove(m);
            widen(&mut out.mask, r);
        }
    }
    out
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
pub fn move_net_roads(w: &mut World, roads: &[u64], m: &Motion) {
    let ends: HashSet<u64> = w.road_net.edges.iter().filter(|e| roads.contains(&e.id)).flat_map(|e| [e.a, e.b]).collect();
    for n in w.road_net.nodes.iter_mut().filter(|n| ends.contains(&n.id)) {
        n.pos = m.apply(n.pos);
    }
}
