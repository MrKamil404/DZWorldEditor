//! The settlement network in the editor: its settings, the list of places, and the places drawn
//! over the map, where they are moved, left out and added before anything is built. The choice
//! itself is in [`dz_core::places`].
use super::*;
use super::town_ui::{choice, ring, share};
use crate::camera::View;
use dz_core::places::{self, Chosen, Place, PlacesGen, Survey};
use dz_core::town::{TownRegion, TownSize};
use std::cell::{Cell, RefCell};
use std::sync::mpsc::{Receiver, TryRecvError};

/// What the editor keeps about settlement networks.
#[derive(Default)]
pub struct Places {
    /// The places being chosen: for which generator, with which settings.
    waiting: Option<(u64, String, Receiver<anyhow::Result<Chosen>>)>,
    /// The settings that gave nothing, not tried again, and why.
    failed: Option<(String, String)>,
    /// How many places found no room with these settings.
    missing: Option<(String, u32)>,
    drag: Option<Drag>,
    /// A click on the map adds a place.
    pub adding: bool,
    /// The place under the pointer in the list.
    pointed: Cell<Option<u64>>,
    /// The place whose full town generator settings are being edited inline.
    editing: Option<u64>,
}

/// A place held by the mouse.
struct Drag {
    place: u64,
    /// From the pointer to the middle of the place.
    grab: [f32; 2],
    from: egui::Pos2,
    moved: bool,
    before: Vec<GeneratorInstance>,
}

/// What the panel needs to know besides the settings.
#[derive(Default)]
pub(super) struct PanelContext {
    /// Set on the map, so there is a list of places.
    placed: bool,
    choosing: bool,
    adding: bool,
    note: Option<String>,
    acts: RefCell<Vec<Act>>,
    /// Shown as a step of the planner, which has the buildings as a step of their own.
    pub(super) in_plan: bool,
    editing: Option<u64>,
}

enum Act {
    Add(bool),
    GoTo([f32; 2], f32),
    Point(u64),
    Fit,
    Rename(u64),
    Edit(u64),
}

pub(super) fn panel_context(app: &App, kind: &GeneratorKind, id: Option<u64>) -> Option<PanelContext> {
    let GeneratorKind::Places(g) = kind else { return None };
    let key = g.settings_key();
    let note = app.places.failed.as_ref().filter(|f| f.0 == key).map(|f| f.1.clone()).or_else(|| app.places.missing.as_ref().filter(|m| m.0 == key && m.1 > 0).map(|m| no_room(m.1)));
    Some(PanelContext { placed: id.is_some(), choosing: app.places.waiting.is_some(), adding: app.places.adding, note, acts: Default::default(), in_plan: false, editing: app.places.editing })
}

fn no_room(n: u32) -> String {
    tf("{0} places found no room. Try less open land between them or a higher slope limit.", &[&n.to_string()])
}

pub(super) fn gen_mut(app: &mut App, id: u64) -> Option<&mut PlacesGen> {
    let g = app.doc.as_mut()?.world.generators.iter_mut().find(|g| g.id == id)?;
    if let GeneratorKind::Places(g) = &mut g.kind { Some(g) } else { None }
}

/// The settlement network whose places are drawn over the map.
fn shown(app: &App) -> Option<(u64, &PlacesGen)> {
    let id = app.selected_generator.filter(|_| app.mode != Mode::Mission)?;
    let g = app.doc.as_ref()?.world.generators.iter().find(|g| g.id == id)?;
    if let GeneratorKind::Places(g) = &g.kind { Some((id, g)) } else { None }
}

/// Changes the places of a network as a step to undo.
fn change(app: &mut App, id: u64, label: String, f: impl FnOnce(&mut PlacesGen)) {
    let Some(before) = app.doc.as_ref().map(|d| d.world.generators.clone()) else { return };
    let Some(g) = gen_mut(app, id) else { return };
    f(g);
    if let Some(d) = &mut app.doc { d.history.push(label, Change::Generators(before)); }
}

/// Chooses the places again when the settings were changed.
pub fn keep(app: &mut App) {
    let ready = app.places.waiting.as_ref().and_then(|w| match w.2.try_recv() {
        Ok(r) => Some(r),
        Err(TryRecvError::Empty) => None,
        Err(_) => Some(Err(anyhow::anyhow!(t("Internal error")))),
    });
    if let Some(made) = ready {
        let Some((id, key, _)) = app.places.waiting.take() else { return };
        match made {
            Err(e) => app.places.failed = Some((key, t(&format!("{e:#}")))),
            Ok(c) => {
                if let Some(g) = gen_mut(app, id).filter(|g| g.settings_key() == key) {
                    let missing = c.missing;
                    g.take(c);
                    (app.places.missing, app.places.failed) = (Some((key, missing)), None);
                }
            }
        }
    }
    if app.places.adding && shown(app).is_none() { app.places.adding = false; }
    // Not in the middle of a change: a value being dragged goes through many.
    if app.places.waiting.is_some() || app.task.is_some() || app.ctx.input(|i| i.pointer.any_down()) { return; }
    let Some((id, g)) = shown(app) else { return };
    if !g.out_of_date() { return; }
    let (g, key) = (g.clone(), g.settings_key());
    if app.places.failed.as_ref().is_some_and(|f| f.0 == key) { return; }
    let Some(d) = &app.doc else { return };
    let land = Survey::of(&d.world, Some(id));
    let (tx, rx) = std::sync::mpsc::channel();
    let ctx = app.ctx.clone();
    std::thread::spawn(move || {
        let _ = tx.send(App::bg_pool().install(|| places::choose(&land, &g, &dz_core::Job::default())));
        ctx.request_repaint();
    });
    app.places.waiting = Some((id, key, rx));
}

/// Puts the places on the map, each with a generator of its own, and lets these build.
pub(super) fn run(app: &mut App, id: u64) {
    let Some(d) = &app.doc else { return };
    let Some(inst) = d.world.generators.iter().find(|g| g.id == id) else { return };
    let GeneratorKind::Places(g) = &inst.kind else { return };
    let (label, g, land) = (inst.name.clone(), (**g).clone(), Survey::of(&d.world, Some(id)));
    app.places.adding = false;
    app.spawn(label.clone(), move |job| {
        let chosen = places::choose(&land, &g, job)?;
        Ok(Box::new(move |a: &mut App| {
            let missing = chosen.missing;
            let Some(d) = a.doc.as_mut() else { return };
            if !d.world.generators.iter().any(|x| x.id == id) { return; }
            let put = places::put(&mut d.world, id, Some(chosen));
            if put.changes.iter().any(|c| matches!(c, Change::Objects(_))) { d.dirty.objects = true; }
            d.history.push(label.clone(), Change::Group(put.changes));
            a.selection.retain(|i| d.world.objects.get(*i).is_some());
            a.selection_rev += 1;
            (a.line.selected_route, a.line.selected_point) = (None, None);
            if let Some(r) = put.height { a.height_changed(r); }
            if let Some(r) = put.mask { a.mask_recomposed(r); }
            let n = put.towns.len().to_string();
            if missing > 0 { a.warn(no_room(missing)); }
            if g.build && !super::planner_ui::at_work(a) && !put.empty.is_empty() {
                put.empty.iter().for_each(|t| a.queue_generator(*t));
                a.info(tf("{0}: {1} places. Building them one after another.", &[&label, &n]));
            } else {
                a.info(tf("{0}: {1} places", &[&label, &n]));
            }
        }) as Finish)
    });
}

// ---------------------------------------------------------------- settings

pub(super) fn panel(ui: &mut egui::Ui, g: &mut PlacesGen, cx: &KindContext) {
    let Some(p) = &cx.places else { return };
    row(ui, &t("Built like on"), |ui| { choice(ui, "places_region", &mut g.region, &TownRegion::ALL, TownRegion::name); });
    if !cx.hide_seed {
        row(ui, &t("Seed"), |ui| {
            ui.add(egui::DragValue::new(&mut g.seed));
            if ui.small_button(crate::icons::DICE_FIVE).on_hover_text(t("Other places. Those you changed or locked stay.")).clicked() {
                g.seed = g.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 16;
            }
        });
    }
    group(ui, "places_counts", t("How many"), true, |ui| {
        count_row(ui, t("Cities"), &mut g.cities, 0..=20);
        count_row(ui, t("Small towns"), &mut g.towns, 0..=60);
        count_row(ui, t("Villages"), &mut g.villages, 0..=200);
        count_row(ui, t("Hamlets"), &mut g.hamlets, 0..=200);
        if p.placed && ui.small_button(t("As many as suit the map")).on_hover_text(t("Counted from the land of this map and how close places lie on the maps of the game.")).clicked() { p.acts.borrow_mut().push(Act::Fit); }
    });
    group(ui, "places_where", t("Where they lie"), true, |ui| {
        number(ui, t("Open land between them m"), &mut g.apart, 0.0..=5000.0);
        number(ui, t("From the edge of the map m"), &mut g.border, 0.0..=5000.0);
        number(ui, t("Max slope"), &mut g.max_slope, 2.0..=30.0);
        share(ui, t("Close to water"), &mut g.water);
        share(ui, t("In valleys"), &mut g.valleys);
    });
    crate::theme::check(ui, &mut g.key_points, t("Names on the map of the game")).on_hover_text(t("Writes each place into the key points, from which the map in the game, the place-name signs and the mission know it."));
    if !p.in_plan { crate::theme::check(ui, &mut g.build, t("Build the places right away")).on_hover_text(t("Generate makes a generator for each place. With this they all run one after another; without it you can lay roads first.")); }
    if p.placed { list(ui, g, p); }
}

fn list(ui: &mut egui::Ui, g: &mut PlacesGen, p: &PanelContext) {
    ui.separator();
    ui.horizontal(|ui| {
        ui.strong(format!("{} ({})", t("Places"), g.on().count()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut adding = p.adding;
            if ui.toggle_value(&mut adding, crate::icons::with(crate::icons::PLUS, &t("Add"))).on_hover_text(t("A click on the map adds a place there.")).changed() { p.acts.borrow_mut().push(Act::Add(adding)); }
        });
    });
    if p.choosing { ui.weak(t("Looking for good places...")); }
    if let Some(n) = &p.note { ui.colored_label(crate::theme::pal().warn, n); }
    ui.weak(t("Drag a place on the map to move it, click it to leave it out. Changed and locked places stay when others are chosen."));
    let mut remove = None;
    let height = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical().id_salt("places_list").max_height(height * 14.0).auto_shrink([false, true]).show_rows(ui, height, g.places.len(), |ui, range| {
        for place in &mut g.places[range] {
            let line = ui.push_id(place.id, |ui| ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                let eye = if place.off { crate::icons::EYE_SLASH } else { crate::icons::EYE };
                if ui.small_button(eye).on_hover_text(if place.off { t("Left out. Click to bring it back.") } else { t("Click to leave it out.") }).clicked() { place.off = !place.off; }
                let room = (ui.available_width() - 208.0).max(60.0);
                if ui.add_enabled(!place.off, egui::TextEdit::singleline(&mut place.name).desired_width(room)).changed() { place.kept = true; }
                let before = place.size;
                egui::ComboBox::from_id_salt("size").width(84.0).selected_text(t(place.size.name())).show_ui(ui, |ui| {
                    for s in TownSize::ALL { ui.selectable_value(&mut place.size, s, t(s.name())); }
                });
                if place.size != before { place.kept = true; }
                let editing_me = p.editing == Some(place.id);
                let gear = if place.settings.is_some() && !editing_me {
                    egui::RichText::new(crate::icons::GEAR).color(crate::theme::pal().accent)
                } else {
                    egui::RichText::new(crate::icons::GEAR)
                };
                if ui.selectable_label(editing_me, gear).on_hover_text(t("Edit town settings")).clicked() {
                    p.acts.borrow_mut().push(Act::Edit(place.id));
                }
                if ui.selectable_label(place.kept, if place.kept { crate::icons::LOCK_SIMPLE } else { crate::icons::LOCK_SIMPLE_OPEN }).on_hover_text(t("Locked places stay when others are chosen.")).clicked() { place.kept = !place.kept; }
                let more = ui.menu_button(crate::icons::DOTS_THREE, |ui| {
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if ui.button(crate::icons::with(crate::icons::CROSSHAIR, &t("Show on the map"))).clicked() { p.acts.borrow_mut().push(Act::GoTo(place.pos, places::radius(place.size))); ui.close_menu(); }
                    if ui.button(crate::icons::with(crate::icons::DICE_FIVE, &t("Another name"))).clicked() { p.acts.borrow_mut().push(Act::Rename(place.id)); ui.close_menu(); }
                    if ui.button(crate::icons::with(crate::icons::TRASH, &t("Delete"))).clicked() { remove = Some(place.id); ui.close_menu(); }
                });
                more.response.on_hover_text(t("More"));
            }).response).inner;
            if ui.rect_contains_pointer(line.rect) { p.acts.borrow_mut().push(Act::Point(place.id)); }
        }
    });
    if let Some(id) = remove { g.remove(id); }
}

/// Does what was clicked in the panel.
pub(super) fn apply(app: &mut App, id: u64, cx: &KindContext) {
    let Some(p) = &cx.places else { return };
    for act in p.acts.take() {
        match act {
            Act::Add(on) => app.places.adding = on,
            Act::GoTo(at, radius) => crate::goto::fly_to(app, dz_core::goto::Spot { x: at[0], z: at[1], radius }),
            Act::Point(place) => app.places.pointed.set(Some(place)),
            Act::Fit => {
                let Some(d) = &mut app.doc else { continue };
                let Some((target, mut g)) = d.world.generators.iter().find(|inst| inst.id == id).and_then(|inst| if let GeneratorKind::Places(g) = &inst.kind { Some((inst.target.clone(), g.clone())) } else { None }) else { continue };
                let area = dz_core::planner::target_polygons(&d.world, &target);
                g.fit_counts_in(&d.world, &area);
                if let Some(x) = d.world.generators.iter_mut().find(|x| x.id == id) { x.kind = GeneratorKind::Places(g); }
            }
            Act::Rename(place) => {
                let Some(d) = &app.doc else { continue };
                let Some((g, p)) = d.world.generators.iter().find(|g| g.id == id).and_then(|g| if let GeneratorKind::Places(g) = &g.kind { Some((g, g.places.iter().find(|p| p.id == place)?)) } else { None }) else { continue };
                let name = places::another_name(&d.world, g, p.size, dz_core::library::new_id());
                change(app, id, t("Rename"), |g| if let Some(p) = g.places.iter_mut().find(|p| p.id == place) { (p.name, p.kept) = (name, true); });
            }
            Act::Edit(place) => {
                app.places.editing = if app.places.editing == Some(place) { None } else { Some(place) };
            }
        }
    }
}

/// Renders the full inline [`TownGen`](dz_core::town::TownGen) settings editor for the selected
/// settlement inside a `Places` generator panel.
pub(super) fn edit_selected_place(app: &mut App, ui: &mut egui::Ui, places_id: u64) {
    let Some(place_id) = app.places.editing else { return };
    let Some((label, town_id, mut town, custom)) = app.doc.as_ref().and_then(|d| {
        let GeneratorKind::Places(pg) = &d.world.generators.iter().find(|g| g.id == places_id)?.kind else { return None };
        let pl = pg.places.iter().find(|pl| pl.id == place_id)?;
        let existing = pl.town.and_then(|tid| {
            let g = d.world.generators.iter().find(|g| g.id == tid)?;
            if let GeneratorKind::Town(t) = &g.kind { Some((tid, (**t).clone())) } else { None }
        });
        match existing {
            Some((tid, t)) => Some((pl.name.clone(), Some(tid), t, false)),
            None => {
                let custom = pl.settings.is_some();
                let t = pl.settings.clone().map(|b| *b).unwrap_or_else(|| dz_core::town::TownGen::preset(pg.region, pl.size));
                Some((pl.name.clone(), None, t, custom))
            }
        }
    }) else {
        app.places.editing = None;
        return;
    };

    let pal = crate::theme::pal();
    let mut close = false;
    let mut reset = false;
    let mut run_one = None;
    ui.add_space(6.0);
    egui::Frame::NONE
        .fill(pal.plate)
        .corner_radius(egui::CornerRadius::same(crate::theme::round().card as u8))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong(crate::icons::with(crate::icons::HOUSE, &label));
                ui.weak(format!("· {}", t(if town_id.is_some() { "On the map" } else { "Planned" })));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button(crate::icons::X).on_hover_text(t("Close")).clicked() {
                        close = true;
                    }
                    if let Some(tid) = town_id {
                        let can_run = app.task.is_none() && !super::planner_ui::at_work(app);
                        if ui.add_enabled(can_run, egui::Button::new(crate::icons::PLAY).small()).on_hover_text(t("Generate this item")).clicked() {
                            run_one = Some(tid);
                        }
                    } else if custom && ui.small_button(crate::icons::ARROW_COUNTER_CLOCKWISE).on_hover_text(t("Reset custom settings")).clicked() {
                        reset = true;
                    }
                });
            });
            ui.separator();
            let mut kind = GeneratorKind::Town(Box::new(town.clone()));
            let changed = ui.push_id(("edit_place_town", place_id), |ui| super::edit_kind_inline(app, ui, &mut kind, town_id)).inner;
            if changed {
                if let GeneratorKind::Town(updated) = kind {
                    town = *updated;
                    if let Some(d) = &mut app.doc {
                        if let Some(tid) = town_id {
                            if let Some(g) = d.world.generators.iter_mut().find(|g| g.id == tid) {
                                g.kind = GeneratorKind::Town(Box::new(town.clone()));
                            }
                        }
                        if let Some(GeneratorKind::Places(pg)) = d.world.generators.iter_mut().find(|g| g.id == places_id).map(|g| &mut g.kind) {
                            if let Some(pl) = pg.places.iter_mut().find(|pl| pl.id == place_id) {
                                pl.size = town.size;
                                pl.kept = true;
                                if town_id.is_none() {
                                    pl.settings = Some(Box::new(town));
                                }
                            }
                        }
                        d.history.revision += 1;
                    }
                }
            }
        });
    if close {
        app.places.editing = None;
    } else if reset {
        if let Some(d) = &mut app.doc {
            if let Some(GeneratorKind::Places(pg)) = d.world.generators.iter_mut().find(|g| g.id == places_id).map(|g| &mut g.kind) {
                if let Some(pl) = pg.places.iter_mut().find(|pl| pl.id == place_id) {
                    pl.settings = None;
                }
            }
            d.history.revision += 1;
        }
    } else if let Some(tid) = run_one {
        super::run_generator(app, tid);
    }
}

// ---------------------------------------------------------------- on the map

/// The place whose mark is under the pointer.
fn place_at(app: &App, v: &View, mouse: egui::Pos2) -> Option<u64> {
    let (_, g) = shown(app)?;
    let w = &app.doc.as_ref()?.world;
    let on_ground = |p: &Place| v.project([p.pos[0], w.height.sample(p.pos[0], p.pos[1]), p.pos[1]]);
    g.places.iter().filter_map(|p| Some((on_ground(p)?.distance(mouse), p.id))).filter(|(d, _)| *d < 13.0).min_by(|a, b| a.0.total_cmp(&b.0)).map(|p| p.1)
}

/// Moving places with the mouse, leaving them out with a click, and adding new ones. True when
/// the pointer was taken.
pub fn map_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: egui::Pos2) -> bool {
    if let Some(mut drag) = app.places.drag.take() {
        let Some((id, _)) = shown(app) else { return false };
        drag.moved |= drag.from.distance(mouse) >= 4.0;
        if let Some(h) = hit.filter(|_| drag.moved) {
            let size = app.doc.as_ref().map_or(0.0, |d| d.world.meta.size_m());
            let at = [h[0] + drag.grab[0], h[2] + drag.grab[1]].map(|v| v.clamp(0.0, size));
            if let Some(p) = gen_mut(app, id).and_then(|g| g.places.iter_mut().find(|p| p.id == drag.place)) { (p.pos, p.kept) = (at, true); }
        }
        if ctx.input(|i| i.pointer.primary_down()) {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            app.places.drag = Some(drag);
            return true;
        }
        let place = drag.place;
        let label = if drag.moved { t("Move a place") } else { t("Leave a place out") };
        if !drag.moved {
            if let Some(p) = gen_mut(app, id).and_then(|g| g.places.iter_mut().find(|p| p.id == place)) { p.off = !p.off; }
        }
        if let Some(d) = &mut app.doc { d.history.push(label, Change::Generators(drag.before)); }
        return true;
    }
    if !biomes_ui::takes_clicks(app) { return false; }
    let Some((id, _)) = shown(app) else { return false };
    if app.places.adding {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { app.places.adding = false; return true; }
        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
        if let Some(h) = hit.filter(|_| resp.clicked()) { add(app, id, [h[0], h[2]]); }
        return true;
    }
    if ctx.input(|i| i.modifiers.any()) { return false; }
    let Some(place) = place_at(app, v, mouse) else { return false };
    ctx.set_cursor_icon(egui::CursorIcon::Grab);
    if ctx.input(|i| i.pointer.primary_pressed()) && resp.is_pointer_button_down_on() {
        let Some(d) = &app.doc else { return false };
        let at = shown(app).and_then(|(_, g)| g.places.iter().find(|p| p.id == place)).map(|p| p.pos);
        if let (Some(at), Some(h)) = (at, hit) {
            app.places.drag = Some(Drag { place, grab: [at[0] - h[0], at[1] - h[2]], from: mouse, moved: false, before: d.world.generators.clone() });
        }
    }
    true
}

/// Adds a place where the map was clicked.
fn add(app: &mut App, id: u64, pos: [f32; 2]) {
    let Some(name) = app.doc.as_ref().and_then(|d| Some(places::another_name(&d.world, shown(app)?.1, TownSize::Village, dz_core::library::new_id()))) else { return };
    change(app, id, t("Add a place"), |g| g.places.push(Place { id: dz_core::library::new_id(), name, pos, kept: true, ..Default::default() }));
}

/// Draws the places of the chosen network: a ring as wide as each, and its name.
pub fn draw(app: &App, painter: &egui::Painter, v: &View) {
    let Some((_, g)) = shown(app) else { return };
    let Some(w) = app.doc.as_ref().map(|d| &d.world) else { return };
    let marked = app.places.pointed.take().or(app.places.drag.as_ref().map(|d| d.place)).or_else(|| painter.ctx().pointer_hover_pos().filter(|p| painter.clip_rect().contains(*p)).and_then(|p| place_at(app, v, p)));
    for p in &g.places {
        let color = match p.size {
            _ if p.off => egui::Color32::from_rgb(150, 150, 150),
            TownSize::City => egui::Color32::from_rgb(255, 96, 80),
            TownSize::SmallTown => egui::Color32::from_rgb(255, 160, 70),
            TownSize::Village => egui::Color32::from_rgb(255, 215, 90),
            TownSize::Hamlet => egui::Color32::from_rgb(190, 225, 120),
        };
        let wide = if marked == Some(p.id) { 3.4f32 } else { 2.0 };
        let line = ring(p.pos, places::radius(p.size));
        for (width, color) in [(wide + 1.6, egui::Color32::from_black_alpha(150)), (wide, color.gamma_multiply(if p.off { 0.5 } else { 1.0 }))] {
            crate::viewport::draw_polyline(painter, v, w, &line, egui::Stroke::new(width, color));
        }
        let Some(at) = v.project([p.pos[0], w.height.sample(p.pos[0], p.pos[1]), p.pos[1]]).filter(|at| painter.clip_rect().expand(40.0).contains(*at)) else { continue };
        painter.circle(at, 6.0, color, egui::Stroke::new(1.5f32, egui::Color32::BLACK));
        let text = if p.off { format!("{} ({})", p.name, t("left out")) } else if p.kept { format!("{} {}", p.name, crate::icons::LOCK_SIMPLE) } else { p.name.clone() };
        let galley = painter.layout_no_wrap(text, egui::FontId::proportional(if matches!(p.size, TownSize::City | TownSize::SmallTown) { 14.0 } else { 12.0 }), egui::Color32::WHITE);
        let at = at + egui::vec2(-galley.size().x * 0.5, 9.0);
        painter.rect_filled(egui::Rect::from_min_size(at - egui::vec2(4.0, 1.0), galley.size() + egui::vec2(8.0, 2.0)), 3.0, egui::Color32::from_black_alpha(150));
        painter.galley(at, galley, egui::Color32::WHITE);
    }
}

/// The command `places` of scripted runs: `add` puts a network on the map, `set {...}` changes its
/// settings, `off N`, `move N X Z`, `new X Z` and `remove N` change places, `state` writes them.
pub fn script(app: &mut App, arg: &str) {
    let (what, rest) = arg.split_once(' ').unwrap_or((arg, ""));
    let found = |app: &App| app.doc.as_ref().and_then(|d| d.world.generators.iter().find(|g| matches!(g.kind, GeneratorKind::Places(_)))).map(|g| g.id);
    let id = shown(app).map(|s| s.0).or_else(|| found(app)).unwrap_or(0);
    let nums: Vec<f32> = rest.split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let place = |g: &PlacesGen| g.places.get(nums.first().map_or(0, |n| *n as usize)).map(|p| p.id);
    match what {
        "add" => add_kind(app, GeneratorKind::Places(Box::default()), t("Settlement network"), None),
        "select" => app.selected_generator = Some(id),
        "set" => if let Some(g) = gen_mut(app, id) { set_json(g, rest, "PLACES"); },
        "off" => change(app, id, t("Leave a place out"), |g| if let Some(p) = place(g).and_then(|id| g.places.iter_mut().find(|p| p.id == id)) { p.off = !p.off; }),
        "move" => if let [_, x, z] = nums[..] { change(app, id, t("Move a place"), |g| if let Some(p) = place(g).and_then(|id| g.places.iter_mut().find(|p| p.id == id)) { (p.pos, p.kept) = ([x, z], true); }) },
        "new" => if let [x, z] = nums[..] { add(app, id, [x, z]) },
        "remove" => if let Some(g) = gen_mut(app, id) { if let Some(p) = place(g) { g.remove(p); } },
        _ => {
            // The list may still be worked out.
            if app.places.waiting.is_some() || shown(app).is_some_and(|(_, g)| g.out_of_date() && app.places.failed.is_none()) {
                if let Some(s) = app.autoscript.as_mut() { s.steps.insert(0, "places state".into()); }
                return;
            }
            let Some(g) = gen_mut(app, id) else { return eprintln!("PLACES none") };
            for (k, p) in g.places.iter().enumerate() {
                eprintln!("PLACE {k} {:?} {:?} {:.0} {:.0} kept={} off={} town={:?}", p.name, p.size, p.pos[0], p.pos[1], p.kept, p.off, p.town);
            }
            eprintln!("PLACES {} gone={} undo={:?}", g.places.len(), g.gone.len(), app.doc.as_ref().and_then(|d| d.history.undo_label()));
        }
    }
}
