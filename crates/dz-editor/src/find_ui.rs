//! Choosing many objects at once and changing them together: the window that finds objects by
//! what they are and where they stand, and the part of the Details that changes all selected
//! objects. The search itself is in `dz_core::find`, the changes are in `dz_core::bulk`.
use crate::app::{App, Pick};
use crate::brush_ground;
use crate::i18n::{t, tf};
use crate::icons;
use crate::library_ui::ConditionField;
use crate::theme::{self, row, section, subsection, ValueField};
use dz_core::bulk::{Randomize, SetAll};
use dz_core::find::{find, ObjectQuery, PlacedBy};
use eframe::egui::{self, vec2};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct FindObjects {
    pub open: bool,
    /// The field takes the keyboard when the window opens.
    focus: bool,
    pub query: ObjectQuery,
    /// Only inside the areas selected in the Shapes tool.
    in_areas: bool,
    found: usize,
    /// How many of each model were found, most first.
    models: Vec<(u32, usize)>,
    /// What the numbers were worked out for.
    seen: Option<Seen>,
}

#[derive(PartialEq)]
struct Seen {
    query: ObjectQuery,
    areas: Option<BTreeSet<(usize, usize)>>,
    revisions: (u64, u64),
    hidden: usize,
}

/// Opens the window with the field ready to type in; `text` is looked for at once.
pub fn open(app: &mut App, text: Option<String>) {
    app.find.open = true;
    app.find.focus = true;
    if let Some(text) = text {
        app.find.query = ObjectQuery { text, ..Default::default() };
        app.find.in_areas = false;
    }
}

/// The objects that fit the window now.
fn search(app: &App, maps: &dz_core::analysis::TerrainMaps) -> Vec<u32> {
    let Some(d) = &app.doc else { return Vec::new() };
    let areas = app.find.in_areas.then(|| app.selected_rings());
    let mut ids = find(&d.world, &app.find.query, areas.as_deref(), &app.db, maps, &crate::asset_browser::search_places(app));
    ids.retain(|id| !app.hidden_objects.contains(id));
    ids
}

/// Counts what fits again after a change. False while the ground is still being worked out.
fn refresh(app: &mut App, ctx: &egui::Context) -> bool {
    crate::asset_browser::keep_templates_current(app);
    let query = app.find.query.clone();
    let Some(maps) = brush_ground::ready(app, &query.ground) else { return false };
    let Some(d) = &app.doc else { return true };
    let now = Seen { query, areas: app.find.in_areas.then(|| app.shape.selection.clone()), revisions: (d.history.revision, d.world.objects.revision), hidden: app.hidden_objects.len() };
    // Not while something is dragged, which changes the map in every frame.
    if app.find.seen.as_ref() == Some(&now) || ctx.input(|i| i.pointer.any_down()) {
        return true;
    }
    let ids = search(app, &maps);
    let Some(d) = &app.doc else { return true };
    let mut count: HashMap<u32, usize> = HashMap::new();
    for o in ids.iter().filter_map(|id| d.world.objects.get(*id)) {
        *count.entry(o.model).or_default() += 1;
    }
    let mut models: Vec<(u32, usize)> = count.into_iter().collect();
    models.sort_by_key(|(m, n)| (std::cmp::Reverse(*n), *m));
    (app.find.found, app.find.models, app.find.seen) = (ids.len(), models, Some(now));
    true
}

/// Takes what fits into the selection, or out of it; of one model only with `model`.
pub fn select(app: &mut App, pick: Pick, model: Option<u32>) {
    crate::asset_browser::keep_templates_current(app);
    let ground = app.find.query.ground.clone();
    let maps = brush_ground::maps(app, &ground);
    let mut ids = search(app, &maps);
    if let (Some(m), Some(d)) = (model, &app.doc) {
        ids.retain(|id| d.world.objects.get(*id).is_some_and(|o| o.model == m));
    }
    app.pick_objects(ids, pick);
}

pub fn window(app: &mut App, ctx: &egui::Context) {
    if !app.find.open {
        return;
    }
    if app.doc.is_none() {
        app.find.open = false;
        return;
    }
    let ready = refresh(app, ctx);
    let mut open = true;
    let mut chosen: Option<(Pick, Option<u32>)> = None;
    let title = icons::with(icons::BINOCULARS, &t("Find objects"));
    theme::PopupWindow::new(egui::Id::new("find_objects"), &title).default_size([400.0, 600.0]).min_size([330.0, 320.0]).show(ctx, &mut open, |ui| {
        let mut q = std::mem::take(&mut app.find.query);
        let width = ui.available_width();
        let field = theme::search_field(ui, &mut q.text, &t("Part of the model name or folder"), width)
            .on_hover_text(t("Every word must be in the name. A word after a minus must not, and a comma stands between alternatives: wreck -boat, barrel"));
        if std::mem::take(&mut app.find.focus) {
            field.request_focus();
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            chosen = Some((Pick::Replace, None));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let n = app.find.found;
            if !ready {
                ui.spinner();
                ui.weak(t("Working out the ground..."));
            } else if n == 0 {
                ui.weak(t("Nothing found"));
            } else {
                ui.colored_label(theme::pal().ok, icons::with(icons::CHECK_CIRCLE, &tf("{0} objects found", &[&n.to_string()])));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let clear = !q.is_empty() || app.find.in_areas;
                if ui.add_enabled(clear, egui::Button::new(icons::ARROW_COUNTER_CLOCKWISE).small()).on_hover_text(t("Clear all conditions")).clicked() {
                    q = ObjectQuery::default();
                    app.find.in_areas = false;
                }
            });
        });
        ui.add_space(2.0);
        let any = ready && app.find.found > 0;
        theme::button_columns(ui, 3, |c| {
            let w = c[0].available_width();
            let buttons = [
                (Pick::Replace, icons::SELECTION_ALL, t("Select"), t("Selects these objects instead of what is selected now.")),
                (Pick::Add, icons::PLUS, t("Add"), t("Adds these objects to the selection.")),
                (Pick::Remove, icons::MINUS, t("Take out"), t("Takes these objects out of the selection.")),
            ];
            for (c, (pick, icon, name, tip)) in c.iter_mut().zip(buttons) {
                if c.add_enabled(any, egui::Button::new(icons::with(icon, &name)).min_size(vec2(w, 24.0))).on_hover_text(tip).clicked() {
                    chosen = Some((pick, None));
                }
            }
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            section(ui, &icons::with(icons::CUBE, &t("Objects")), true, |ui| object_rows(app, ui, &mut q));
            section(ui, &icons::with(icons::MOUNTAINS, &t("Ground under them")), true, |ui| brush_ground::conditions(app, ui, &mut q.ground));
            section(ui, &icons::with(icons::LIST_BULLETS, &t("Found models")), true, |ui| {
                // The most used ones; a longer list helps no one.
                const SHOWN: usize = 100;
                let Some(d) = &app.doc else { return };
                for (m, n) in app.find.models.iter().take(SHOWN) {
                    let Some(path) = d.world.objects.models.get(*m as usize).map(|m| m.path.as_str()) else { continue };
                    let name = path.rsplit('\\').next().unwrap_or(path).trim_end_matches(".p3d");
                    let r = theme::list_row(ui, false, icons::CUBE, theme::pal().kind_model, name, &n.to_string()).on_hover_text(format!("{path}\n{}", t("Click selects only these. With Shift they are added to the selection.")));
                    if r.clicked() {
                        chosen = Some((if ui.input(|i| i.modifiers.shift) { Pick::Add } else { Pick::Replace }, Some(*m)));
                    }
                }
                if app.find.models.len() > SHOWN {
                    ui.weak(tf("and {0} more models", &[&(app.find.models.len() - SHOWN).to_string()]));
                }
            });
        });
        app.find.query = q;
    });
    app.find.open = open;
    if let Some((pick, model)) = chosen {
        select(app, pick, model);
    }
}

/// What the objects themselves must be like.
fn object_rows(app: &mut App, ui: &mut egui::Ui, q: &mut ObjectQuery) {
    let Some(d) = &app.doc else { return };
    row(ui, &t("Layer"), |ui| {
        let layers = &d.world.object_layers;
        let shown = q.layer.and_then(|l| layers.get(l as usize)).map_or_else(|| t("Every layer"), |l| l.name.clone());
        egui::ComboBox::from_id_salt("find_layer").selected_text(shown).width(ui.available_width()).show_ui(ui, |ui| {
            ui.selectable_value(&mut q.layer, None, t("Every layer"));
            for (i, l) in layers.iter().enumerate().filter(|(_, l)| !l.deleted) {
                ui.selectable_value(&mut q.layer, Some(i as u16), &l.name);
            }
        });
    });
    row(ui, &t("Placed by"), |ui| {
        let name = |p| match p { PlacedBy::Anyone => t("Anyone"), PlacedBy::Hand => t("Hand or import"), PlacedBy::Generator => t("A generator") };
        egui::ComboBox::from_id_salt("find_maker").selected_text(name(q.placed_by)).width(ui.available_width()).show_ui(ui, |ui| {
            for p in [PlacedBy::Anyone, PlacedBy::Hand, PlacedBy::Generator] {
                ui.selectable_value(&mut q.placed_by, p, name(p));
            }
        });
    });
    let areas = app.selected_areas();
    theme::check_row(ui, &mut app.find.in_areas, t("In the selected areas")).on_hover_text(t("Only inside the areas selected in the Shapes tool."));
    if app.find.in_areas && areas == 0 {
        ui.colored_label(theme::pal().warn, icons::with(icons::WARNING, &t("No area is selected in the Shapes tool.")));
    }
    let own = [
        ConditionField { label: t("Over the ground m"), hint: t("From the ground up to the bottom of the object; below 0 it is sunk into the ground."), value: &mut q.over_ground, default: [0.5, 100.0], bounds: -100.0..=100.0, speed: 0.1 },
        ConditionField { label: t("Leaning °"), hint: t("How far the object leans from upright."), value: &mut q.tilt, default: [10.0, 180.0], bounds: 0.0..=180.0, speed: 0.5 },
        ConditionField { label: t("Scale"), hint: t("1 is the size of the model."), value: &mut q.scale, default: [0.0, 0.8], bounds: 0.0..=10.0, speed: 0.01 },
    ];
    for f in own {
        brush_ground::condition(ui, f, "");
    }
}

/// The values of the part of the Details that changes all selected objects.
pub struct Bulk {
    random: Randomize,
    set: SetAll,
    /// Percent of the selection.
    part: f32,
    /// Every n-th object along the line instead of a random part.
    every: bool,
    /// Every how many objects, and which of them comes first (from 0).
    every_n: u32,
    every_start: u32,
}

impl Default for Bulk {
    fn default() -> Self {
        Self { random: Default::default(), set: Default::default(), part: 30.0, every: false, every_n: 3, every_start: 0 }
    }
}

/// Changes to all selected objects, in the Details.
pub fn bulk_section(app: &mut App, ui: &mut egui::Ui) {
    // A whole road or generator is changed through its own settings.
    if app.whole.is_some() {
        return;
    }
    let (mut randomize, mut set, mut part) = (false, false, None);
    section(ui, &icons::with(icons::STACK_SIMPLE, &t("Change together")), false, |ui| {
        let b = &mut app.bulk;
        subsection(ui, &t("At random"), true, |ui| {
            crate::theme::slider_field(ui, &t("Turn ±°"), ValueField::new(&mut b.random.turn, 0.0..=180.0));
            row(ui, &t("Size × from – to"), |ui| brush_ground::range_fields(ui, &mut b.random.size, 0.1..=3.0, false));
            crate::theme::slider_field(ui, &t("Move ±m"), ValueField::new(&mut b.random.shift, 0.0..=50.0).logarithmic(true));
            crate::theme::slider_field(ui, &t("Raise or lower ±m"), ValueField::new(&mut b.random.raise, 0.0..=10.0).logarithmic(true));
            randomize = wide(ui, icons::SHUFFLE, t("Randomize")).on_hover_text(t("Each object changes by an amount of its own. Click again to change them further; Undo takes it back.")).clicked();
        });
        subsection(ui, &t("The same for all"), true, |ui| {
            let fields = [
                (t("Yaw"), &mut b.set.yaw, 0.0, 0.0..=360.0),
                (t("Scale"), &mut b.set.scale, 1.0, 0.1..=5.0),
                (t("Height over the ground m"), &mut b.set.over_ground, 0.0, -20.0..=20.0),
            ];
            for (label, value, default, bounds) in fields {
                let mut on = value.is_some();
                if theme::check_row(ui, &mut on, &label).changed() { *value = on.then_some(default); }
                if let Some(v) = value { row(ui, "", |ui| { ui.add(ValueField::new(v, bounds)); }); }
            }
            let any = !b.set.is_empty();
            ui.add_enabled_ui(any, |ui| set = wide(ui, icons::CHECK, t("Apply to all")).clicked());
        });
        subsection(ui, &t("A part"), true, |ui| {
            row(ui, &t("Which"), |ui| {
                theme::segmented(ui, &mut b.every, &[
                    (false, t("At random"), String::new()),
                    (true, t("Every N-th"), t("Every N-th object along the line they stand in, as along a fence or a row of lamps.")),
                ]);
            });
            if b.every {
                crate::theme::slider_field(ui, &t("Every"), ValueField::new(&mut b.every_n, 2..=100).step_by(1.0));
                let last = b.every_n.saturating_sub(1);
                b.every_start = b.every_start.min(last);
                row(ui, &t("Start at"), |ui| {
                    ui.add(ValueField::new(&mut b.every_start, 0..=last).step_by(1.0)).on_hover_text(t("Which object of each group is taken: 0 is the first, from the end of the line."));
                });
            } else {
                crate::theme::slider_field(ui, &t("How many"), ValueField::new(&mut b.part, 1.0..=99.0).step_by(1.0).suffix(" %"));
            }
            crate::details_search::item(ui, &[&t("Keep selected"), &t("Delete")], |ui| theme::button_columns(ui, 2, |c| {
                let w = c[0].available_width();
                if c[0].add(egui::Button::new(icons::with(icons::SELECTION, &t("Keep selected"))).min_size(vec2(w, 24.0))).on_hover_text(t("Only this part of the objects stays selected.")).clicked() { part = Some(false); }
                if c[1].add(egui::Button::new(icons::with(icons::TRASH, &t("Delete"))).min_size(vec2(w, 24.0))).on_hover_text(t("Deletes this part of the objects; the others stay selected.")).clicked() { part = Some(true); }
            }));
        });
    });
    if randomize { randomize_selection(app); }
    if set {
        let set = app.bulk.set;
        app.change_selection(t("Change together"), |o, w| set.apply(o, &w.height));
    }
    if let Some(delete) = part {
        if app.bulk.every {
            let (n, start) = (app.bulk.every_n as usize, app.bulk.every_start as usize);
            take_every(app, n, start, delete);
        } else {
            take_part(app, delete);
        }
    }
}

fn wide(ui: &mut egui::Ui, icon: &str, name: String) -> egui::Response {
    ui.add_space(2.0);
    let w = ui.available_width();
    crate::details_search::widget(ui, icons::with(icon, &name), |ui, name| ui.add(egui::Button::new(name).min_size(vec2(w, 24.0))))
}

pub fn randomize_selection(app: &mut App) {
    let (random, db, stick) = (app.bulk.random, app.db.clone(), app.settings.align_to_ground);
    let mut rng = rand::thread_rng();
    app.change_selection(t("Randomize"), |o, w| {
        let mut n = random.apply(o, &w.height, w.meta.size_m(), &mut rng);
        // "Stick to the ground", as when objects are moved or turned by hand.
        if stick && (n.x, n.z, n.yaw) != (o.x, o.z, o.yaw) && !db.get(w.objects.model_path(o)).placement.skews() {
            (n.pitch, n.roll) = dz_core::gen::slope_angles(&w.height, n.x, n.z, n.yaw);
        }
        n
    });
}

/// Keeps a random part of the selection selected, or deletes it and keeps the rest.
fn take_part(app: &mut App, delete: bool) {
    let all: Vec<u32> = app.selection.iter().copied().collect();
    let part = dz_core::bulk::random_part(&all, app.bulk.part / 100.0, &mut rand::thread_rng());
    keep_or_delete(app, part, delete);
}

/// Keeps every `n`-th selected object along their line selected, or deletes those and keeps the
/// rest. A model can then be put in place of the ones kept, with Replace model.
pub fn take_every(app: &mut App, n: usize, start: usize, delete: bool) {
    let Some(doc) = &app.doc else { return };
    let objects = &doc.world.objects;
    let points: Vec<(u32, f32, f32)> = app.selection.iter().filter_map(|&id| objects.get(id).map(|o| (id, o.x, o.z))).collect();
    let part = dz_core::bulk::every_nth(&points, n, start);
    keep_or_delete(app, part, delete);
}

fn keep_or_delete(app: &mut App, part: Vec<u32>, delete: bool) {
    if !delete {
        app.pick_objects(part, Pick::Replace);
        return;
    }
    let part: BTreeSet<u32> = part.into_iter().collect();
    let rest: BTreeSet<u32> = app.selection.difference(&part).copied().collect();
    app.selection = part;
    app.delete_selection();
    app.selection = rest;
    app.selection_rev += 1;
}
