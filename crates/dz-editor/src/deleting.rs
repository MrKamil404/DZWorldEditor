//! Deleting generators, routes and modifiers together with what they made. When something
//! else hangs on what is deleted, a window asks what of it to keep; all of it is one step to
//! undo.
use crate::app::{App, Dialog};
use crate::i18n::{t, tf};
use dz_core::edit::Change;
use dz_core::library::GenTarget;
use eframe::egui;

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Generator(u64),
    /// What these generators made; they stay with their settings, as if they had not run yet.
    /// The last ones keep their rivers and ponds.
    Results(Vec<u64>, Vec<u64>),
    /// A road or track, by its id.
    Route(u64),
    /// A generated road, or some of its parts.
    NetRoad(Vec<u64>),
    /// One or more terrain modifiers.
    Modifiers(Vec<u64>),
    MaskModifier(u32),
    /// One or more shapes `(layer_index, shape_index)`.
    Shapes(Vec<(usize, usize)>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The objects a generator placed or the models of a route.
    Objects,
    /// The streets a village or town laid; what is kept stays as roads of their own.
    Streets,
    /// The objects a generator took off the map come back.
    Restore,
    /// The terrain change of a generator or route.
    Terrain,
    /// The surface a generator painted.
    Surface,
    /// Its part of the satellite image.
    Satellite,
    /// What a modifier belongs to: its generator, route or object.
    Owner,
    /// The generators that follow a route.
    Followers,
    /// The places of a settlement network, with their names in the key points.
    Places,
    /// The shape the deleted terrain modifiers gave the ground stays, written into the
    /// sculpted terrain (the heightmap exported as ASC).
    KeepTerrain,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub kind: Kind,
    pub label: String,
    /// Deleted too, when set.
    pub remove: bool,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub target: Target,
    pub title: String,
    pub parts: Vec<Part>,
    /// In team work, who made what is deleted when it is someone else, with the key the
    /// warnings know it by.
    pub owner: Option<(String, String)>,
    /// Extra warning shown when something broader (such as a layer-wide generator) depends on the
    /// target.
    pub note: Option<String>,
}

impl Plan {
    fn removes(&self, k: Kind) -> bool {
        self.parts.iter().any(|p| p.kind == k && p.remove)
    }
}

pub fn plan(app: &App, target: Target) -> Option<Plan> {
    let w = &app.doc.as_ref()?.world;
    let alive = |ids: &[u32]| ids.iter().filter(|id| w.objects.get(**id).is_some()).count();
    let mut parts = Vec::new();
    let mut part = |kind, label: String, remove| parts.push(Part { kind, label, remove });
    let mut note: Option<String> = None;
    let title = match &target {
        Target::Generator(id) => {
            let g = w.generators.iter().find(|g| g.id == *id)?;
            let n = alive(&g.objects);
            if n > 0 { part(Kind::Objects, tf("The objects it placed ({0})", &[&n.to_string()]), true); }
            let streets: Vec<&dz_core::world::RoadRoute> = w.routes.iter().filter(|r| g.routes.contains(&r.id)).collect();
            let made: std::collections::HashSet<u64> = g.net_roads.iter().copied().collect();
            let made = w.road_net.whole_roads().iter().filter(|r| r.edges.iter().any(|e| made.contains(e))).count();
            let network = matches!(g.kind, dz_core::library::GeneratorKind::Roads(_));
            if streets.len() + made > 0 { part(Kind::Streets, tf(if network { "Its roads ({0})" } else { "Its streets ({0})" }, &[&(streets.len() + made).to_string()]), true); }
            if !g.removed.is_empty() { part(Kind::Restore, tf("Put back the objects it removed ({0})", &[&g.removed.len().to_string()]), true); }
            if [g.modifier, g.river_modifier].into_iter().flatten().any(|m| w.modifiers.iter().any(|x| x.id == m)) {
                part(Kind::Terrain, t("Its change of the terrain"), true);
                part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
            }
            let mine: std::collections::HashSet<u32> = if streets.is_empty() { Default::default() } else { g.objects.iter().copied().collect() };
            if streets.iter().any(|r| r.modifier.is_some()) || w.modifiers.iter().any(|m| m.attached.is_some_and(|a| mine.contains(&a))) {
                part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
            }
            if g.mask_modifier.is_some_and(|m| w.mask_mods.position(m).is_some()) { part(Kind::Surface, t("The surface it painted"), true); }
            if g.sat_modifier.is_some_and(|m| w.sat.position(m).is_some()) { part(Kind::Satellite, t("Its part of the satellite image"), true); }
            let places = places_of(w, g).len();
            if places > 0 { part(Kind::Places, tf("Its places with all that stands there ({0})", &[&places.to_string()]), true); }
            tf("Delete generator {0}", &[&g.name])
        }
        Target::Results(ids, but_water) => {
            if !w.generators.iter().any(|g| ids.contains(&g.id) || but_water.contains(&g.id)) { return None; }
            t("Clear what was made before")
        }
        Target::Route(id) => {
            let r = w.routes.iter().find(|r| r.id == *id)?;
            let n = alive(&r.objects);
            if n > 0 { part(Kind::Objects, tf("Its models ({0})", &[&n.to_string()]), true); }
            if r.modifier.is_some_and(|m| w.modifiers.iter().any(|x| x.id == m)) {
                part(Kind::Terrain, t("The terrain levelled under it"), true);
                part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
            }
            let followers = w.generators.iter().filter(|g| g.target == GenTarget::Route(*id)).count();
            if followers > 0 { part(Kind::Followers, tf("The generators along it and what they made ({0})", &[&followers.to_string()]), true); }
            tf("Delete route {0}", &[&r.name])
        }
        Target::NetRoad(parts_of_it) => {
            let first = parts_of_it.iter().filter_map(|e| w.road_net.edge(*e)).min_by_key(|e| e.id)?;
            let followers = w.generators.iter().filter(|g| on_parts(&g.target, parts_of_it)).count();
            if followers > 0 { part(Kind::Followers, tf("The generators along it and what they made ({0})", &[&followers.to_string()]), true); }
            tf("Delete route {0}", &[&dz_core::team::road_name(&first.family, first.id)])
        }
        Target::Modifiers(ids) => {
            let mut valid: Vec<u64> = ids.iter().copied().filter(|id| w.modifiers.iter().any(|m| m.id == *id)).collect();
            valid.sort_unstable();
            valid.dedup();
            if valid.is_empty() { return None; }
            if valid.len() == 1 {
                let id = valid[0];
                let m = w.modifiers.iter().find(|m| m.id == id)?;
                if let Some(r) = w.routes.iter().find(|r| r.modifier == Some(id)) {
                    part(Kind::Owner, tf("Delete the route {0} too", &[&r.name]), false);
                } else if let Some(g) = w.generators.iter().find(|g| g.modifier == Some(id) || g.river_modifier == Some(id)) {
                    part(Kind::Owner, tf("Delete the generator {0} too", &[&g.name]), false);
                } else if let Some(o) = m.attached.and_then(|a| w.objects.get(a)) {
                    let name = w.objects.model_path(o).rsplit('\\').next().unwrap_or("").to_string();
                    part(Kind::Owner, tf("Delete the object {0} too", &[&name]), false);
                }
                part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
                tf("Delete terrain modifier {0}", &[&m.name])
            } else {
                let owners = valid.iter().filter(|&&id| {
                    let m = w.modifiers.iter().find(|m| m.id == id);
                    w.routes.iter().any(|r| r.modifier == Some(id))
                        || w.generators.iter().any(|g| g.modifier == Some(id) || g.river_modifier == Some(id))
                        || m.and_then(|m| m.attached).is_some_and(|a| w.objects.get(a).is_some())
                }).count();
                if owners > 0 {
                    part(Kind::Owner, tf("Delete what they belong to ({0})", &[&owners.to_string()]), false);
                }
                part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
                tf("Delete {0} terrain modifiers", &[&valid.len().to_string()])
            }
        }
        Target::MaskModifier(id) => {
            let at = w.mask_mods.position(*id)?;
            if let Some(g) = w.generators.iter().find(|g| g.mask_modifier == Some(*id)) {
                part(Kind::Owner, tf("Delete the generator {0} too", &[&g.name]), false);
            }
            tf("Delete mask modifier {0}", &[&w.mask_mods.modifiers[at].name])
        }
        Target::Shapes(shapes) => {
            let valid: Vec<(usize, usize)> = shapes.iter().copied().filter(|(l, s)| w.shape_layers.get(*l).is_some_and(|sl| *s < sl.shapes.len())).collect();
            if valid.is_empty() { return None; }
            let direct: Vec<&dz_core::library::GeneratorInstance> = w.generators.iter().filter(|g| on_shapes(&g.target, w, &valid)).collect();
            if !direct.is_empty() {
                part(Kind::Followers, tf("The generators on it and what they made ({0})", &[&direct.len().to_string()]), true);
                if direct.iter().any(|g| [g.modifier, g.river_modifier].into_iter().flatten().any(|m| w.modifiers.iter().any(|x| x.id == m))) {
                    part(Kind::KeepTerrain, t("Keep the terrain as it is for good (written into the heightmap)"), false);
                }
            }
            let layer_names: std::collections::HashSet<&str> = valid.iter().filter_map(|(l, _)| w.shape_layers.get(*l).map(|sl| sl.name.as_str())).collect();
            let layer_gens = w.generators.iter().filter(|g| matches!(&g.target, GenTarget::Layer(name) if layer_names.contains(name.as_str()))).count();
            if layer_gens > 0 {
                note = Some(tf("Used by {0} layer generator(s). Re-running them will no longer include the deleted shape.", &[&layer_gens.to_string()]));
            }
            if valid.len() == 1 {
                let (l, s) = valid[0];
                let sh = &w.shape_layers[l].shapes[s];
                let label = if !sh.name().is_empty() {
                    sh.name().to_string()
                } else {
                    let kind = match sh.kind {
                        dz_core::shapes::ShapeKind::Point => t("Point"),
                        dz_core::shapes::ShapeKind::Polyline => t("Polyline"),
                        dz_core::shapes::ShapeKind::Polygon => t("Polygon"),
                    };
                    format!("{kind} #{}", s + 1)
                };
                tf("Delete shape {0}", &[&label])
            } else {
                tf("Delete {0} shapes", &[&valid.len().to_string()])
            }
        }
    };
    // Made by someone else in team work.
    let (key, author) = match &target {
        // Of several people who made parts of it, someone else than this one.
        Target::NetRoad(parts) => {
            let mine = |e: &&u64| [w.team_me.as_str(), ""].contains(&w.net_road_author(**e));
            (String::new(), parts.iter().find(|e| !mine(e)).map_or("", |e| w.net_road_author(*e)))
        }
        Target::Generator(id) | Target::Route(id) => (format!("id:{id}"), w.author(*id)),
        Target::Modifiers(ids) => {
            let mine = |id: &&u64| [w.team_me.as_str(), ""].contains(&w.author(**id));
            match ids.iter().find(|id| !mine(id)) {
                Some(id) => (format!("id:{id}"), w.author(*id)),
                None => (String::new(), ""),
            }
        }
        Target::MaskModifier(id) => (format!("mask:{id}"), w.mask_mod_author(*id)),
        Target::Shapes(_) | Target::Results(..) => (String::new(), ""),
    };
    let owner = (!w.team_me.is_empty() && !author.is_empty() && author != w.team_me).then(|| (key, author.to_string()));
    Some(Plan { target, title, parts, owner, note })
}

/// The generators of the places of a settlement network that are on the map.
fn places_of(w: &dz_core::world::World, g: &dz_core::library::GeneratorInstance) -> Vec<u64> {
    let dz_core::library::GeneratorKind::Places(p) = &g.kind else { return Vec::new() };
    p.places.iter().chain(&p.gone).filter_map(|p| p.town).filter(|t| w.generators.iter().any(|x| x.id == *t)).collect()
}

/// Whether a generator targets one of `shapes` directly.
fn on_shapes(target: &GenTarget, w: &dz_core::world::World, shapes: &[(usize, usize)]) -> bool {
    matches!(target, GenTarget::Shape { layer, index } if shapes.iter().any(|(l, s)| *s == *index && w.shape_layers.get(*l).is_some_and(|sl| sl.name == *layer)))
}

/// Whether a generator follows one of these parts of a generated road.
fn on_parts(target: &GenTarget, parts: &[u64]) -> bool {
    matches!(target, GenTarget::Route(id) if parts.contains(id))
}

/// Deletes `target`; when anything else hangs on it, a window first asks what to keep.
pub fn request(app: &mut App, mut target: Target) {
    app.ensure_mod_layers();
    // A motorway goes with both its carriageways.
    if let (Target::NetRoad(parts), Some(doc)) = (&mut target, &app.doc) {
        parts.extend(doc.world.road_net.other_carriageway(parts));
    }
    let Some(plan) = plan(app, target) else { return };
    // Only what a modifier belongs to is a real question; the effects of a generator or a
    // route are asked about too, as they may be worth keeping.
    if plan.parts.is_empty() && plan.owner.is_none() && plan.note.is_none() {
        execute(app, &plan);
    } else {
        app.dialog = Dialog::Delete(plan);
    }
}

/// The window that asks what to keep. Returns true when it is done.
pub fn window(app: &mut App, ctx: &egui::Context, plan: &mut Plan, open: &mut bool) -> bool {
    let mut done = false;
    egui::Window::new(format!("{} {}", crate::icons::TRASH, plan.title)).collapsible(false).resizable(false).open(open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        if let Some((_, owner)) = &plan.owner {
            ui.colored_label(crate::theme::pal().warn, tf("{0} made this. Delete it anyway? It goes from their copy too when they merge your changes.", &[owner]));
            ui.add_space(4.0);
        }
        if let Some(note) = &plan.note {
            ui.colored_label(crate::theme::pal().warn, note);
            ui.add_space(4.0);
        }
        if plan.parts.iter().any(|p| p.kind != Kind::KeepTerrain) {
            ui.label(t("Delete with it:"));
        }
        for p in plan.parts.iter_mut().filter(|p| p.kind != Kind::KeepTerrain) {
            ui.checkbox(&mut p.remove, &p.label);
        }
        // Keeping the ground only means something when the terrain change goes.
        let terrain_goes = matches!(plan.target, Target::Modifiers(_))
            || plan.parts.iter().any(|p| matches!(p.kind, Kind::Terrain | Kind::Streets) && p.remove)
            || (matches!(plan.target, Target::Shapes(_)) && plan.removes(Kind::Followers));
        if let Some(p) = plan.parts.iter_mut().find(|p| p.kind == Kind::KeepTerrain) {
            ui.add_space(4.0);
            ui.add_enabled(terrain_goes, egui::Checkbox::new(&mut p.remove, &p.label)).on_hover_text(t("The ground keeps the shape the modifier gave it, and it is part of the exported heightmap; without this, the terrain goes back to how it was before the modifier."));
        }
        if plan.parts.iter().any(|p| p.kind != Kind::KeepTerrain) {
            ui.weak(t("What is not ticked stays on the map. All of it can be undone in one step."));
        } else {
            ui.weak(t("It can be undone."));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new(format!("{} {}", crate::icons::TRASH, t("Delete"))).color(egui::Color32::WHITE)).fill(crate::theme::pal().error)).clicked() {
                execute(app, plan);
                done = true;
            }
            if ui.button(t("Cancel")).clicked() {
                done = true;
            }
        });
    });
    done
}

/// Deletes what the plan says, as one step of the history.
pub fn execute(app: &mut App, plan: &Plan) {
    app.ensure_mod_layers();
    // Asked about already: no second word after it is gone.
    if let Some((key, _)) = &plan.owner {
        app.team_warned.insert(key.clone());
    }
    let Some(doc) = app.doc.as_mut() else { return };
    let w = &mut doc.world;
    let label = plan.title.clone();
    let (gens_before, routes_before, mods_before, masks_before, holes_before) = (w.generators.clone(), w.routes.clone(), w.modifiers.clone(), w.mask_mods.modifiers.clone(), w.holes.clone());
    let sats_before = w.sat.modifiers.clone();
    let mut objects: Vec<u32> = Vec::new();
    let mut restore = Vec::new();
    let mut drop_mods: Vec<u64> = Vec::new();
    let mut drop_masks: Vec<u32> = Vec::new();
    let mut drop_gens: Vec<u64> = Vec::new();
    let mut drop_routes: Vec<u64> = Vec::new();
    let net_before = (matches!(plan.target, Target::NetRoad(_)) || w.generators.iter().any(|g| !g.net_roads.is_empty())).then(|| w.road_net.clone());
    let points_before = plan.removes(Kind::Places).then(|| w.keypoints.clone());
    let shapes_before = matches!(plan.target, Target::Shapes(_)).then(|| w.shape_layers.clone());
    let mut shapes_changed = false;
    // A generator with everything it made, as far as the plan lets it go.
    let take_generator = |w: &dz_core::world::World, id: u64, all: bool, objects: &mut Vec<u32>, restore: &mut Vec<dz_core::library::RemovedObject>, drop_mods: &mut Vec<u64>, drop_masks: &mut Vec<u32>, drop_gens: &mut Vec<u64>| {
        let Some(g) = w.generators.iter().find(|g| g.id == id) else { return };
        drop_gens.push(id);
        if all || plan.removes(Kind::Objects) { objects.extend(&g.objects); }
        if all || plan.removes(Kind::Restore) { restore.extend(g.removed.iter().cloned()); }
        if all || plan.removes(Kind::Terrain) { drop_mods.extend(g.modifier.into_iter().chain(g.river_modifier)); }
        if let Some(m) = g.mask_modifier.filter(|_| all || plan.removes(Kind::Surface)) { drop_masks.push(m); }
        if all || plan.removes(Kind::Streets) {
            for r in w.routes.iter().filter(|r| g.routes.contains(&r.id)) {
                objects.extend(&r.objects);
                drop_mods.extend(r.modifier);
            }
        }
    };
    match &plan.target {
        Target::Generator(id) => {
            take_generator(w, *id, false, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens);
            if plan.removes(Kind::Places) {
                let network = w.generators.iter().find(|g| g.id == *id).cloned();
                for town in network.iter().flat_map(|g| places_of(w, g)) { take_generator(w, town, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens); }
                if let Some(dz_core::library::GeneratorKind::Places(p)) = network.map(|g| g.kind) { p.take_labels(&mut w.keypoints); }
            }
        }
        Target::Results(ids, but_water) => {
            ids.iter().for_each(|id| take_generator(w, *id, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens));
            for g in w.generators.iter().filter(|g| but_water.contains(&g.id)) {
                let water = |id: &u32| w.objects.get(*id).is_some_and(|o| dz_core::objects::is_water_model(w.objects.model_path(o)));
                objects.extend(g.objects.iter().filter(|o| !water(o)));
                drop_masks.extend(g.mask_modifier);
            }
        }
        Target::Route(id) => {
            if let Some(r) = w.routes.iter().find(|r| r.id == *id) {
                drop_routes.push(*id);
                if plan.removes(Kind::Objects) { objects.extend(&r.objects); }
                if let Some(m) = r.modifier.filter(|_| plan.removes(Kind::Terrain)) { drop_mods.push(m); }
            }
            if plan.removes(Kind::Followers) {
                let followers: Vec<u64> = w.generators.iter().filter(|g| g.target == GenTarget::Route(*id)).map(|g| g.id).collect();
                for g in followers { take_generator(w, g, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens); }
            }
        }
        Target::NetRoad(parts) => {
            parts.iter().for_each(|e| w.road_net.remove_edge(*e));
            if plan.removes(Kind::Followers) {
                let followers: Vec<u64> = w.generators.iter().filter(|g| on_parts(&g.target, parts)).map(|g| g.id).collect();
                for g in followers { take_generator(w, g, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens); }
            }
        }
        Target::Modifiers(ids) => {
            drop_mods.extend(ids.iter().copied());
            if plan.removes(Kind::Owner) {
                for &id in ids {
                    if let Some(r) = w.routes.iter().find(|r| r.modifier == Some(id)) {
                        drop_routes.push(r.id);
                        objects.extend(&r.objects);
                    } else if let Some(g) = w.generators.iter().find(|g| g.modifier == Some(id) || g.river_modifier == Some(id)).map(|g| g.id) {
                        if !drop_gens.contains(&g) {
                            take_generator(w, g, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens);
                        }
                    } else if let Some(a) = w.modifiers.iter().find(|m| m.id == id).and_then(|m| m.attached) {
                        objects.push(a);
                    }
                }
            }
        }
        Target::MaskModifier(id) => {
            drop_masks.push(*id);
            if plan.removes(Kind::Owner) {
                if let Some(g) = w.generators.iter().find(|g| g.mask_modifier == Some(*id)).map(|g| g.id) {
                    take_generator(w, g, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens);
                }
            }
        }
        Target::Shapes(shapes) => {
            if plan.removes(Kind::Followers) {
                let followers: Vec<u64> = w.generators.iter().filter(|g| on_shapes(&g.target, w, shapes)).map(|g| g.id).collect();
                for g in followers {
                    take_generator(w, g, true, &mut objects, &mut restore, &mut drop_mods, &mut drop_masks, &mut drop_gens);
                }
            }
            let mut sorted: Vec<(usize, usize)> = shapes.clone();
            sorted.sort_unstable();
            sorted.dedup();
            for (l, s) in sorted.into_iter().rev() {
                if let Some(layer) = w.shape_layers.get_mut(l) {
                    if s < layer.shapes.len() {
                        let layer_name = layer.name.clone();
                        layer.shapes.remove(s);
                        shapes_changed = true;
                        // Keep remaining shape-targeted generators pointing at the right index.
                        for g in &mut w.generators {
                            if let GenTarget::Shape { layer, index } = &mut g.target {
                                if *layer == layer_name && *index > s {
                                    *index -= 1;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    // Objects go, and the modifiers that follow them go with them.
    let mut change = Vec::new();
    for id in objects {
        if let Some(o) = w.objects.remove(id) {
            change.push((id, Some(o), None));
            drop_mods.extend(w.modifiers.iter().filter(|m| m.attached == Some(id)).map(|m| m.id));
        }
    }
    for saved in &restore {
        let model = w.objects.intern(&saved.model);
        let o = saved.object(model);
        change.push((w.objects.insert(o), None, Some(o)));
    }
    // An object whose ground followed it stood at a height of its own; without that ground
    // it goes back down onto the terrain.
    let grounded: Vec<u32> = w.modifiers.iter().filter(|m| m.follow && drop_mods.contains(&m.id)).filter_map(|m| m.attached).collect();
    for id in grounded {
        if let Some(o) = w.objects.get(id).copied() {
            let down = crate::app::on_ground(&app.db, w.objects.model_path(&o), o);
            if down != o {
                w.objects.update(id, down);
                change.push((id, Some(o), Some(down)));
            }
        }
    }
    let objects_changed = !change.is_empty();
    let drop_holes: Vec<[u32; 2]> = w
        .generators
        .iter()
        .filter(|g| drop_gens.contains(&g.id))
        .flat_map(|g| g.holes.iter().copied())
        .collect();
    let dropped_underground = w
        .generators
        .iter()
        .any(|g| drop_gens.contains(&g.id) && matches!(g.kind, dz_core::library::GeneratorKind::Underground(_)));
    let dropped_ponds = w
        .generators
        .iter()
        .any(|g| drop_gens.contains(&g.id) && matches!(g.kind, dz_core::library::GeneratorKind::Pond(_) | dz_core::library::GeneratorKind::Dam(_) | dz_core::library::GeneratorKind::Biomes(_)));
    // What stays forgets what was deleted, so that running it again starts afresh.
    let emptied = matches!(plan.target, Target::Results(..));
    if emptied {
        for g in w.generators.iter_mut().filter(|g| drop_gens.contains(&g.id)) {
            *g = dz_core::library::GeneratorInstance::new(g.id, g.name.clone(), g.kind.clone(), g.target.clone());
        }
    } else {
        w.generators.retain(|g| !drop_gens.contains(&g.id));
        // A place deleted by hand is left out of its settlement network, and does not come back.
        for g in &mut w.generators {
            if let dz_core::library::GeneratorKind::Places(p) = &mut g.kind { p.leave_out(&drop_gens); }
        }
    }
    let mut holes_changed = false;
    if !drop_holes.is_empty() {
        let kept_holes: std::collections::HashSet<[u32; 2]> = w.generators.iter().flat_map(|g| g.holes.iter().copied()).collect();
        for c in drop_holes {
            if !kept_holes.contains(&c) {
                w.holes.remove(&c);
            }
        }
        if w.holes != holes_before {
            w.holes_rev += 1;
            holes_changed = true;
        }
    }
    // The satellite image of the generators that go, unless it is to stay.
    let asked = |id: u64| plan.target == Target::Generator(id);
    let mut drop_sats: Vec<u32> = gens_before.iter().filter(|g| drop_gens.contains(&g.id) && (!asked(g.id) || plan.removes(Kind::Satellite))).filter_map(|g| g.sat_modifier).collect();
    if let Target::Results(_, but_water) = &plan.target {
        for g in w.generators.iter_mut().filter(|g| but_water.contains(&g.id)) {
            drop_sats.extend(g.sat_modifier.take());
            g.objects.retain(|o| w.objects.get(*o).is_some());
        }
    }
    for g in &mut w.generators {
        if g.modifier.is_some_and(|m| drop_mods.contains(&m)) { g.modifier = None; }
        if g.river_modifier.is_some_and(|m| drop_mods.contains(&m)) { g.river_modifier = None; }
        if g.mask_modifier.is_some_and(|m| drop_masks.contains(&m)) { g.mask_modifier = None; }
    }
    // The streets of a town that goes; when they are kept, they stay as roads of their own.
    for g in gens_before.iter().filter(|g| drop_gens.contains(&g.id) && (!asked(g.id) || plan.removes(Kind::Streets))) {
        drop_routes.extend(&g.routes);
        g.net_roads.iter().for_each(|e| w.road_net.remove_edge(*e));
    }
    w.routes.retain(|r| !drop_routes.contains(&r.id));
    for r in &mut w.routes {
        // A route whose levelling was deleted no longer levels the terrain.
        if r.modifier.is_some_and(|m| drop_mods.contains(&m)) { r.modifier = None; r.grade = false; }
    }
    let terrain = w.modifiers.iter().any(|m| drop_mods.contains(&m.id));
    // The ground keeps the shape they gave it, in the sculpted terrain.
    let baked = if terrain && plan.removes(Kind::KeepTerrain) { dz_core::edit::bake_modifiers(w, &drop_mods) } else { None };
    w.modifiers.retain(|m| !drop_mods.contains(&m.id));
    let mut mask_area = None;
    for m in &drop_masks {
        if let Some(r) = w.mask_remove(*m) { mask_area = Some(mask_area.map_or(r, |a: dz_core::terrain::Rect| a.union(r))); }
    }
    let mut sat_area = Vec::new();
    for m in &drop_sats { sat_area.extend(w.sat_remove(*m)); }
    let mut group = Vec::new();
    if objects_changed { group.push(Change::Objects(change)); doc.dirty.objects = true; }
    group.push(Change::Generators(gens_before));
    group.push(Change::Routes(routes_before));
    if let Some(before) = net_before.filter(|n| *n != w.road_net) {
        group.push(Change::RoadNet(before));
        app.net.selected_edge = None;
        app.net.mark(None);
    }
    if let Some((before, _)) = baked {
        group.push(Change::Height(before));
        doc.dirty.height = true;
    }
    if let Some(before) = shapes_before {
        if shapes_changed {
            group.push(Change::Shapes(before));
        }
    }
    if let Some(before) = points_before { group.push(Change::KeyPoints(before)); }
    if terrain { group.push(Change::Modifiers(mods_before)); }
    if !drop_masks.is_empty() { group.push(Change::MaskMods(masks_before)); }
    if !drop_sats.is_empty() { group.push(Change::Satellite(sats_before)); }
    if holes_changed { group.push(Change::Holes(holes_before)); }
    doc.history.push(label, Change::Group(group));
    if dropped_underground {
        let root = app.settings.tools.work_drive.clone();
        let _ = dz_core::underground::sync_folder(&doc.world, &root);
        if let Some(mut m) = doc.world.mission.take() {
            dz_core::road_net::tunnel::sync_mission_triggers(&doc.world, root.is_dir().then_some(root.as_path()), &mut m);
            doc.world.mission = Some(m);
        }
    }
    if dropped_ponds {
        let root = app.settings.tools.work_drive.clone();
        let _ = dz_core::ponds::sync_folder(&doc.world, &root);
        let _ = dz_core::hydro_dam::sync_folder(&doc.world, &root);
    }
    if terrain {
        doc.world.recompose(None);
        app.whole_height_changed();
    }
    if holes_changed {
        if let Some(d) = &app.doc {
            app.renderer.lock().unwrap().set_holes(&d.world);
        }
    }
    if let Some(r) = mask_area { app.mask_recomposed(r); }
    for r in sat_area { app.satellite_changed(r); }
    if app.sat.active.is_some_and(|m| drop_sats.contains(&m)) { app.sat.active = None; }
    if let Some(d) = &app.doc {
        app.selection.retain(|i| d.world.objects.get(*i).is_some());
    }
    app.selection_rev += 1;
    if !emptied && app.selected_generator.is_some_and(|id| drop_gens.contains(&id)) { app.selected_generator = None; }
    app.selected_modifiers.retain(|id| !drop_mods.contains(id));
    if matches!(plan.target, Target::Shapes(_)) {
        app.shape.selection.clear();
        app.shape.vertices.clear();
    }
    if !drop_routes.is_empty() {
        app.line.selected_route = None;
        app.line.selected_point = None;
    }
}
