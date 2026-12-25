//! The generator of villages, towns and cities in the editor: its settings, the outline of the
//! place on the map, and running it. The work itself is in [`dz_core::town`].
use super::*;
use dz_core::town::{self, Area, TownBuilding, TownFence, TownFront, TownGen, TownLayout, TownPavement, TownRegion, TownRole, TownSize};

/// What the panel needs to know besides the settings.
pub(super) struct PanelContext {
    /// Road types to choose from.
    families: Vec<String>,
    /// The place is given by a point, so its size is a radius.
    by_point: bool,
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    if !matches!(kind, GeneratorKind::Town(_)) { return None; }
    let target = id.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)).map(|g| &g.target);
    Some(PanelContext { families: app.road_families.clone(), by_point: target.is_none_or(|t| matches!(t, GenTarget::Point(_) | GenTarget::Map)) })
}

/// The ground a generator builds on: a circle round its point, or its polygons.
fn area_of(w: &World, target: &GenTarget, g: &TownGen) -> Option<Area> {
    match target {
        GenTarget::Point(p) => Some(Area::round(*p, g.radius)),
        GenTarget::Map => { let s = w.meta.size_m() * 0.5; Some(Area::round([s, s], g.radius)) }
        _ => Area::of(target.shapes(w, ShapeKind::Polygon).into_iter().map(|s| s.points).collect()),
    }
}

/// The outline of the selected place and of its parts, to draw over the map: each line with how
/// strong it is drawn.
pub fn outlines(app: &App) -> Vec<(Vec<[f32; 2]>, f32)> {
    let Some(g) = app.selected_generator.and_then(|id| app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)) else { return Vec::new() };
    let (GeneratorKind::Town(t), GenTarget::Point(p)) = (&g.kind, &g.target) else { return Vec::new() };
    let ring = |r: f32| (0..=72).map(|k| { let (s, c) = (k as f32 / 72.0 * std::f32::consts::TAU).sin_cos(); [p[0] + s * r, p[1] + c * r] }).collect();
    vec![(ring(t.radius), 1.0), (ring(t.radius * t.outer.max(t.middle)), 0.45), (ring(t.radius * t.middle), 0.45)]
}

pub(super) fn run(app: &mut App, id: u64) {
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
        let (homes, others, streets) = (made.homes, made.others, made.roads.len());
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
            } else {
                a.info(tf("{0}: {1} homes, {2} other buildings, {3} streets", &[&label, &homes.to_string(), &others.to_string(), &streets.to_string()]));
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings

/// A share shown in percent.
fn share(ui: &mut egui::Ui, label: String, v: &mut f32) {
    let mut p = (*v * 100.0).round();
    row(ui, &label, |ui| { if ui.add(crate::theme::ValueField::new(&mut p, 0.0..=100.0).suffix(" %")).changed() { *v = p / 100.0; } });
}

fn choice<T: PartialEq + Copy>(ui: &mut egui::Ui, salt: impl std::hash::Hash, value: &mut T, all: &[T], name: impl Fn(T) -> &'static str) -> bool {
    let before = *value;
    egui::ComboBox::from_id_salt(salt).selected_text(t(name(*value))).show_ui(ui, |ui| {
        for v in all { ui.selectable_value(value, *v, t(name(*v))); }
    });
    *value != before
}

fn road_type(ui: &mut egui::Ui, label: String, value: &mut String, families: &[String]) {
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
        let own: Vec<_> = g.buildings.iter().filter_map(|b| b.prefab.clone()).collect();
        *g = TownGen { seed: g.seed, ..TownGen::preset(region, size) };
        for p in own { g.add_prefab(&p); }
    }
    ui.weak(t("Choosing another kind of place or map fills in all settings below."));
    row(ui, &t("Seed"), |ui| {
        ui.add(egui::DragValue::new(&mut g.seed));
        if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Another seed")).clicked() {
            g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
        }
    });
    if p.by_point { number(ui, t("Radius"), &mut g.radius, 60.0..=1500.0); }
    share(ui, t("Middle reaches"), &mut g.middle);
    share(ui, t("Edge starts at"), &mut g.outer);
    if g.outer < g.middle { g.outer = g.middle; }
    group(ui, "town_streets", t("Streets"), true, |ui| streets(ui, g, p));
    let total: u32 = TownRole::COUNTED.iter().map(|r| g.services.count(*r)).sum();
    group(ui, "town_services", format!("{} ({total})", t("Shops, services and farms")), false, |ui| {
        for role in TownRole::COUNTED {
            if let Some(n) = g.services.count_mut(role) { count_row(ui, t(role.name()), n, 0..=20); }
        }
    });
    group(ui, "town_estates", format!("{} ({})", t("Housing estates"), g.estates.count), false, |ui| {
        let e = &mut g.estates;
        ui.weak(t("Blocks of flats in rows on a lawn of their own, with a car park by the street."));
        count_row(ui, t("Housing estates"), &mut e.count, 0..=20);
        if e.count > 0 {
            let had = e.blocks;
            count_row(ui, t("Fewest blocks"), &mut e.blocks[0], 1..=15);
            count_row(ui, t("Most blocks"), &mut e.blocks[1], 1..=15);
            if e.blocks[1] < e.blocks[0] {
                if had[0] != e.blocks[0] { e.blocks[1] = e.blocks[0]; } else { e.blocks[0] = e.blocks[1]; }
            }
            ui.checkbox(&mut e.paths, t("Paths to the entrances"));
            share(ui, t("Rows of garages"), &mut e.garages);
            share(ui, t("Playgrounds"), &mut e.playgrounds);
            share(ui, t("Trees on the lawns"), &mut e.trees);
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
            layer_pick(ui, "town_parks_surface", t("Surface"), &mut c.surface, &cx.layers, &cx.layer_pics);
        }
        share(ui, t("Details round them"), &mut c.details);
        ui.weak(t("Tables at pubs, pallets and containers behind shops, fire engines at fire stations, concrete blocks at the police and so on."));
    });
    group(ui, "town_zones", t("How densely houses stand"), false, |ui| {
        for (name, z) in zone_names().into_iter().zip(&mut g.zones) {
            ui.push_id(&name, |ui| {
                ui.strong(&name);
                let ([a, b], [c, d]) = (&mut z.setback, &mut z.gap);
                range_row(ui, t("From the road m"), a, b, 0.5..=60.0, 0.1);
                range_row(ui, t("Between houses m"), c, d, 0.5..=150.0, 0.2);
                share(ui, t("Empty plots"), &mut z.empty);
                share(ui, t("Terraced houses"), &mut z.terraces);
                share(ui, t("Blocks of flats"), &mut z.flats);
            });
        }
        number(ui, t("Random turn ±°"), &mut g.turn, 0.0..=15.0);
    });
    let own = g.buildings.iter().filter(|b| b.prefab.is_some()).count();
    group(ui, "town_prefabs", format!("{} ({own})", t("Prefabs")), false, |ui| prefabs(ui, g, cx));
    group(ui, "town_buildings", format!("{} ({})", t("Buildings"), g.buildings.len()), false, |ui| buildings(ui, g, cx));
    group(ui, "town_plots", t("Plots and fences"), false, |ui| {
        let [a, b] = &mut g.plots.depth;
        range_row(ui, t("Plot depth m"), a, b, 12.0..=150.0, 0.5);
        number(ui, t("Verge by the road m"), &mut g.plots.verge, 0.0..=10.0);
        share(ui, t("Fenced plots"), &mut g.plots.fenced);
        share(ui, t("Fence by the road"), &mut g.plots.front_fence);
        fences(ui, &mut g.plots.fences, cx);
    });
    group(ui, "town_yards", t("In the yards"), false, |ui| {
        ui.weak(t("Share of yards that have it."));
        let y = &mut g.yards;
        for (label, v) in [
            (t("Sheds and garages"), &mut y.sheds), (t("Outdoor toilet"), &mut y.toilets), (t("Coops and kennels"), &mut y.animals), (t("Greenhouse"), &mut y.gardens),
            (t("Fruit trees"), &mut y.trees), (t("Bushes"), &mut y.bushes), (t("Firewood"), &mut y.wood), (t("Benches and tables"), &mut y.seats),
            (t("Gas tank"), &mut y.tanks), (t("Rubbish bin"), &mut y.bins), (t("Rubbish and pallets"), &mut y.rubbish), (t("Wrecked car"), &mut y.wrecks),
        ] {
            share(ui, label, v);
        }
    });
    group(ui, "town_side", t("Along the streets"), false, |ui| {
        let s = &mut g.street_side;
        ui.label(t("Pavements")).on_hover_text(t("The parts of the place with pavements along their streets."));
        ui.horizontal_wrapped(|ui| {
            for (name, on) in zone_names().into_iter().zip(&mut s.pavements) { ui.toggle_value(on, name); }
        });
        if s.pavements.contains(&true) {
            for ((k, name), kind) in road_names().into_iter().enumerate().zip(&mut s.road_pavements) {
                ui.scope(|ui| row(ui, &name, |ui| { choice(ui, ("town_pavement", k), kind, &TownPavement::ALL, TownPavement::name); })).response.on_hover_text(t("The pavement along these roads. Automatic is wide in the middle of towns and cities and narrow elsewhere."));
            }
            number(ui, t("Gap to the road m"), &mut s.pavement_gap, 0.0..=10.0);
            model_field(ui, t("Wide pavement"), &mut s.pavement, cx);
            model_field(ui, t("Narrow pavement"), &mut s.pavement_narrow, cx);
        }
        let spacing = |ui: &mut egui::Ui, label: String, v: &mut f32, usual: f32| {
            let mut on = *v > 0.0;
            if ui.checkbox(&mut on, label).changed() { *v = if on { usual } else { 0.0 }; }
            if on { number(ui, t("Spacing"), v, 8.0..=120.0); }
            on
        };
        if spacing(ui, t("Power poles"), &mut s.pole_spacing, 30.0) {
            model_field(ui, t("Pole"), &mut s.pole, cx);
            model_field(ui, t("Every third pole"), &mut s.pole_lamp, cx);
            ui.checkbox(&mut s.wires, t("Wires between poles")).on_hover_text(t("Strung between the wooden poles of the game. Other models get none."));
        }
        if spacing(ui, t("Street lamps in the middle"), &mut s.lamp_spacing, 30.0) { model_field(ui, t("Lamp"), &mut s.lamp, cx); }
        spacing(ui, t("Trees by the pavement"), &mut s.tree_spacing, 15.0);
        count_row(ui, t("Bus stops"), &mut s.bus_stops, 0..=20);
        count_row(ui, t("Water pumps"), &mut s.pumps, 0..=20);
        share(ui, t("Benches and bins"), &mut s.benches);
        ui.checkbox(&mut s.signs, t("Road signs at junctions"));
    });
    group(ui, "town_ground", t("Ground"), false, |ui| {
        let s = &mut g.ground;
        number(ui, t("Max slope"), &mut s.max_slope, 2.0..=45.0);
        ui.checkbox(&mut s.flatten, t("Level the ground under buildings"));
        ui.checkbox(&mut s.clear, t("Clear trees and bushes")).on_hover_text(t("Takes away the plants in the way of streets, buildings and yards. They come back when the place is deleted."));
        skipped(ui, &mut s.skip, cx);
        ui.checkbox(&mut s.paint, t("Paint surfaces"));
        if s.paint {
            layer_pick(ui, "town_yard", t("Yards"), &mut s.yard, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "town_roadside", t("Roadside"), &mut s.roadside, &cx.layers, &cx.layer_pics);
            layer_pick(ui, "town_middle", t("In the middle"), &mut s.middle, &cx.layers, &cx.layer_pics);
            row(ui, &t("Past the road's edge m"), |ui| { ui.add(crate::theme::ValueField::new(&mut s.past_road, -5.0..=15.0)).on_hover_text(t("How far the surface under a street reaches past its edge on each side. 0 is as wide as the street with its pavements, below 0 is narrower.")); });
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
        if ui.button(format!("+ {}", t("Add a surface"))).clicked() {
            if let Some(n) = cx.layers.iter().find(|n| !list.contains(n)) { list.push(n.clone()); }
        }
        let woods: Vec<&String> = cx.layers.iter().filter(|n| town::is_forest_floor(n) && !list.contains(n)).collect();
        if !woods.is_empty() && ui.button(format!("+ {}", t("Forest floors"))).on_hover_text(t("Adds the surfaces of this map that are named like the ground of a forest, so the woods that are there stay.")).clicked() {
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
    ui.checkbox(&mut s.use_roads, t("Build along roads that are already there")).on_hover_text(t("Roads through the place become its main streets, and side streets join them."));
    let mut link = s.link > 0.0;
    if ui.checkbox(&mut link, t("Join a road nearby")).on_hover_text(t("Leads the main street on to the nearest road outside the place.")).changed() { s.link = if link { 250.0 } else { 0.0 }; }
    if link { number(ui, t("Up to m"), &mut s.link, 20.0..=1000.0); }
    let mut own = s.heading.is_some();
    if ui.checkbox(&mut own, t("Set the direction of the main street")).on_hover_text(t("Otherwise it follows the flattest way through the place.")).changed() { s.heading = own.then_some(90.0); }
    if let Some(h) = &mut s.heading { number(ui, t("Direction °"), h, 0.0..=360.0); }
    number(ui, t("Side streets every m"), &mut s.block, 40.0..=300.0);
    number(ui, t("Longest side street m"), &mut s.length, 40.0..=1500.0);
    share(ui, t("Side streets built"), &mut s.branches);
    share(ui, t("Of them lanes"), &mut s.lanes);
    share(ui, t("Dead ends"), &mut s.dead_ends);
    share(ui, t("Bends"), &mut s.curves);
    number(ui, t("Steepest street %"), &mut s.max_grade, 2.0..=30.0);
    ui.checkbox(&mut s.grade, t("Level the ground under streets"));
    let mut square = s.square > 0.0;
    if ui.checkbox(&mut square, t("Open square in the middle")).changed() { s.square = if square { 34.0 } else { 0.0 }; }
    if square { number(ui, t("Side of the square m"), &mut s.square, 20.0..=120.0); }
}

/// The buildings by what they are for, each with where it stands and its front.
fn buildings(ui: &mut egui::Ui, g: &mut TownGen, cx: &KindContext) {
    ui.weak(t("The front is the side of the model that looks at the road. Automatic takes the side the game's maps turn to the road, and for other models the side with the most doors."));
    let mut remove = None;
    for role in TownRole::ALL {
        let count = g.buildings.iter().filter(|b| b.role == role).count();
        group(ui, &format!("town_role_{role:?}"), format!("{} ({count})", t(role.name())), false, |ui| {
            let list = ui.vertical(|ui| {
                for (i, b) in g.buildings.iter_mut().enumerate().filter(|(_, b)| b.role == role) {
                    ui.push_id(i, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut b.weight).speed(0.05).range(0.0..=100.0)).on_hover_text(t("Weight"));
                            if let Some(p) = &b.prefab {
                                ui.add(egui::Label::new(crate::icons::with(crate::icons::PACKAGE, &p.name)).truncate()).on_hover_text(t("A prefab of the library"));
                            } else {
                                crate::slots::small_picture(ui, &b.model, &cx.thumbs);
                                ui.add(egui::Label::new(b.model.rsplit('\\').next().unwrap_or(&b.model)).truncate()).on_hover_text(b.model.as_str());
                            }
                            if ui.small_button("✖").on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                        });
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
            crate::theme::drop_zone(&list, crate::theme::dragging_models(&list.ctx));
            let mut added: Vec<String> = crate::theme::dropped_models(&list).iter().map(|m| m.to_string()).collect();
            added.extend(crate::theme::add_models_box(ui).iter().map(|m| m.to_string()));
            if ui.button(format!("+ {}", t("Add selected model"))).clicked() { added.extend(cx.model.clone()); }
            for model in added {
                if !g.buildings.iter().any(|b| b.role == role && b.model.eq_ignore_ascii_case(&model)) { g.buildings.push(TownBuilding { model, role, roads: role.usual_roads(), ..Default::default() }); }
            }
        });
    }
    if let Some(i) = remove { g.buildings.remove(i); }
}

/// What a prefab is called as a kind of place.
fn place_name(role: TownRole) -> String {
    if role == TownRole::Flats { t("Housing estate") } else { t(role.name()) }
}

/// The prefabs of the library that say what they are, each ticked when the place uses it.
fn prefabs(ui: &mut egui::Ui, g: &mut TownGen, cx: &KindContext) {
    ui.weak(t("Plots and places you laid out yourself. Save the selected objects as a prefab and choose in its details what it is; it is then listed here."));
    let list = ui.vertical(|ui| {
        let (mut add, mut remove) = (None, None);
        let known = |id: u64| cx.prefabs.iter().any(|p| p.id == id);
        // Those of the map that this library does not have come from another computer.
        let foreign: Vec<_> = g.buildings.iter().filter_map(|b| b.prefab.as_deref()).filter(|p| !known(p.id)).cloned().collect();
        let mut shown: Vec<&dz_core::library::Prefab> = cx.prefabs.iter().filter(|p| p.place.is_some() || g.has_prefab(p.id)).chain(&foreign).collect();
        shown.sort_by_key(|p| TownRole::ALL.iter().position(|r| Some(*r) == p.place));
        for p in shown {
            ui.push_id(p.id, |ui| ui.horizontal(|ui| {
                let mut on = g.has_prefab(p.id);
                if ui.checkbox(&mut on, "").changed() { if on { add = Some(p.clone()); } else { remove = Some(p.id); } }
                if let Some(b) = g.buildings.iter_mut().find(|b| b.prefab.as_ref().is_some_and(|q| q.id == p.id)) {
                    ui.add(egui::DragValue::new(&mut b.weight).speed(0.05).range(0.0..=100.0)).on_hover_text(t("Weight against the models of the same kind. It starts as high as all of them together, so about every second one is this prefab."));
                }
                let name = if known(p.id) { p.name.clone() } else { tf("{0} (not in the library)", &[&p.name]) };
                ui.add(egui::Label::new(format!("{}: {name}", place_name(p.place.unwrap_or(TownRole::Other)))).truncate());
            }));
        }
        if let Some(p) = add { g.add_prefab(&p); }
        if let Some(id) = remove { g.remove_prefab(id); }
        ui.add_space(4.0);
        ui.weak(t("Drop prefabs here to add them"));
    }).response;
    let dragged = egui::DragAndDrop::payload::<LibDrag>(&list.ctx).is_some_and(|d| matches!(*d, LibDrag::Prefab(_)));
    crate::theme::drop_zone(&list, dragged);
    if dragged {
        if let Some(LibDrag::Prefab(id)) = crate::theme::take::<LibDrag>(&list).as_deref() {
            if let Some(p) = cx.prefabs.iter().find(|p| p.id == *id) { g.add_prefab(p); }
        }
    }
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
                    ui.checkbox(&mut f.street, t("Also by the road"));
                    if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() { remove = Some(i); }
                });
            });
        });
    }
    if let Some(i) = remove { list.remove(i); }
    if ui.button(format!("+ {}", t("Add a fence"))).clicked() { list.push(TownFence { model: cx.model.clone().unwrap_or_default(), weight: 1.0, street: true, ..Default::default() }); }
}
