//! The generator of villages, towns and cities in the editor: its settings, the outline of the
//! place on the map, and running it. The work itself is in [`dz_core::town`].
use super::*;
use dz_core::town::{self, Area, TownBridgeKind, TownBuilding, TownFence, TownFront, TownGen, TownIndustrialKind, TownLayout, TownPavement, TownRegion, TownRole, TownSize};

/// What the panel needs to know besides the settings.
pub(super) struct PanelContext {
    /// Road types to choose from.
    families: Vec<String>,
    /// The place is given by a point, so its size is a radius.
    by_point: bool,
    /// The kits of the user's own models for bridges: file, name, and whether the project has it.
    kits: Vec<(String, String, bool)>,
    /// Metres from the middle to a kerb at the edge of main streets, side streets, and lanes.
    kerbs: [f32; 3],
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Town(g) = kind else { return None };
    let kerbs = [&g.streets.main_road, &g.streets.side_road, &g.streets.lane_road].map(|f| town::kerb_at_edge(&app.road_catalog, f));
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    let kits = crate::kits_ui::choices(app).into_iter().filter(|(_, m, _)| m.kind() == "bridge").map(|(file, m, kept)| (file, m.name, kept)).collect();
    Some(PanelContext { families: app.road_families.clone(), by_point: target.is_none_or(|t| matches!(t, GenTarget::Point(_) | GenTarget::Map)), kits, kerbs })
}

/// The ground a generator builds on: a circle round its point, or its polygons.
fn area_of(w: &World, target: &GenTarget, g: &TownGen) -> Option<Area> {
    match target {
        GenTarget::Point(p) => Some(Area::round(*p, g.radius)),
        GenTarget::Map => { let s = w.meta.size_m() * 0.5; Some(Area::round([s, s], g.radius)) }
        _ => Area::of(target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()),
    }
}

/// A circle on the ground, as a closed line.
pub(super) fn ring(p: [f32; 2], r: f32) -> Vec<[f32; 2]> {
    (0..=72).map(|k| { let (s, c) = (k as f32 / 72.0 * std::f32::consts::TAU).sin_cos(); [p[0] + s * r, p[1] + c * r] }).collect()
}

/// The outline of the selected place and of its parts, to draw over the map: each line with how
/// strong it is drawn.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(g) = app.selected_generator.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let (GeneratorKind::Town(t), GenTarget::Point(p)) = (&g.kind, &g.target) else { return Vec::new() };
    vec![(ring(*p, t.radius), 1.0), (ring(*p, t.radius * t.outer.max(t.middle)), 0.45), (ring(*p, t.radius * t.middle), 0.45)]
}

/// Copies the kits its bridges are made of into the project; false where one is gone.
fn take_kits(app: &mut App, id: u64) -> bool {
    let Some(d) = app.doc.as_mut() else { return true };
    let Some(GeneratorKind::Town(g)) = d.world.generators.iter().find(|g| g.id == id).map(|g| &g.kind) else { return true };
    let b = &g.streets.bridges;
    let kinds: Vec<String> = b.roads.iter().filter(|r| b.on && r.kind == TownBridgeKind::Generated).map(|r| r.style.clone()).collect();
    copy_kits(d, &kinds)
}

/// Copies the kits among `kinds` of bridges and tunnels into the project; false where one is gone.
pub(super) fn copy_kits(d: &mut crate::app::Doc, kinds: &[String]) -> bool {
    use dz_core::road_net::kit;
    let files: Vec<String> = kinds.iter().filter_map(|k| kit::name_in(k).map(str::to_string)).collect();
    files.iter().all(|f| kit::take_from_library(&mut d.world.pictures, &crate::kits_ui::library_dir(), f).is_ok())
}

pub(super) fn run(app: &mut App, id: u64) {
    if !take_kits(app, id) {
        app.warn(t("The kit chosen for the bridges could not be loaded"));
        return;
    }
    // Prefabs changed in the library since they were added are taken as they are now.
    if let Some(GeneratorKind::Town(g)) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)).map(|g| &mut g.kind) {
        g.take_newer_prefabs(&app.library.prefabs);
    }
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let Some(inst) = w.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Town(g) = &inst.kind else { return };
    let mut g = (**g).clone();
    let Some(area) = area_of(w, &inst.target, &g) else {
        app.warn(t("The shape this generator works on no longer exists"));
        return;
    };
    if app.road_catalog.is_empty() {
        app.warn(t("The streets need the game's road models from the work drive"));
        return;
    }
    if app.ground_locked() {
        // The ground and surfaces of a map of the game stay as the game has them.
        (g.ground.flatten, g.ground.paint, g.streets.grade) = (false, false, false);
    }
    let (label, db, catalog) = (inst.name.clone(), app.db.clone(), app.road_catalog.clone());
    let mut copy = town::copy_for(w, id, &area);
    let start = doc.history.revision;
    app.spawn(label.clone(), move |job| {
        let mut made = town::build(&mut copy, &db, &catalog, &area, &g, job)?;
        let models = model_list(&copy);
        prewarm_models(&db, &models);
        job.stage("Painting the yards");
        let paint: Vec<(u8, &[Vec<[f32; 2]>])> = made.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
        let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
        town::KeptSurfaces::of(&copy, &g).unpaint(&copy, &mut tiles);
        let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
        made.paint.clear();
        let (homes, others, streets, bridges) = (made.homes, made.others, made.roads.len(), made.bridges);
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|g| g.id == id) { return; }
            let same = d.history.revision == start;
            let put = town::put(&mut d.world, &db, id, made, &models);
            d.history.push(label.clone(), Change::Group(put.changes));
            d.dirty.objects = true;
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            // The roads are counted anew.
            (a.line.selected_route, a.line.selected_point) = (None, None);
            if a.net.selected_edge.is_some_and(|e| d.world.road_net.edge(e).is_none()) {
                a.net.selected_edge = None;
                a.net.mark(None);
            }
            if let Some(r) = put.area { a.height_changed(r); }
            let earlier = a.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| g.id == id)).and_then(|g| g.mask_modifier);
            let painted = if tiles.is_empty() {
                if let Some(m) = earlier { crate::maskmods::remove(a, m, &label); }
                earlier.is_some()
            } else {
                crate::maskmods::store_checked(a, Some(id), dz_core::maskmod::MaskKind::Paint, label.clone(), tiles, same.then_some(dropped)).is_some()
            };
            if let Some(d) = a.doc.as_mut().filter(|_| painted) { d.history.group_last(2, label.clone()); }
            if homes + others == 0 {
                a.warn(t("No building fits here. Try flatter ground, a larger area or a higher slope limit."));
            } else if bridges > 0 {
                a.info(tf("{0}: {1} homes, {2} other buildings, {3} streets, {4} bridges", &[&label, &homes.to_string(), &others.to_string(), &streets.to_string(), &bridges.to_string()]));
            } else {
                a.info(tf("{0}: {1} homes, {2} other buildings, {3} streets", &[&label, &homes.to_string(), &others.to_string(), &streets.to_string()]));
            }
        }) as Finish)
    });
}

/// Builds multiple independent settlements in parallel inside a single background task,
/// deferring `height_changed` and `upload_mask` to a single combined GPU update at the end.
/// Overlapping towns are left in `app.gen_queue` to run safely after the first wave.
pub(super) fn run_batch(app: &mut App, ids: Vec<u64>) {
    if ids.len() <= 1 {
        if let Some(id) = ids.into_iter().next() {
            run(app, id);
        }
        return;
    }
    if app.road_catalog.is_empty() {
        app.warn(t("The streets need the game's road models from the work drive"));
        return;
    }
    let mut ready_ids = Vec::with_capacity(ids.len());
    for id in ids {
        if !take_kits(app, id) {
            app.warn(t("The kit chosen for the bridges could not be loaded"));
            continue;
        }
        if let Some(GeneratorKind::Town(g)) = app.doc.as_mut().and_then(|d| d.world.generators.iter_mut().find(|g| g.id == id)).map(|g| &mut g.kind) {
            g.take_newer_prefabs(&app.library.prefabs);
        }
        ready_ids.push(id);
    }
    let Some(doc) = &app.doc else { return };
    let w = &doc.world;
    let ground_locked = app.ground_locked();
    let mut wave: Vec<(u64, String, town::TownGen, town::Area)> = Vec::new();
    let mut deferred: Vec<u64> = Vec::new();
    for id in ready_ids {
        let Some(inst) = w.generators.iter().find(|g| g.id == id) else { continue };
        let GeneratorKind::Town(g) = &inst.kind else { continue };
        let mut g = (**g).clone();
        let Some(area) = area_of(w, &inst.target, &g) else { continue };
        if ground_locked {
            (g.ground.flatten, g.ground.paint, g.streets.grade) = (false, false, false);
        }
        let overlaps = wave.iter().any(|(_, _, _, other)| {
            let d = (other.centre[0] - area.centre[0]).hypot(other.centre[1] - area.centre[1]);
            d < other.radius + area.radius + 80.0
        });
        if overlaps {
            deferred.push(id);
        } else {
            wave.push((id, inst.name.clone(), g, area));
        }
    }
    if wave.is_empty() {
        deferred.into_iter().for_each(|id| app.queue_generator(id));
        return;
    }
    if wave.len() == 1 {
        let id = wave[0].0;
        deferred.into_iter().for_each(|d| app.queue_generator(d));
        return run(app, id);
    }

    // Prepare lightweight shared snapshot once on the UI thread.
    struct TownPrep {
        id: u64,
        label: String,
        g: town::TownGen,
        area: town::Area,
        own_mods: Vec<u64>,
        old_routes: Vec<u64>,
        old_net_roads: Vec<u64>,
        mask_mod: Option<u32>,
        near: Vec<Obj>,
    }
    let waters = |g: &&GeneratorInstance| !g.courses.is_empty() || !g.ponds.is_empty();
    let known_water: std::collections::HashSet<u32> = w
        .generators
        .iter()
        .filter(waters)
        .flat_map(|g| g.objects.iter().copied())
        .filter(|i| w.objects.get(*i).is_some_and(|o| dz_core::objects::is_water_model(w.objects.model_path(o))))
        .collect();
    let water_gens: Vec<GeneratorInstance> = w
        .generators
        .iter()
        .filter(waters)
        .map(|g| GeneratorInstance { objects: Vec::new(), removed: Vec::new(), ..g.clone() })
        .collect();

    let mut base = w.lite();
    base.routes = w.routes.clone();
    base.road_net = w.road_net.clone();
    base.road_cache = w.road_cache.clone();
    base.generators = water_gens;
    let base_mods = w.modifiers.clone();
    let base_mask_mods = w.mask_mods.clone();
    let has_any_own_mods = wave.iter().any(|(id, _, _, _)| !dz_core::owned::own_modifiers(w, *id).is_empty());
    let has_any_mask_mod = wave.iter().any(|(id, _, _, _)| w.generators.iter().find(|g| g.id == *id).and_then(|g| g.mask_modifier).is_some());
    let base_height = has_any_own_mods.then(|| w.base.clone());
    let base_road_beds = has_any_own_mods.then(|| w.road_beds.clone());
    let base_mask_mods = has_any_mask_mod.then_some(base_mask_mods);
    let base_mods = has_any_own_mods.then_some(base_mods);
    let base = std::sync::Arc::new(base);

    let preps: Vec<TownPrep> = wave
        .into_iter()
        .map(|(id, label, g, area)| {
            let old = dz_core::owned::own(w, id);
            let mine: std::collections::HashSet<u32> = old.objects.iter().copied().collect();
            let r = area.radius + 80.0;
            let mut near = Vec::new();
            w.objects.for_each_in(area.centre[0] - r, area.centre[1] - r, area.centre[0] + r, area.centre[1] + r, |i, o| {
                if !mine.contains(&i) && !known_water.contains(&i) {
                    near.push(*o);
                }
            });
            let mask_mod = w.generators.iter().find(|x| x.id == id).and_then(|x| x.mask_modifier);
            let own_mods = dz_core::owned::own_modifiers(w, id);
            TownPrep { id, label, g, area, own_mods, old_routes: old.routes, old_net_roads: old.net_roads, mask_mod, near }
        })
        .collect();

    let (db, catalog) = (app.db.clone(), app.road_catalog.clone());
    let start = doc.history.revision;
    let total = preps.len();
    let title = t(dz_core::planner::Step::Buildings.name());

    app.spawn(title.clone(), move |job| {
        use rayon::prelude::*;
        let done = std::sync::atomic::AtomicUsize::new(0);
        // Bound chunk concurrency to keep peak RAM reasonable on large maps.
        let chunk_size = rayon::current_num_threads().clamp(2, 8);
        let mut results = Vec::with_capacity(total);
        for chunk in preps.chunks(chunk_size) {
            job.check()?;
            let part: Vec<anyhow::Result<_>> = chunk
                .par_iter()
                .map(|prep| {
                    job.check()?;
                    let mut copy = (*base).clone();
                    if !prep.own_mods.is_empty() {
                        if let (Some(bh), Some(bm), Some(beds)) = (&base_height, &base_mods, &base_road_beds) {
                            let mut h = bh.clone();
                            let full = h.full_rect();
                            let left: Vec<_> = bm.iter().filter(|m| !prep.own_mods.contains(&m.id)).cloned().collect();
                            dz_core::world::apply_all_modifiers(&mut h, bh, &left, full);
                            dz_core::road_net::bed::apply(&mut h, beds, full);
                            copy.height = h;
                        }
                    }
                    if let (Some(m), Some(mm)) = (prep.mask_mod, &base_mask_mods) {
                        copy.mask_mods = mm.clone();
                        copy.mask_remove(m);
                        copy.mask_mods = Default::default();
                    }
                    if !prep.old_routes.is_empty() {
                        copy.routes.retain(|r| !prep.old_routes.contains(&r.id));
                    }
                    for &e in &prep.old_net_roads {
                        copy.road_net.remove_edge(e);
                    }
                    let count = prep.near.len();
                    copy.objects.insert_many(prep.near.clone(), count);
                    let mut made = town::build(&mut copy, &db, &catalog, &prep.area, &prep.g, job)?;
                    let models = model_list(&copy);
                    prewarm_models(&db, &models);
                    let paint: Vec<(u8, &[Vec<[f32; 2]>])> = made.paint.iter().map(|p| (p.layer, p.polygons.as_slice())).collect();
                    let mut tiles = dz_core::landscape::polygon_tiles(&copy, &paint);
                    town::KeptSurfaces::of(&copy, &prep.g).unpaint(&copy, &mut tiles);
                    let dropped = dz_core::maskmod::keep_tile_limit(&copy, &mut tiles);
                    made.paint.clear();
                    let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    job.stage(format!("Building settlements ({n}/{total})"));
                    job.set_progress(n as f32 / total as f32);
                    Ok((prep.id, prep.label.clone(), made, models, tiles, dropped))
                })
                .collect();
            for r in part {
                results.push(r?);
            }
        }
        Ok(Box::new(move |a: &mut App| {
            let Some(d) = a.doc.as_ref() else { return };
            let same = d.history.revision == start;
            let mut height_union: Option<dz_core::terrain::Rect> = None;
            let mut mask_union: Option<dz_core::terrain::Rect> = None;
            let mut total_homes = 0usize;
            let mut total_others = 0usize;
            let mut total_streets = 0usize;
            let mut total_bridges = 0usize;
            let mut built = 0usize;
            let mut pushed_groups = 0usize;

            for (id, label, made, models, tiles, dropped) in results {
                let Some(d) = a.doc.as_mut() else { return };
                if !d.world.generators.iter().any(|g| g.id == id) { continue; }
                total_homes += made.homes;
                total_others += made.others;
                total_streets += made.roads.len();
                total_bridges += made.bridges;
                built += 1;
                let put = town::put(&mut d.world, &db, id, made, &models);
                d.history.push(label.clone(), Change::Group(put.changes));
                d.dirty.objects = true;
                pushed_groups += 1;
                if let Some(r) = put.area {
                    height_union = Some(height_union.map_or(r, |u| u.union(r)));
                }
                let earlier = d.world.generators.iter().find(|g| g.id == id).and_then(|g| g.mask_modifier);
                if tiles.is_empty() {
                    if let Some(m) = earlier {
                        let before = d.world.mask_mods.modifiers.clone();
                        let touched = d.world.mask_remove(m);
                        d.history.push(label.clone(), Change::MaskMods(before));
                        pushed_groups += 1;
                        if let Some(r) = touched {
                            mask_union = Some(mask_union.map_or(r, |u| u.union(r)));
                        }
                    }
                } else if let Some((_, touched)) = crate::maskmods::store_checked_deferred(
                    a,
                    Some(id),
                    dz_core::maskmod::MaskKind::Paint,
                    label.clone(),
                    tiles,
                    same.then_some(dropped),
                ) {
                    pushed_groups += 1;
                    if let Some(r) = touched {
                        mask_union = Some(mask_union.map_or(r, |u| u.union(r)));
                    }
                }
            }
            if let Some(d) = a.doc.as_mut() {
                if pushed_groups > 1 {
                    d.history.group_last(pushed_groups, title.clone());
                }
                a.selection.retain(|i| d.world.objects.get(*i).is_some());
            }
            a.selection_rev += 1;
            (a.line.selected_route, a.line.selected_point) = (None, None);
            if let Some(d) = &a.doc {
                if a.net.selected_edge.is_some_and(|e| d.world.road_net.edge(e).is_none()) {
                    a.net.selected_edge = None;
                    a.net.mark(None);
                }
            }
            if let Some(r) = height_union { a.height_changed(r); }
            if let Some(r) = mask_union { a.mask_recomposed(r); }
            if total_bridges > 0 {
                a.info(tf("{0}: {1} homes, {2} other buildings, {3} streets, {4} bridges", &[&format!("{built} settlements"), &total_homes.to_string(), &total_others.to_string(), &total_streets.to_string(), &total_bridges.to_string()]));
            } else {
                a.info(tf("{0}: {1} homes, {2} other buildings, {3} streets", &[&format!("{built} settlements"), &total_homes.to_string(), &total_others.to_string(), &total_streets.to_string()]));
            }
            deferred.into_iter().for_each(|id| a.queue_generator(id));
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings

/// A share shown in percent.
pub(super) fn share(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    row(ui, &label, |ui| { if ui.add(crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() { *v = p / 100.0; } });
}

pub(super) fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: &mut T, all: &[T], name: impl Fn(T) -> &'static str) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt).selected_text(t(name(*value))).show_ui(ui, |ui| {
        for v in all { ui.selectable_value(value, *v, t(name(*v))); }
    });
    *value != before
}

pub(super) fn road_type(ui: &mut egui::Ui, label: String, value: &mut String, families: &[String]) {
    row(ui, &label, |ui| {
        egui::ComboBox::from_id_salt(("town_road", &label)).selected_text(value.clone()).truncate().show_ui(ui, |ui| {
            for f in families { ui.selectable_value(value, f.clone(), f); }
        });
    });
}

fn zone_names() -> [String; 3] {
    [t("In the middle"), t("Round it"), t("Edge")]
}

fn road_names() -> [String; 3] {
    [t("Main streets"), t("Side streets"), t("Lanes and dirt roads")]
}

pub(super) fn panel(ui: &mut egui::Ui, g: &mut TownGen, cx: &KindContext) {
    let Some(p) = &cx.town else { return };
    let (mut region, mut size) = (g.region, g.size);
    let mut changed = false;
    row(ui, &t("Kind of place"), |ui| { changed |= choice(ui, "town_size", &mut size, &TownSize::ALL, TownSize::name); });
    row(ui, &t("Built like on"), |ui| { changed |= choice(ui, "town_region", &mut region, &TownRegion::ALL, TownRegion::name); });
    let reset = ui.small_button(crate::icons::with(crate::icons::ARROW_COUNTER_CLOCKWISE, &t("Default settings"))).on_hover_text(t("Fills in all settings below as for a new place of this kind.")).clicked();
    if changed || reset {
        g.renew(region, size);
    }
    ui.weak(t("Choosing another kind of place or map fills in all settings below."));
    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }
    if p.by_point { number(ui, t("Radius"), &mut g.radius, 60.0..=1500.0); }
    share(ui, t("Middle reaches"), &mut g.middle);
    share(ui, t("Edge starts at"), &mut g.outer);
    if g.outer < g.middle { g.outer = g.middle; }
    group(ui, "town_streets", t("Streets"), true, |ui| streets(ui, g, p));
    group(ui, "town_bridges", t("Bridges"), false, |ui| bridges(ui, &mut g.streets.bridges, p, &cx.thumbs));
    group(ui, "town_services", format!("{} ({})", t("Shops, services and farms"), g.counted()), false, |ui| {
        ui.weak(t("How many there are of each kind. Which models and prefabs they are is set under Prefabs and Buildings."));
        for role in TownRole::COUNTED {
            if let Some(n) = g.services.count_mut(role) { count_row(ui, t(role.name()), n, 0..=20); }
        }
        ui.scope(|ui| count_row(ui, t("Parks"), &mut g.services.parks, 0..=20)).response.on_hover_text(t("Lawns by a street with paths, benches, old trees and a monument."));
        ui.scope(|ui| count_row(ui, t("Cemeteries"), &mut g.services.cemeteries, 0..=10)).response.on_hover_text(t("Walled graveyards with rows of graves, crosses, tombstones, a chapel and old trees."));
        ui.scope(|ui| share(ui, t("Churchyard cemeteries"), &mut g.services.church_cemetery)).response.on_hover_text(t("Share of churches that have a small graveyard on the plot beside them."));
        for k in &mut g.groups { ui.push_id(k.id, |ui| count_row(ui, k.name.clone(), &mut k.count, 0..=20)); }
    });
    group(ui, "town_estates", format!("{} ({})", t("Housing estates"), g.estates.count), false, |ui| {
        let e = &mut g.estates;
        ui.weak(t("Blocks of flats on a lawn of their own, with a car park by the street."));
        count_row(ui, t("Housing estates"), &mut e.count, 0..=20);
        if e.count > 0 {
            let had = e.blocks;
            count_row(ui, t("Fewest blocks"), &mut e.blocks[0], 1..=15);
            count_row(ui, t("Most blocks"), &mut e.blocks[1], 1..=15);
            if e.blocks[1] < e.blocks[0] {
                if had[0] != e.blocks[0] { e.blocks[1] = e.blocks[0]; } else { e.blocks[0] = e.blocks[1]; }
            }
            ui.scope(|ui| share(ui, t("Scattered blocks"), &mut e.scattered)).response.on_hover_text(t("Share of the estates whose blocks stand freely, each at an angle of its own, with winding paths of old panels. In the others they stand in straight rows."));
            let [a, b] = &mut e.apart;
            range_row(ui, t("Between the blocks m"), a, b, 12.0..=60.0, 0.5);
            crate::theme::check(ui, &mut e.paths, t("Paths to the entrances"));
            share(ui, t("Rows of garages"), &mut e.garages);
            share(ui, t("Playgrounds"), &mut e.playgrounds);
            share(ui, t("Trees on the lawns"), &mut e.trees);
        }
    });
    group(ui, "town_industrial", format!("{} ({})", t("Industrial districts"), g.industrial.count), false, |ui| {
        let ind = &mut g.industrial;
        ui.weak(t("Fenced industrial zones on the edge of the place: aligned factory halls, warehouses, smokestacks, tanks, container lanes and guardhouses."));
        count_row(ui, t("Industrial districts"), &mut ind.count, 0..=10);
        if ind.count > 0 {
            row(ui, &t("District style"), |ui| { choice(ui, "town_ind_kind", &mut ind.kind, &TownIndustrialKind::ALL, TownIndustrialKind::name); });
            let had = ind.buildings;
            count_row(ui, t("Fewest buildings"), &mut ind.buildings[0], 1..=14);
            count_row(ui, t("Most buildings"), &mut ind.buildings[1], 1..=14);
            if ind.buildings[1] < ind.buildings[0] {
                if had[0] != ind.buildings[0] { ind.buildings[1] = ind.buildings[0]; } else { ind.buildings[0] = ind.buildings[1]; }
            }
            ui.scope(|ui| share(ui, t("Perimeter wall and gate"), &mut ind.fenced)).response.on_hover_text(t("Share of industrial districts enclosed by a concrete or mesh wall with a wide industrial gate and guardhouse."));
            ui.scope(|ui| share(ui, t("Smokestacks, tanks and pipes"), &mut ind.landmarks)).response.on_hover_text(t("Share of industrial districts with smokestacks, large tank batteries, pipe runs and transformer stations."));
            share(ui, t("Container yards"), &mut ind.containers);
            ui.scope(|ui| share(ui, t("Industrial details"), &mut ind.details)).response.on_hover_text(t("Material stockpiles (boards, timber, pipes, concrete panels, cable coils, pallets), industrial floodlights and oil stains."));
            share(ui, t("Trucks and machinery"), &mut ind.trucks);
        }
    });
    group(ui, "town_parks", t("Car parks and details"), false, |ui| {
        let c = &mut g.car_parks;
        ui.weak(t("Round shops, pubs, offices, stations, schools and the like."));
        share(ui, t("With a car park"), &mut c.share);
        if c.share > 0.0 {
            count_row(ui, t("Fewest bays"), &mut c.bays[0], 1..=40);
            count_row(ui, t("Most bays"), &mut c.bays[1], 1..=40);
            if c.bays[1] < c.bays[0] { c.bays[1] = c.bays[0]; }
            ui.weak(t("Bigger buildings get bigger car parks."));
            share(ui, t("Wrecks in the bays"), &mut c.cars);
            ui.scope(|ui| share(ui, t("In front of big shops"), &mut c.in_front)).response.on_hover_text(t("How often a big shop stands back from the street behind its car park, with a yard for deliveries at its back. The others have the car park beside them."));
            crate::theme::check(ui, &mut c.kerbs, t("Kerbs round them")).on_hover_text(t("Round car parks and petrol stations on paved streets."));
            layer_pick(ui, "town_parks_surface", t("Surface"), &mut c.surface, &cx.layers, &cx.layer_pics);
        }
        share(ui, t("Details round them"), &mut c.details);
        ui.weak(t("Tables at pubs, pallets and containers behind shops, fire engines at fire stations, concrete blocks at the police and so on."));
    });
    group(ui, "town_zones", t("How densely houses stand"), false, |ui| {
        if g.zones.iter().any(|z| z.terraces > 0.0) {
            ui.weak(t("Terraced houses: the share of blocks that have them. They take a whole block, or else half of it, one side or a corner."));
        }
        for (name, z) in zone_names().into_iter().zip(&mut g.zones) {
            crate::details_search::part(ui, &name, |ui| { ui.push_id(&name, |ui| {
                ui.strong(&name);
                let ([a, b], [c, d]) = (&mut z.setback, &mut z.gap);
                range_row(ui, t("From the road m"), a, b, 0.5..=60.0, 0.1);
                range_row(ui, t("Between houses m"), c, d, 0.5..=150.0, 0.2);
                share(ui, t("Empty plots"), &mut z.empty);
                share(ui, t("Terraced houses"), &mut z.terraces);
                if z.terraces > 0.0 {
                    share(ui, t("Whole blocks of them"), &mut z.closed);
                }
                share(ui, t("Blocks of flats"), &mut z.flats);
            }); });
        }
        ui.scope(|ui| share(ui, t("Overgrown empty plots"), &mut g.yards.overgrown)).response.on_hover_text(t("Share of the empty plots with bushes and young trees on them."));
        number(ui, t("Random turn ±°"), &mut g.turn, 0.0..=15.0);
        ui.scope(|ui| share(ui, t("Houses askew to the road"), &mut g.askew)).response.on_hover_text(t("Share of the houses with a garden that stand clearly askew. Neighbours are often turned alike, as along an old field border."));
        if g.askew > 0.0 { number(ui, t("Askew by up to °"), &mut g.askew_by, 3.0..=45.0); }
    });
    let own = g.buildings.iter().filter(|b| b.prefab.is_some()).count();
    group(ui, "town_prefabs", format!("{} ({own})", t("Prefabs")), false, |ui| prefabs(ui, g, cx));
    group(ui, "town_buildings", format!("{} ({})", t("Buildings"), g.buildings.len()), false, |ui| buildings(ui, g, cx));
    group(ui, "town_plots", t("Plots and fences"), false, |ui| {
        ui.weak(t("How big plots are. Where there is less room they are smaller."));
        plot_sizes(ui, &mut g.plots);
        ui.separator();
        ui.scope(|ui| share(ui, t("Houses in a second row"), &mut g.plots.second_row)).response.on_hover_text(t("Share of the houses with another one behind them, at the end of a way of its own, where there is enough land."));
        number(ui, t("Verge by the road m"), &mut g.plots.verge, 0.0..=10.0);
        share(ui, t("Fenced plots"), &mut g.plots.fenced);
        share(ui, t("Fence by the road"), &mut g.plots.front_fence);
        crate::theme::check(ui, &mut g.plots.dual_fence, t("Different fence at the front")).on_hover_text(t("Uses a neater fence along the street and a simpler wire or wooden fence on the sides and back."));
        ui.scope(|ui| share(ui, t("Damaged fence panels"), &mut g.plots.fence_damage)).response.on_hover_text(t("Share of fence sections that use broken or sagging panels where the game has them."));
        ui.scope(|ui| share(ui, t("Open gates"), &mut g.plots.open_gates)).response.on_hover_text(t("Share of yard gates left standing ajar."));
        fences(ui, &mut g.plots.fences, cx);
        ui.separator();
        ui.label(t("Fences of shops, clinics and stations")).on_hover_text(t("With none in the list they get the fences above."));
        ui.push_id("service_fences", |ui| fences(ui, &mut g.plots.service_fences, cx));
    });
    group(ui, "town_yards", t("In the yards"), false, |ui| {
        ui.weak(t("Share of yards that have it."));
        let y = &mut g.yards;
        for (label, v) in [
            (t("Sheds and garages"), &mut y.sheds), (t("Outdoor toilet"), &mut y.toilets), (t("Coops and kennels"), &mut y.animals), (t("Greenhouse"), &mut y.gardens),
            (t("Fruit trees"), &mut y.trees), (t("Bushes"), &mut y.bushes), (t("Firewood"), &mut y.wood), (t("Benches and tables"), &mut y.seats),
            (t("Gas tank"), &mut y.tanks), (t("Rubbish bin"), &mut y.bins), (t("Rubbish and pallets"), &mut y.rubbish), (t("Wrecked car"), &mut y.wrecks),
            (t("Weeds along fences"), &mut y.weeds), (t("Footpaths and driveways"), &mut y.driveways),
        ] {
            share(ui, label, v);
        }
        ui.scope(|ui| share(ui, t("Ivy on buildings"), &mut y.ivy)).response.on_hover_text(t("Share of buildings with vanilla ivy. Off by default so it does not double up with the Ivy on buildings generator."));
        if g.zones.iter().any(|z| z.terraces > 0.0) {
            ui.scope(|ui| share(ui, t("Shared courtyards"), &mut y.courts)).response.on_hover_text(t("Yards behind terraced houses that all neighbours use: bins, a row of sheds, parked cars, garages and a sandbox. The others look like the yard of one house."));
            ui.scope(|ui| share(ui, t("Small gardens at the back"), &mut y.back_gardens)).response.on_hover_text(t("Share of the rows of terraced houses with small fenced gardens at the far end of their yards: greenhouses, firewood, sheds and hutches. They need deep plots."));
        }
    });
    group(ui, "town_side", t("Along the streets"), false, |ui| {
        let s = &mut g.street_side;
        ui.label(t("Pavements")).on_hover_text(t("The parts of the place with pavements along their streets."));
        ui.horizontal_wrapped(|ui| {
            for (name, on) in zone_names().into_iter().zip(&mut s.pavements) { ui.toggle_value(on, name); }
        });
        if s.pavements.contains(&true) {
            for ((k, name), (kind, from_middle)) in road_names().into_iter().enumerate().zip(s.road_pavements.iter_mut().zip(&mut s.pavement_from_middle)) {
                ui.scope(|ui| row(ui, &name, |ui| { choice(ui, ("town_pavement", k), kind, &TownPavement::ALL, TownPavement::name); })).response.on_hover_text(t("The pavement along these roads. Automatic is wide in the middle of towns and cities and narrow elsewhere."));
                if *kind != TownPavement::None { ui.push_id(("town_kerb", k), |ui| kerb_row(ui, from_middle, p.kerbs[k])); }
            }
            model_field(ui, t("Wide pavement"), &mut s.pavement, cx);
            model_field(ui, t("Narrow pavement"), &mut s.pavement_narrow, cx);
        }
        let spacing = |ui: &mut egui::Ui, label: String, v: &mut f32, usual: f32| {
            let mut on = *v > 0.0;
            if crate::theme::check(ui, &mut on, label).changed() { *v = if on { usual } else { 0.0 }; }
            if on { number(ui, t("Spacing"), v, 8.0..=120.0); }
            on
        };
        if spacing(ui, t("Power poles"), &mut s.pole_spacing, 30.0) {
            model_field(ui, t("Pole"), &mut s.pole, cx);
            model_field(ui, t("Every third pole"), &mut s.pole_lamp, cx);
            crate::theme::check(ui, &mut s.wires, t("Wires between poles")).on_hover_text(t("Strung between the wooden poles of the game. Other models get none."));
        }
        if spacing(ui, t("Street lamps in the middle"), &mut s.lamp_spacing, 30.0) { model_field(ui, t("Lamp"), &mut s.lamp, cx); }
        spacing(ui, t("Trees by the pavement"), &mut s.tree_spacing, 15.0);
        count_row(ui, t("Bus stops"), &mut s.bus_stops, 0..=20);
        count_row(ui, t("Water pumps"), &mut s.pumps, 0..=20);
        share(ui, t("Benches and bins"), &mut s.benches);
        ui.scope(|ui| number(ui, t("Cars at the kerb per 100 m"), &mut s.parked, 0.0..=10.0)).response.on_hover_text(t("Wrecks parked along the paved streets in the middle. Round it there are half as many."));
        ui.scope(|ui| share(ui, t("Roadside parking strips"), &mut s.street_parking)).response.on_hover_text(t("Share of paved central streets with a continuous parking strip between the road and the stepped pavement."));
        if s.street_parking > 0.0 {
            ui.indent("town_street_parking_angles", |ui| {
                share(ui, t("Parallel 0°"), &mut s.street_parking_angles[0]);
                share(ui, t("Angled 45°"), &mut s.street_parking_angles[1]);
                share(ui, t("Perpendicular 90°"), &mut s.street_parking_angles[2]);
                crate::theme::check(ui, &mut s.street_parking_lines, t("Parking bay lines")).on_hover_text(t("Paints white stall lines inside roadside parking strips."));
                ui.scope(|ui| share(ui, t("Railings along parking"), &mut s.street_parking_railings)).response.on_hover_text(t("Share of roadside parking strips separated from the pavement by pedestrian railings instead of kerbs."));
            });
        }
        ui.scope(|ui| share(ui, t("Pedestrian crossings"), &mut s.crossings)).response.on_hover_text(t("Share of junctions, bus stops and public buildings on paved streets that get a zebra crossing and signs."));
        crate::theme::check(ui, &mut s.signs, t("Road signs at junctions"));
    });
    group(ui, "town_ground", t("Ground"), false, |ui| {
        let s = &mut g.ground;
        number(ui, t("Max slope"), &mut s.max_slope, 2.0..=45.0);
        crate::theme::check(ui, &mut s.flatten, t("Level the ground under buildings"));
        if s.flatten {
            ui.indent("town_ground_pad", |ui| {
                ui.scope(|ui| number(ui, t("Building pad margin m"), &mut s.pad_margin, 0.0..=2.0)).response.on_hover_text(t("Flat rim around each building's footprint. Kept tight and clamped automatically against nearby roads and buildings."));
                ui.scope(|ui| number(ui, t("Building pad falloff m"), &mut s.pad_falloff, 0.3..=6.0)).response.on_hover_text(t("Slope blend outside the flat rim. Clamped automatically so neighbouring pads and roads do not cut into each other."));
            });
        }
        crate::theme::check(ui, &mut s.clear, t("Clear trees and bushes")).on_hover_text(t("Takes away the plants in the way of streets, buildings and yards. They come back when the place is deleted."));
        skipped(ui, &mut s.skip, cx);
        crate::theme::check(ui, &mut s.paint, t("Paint surfaces"));
        if s.paint {
            layer_pick(ui, "town_yard", t("Yards"), &mut s.yard, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "town_roadside", t("Roadside"), &mut s.roadside, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "town_middle", t("In the middle"), &mut s.middle, &cx.layers, &cx.layer_pics);
            crate::theme::slider_field(ui, &t("Past the road's edge m"), crate::theme::ValueField::new(&mut s.past_road, -5.0..=15.0)).on_hover_text(t("How far the surface under a street reaches past its edge on each side. 0 is as wide as the street with its pavements, below 0 is narrower."));
        }
    });
}

/// The surfaces the place leaves alone.
fn skipped(ui: &mut egui::Ui, list: &mut Vec<String>, cx: &KindContext) {
    ui.label(t("Skipped surfaces")).on_hover_text(t("Nothing is built or painted on these surfaces, and their trees stay."));
    let mut remove = None;
    for (i, name) in list.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 30.0).max(60.0);
            crate::theme::surface_pick(ui, ("town_skip", i), name, None, &cx.layers, &cx.layer_pics, |_, n| n.to_string(), w);
            if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
        });
    }
    if let Some(i) = remove { list.remove(i); }
    ui.horizontal_wrapped(|ui| {
        if crate::theme::button(ui, format!("+ {}", t("Add a surface"))).clicked() {
            if let Some(n) = cx.layers.iter().find(|n| !list.contains(n)) { list.push(n.clone()); }
        }
        let woods: Vec<&String> = cx.layers.iter().filter(|n| town::is_forest_floor(n) && !list.contains(n)).collect();
        if !woods.is_empty() && crate::theme::button(ui, format!("+ {}", t("Forest floors"))).on_hover_text(t("Adds the surfaces of this map that are named like the ground of a forest, so the woods that are there stay.")).clicked() {
            list.extend(woods.into_iter().cloned().collect::<Vec<_>>());
        }
    });
}

fn streets(ui: &mut egui::Ui, g: &mut TownGen, p: &PanelContext) {
    let s = &mut g.streets;
    row(ui, &t("Layout"), |ui| { choice(ui, "town_layout", &mut s.layout, &TownLayout::ALL, TownLayout::name); });
    ui.weak(t("The streets are classic roads: you can change each of them like any other road."));
    road_type(ui, t("Main street"), &mut s.main_road, &p.families);
    road_type(ui, t("Side streets"), &mut s.side_road, &p.families);
    road_type(ui, t("Lanes"), &mut s.lane_road, &p.families);
    crate::theme::check(ui, &mut s.use_roads, t("Build along roads that are already there")).on_hover_text(t("Roads through the place become its main streets, and side streets join them."));
    let mut link = s.link > 0.0;
    if crate::theme::check(ui, &mut link, t("Join a road nearby")).on_hover_text(t("Leads the main street on to the nearest road outside the place.")).changed() { s.link = if link { 250.0 } else { 0.0 }; }
    if link { number(ui, t("Up to m"), &mut s.link, 20.0..=1000.0); }
    let mut own = s.heading.is_some();
    if crate::theme::check(ui, &mut own, t("Set the direction of the main street")).on_hover_text(t("Otherwise it follows the flattest way through the place.")).changed() { s.heading = own.then_some(90.0); }
    if let Some(h) = &mut s.heading { number(ui, t("Direction °"), h, 0.0..=360.0); }
    if s.layout == TownLayout::Grid {
        ui.scope(|ui| share(ui, t("Regular blocks"), &mut s.regular)).response.on_hover_text(t("High: straight streets and even blocks, as drawn with a ruler. Low: bent streets and blocks of all sizes, as in a town that grew over the centuries."));
    }
    ui.scope(|ui| count_row(ui, t("Main roads out"), &mut s.exits, 2..=6)).response.on_hover_text(t("How many main roads leave the place. The main street makes two of them. Counts only where the main street is a new one."));
    number(ui, t("Side streets every m"), &mut s.block, 40.0..=300.0);
    number(ui, t("Longest side street m"), &mut s.length, 40.0..=1500.0);
    share(ui, t("Side streets built"), &mut s.branches);
    share(ui, t("Of them lanes"), &mut s.lanes);
    share(ui, t("Dead ends"), &mut s.dead_ends);
    share(ui, t("Bends"), &mut s.curves);
    number(ui, t("Steepest street %"), &mut s.max_grade, 2.0..=30.0);
    crate::theme::check(ui, &mut s.grade, t("Level the ground under streets"));
    let mut square = s.square > 0.0;
    if crate::theme::check(ui, &mut square, t("Open square in the middle")).changed() { s.square = if square { 34.0 } else { 0.0 }; }
    if square {
        number(ui, t("Side of the square m"), &mut s.square, 20.0..=120.0);
        ui.scope(|ui| share(ui, t("Town hall on the square"), &mut s.town_hall)).response.on_hover_text(t("How often one of the offices, a town hall if there is one, stands at the end of the square away from the street. The square gets longer by it."));
    }
}

/// How far from the middle of a road its kerb stands: `at_edge` until it is set.
fn kerb_row(ui: &mut egui::Ui, from_middle: &mut f32, at_edge: f32) {
    ui.scope(|ui| row(ui, &t("From the middle m"), |ui| {
        let [least, most] = town::KERB_FROM_MIDDLE;
        let own = *from_middle > 0.0;
        let mut v = if own { *from_middle } else { at_edge };
        let field = crate::theme::ValueField::new(&mut v, least..=most).step_by(0.05);
        let field = if own { field } else { field.custom_formatter(|v, _| tf("Auto ({0})", &[&format!("{v:.2}")])).custom_parser(|s| s.trim_matches(|c: char| !c.is_ascii_digit()).replace(',', ".").parse().ok()) };
        // Room for the arrow beside it, which is there all the time so that nothing moves.
        let wide = ui.available_width() - 28.0;
        // Opened and left as it was, it stays automatic.
        if ui.scope(|ui| { ui.set_max_width(wide); ui.add(field) }).inner.changed() && (own || (v - at_edge).abs() > 0.03) { *from_middle = v; }
        if ui.add_enabled(own, egui::Button::new(crate::icons::ARROW_COUNTER_CLOCKWISE).small()).on_hover_text(t("Back to the edge of the road")).clicked() { *from_middle = 0.0; }
    })).response.on_hover_text(t("From the middle of the road to the kerb. Auto puts the kerb at the edge of the road, however wide the road is. A distance you set is the same on every road of this kind."));
}

/// How the streets get over rivers: which bridge on which kind of street.
fn bridges(ui: &mut egui::Ui, b: &mut town::TownBridges, p: &PanelContext, thumbs: &crate::models::ThumbPeek) {
    crate::theme::check(ui, &mut b.on, t("Bridges over rivers")).on_hover_text(t("Streets go over rivers and other water, and the place is built on both banks. Without bridges the streets end at the water."));
    if !b.on { return; }
    count_row(ui, t("Most bridges"), &mut b.most, 1..=12);
    ui.scope(|ui| number(ui, t("Longest bridge m"), &mut b.longest, 15.0..=300.0)).response.on_hover_text(t("Where the water is wider, the streets end at it."));
    number(ui, t("Apart at least m"), &mut b.apart, 40.0..=600.0);
    for (k, name) in road_names().into_iter().enumerate() {
        let r = &mut b.roads[k];
        ui.push_id(("town_bridge", k), |ui| {
            row(ui, &name, |ui| { choice(ui, "kind", &mut r.kind, &TownBridgeKind::ALL, TownBridgeKind::name); });
            match r.kind {
                TownBridgeKind::None => {}
                TownBridgeKind::Game => { crate::panels::bridge_model_slot(ui, &mut r.model, thumbs); }
                TownBridgeKind::Generated => kind_of(ui, &mut r.style, &dz_core::road_net::bridge::KINDS.iter().map(|k| (k.id, k.name)).collect::<Vec<_>>(), &p.kits),
            }
        });
    }
    if b.roads.iter().any(|r| r.kind == TownBridgeKind::Generated) {
        ui.scope(|ui| number(ui, t("Walkways m"), &mut b.walk, 0.0..=5.0)).response.on_hover_text(t("How wide the walkways on both sides of generated bridges are; 0 for none."));
    }
    ui.weak(t("A bridge of the game comes in pieces of one length and is part of the street. A generated bridge is a short generated road between two streets: it is as long as it has to be, and can be changed like any other generated road."));
}

/// Kits of the user's own models to choose from: file, name, and whether the project has it.
pub(super) type Kits = Vec<(String, String, bool)>;

/// The kind of a generated bridge or tunnel: one of the built-in ones (`kinds`, by id and name)
/// or a kit of the user's own models.
pub(super) fn kind_of(ui: &mut egui::Ui, kind: &mut String, kinds: &[(&str, &str)], kits: &[(String, String, bool)]) {
    use dz_core::road_net::kit;
    let own = kit::name_in(kind).map(str::to_string);
    let shown = match &own {
        Some(f) => kits.iter().find(|k| k.0 == *f).map_or_else(|| dz_core::pictures::shown_name(f), |k| k.1.clone()),
        None => t(kinds.iter().find(|k| k.0 == *kind).unwrap_or(&kinds[0]).1),
    };
    row(ui, &t("Kind"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt("style").selected_text(shown).width(w).truncate().show_ui(ui, |ui| {
            for (id, name) in kinds { ui.selectable_value(kind, id.to_string(), t(name)); }
            if !kits.is_empty() {
                ui.separator();
                ui.weak(t("Kits of your own models"));
                for (file, name, kept) in kits {
                    let label = if *kept { name.clone() } else { tf("{0} (library)", &[name]) };
                    ui.selectable_value(kind, format!("{}{file}", kit::PREFIX), label);
                }
            }
        });
    });
}

/// Which kind of building a list shows: one of the kinds there are, or one of the user.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Role(TownRole),
    Own(u32),
    /// A new kind of the user.
    New,
}

impl Kind {
    fn of(b: &TownBuilding) -> Self {
        b.group.map_or(Kind::Role(b.role), Kind::Own)
    }
    /// Its name. A prefab of blocks of flats is a whole estate.
    fn name(self, g: &TownGen, prefab: bool) -> String {
        match self {
            Kind::Role(TownRole::Flats) if prefab => t("Housing estate"),
            Kind::Role(r) => t(r.name()),
            Kind::Own(id) => g.groups.iter().find(|k| k.id == id).map_or_else(String::new, |k| k.name.clone()),
            Kind::New => format!("+ {}", t("New kind")),
        }
    }
    /// The kinds a building or a prefab can be.
    fn all(g: &TownGen, prefab: bool) -> Vec<Self> {
        let roles: Vec<TownRole> = if prefab { TownRole::for_prefabs().collect() } else { TownRole::ALL.to_vec() };
        roles.into_iter().map(Kind::Role).chain(g.groups.iter().map(|k| Kind::Own(k.id))).chain([Kind::New]).collect()
    }
    /// Makes a building of the place this kind.
    fn give(self, g: &mut TownGen, building: usize) {
        match self {
            Kind::Role(r) => g.set_kind(building, r, None),
            Kind::Own(id) => g.set_kind(building, TownRole::Other, Some(id)),
            Kind::New => {
                let Some(b) = g.buildings.get(building) else { return };
                let name = b.prefab.as_ref().map_or_else(|| b.model.rsplit('\\').next().unwrap_or_default().trim_end_matches(".p3d").to_string(), |p| p.name.clone());
                let like = if TownRole::for_groups().any(|r| r == b.role) { b.role } else { TownRole::Other };
                let id = g.add_group(&name, like);
                g.set_kind(building, like, Some(id));
            }
        }
    }
}

/// The buildings by what they are for, each with where it stands and its front.
fn buildings(ui: &mut egui::Ui, g: &mut TownGen, cx: &KindContext) {
    ui.weak(t("The front is the side of the model that looks at the road. Automatic takes the side the game's maps turn to the road, and for other models the side with the most doors."));
    for role in TownRole::ALL {
        building_list(ui, g, Kind::Role(role), cx);
    }
    for id in g.groups.iter().map(|k| k.id).collect::<Vec<_>>() {
        building_list(ui, g, Kind::Own(id), cx);
    }
    if crate::theme::button(ui, format!("+ {}", t("New kind"))).on_hover_text(t("A kind of building or place with a number of its own, such as a town hall or a market.")).clicked() {
        g.add_group(&t("New kind"), TownRole::Other);
    }
}

/// The buildings of one kind.
fn building_list(ui: &mut egui::Ui, g: &mut TownGen, kind: Kind, cx: &KindContext) {
    let count = g.buildings.iter().filter(|b| Kind::of(b) == kind).count();
    let id = match kind { Kind::Role(r) => format!("town_role_{r:?}"), Kind::Own(id) => format!("town_own_{id}"), Kind::New => return };
    let (mut remove, mut given) = (None, None);
    group(ui, &id, format!("{} ({count})", kind.name(g, false)), false, |ui| {
        match kind {
            Kind::Own(id) => {
                let mut like = None;
                if let Some(k) = g.groups.iter_mut().find(|k| k.id == id) {
                    row(ui, &t("Name"), |ui| { ui.text_edit_singleline(&mut k.name); });
                    count_row(ui, t("How many"), &mut k.count, 0..=20);
                    row(ui, &t("Treated like"), |ui| {
                        egui::ComboBox::from_id_salt("like").selected_text(t(k.like.name())).show_ui(ui, |ui| {
                            for r in TownRole::for_groups() { if ui.selectable_label(k.like == r, t(r.name())).clicked() { like = Some(r); } }
                        }).response.on_hover_text(t("Where in the place it stands, whether it has a car park and what stands round it."));
                    });
                }
                if let Some(r) = like { g.set_like(id, r); }
                if ui.small_button(crate::icons::with(crate::icons::TRASH, &t("Delete this kind"))).on_hover_text(t("Its prefabs go back to the kind it was treated like.")).clicked() { g.remove_group(id); return; }
            }
            Kind::Role(role) => if let Some(n) = g.services.count_mut(role) { count_row(ui, t("How many"), n, 0..=20); },
            Kind::New => {}
        }
        let list = ui.vertical(|ui| {
            for i in (0..g.buildings.len()).filter(|i| Kind::of(&g.buildings[*i]) == kind).collect::<Vec<_>>() {
                ui.push_id(i, |ui| {
                    ui.horizontal(|ui| {
                        let b = &mut g.buildings[i];
                        ui.add(egui::DragValue::new(&mut b.weight).speed(0.05).range(0.0..=100.0)).on_hover_text(t("Weight"));
                        if ui.small_button("✖").on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        let prefab = b.prefab.is_some();
                        ui.menu_button(crate::icons::ARROWS_LEFT_RIGHT, |ui| {
                            for k in Kind::all(g, prefab) {
                                if ui.selectable_label(k == kind, k.name(g, prefab)).clicked() { given = Some((i, k)); ui.close_menu(); }
                            }
                        }).response.on_hover_text(t("Move to another kind"));
                        let b = &g.buildings[i];
                        if let Some(p) = &b.prefab {
                            ui.add(egui::Label::new(crate::icons::with(crate::icons::PACKAGE, &p.name)).truncate()).on_hover_text(t("A prefab of the library"));
                        } else {
                            crate::slots::small_picture(ui, &b.model, &cx.thumbs);
                            ui.add(egui::Label::new(b.model.rsplit('\\').next().unwrap_or(&b.model)).truncate()).on_hover_text(b.model.as_str());
                        }
                    });
                    let b = &mut g.buildings[i];
                    ui.horizontal_wrapped(|ui| {
                        for (name, on) in road_names().into_iter().zip(&mut b.roads) { ui.toggle_value(on, name).on_hover_text(t("Along which roads it may stand.")); }
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (name, on) in zone_names().into_iter().zip(&mut b.zones) { ui.toggle_value(on, name).on_hover_text(t("In which part of the place it may stand.")); }
                        // A prefab says itself which side is by the road.
                        if b.prefab.is_some() { return; }
                        ui.label(t("Front"));
                        egui::ComboBox::from_id_salt("front").width(84.0).selected_text(t(b.front.name())).show_ui(ui, |ui| {
                            for f in TownFront::ALL { ui.selectable_value(&mut b.front, f, t(f.name())); }
                        });
                    });
                });
            }
        }).response;
        let mut added: Vec<String> = Vec::new();
        let boxed = ui.scope(|ui| added.extend(crate::theme::add_models_box(ui).iter().map(|m| m.to_string()))).response;
        // Prefabs can be dropped here too, but no whole prefab is one house of a row.
        let takes = !matches!(kind, Kind::Role(TownRole::Terrace | TownRole::TerraceCorner)) && dragging_prefab(ui.ctx());
        for area in [&list, &boxed] {
            crate::theme::drop_zone(area, takes || std::ptr::eq(area, &list) && crate::theme::dragging_models(ui.ctx()));
            if let Some(p) = takes.then(|| dropped_prefab(area, cx)).flatten() {
                g.add_prefab(p);
                given = g.buildings.iter().position(|b| b.prefab.as_ref().is_some_and(|q| q.id == p.id)).map(|i| (i, kind));
            }
        }
        added.extend(crate::theme::dropped_models(&list).iter().map(|m| m.to_string()));
        if crate::theme::button(ui, format!("+ {}", t("Add selected model"))).clicked() { added.extend(cx.model.clone()); }
        for model in added {
            if !g.buildings.iter().any(|b| Kind::of(b) == kind && b.model.eq_ignore_ascii_case(&model)) {
                g.buildings.push(TownBuilding { model, ..Default::default() });
                kind.give(g, g.buildings.len() - 1);
            }
        }
    });
    if let Some((i, k)) = given { k.give(g, i); }
    if let Some(i) = remove { g.buildings.remove(i); }
}

fn dragging_prefab(ctx: &egui::Context) -> bool {
    egui::DragAndDrop::payload::<LibDrag>(ctx).is_some_and(|d| matches!(*d, LibDrag::Prefab(_)))
}

/// The prefab dropped on a place this frame.
fn dropped_prefab<'a>(resp: &egui::Response, cx: &'a KindContext) -> Option<&'a dz_core::library::Prefab> {
    if !dragging_prefab(&resp.ctx) { return None; }
    match crate::theme::take::<LibDrag>(resp).as_deref() {
        Some(LibDrag::Prefab(id)) => cx.prefabs.iter().find(|p| p.id == *id),
        _ => None,
    }
}

/// The prefabs of the library that say what they are, each ticked when the place uses it.
fn prefabs(ui: &mut egui::Ui, g: &mut TownGen, cx: &KindContext) {
    ui.weak(t("Plots and places you laid out yourself. Save the selected objects as a prefab and choose in its details what it is; it is then listed here."));
    let list = ui.vertical(|ui| {
        let (mut add, mut remove, mut given) = (None, None, None);
        let known = |id: u64| cx.prefabs.iter().any(|p| p.id == id);
        // Those of the map that this library does not have come from another computer.
        let foreign: Vec<_> = g.buildings.iter().filter_map(|b| b.prefab.as_deref()).filter(|p| !known(p.id)).cloned().collect();
        let mut shown: Vec<&dz_core::library::Prefab> = cx.prefabs.iter().filter(|p| p.place.is_some() || g.has_prefab(p.id)).chain(&foreign).collect();
        shown.sort_by_key(|p| TownRole::ALL.iter().position(|r| Some(*r) == p.place));
        for p in shown {
            ui.push_id(p.id, |ui| ui.horizontal(|ui| {
                let mut on = g.has_prefab(p.id);
                if ui.checkbox(&mut on, "").changed() { if on { add = Some(p.clone()); } else { remove = Some(p.id); } }
                if let Some(i) = g.buildings.iter().position(|b| b.prefab.as_ref().is_some_and(|q| q.id == p.id)) {
                    ui.add(egui::DragValue::new(&mut g.buildings[i].weight).speed(0.05).range(0.0..=100.0)).on_hover_text(t("Weight against the models of the same kind. It starts as high as all of them together, so about every second one is this prefab."));
                    let kind = Kind::of(&g.buildings[i]);
                    egui::ComboBox::from_id_salt("kind").width(104.0).selected_text(kind.name(g, true)).truncate().show_ui(ui, |ui| {
                        for k in Kind::all(g, true) { if ui.selectable_label(k == kind, k.name(g, true)).clicked() { given = Some((i, k)); } }
                    }).response.on_hover_text(t("What it is in this place. How many there are is set for the whole kind; a new kind has a number of its own."));
                }
                let name = if known(p.id) { p.name.clone() } else { tf("{0} (not in the library)", &[&p.name]) };
                ui.add(egui::Label::new(&name).truncate()).on_hover_text(&name);
            }));
        }
        if let Some((i, k)) = given { k.give(g, i); }
        if let Some(p) = add { g.add_prefab(&p); }
        if let Some(id) = remove { g.remove_prefab(id); }
        ui.add_space(4.0);
        ui.weak(t("Drop prefabs here to add them"));
    }).response;
    crate::theme::drop_zone(&list, dragging_prefab(&list.ctx));
    if let Some(p) = dropped_prefab(&list, cx) { g.add_prefab(p); }
}

/// How big the plots of each kind of building are.
fn plot_sizes(ui: &mut egui::Ui, p: &mut dz_core::town::TownPlots) {
    let [a, b, c] = [&mut p.terraces, &mut p.flats, &mut p.services].map(|s| (&mut s.width, &mut s.depth));
    let kinds = [
        (t("Houses"), (&mut p.width, &mut p.depth), [18.0, 36.0], t("The width of a plot along the road. Without it plots are as wide as the gaps between the houses, set in How densely houses stand.")),
        (t("Terraced houses"), a, [24.0, 40.0], t("The width of a yard along the road. The houses of a row share their yards, two or three of them each; without a width it is chosen for them.")),
        (t("Blocks of flats"), b, [40.0, 70.0], t("The width of a plot along the road. Without it plots are as wide as the gaps between the houses, set in How densely houses stand.")),
        (t("Shops and services"), c, [30.0, 60.0], t("The width of a plot along the road. Without it a plot reaches half way to the neighbours.")),
    ];
    for (name, (width, depth), usual, hint) in kinds {
        crate::details_search::part(ui, &name, |ui| { ui.push_id(&name, |ui| {
            ui.strong(&name);
            let mut on = width[1] > 0.0;
            if crate::theme::check(ui, &mut on, t("Set the width")).on_hover_text(&hint).changed() { *width = if on { usual } else { [0.0; 2] }; }
            if on { let [a, b] = width; range_row(ui, t("Width m"), a, b, 8.0..=150.0, 0.5); }
            let [a, b] = depth;
            range_row(ui, t("Depth m"), a, b, 12.0..=150.0, 0.5);
        }); });
    }
}

/// What a prefab is called as a kind of place.
fn place_name(role: TownRole) -> String {
    if role == TownRole::Flats { t("Housing estate") } else { t(role.name()) }
}

/// What a prefab is for the generator of settlements, and what that makes of it. True when it
/// was changed.
pub(super) fn prefab_place(ui: &mut egui::Ui, p: &mut dz_core::library::Prefab, db: &dz_core::model_info::ModelDb) -> bool {
    let (place, front) = (p.place, p.front);
    row(ui, &t("What it is"), |ui| {
        let name = |v: Option<TownRole>| v.map_or_else(|| t("Only placed by hand"), place_name);
        egui::ComboBox::from_id_salt("prefab_place").selected_text(name(p.place)).truncate().show_ui(ui, |ui| {
            for v in std::iter::once(None).chain(TownRole::for_prefabs().map(Some)) { ui.selectable_value(&mut p.place, v, name(v)); }
        }).response.on_hover_text(t("The generator of villages, towns and cities can build with it: tick it there under Prefabs."));
    });
    if p.place.is_some() {
        row(ui, &t("Side by the road"), |ui| { choice(ui, "prefab_front", &mut p.front, &TownFront::ALL, TownFront::name); });
        if let Some(l) = town::prefabs::Layout::read(p, db) {
            let [wide, deep] = l.size();
            ui.weak(tf("{0} × {1} m, the road in the {2}", &[&format!("{wide:.0}"), &format!("{deep:.0}"), &t(match l.front() { TownFront::North => "north", TownFront::East => "east", TownFront::West => "west", _ => "south" })]));
            if l.sides.is_some() {
                ui.weak(tf("Its fence is laid anew along the borders of each plot, with {0} ways in. What stands by the fence moves with it.", &[&l.gates().to_string()]));
            } else {
                ui.weak(t("It has no fence, so it is copied as it is and gets none."));
            }
        }
    }
    (place, front) != (p.place, p.front)
}

fn fences(ui: &mut egui::Ui, list: &mut Vec<TownFence>, cx: &KindContext) {
    let mut remove = None;
    for (i, f) in list.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            egui::Frame::group(ui.style()).show(ui, |ui| {
                model_field(ui, t("Fence"), &mut f.model, cx);
                model_field(ui, t("Wicket"), &mut f.gate, cx);
                model_field(ui, t("Gate for cars"), &mut f.wide_gate, cx);
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut f.weight).speed(0.05).range(0.0..=100.0)).on_hover_text(t("Weight"));
                    crate::theme::check(ui, &mut f.street, t("Also by the road"));
                    if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                });
            });
        });
    }
    if let Some(i) = remove { list.remove(i); }
    if crate::theme::button(ui, format!("+ {}", t("Add a fence"))).clicked() { list.push(TownFence { model: cx.model.clone().unwrap_or_default(), weight: 1.0, street: true, ..Default::default() }); }
}
